//! Frame composition for the fullscreen conversation surface.

use super::fullscreen::FullscreenContentRender;
use super::fullscreen::FullscreenTranscriptLayoutCacheKey;
use super::fullscreen::FullscreenTranscriptSnapshot;
use super::fullscreen::register_fullscreen_link_regions;
use super::fullscreen::render_fullscreen_scrollbar;
use super::fullscreen::render_fullscreen_selection;
use super::fullscreen_agent_strip::AgentStripIdentity;
use super::fullscreen_agent_strip::AgentStripModel;
use super::fullscreen_agent_strip::AgentStripStatus;
use super::fullscreen_agent_strip::AgentStripVisualState;
use super::fullscreen_agent_strip::layout_agent_strip;
use super::fullscreen_mouse::InteractionLayer;
use super::fullscreen_mouse::MouseAction;
use super::fullscreen_mouse::MouseHitMap;
use super::fullscreen_mouse::MouseHitRegion;
use super::fullscreen_mouse::MouseScrollTarget;
use super::fullscreen_transcript_projection::FullscreenTranscriptProjection;
use super::fullscreen_transcript_projection::project_fullscreen_transcript;
use super::*;
use ratatui::buffer::Buffer;
use ratatui::layout::Size;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Clear;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;
use std::sync::Arc;

impl App {
    pub(super) fn render_fullscreen_chat_frame(
        &mut self,
        tui: &mut tui::Tui,
        screen_size: Size,
    ) -> Result<Rect> {
        let frame_id = self.fullscreen.next_frame_id();
        let mut hit_map = MouseHitMap::new(frame_id, screen_size);
        let mut rendered_area = Rect::default();
        let mut content_render = None;
        tui.draw_with_resize_reflow(screen_size.height, screen_size, |frame| {
            let area = frame.area();
            rendered_area = area;
            let rendered = self.render_fullscreen_chat_content(area, frame.buffer, &mut hit_map);
            if let Some(((x, y), cursor_style)) = rendered.cursor {
                frame.set_cursor_style(cursor_style);
                frame.set_cursor_position((x, y));
            }
            content_render = Some(rendered);
        })?;
        if let Some(content_render) = content_render {
            self.fullscreen.rendered_output_blocks = content_render.rendered_output_blocks;
            self.fullscreen.rendered_output_block_rows = content_render.rendered_output_block_rows;
            self.fullscreen.ordered_output_keys = content_render.ordered_output_keys;
            self.fullscreen.bottom_area = Some(content_render.bottom_area);
            self.fullscreen.scrollbar = content_render.scrollbar;
            self.fullscreen.transcript_snapshot = Some(content_render.transcript_snapshot);
        }
        if self.fullscreen.present_hit_map(hit_map) {
            tui.frame_requester().schedule_frame();
        }
        if let Some(delay) = crate::fullscreen_startup_health::mark_frame_presented() {
            tui.frame_requester().schedule_frame_in(delay);
        }
        Ok(rendered_area)
    }

    pub(super) fn render_fullscreen_chat_content(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        hit_map: &mut MouseHitMap,
    ) -> FullscreenContentRender {
        let width = area.width.max(1);
        let history_width = self.chat_widget.history_wrap_width(width);
        let render_mode = self.chat_widget.history_render_mode();
        let thread_id = self.current_displayed_thread_id();
        self.ensure_transcript_entry_ids();
        let cache_key = (history_width, render_mode);
        if self.fullscreen.height_cache_key != Some(cache_key) {
            self.fullscreen.height_cache.clear();
            self.fullscreen.height_cache_key = Some(cache_key);
        }
        let active_identity_source = self.chat_widget.fullscreen_active_cell().map(|cell| {
            (
                super::transcript_identity::cell_pointer(cell),
                cell.transcript_entry_id().cloned(),
            )
        });
        let active_entry_id = match active_identity_source {
            Some((pointer, explicit)) => Some(self.active_transcript_entry_id(pointer, explicit)),
            None => {
                self.clear_active_transcript_entry_id();
                None
            }
        };
        let active_cell = self.chat_widget.fullscreen_active_cell();
        let layout_cache_key = FullscreenTranscriptLayoutCacheKey {
            width: history_width,
            render_mode,
            thread_id,
            output_revision: thread_id
                .map(|thread_id| self.fullscreen.output_blocks.revision(thread_id))
                .unwrap_or_default(),
        };
        let cached_layout = if active_cell.is_none() {
            self.fullscreen
                .transcript_layout_cache
                .as_ref()
                .filter(|(key, _)| *key == layout_cache_key)
                .map(|(_, layout)| Arc::clone(layout))
        } else {
            None
        };
        let projection = if let Some(layout) = cached_layout {
            FullscreenTranscriptProjection::from_cached_layout(layout, &self.transcript_cells)
        } else {
            let output_blocks = &mut self.fullscreen.output_blocks;
            let height_cache = &mut self.fullscreen.height_cache;
            let projection = project_fullscreen_transcript(
                &self.transcript_cells,
                &self.transcript_entry_ids,
                active_cell,
                active_entry_id.as_ref(),
                thread_id,
                history_width,
                render_mode,
                output_blocks,
                |cell, is_active, entry_id| {
                    if is_active || !cell.has_stable_transcript_height() {
                        return cell
                            .display_lines_for_mode(history_width, render_mode)
                            .len();
                    }
                    if !height_cache.contains_key(entry_id) && height_cache.len() >= 16_384 {
                        height_cache.clear();
                    }
                    *height_cache.entry(entry_id.clone()).or_insert_with(|| {
                        cell.display_lines_for_mode(history_width, render_mode)
                            .len()
                    })
                },
            );
            if active_cell.is_none() {
                self.fullscreen.transcript_layout_cache =
                    Some((layout_cache_key, projection.layout_data()));
            }
            projection
        };
        if let Some(thread_id) = thread_id {
            self.fullscreen
                .output_blocks
                .retain_blocks(thread_id, projection.ordered_output_keys.iter().cloned());
        }

        let agent_strip = AgentStripModel::from_navigation_with_status(
            &self.agent_navigation,
            AgentStripIdentity {
                primary_thread_id: self.primary_thread_id,
                displayed_thread_id: thread_id,
            },
            |candidate, status| {
                if self
                    .thread_event_channels
                    .get(&candidate)
                    .and_then(|channel| channel.store.try_lock().ok())
                    .is_some_and(|store| {
                        store.has_pending_thread_approvals()
                            || store.has_pending_thread_user_input()
                    })
                {
                    AgentStripStatus::NeedsAttention
                } else {
                    status
                }
            },
        );

        let bottom = self.chat_widget.fullscreen_bottom_renderable();
        let bottom_height = bottom.desired_height(width).min(area.height);
        let show_agent_strip = self.chat_widget.no_modal_or_popup_active()
            && agent_strip.is_visible()
            && area.height > bottom_height;
        let agent_strip_height = u16::from(show_agent_strip);
        let transcript_height = area
            .height
            .saturating_sub(bottom_height)
            .saturating_sub(agent_strip_height);
        let scroll_top = self.fullscreen.viewports.update_layout(
            thread_id,
            projection.layout.clone(),
            usize::from(transcript_height),
        );
        let visible_lines = projection.visible_lines(scroll_top, usize::from(transcript_height));
        let visible_plain_lines = visible_lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        let unseen_items = self.fullscreen.viewports.unseen_items(thread_id);
        Clear.render(area, buf);
        let transcript_area = Rect::new(area.x, area.y, area.width, transcript_height);
        Paragraph::new(visible_lines).render(transcript_area, buf);
        let transcript_snapshot = FullscreenTranscriptSnapshot {
            area: transcript_area,
            scroll_top,
            lines: visible_plain_lines,
        };
        if let Some(selection) = self.fullscreen.selection {
            render_fullscreen_selection(selection, &transcript_snapshot, buf);
        }
        hit_map.push(MouseHitRegion::scroll_surface(
            transcript_area,
            InteractionLayer::TranscriptContent,
            MouseScrollTarget::Transcript,
        ));
        hit_map.push(MouseHitRegion::click_and_drag(
            transcript_area,
            InteractionLayer::TranscriptContent,
            MouseAction::BeginTextSelection,
        ));
        let scrollbar = render_fullscreen_scrollbar(
            transcript_area,
            projection.total_rows,
            scroll_top,
            buf,
            hit_map,
        );
        for block in &projection.output_blocks {
            let Some(visible_row) = block.header_row.checked_sub(scroll_top) else {
                continue;
            };
            if visible_row >= usize::from(transcript_area.height) || !block.meta.can_expand {
                continue;
            }
            hit_map.push(MouseHitRegion::click(
                Rect::new(
                    transcript_area.x,
                    transcript_area
                        .y
                        .saturating_add(u16::try_from(visible_row).unwrap_or(u16::MAX)),
                    transcript_area.width,
                    1,
                ),
                InteractionLayer::TranscriptContent,
                MouseAction::ToggleOutputBlock(block.id.clone()),
            ));
        }
        register_fullscreen_link_regions(transcript_area, buf, hit_map);
        if unseen_items > 0 && transcript_area.height > 0 {
            let follow_binding =
                crate::keymap::primary_binding(&self.keymap.pager.fullscreen_jump_bottom)
                    .map(|binding| binding.display_label())
                    .unwrap_or_else(|| "bottom binding".to_string());
            let hint = format!("↓ {unseen_items} new items · {follow_binding} to follow");
            let hint_width = transcript_area
                .width
                .saturating_sub(u16::from(scrollbar.is_some()));
            let hint_area = Rect::new(
                transcript_area.x,
                transcript_area.bottom().saturating_sub(1),
                hint_width,
                1,
            );
            Line::from(hint).dim().render(hint_area, buf);
            hit_map.push(MouseHitRegion::click(
                hint_area,
                InteractionLayer::TranscriptChrome,
                MouseAction::FollowTranscriptBottom,
            ));
        }
        let bottom_area = Rect::new(
            area.x,
            area.bottom().saturating_sub(bottom_height),
            area.width,
            bottom_height,
        );
        if show_agent_strip {
            let strip_area = Rect::new(area.x, bottom_area.y.saturating_sub(1), area.width, 1);
            let visual = AgentStripVisualState {
                hovered_action: self.fullscreen.mouse.hovered_action(),
                pressed_action: self.fullscreen.mouse.pressed_action(),
                pending_thread_id: self.pending_agent_thread_id,
            };
            if let Some(layout) = layout_agent_strip(&agent_strip, strip_area, visual) {
                layout.render(buf);
                hit_map.extend(layout.hit_regions().iter().cloned());
            }
        }
        bottom.render(bottom_area, buf);
        hit_map.push(MouseHitRegion::scroll_surface(
            bottom_area,
            InteractionLayer::Composer,
            MouseScrollTarget::Transcript,
        ));
        if let Some(composer_area) = self.chat_widget.fullscreen_composer_hit_area(bottom_area) {
            hit_map.push(MouseHitRegion::click(
                composer_area,
                InteractionLayer::Composer,
                MouseAction::PlaceComposerCursor,
            ));
        }
        let popup_rows = self.chat_widget.fullscreen_popup_rows();
        if self.chat_widget.fullscreen_bottom_mouse_active() {
            let shield_area = if self.chat_widget.has_active_view() {
                area
            } else {
                bottom_area
            };
            hit_map.push(MouseHitRegion::scroll_surface(
                shield_area,
                InteractionLayer::Popup,
                MouseScrollTarget::Popup,
            ));
        }
        for popup_row in popup_rows {
            hit_map.push(
                MouseHitRegion::click(
                    popup_row.rect,
                    InteractionLayer::Popup,
                    MouseAction::SelectPopupItem(popup_row.item_id.into_string()),
                )
                .with_scroll_target(MouseScrollTarget::Popup),
            );
        }
        self.chat_widget.note_rendered_width(area.width);
        let cursor = bottom
            .cursor_pos(bottom_area)
            .map(|position| (position, bottom.cursor_style(bottom_area)));
        FullscreenContentRender {
            cursor,
            rendered_output_blocks: projection
                .output_blocks
                .iter()
                .map(|block| (block.id.clone(), block.meta.clone()))
                .collect(),
            rendered_output_block_rows: projection
                .output_blocks
                .iter()
                .map(|block| (block.id.clone(), block.header_row))
                .collect(),
            ordered_output_keys: projection.ordered_output_keys.clone(),
            bottom_area,
            scrollbar,
            transcript_snapshot,
        }
    }
}

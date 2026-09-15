//! Frame composition for the fullscreen conversation surface.

use super::fullscreen::FullscreenContentRender;
use super::fullscreen::FullscreenTranscriptLayoutCacheKey;
use super::fullscreen::FullscreenTranscriptSnapshot;
use super::fullscreen::register_fullscreen_link_regions;
use super::fullscreen::render_fullscreen_scrollbar;
use super::fullscreen::render_fullscreen_selection;
use super::fullscreen_agent_tree::AgentTreeStatus;
use super::fullscreen_agent_tree::render_agent_tree;
use super::fullscreen_mouse::InteractionLayer;
use super::fullscreen_mouse::MouseAction;
use super::fullscreen_mouse::MouseHitMap;
use super::fullscreen_mouse::MouseHitRegion;
use super::fullscreen_mouse::MouseMode;
use super::fullscreen_mouse::MouseScrollTarget;
use super::fullscreen_transcript_projection::FullscreenTranscriptProjection;
use super::fullscreen_transcript_projection::project_fullscreen_transcript;
use super::*;
use ratatui::buffer::Buffer;
use ratatui::buffer::CellWidth;
use ratatui::layout::Alignment;
use ratatui::layout::Size;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Clear;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;
use std::sync::Arc;
use unicode_width::UnicodeWidthStr;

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
            self.fullscreen.composer_snapshot = content_render.composer_snapshot;
        }
        if self.fullscreen.present_hit_map(hit_map) {
            tui.frame_requester().schedule_frame();
        }
        if let Some(delay) = crate::fullscreen_startup_health::mark_frame_presented() {
            tui.frame_requester().schedule_frame_in(delay);
        }
        if let Some(delay) = self.fullscreen.agent_tree.next_deadline_delay() {
            tui.frame_requester().schedule_frame_in(delay);
        }
        if let Some(delay) = self.fullscreen.copy_toast.next_deadline_delay() {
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
                            .fullscreen_lines_for_mode(history_width, render_mode)
                            .len();
                    }
                    if !height_cache.contains_key(entry_id) && height_cache.len() >= 16_384 {
                        height_cache.clear();
                    }
                    *height_cache.entry(entry_id.clone()).or_insert_with(|| {
                        cell.fullscreen_lines_for_mode(history_width, render_mode)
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
                .retain_blocks(thread_id, projection.retained_output_keys.iter().cloned());
        }

        let bottom = self.chat_widget.fullscreen_bottom_renderable();
        let bottom_height = bottom.desired_height(width).min(area.height);
        let chrome_allowed = self.chat_widget.no_modal_or_popup_active();
        let attention_threads = self
            .agent_navigation
            .tracked_thread_ids()
            .into_iter()
            .filter(|candidate| {
                self.thread_event_channels
                    .get(candidate)
                    .and_then(|channel| channel.store.try_lock().ok())
                    .is_some_and(|store| {
                        store.has_pending_thread_approvals()
                            || store.has_pending_thread_user_input()
                    })
            })
            .collect::<std::collections::HashSet<_>>();
        let agent_tree_rows = if chrome_allowed {
            self.fullscreen.agent_tree.rows(
                &self.agent_navigation,
                self.primary_thread_id,
                thread_id,
                |candidate, status| {
                    if attention_threads.contains(&candidate) {
                        AgentTreeStatus::NeedsInput
                    } else {
                        status
                    }
                },
            )
        } else {
            Vec::new()
        };
        let max_agent_tree_height = area
            .height
            .saturating_sub(bottom_height)
            .min((area.height / 3).max(1));
        let agent_tree_height = u16::try_from(agent_tree_rows.len())
            .unwrap_or(u16::MAX)
            .min(max_agent_tree_height);
        let transcript_surface_height = area
            .height
            .saturating_sub(bottom_height)
            .saturating_sub(agent_tree_height);
        let mut follow_height = u16::from(
            chrome_allowed
                && self.fullscreen.viewports.is_pinned(thread_id)
                && transcript_surface_height > 0,
        );
        let mut transcript_height = transcript_surface_height.saturating_sub(follow_height);
        let mut scroll_top = self.fullscreen.viewports.update_layout(
            thread_id,
            projection.layout.clone(),
            usize::from(transcript_height),
        );
        if follow_height > 0 && !self.fullscreen.viewports.is_pinned(thread_id) {
            follow_height = 0;
            transcript_height = transcript_surface_height;
            scroll_top = self.fullscreen.viewports.update_layout(
                thread_id,
                projection.layout.clone(),
                usize::from(transcript_height),
            );
        }
        let mut sticky_prompt = chrome_allowed
            .then(|| projection.sticky_prompt(scroll_top))
            .flatten();
        let sticky_height = u16::from(sticky_prompt.is_some() && transcript_height > 1);
        if sticky_height > 0 {
            transcript_height = transcript_height.saturating_sub(sticky_height);
            scroll_top = self.fullscreen.viewports.update_layout(
                thread_id,
                projection.layout.clone(),
                usize::from(transcript_height),
            );
            sticky_prompt = projection.sticky_prompt(scroll_top);
        }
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
        let sticky_area = Rect::new(area.x, area.y, area.width, sticky_height);
        if let Some(prompt) = sticky_prompt.filter(|_| sticky_height > 0) {
            Line::from(vec!["› ".dim(), prompt.label.clone().into()])
                .style(crate::style::fullscreen_muted_surface_style())
                .render(sticky_area, buf);
        }
        let transcript_area = Rect::new(
            area.x,
            area.y.saturating_add(sticky_height),
            area.width,
            transcript_height,
        );
        let transcript_snapshot = FullscreenTranscriptSnapshot {
            area: transcript_area,
            scroll_top,
            lines: visible_plain_lines,
        };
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
        let has_scrollbar = transcript_area.width >= 2
            && transcript_area.height >= 2
            && projection.total_rows > usize::from(transcript_area.height);
        for block in &projection.output_blocks {
            let visible_start = block.header_row.max(scroll_top);
            let visible_end = block
                .end_row
                .min(scroll_top.saturating_add(usize::from(transcript_area.height)));
            if visible_start >= visible_end {
                continue;
            }
            let visible_y = transcript_area.y.saturating_add(
                u16::try_from(visible_start.saturating_sub(scroll_top)).unwrap_or(u16::MAX),
            );
            if block.expanded {
                let horizontal_inset = u16::from(transcript_area.width > 2);
                let surface_width = transcript_area
                    .width
                    .saturating_sub(u16::from(has_scrollbar))
                    .saturating_sub(horizontal_inset.saturating_mul(2));
                let surface = Rect::new(
                    transcript_area.x.saturating_add(horizontal_inset),
                    visible_y,
                    surface_width,
                    u16::try_from(visible_end.saturating_sub(visible_start)).unwrap_or(u16::MAX),
                );
                if block.meta.key.kind != crate::history_cell::OutputBlockKind::Edit {
                    buf.set_style(surface, crate::style::fullscreen_muted_surface_style());
                }
                if self.fullscreen.mouse.mode() == MouseMode::Full {
                    hit_map.push(MouseHitRegion::click_and_drag(
                        surface,
                        InteractionLayer::TranscriptContent,
                        MouseAction::ToggleOutputBlock(block.id.clone()),
                    ));
                }
            } else if block.header_row >= scroll_top && block.meta.can_expand {
                hit_map.push(MouseHitRegion::click(
                    Rect::new(transcript_area.x, visible_y, transcript_area.width, 1),
                    InteractionLayer::TranscriptContent,
                    MouseAction::ToggleOutputBlock(block.id.clone()),
                ));
            }
        }
        // Paint row backgrounds after block surfaces, before styled glyphs and selection.
        for (offset, line) in visible_lines.iter().enumerate() {
            if line.style.bg.is_some() {
                let row = Rect::new(
                    transcript_area.x,
                    transcript_area.y + offset as u16,
                    transcript_area.width,
                    /*height*/ 1,
                );
                buf.set_style(row, ratatui::style::Style::reset().patch(line.style));
            }
        }
        Paragraph::new(visible_lines).render(transcript_area, buf);
        if let Some((_, position)) = self.fullscreen.mouse.transcript_selection_drag()
            && let Some(focus) = transcript_snapshot.clamped_point_at(position)
            && let Some(selection) = self.fullscreen.selection.as_mut()
        {
            selection.focus = focus;
        }
        if let Some(selection) = self.fullscreen.selection {
            render_fullscreen_selection(selection, &transcript_snapshot, buf);
        }
        let scrollbar = render_fullscreen_scrollbar(
            transcript_area,
            projection.total_rows,
            scroll_top,
            buf,
            hit_map,
        );
        register_fullscreen_link_regions(transcript_area, buf, hit_map);
        if follow_height > 0 {
            let binding = crate::keymap::primary_binding(&self.keymap.pager.fullscreen_jump_bottom)
                .map(|binding| binding.display_label());
            let follow_area = Rect::new(
                area.x,
                transcript_area.bottom(),
                area.width.saturating_sub(u16::from(scrollbar.is_some())),
                1,
            );
            Line::from(follow_bottom_label(
                follow_area.width,
                unseen_items,
                binding.as_deref(),
            ))
            .alignment(Alignment::Center)
            .dim()
            .render(follow_area, buf);
            if self.fullscreen.mouse.mode() == MouseMode::Full {
                hit_map.push(MouseHitRegion::click(
                    follow_area,
                    InteractionLayer::TranscriptChrome,
                    MouseAction::FollowTranscriptBottom,
                ));
            }
        }
        let bottom_area = Rect::new(
            area.x,
            area.bottom()
                .saturating_sub(agent_tree_height)
                .saturating_sub(bottom_height),
            area.width,
            bottom_height,
        );
        let agent_tree_area =
            Rect::new(area.x, bottom_area.bottom(), area.width, agent_tree_height);
        if agent_tree_height > 0 {
            let scroll = self
                .fullscreen
                .agent_tree
                .visible_scroll(&agent_tree_rows, usize::from(agent_tree_height));
            hit_map.extend(render_agent_tree(
                &agent_tree_rows,
                agent_tree_area,
                scroll,
                buf,
            ));
        }
        self.fullscreen.agent_tree_area = (agent_tree_height > 0).then_some(agent_tree_area);
        self.fullscreen.agent_tree_row_count = agent_tree_rows.len();
        bottom.render(bottom_area, buf);
        hit_map.push(MouseHitRegion::scroll_surface(
            bottom_area,
            InteractionLayer::Composer,
            MouseScrollTarget::Transcript,
        ));
        let composer_area = self.chat_widget.fullscreen_composer_hit_area(bottom_area);
        let composer_snapshot = self
            .chat_widget
            .fullscreen_composer_textarea_area(bottom_area)
            .filter(|_| self.chat_widget.fullscreen_composer_has_text())
            .map(|area| fullscreen_text_snapshot(area, buf));
        if let (Some(selection), Some(snapshot)) = (
            self.fullscreen.composer_selection,
            composer_snapshot.as_ref(),
        ) {
            render_fullscreen_selection(selection, snapshot, buf);
        }
        if let Some(textarea_area) = composer_snapshot.as_ref().map(|snapshot| snapshot.area) {
            hit_map.push(MouseHitRegion::click_and_drag(
                textarea_area,
                InteractionLayer::Composer,
                MouseAction::PlaceComposerCursor,
            ));
        } else if let Some(textarea_area) = self
            .chat_widget
            .fullscreen_composer_textarea_area(bottom_area)
        {
            hit_map.push(MouseHitRegion::click(
                textarea_area,
                InteractionLayer::Composer,
                MouseAction::PlaceComposerCursor,
            ));
        }
        if let Some(composer_area) = composer_area {
            self.fullscreen.copy_toast.render(composer_area, area, buf);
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
            composer_snapshot,
        }
    }
}

fn fullscreen_text_snapshot(area: Rect, buf: &Buffer) -> FullscreenTranscriptSnapshot {
    let lines = (area.y..area.bottom())
        .map(|y| {
            let mut line = String::new();
            let mut x = area.x;
            while x < area.right() {
                let cell = &buf[(x, y)];
                line.push_str(cell.symbol());
                x = x.saturating_add(cell.cell_width().max(1));
            }
            line.trim_end().to_string()
        })
        .collect();
    FullscreenTranscriptSnapshot {
        area,
        scroll_top: 0,
        lines,
    }
}

fn follow_bottom_label(width: u16, unseen_items: usize, binding: Option<&str>) -> String {
    let binding_suffix = binding
        .map(|binding| format!("  {binding}"))
        .unwrap_or_default();
    let count_prefix = (unseen_items > 0).then(|| format!("{unseen_items} new items · "));
    let compact_count = (unseen_items > 0).then(|| format!("+{unseen_items} · "));
    let candidates = [
        format!(
            "{}Jump to bottom{binding_suffix} ↓",
            count_prefix.as_deref().unwrap_or_default()
        ),
        format!(
            "{}Bottom{binding_suffix} ↓",
            compact_count.as_deref().unwrap_or_default()
        ),
        binding
            .map(|binding| format!("{binding} ↓"))
            .unwrap_or_else(|| "Jump to bottom ↓".to_string()),
    ];
    candidates
        .iter()
        .find(|candidate| candidate.width() <= usize::from(width))
        .unwrap_or(&candidates[2])
        .clone()
}

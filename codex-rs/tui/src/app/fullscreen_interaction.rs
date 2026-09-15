//! Keyboard and mouse routing for the fullscreen conversation surface.

use super::fullscreen::link_activation_modifier_pressed;
use super::fullscreen_mouse::MouseAction;
use super::fullscreen_mouse::MouseGesture;
use super::fullscreen_mouse::MouseScrollTarget;
use super::fullscreen_mouse::MouseWheelDirection;
use super::fullscreen_mouse::PageDirection;
use super::fullscreen_output_blocks::BlockFocusDirection;
use super::fullscreen_output_blocks::ToggleOutputBlockResult;
use super::*;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyEventKind;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FullscreenSelectionCopyAction {
    ConsumePress,
    CopyOnRelease,
}

fn fullscreen_selection_copy_action(kind: MouseEventKind) -> Option<FullscreenSelectionCopyAction> {
    match kind {
        MouseEventKind::Down(MouseButton::Right) => {
            Some(FullscreenSelectionCopyAction::ConsumePress)
        }
        MouseEventKind::Up(MouseButton::Right) => {
            Some(FullscreenSelectionCopyAction::CopyOnRelease)
        }
        MouseEventKind::Down(MouseButton::Left | MouseButton::Middle)
        | MouseEventKind::Up(MouseButton::Left | MouseButton::Middle)
        | MouseEventKind::Drag(_)
        | MouseEventKind::Moved
        | MouseEventKind::ScrollDown
        | MouseEventKind::ScrollUp
        | MouseEventKind::ScrollLeft
        | MouseEventKind::ScrollRight => None,
    }
}

impl App {
    pub(super) fn handle_fullscreen_key_event(&mut self, key_event: KeyEvent) -> bool {
        if !self.chat_widget.no_modal_or_popup_active()
            || !matches!(key_event.kind, KeyEventKind::Press | KeyEventKind::Repeat)
        {
            return false;
        }
        let thread_id = self.current_displayed_thread_id();
        if key_event.code == KeyCode::Char('c')
            && key_event.modifiers.contains(KeyModifiers::CONTROL)
            && let Some(text) = self.selected_fullscreen_text()
        {
            return self.copy_fullscreen_text(&text);
        }
        if key_event.modifiers.contains(KeyModifiers::SHIFT)
            && let Some(selection) = self.fullscreen.selection.as_mut()
        {
            let previous = selection.focus;
            match key_event.code {
                KeyCode::Left => {
                    selection.focus.column = selection.focus.column.saturating_sub(1);
                }
                KeyCode::Right => {
                    selection.focus.column = selection.focus.column.saturating_add(1);
                }
                KeyCode::Up => selection.focus.row = selection.focus.row.saturating_sub(1),
                KeyCode::Down => selection.focus.row = selection.focus.row.saturating_add(1),
                KeyCode::Home => selection.focus.column = 0,
                KeyCode::End => {
                    selection.focus.column = self
                        .fullscreen
                        .transcript_snapshot
                        .as_ref()
                        .and_then(|snapshot| {
                            snapshot
                                .lines
                                .get(selection.focus.row.saturating_sub(snapshot.scroll_top))
                        })
                        .map(|line| {
                            u16::try_from(crate::width::display_width(line).saturating_sub(1))
                                .unwrap_or(u16::MAX)
                        })
                        .unwrap_or(selection.focus.column);
                }
                _ => {}
            }
            if selection.focus != previous {
                if let Some(snapshot) = self.fullscreen.transcript_snapshot.as_ref() {
                    if selection.focus.row < snapshot.scroll_top {
                        self.fullscreen.viewports.scroll_up(thread_id, /*rows*/ 1);
                    } else if selection.focus.row
                        >= snapshot.scroll_top.saturating_add(snapshot.lines.len())
                    {
                        self.fullscreen.viewports.scroll_down(thread_id, /*rows*/ 1);
                    }
                }
                return true;
            }
        }
        if (self.fullscreen.selection.is_some() || self.fullscreen.composer_selection.is_some())
            && matches!(
                key_event.code,
                KeyCode::Char(_) | KeyCode::Enter | KeyCode::Left | KeyCode::Right
            )
            && !key_event.modifiers.contains(KeyModifiers::ALT)
            && !key_event.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.fullscreen.clear_selection();
        }
        if self.keymap.pager.page_up.is_pressed(key_event) {
            let rows = self.fullscreen.viewports.page_rows(thread_id);
            return self.fullscreen.viewports.scroll_up(thread_id, rows);
        }
        if self.keymap.pager.page_down.is_pressed(key_event) {
            let rows = self.fullscreen.viewports.page_rows(thread_id);
            return self.fullscreen.viewports.scroll_down(thread_id, rows);
        }
        if self.keymap.pager.half_page_up.is_pressed(key_event) {
            let rows = self.fullscreen.viewports.half_page_rows(thread_id);
            return self.fullscreen.viewports.scroll_up(thread_id, rows);
        }
        if self.keymap.pager.half_page_down.is_pressed(key_event) {
            let rows = self.fullscreen.viewports.half_page_rows(thread_id);
            return self.fullscreen.viewports.scroll_down(thread_id, rows);
        }
        if self.keymap.pager.fullscreen_jump_top.is_pressed(key_event) {
            return self.fullscreen.viewports.jump_top(thread_id);
        }
        if self
            .keymap
            .pager
            .fullscreen_jump_bottom
            .is_pressed(key_event)
        {
            return self.fullscreen.viewports.follow_bottom(thread_id);
        }
        if self
            .keymap
            .pager
            .previous_output_block
            .is_pressed(key_event)
        {
            let Some(thread_id) = thread_id else {
                return false;
            };
            let ordered_keys = self.fullscreen.ordered_output_keys.clone();
            let Some(id) = self.fullscreen.output_blocks.move_focus(
                thread_id,
                &ordered_keys,
                BlockFocusDirection::Previous,
            ) else {
                return false;
            };
            if let Some(row) = self.fullscreen.rendered_output_block_rows.get(&id).copied() {
                self.fullscreen
                    .viewports
                    .scroll_to_row(Some(thread_id), row);
            }
            return true;
        }
        if self.keymap.pager.next_output_block.is_pressed(key_event) {
            let Some(thread_id) = thread_id else {
                return false;
            };
            let ordered_keys = self.fullscreen.ordered_output_keys.clone();
            let Some(id) = self.fullscreen.output_blocks.move_focus(
                thread_id,
                &ordered_keys,
                BlockFocusDirection::Next,
            ) else {
                return false;
            };
            if let Some(row) = self.fullscreen.rendered_output_block_rows.get(&id).copied() {
                self.fullscreen
                    .viewports
                    .scroll_to_row(Some(thread_id), row);
            }
            return true;
        }
        if self.keymap.pager.toggle_output_block.is_pressed(key_event) {
            let Some(thread_id) = thread_id else {
                return false;
            };
            let Some(id) = self.fullscreen.output_blocks.focused_block(thread_id) else {
                return false;
            };
            let Some(meta) = self.fullscreen.rendered_output_blocks.get(&id).cloned() else {
                return false;
            };
            return matches!(
                self.fullscreen.output_blocks.toggle(&id, &meta),
                ToggleOutputBlockResult::Updated(_)
            );
        }
        match key_event {
            KeyEvent {
                code: KeyCode::Esc,
                modifiers: KeyModifiers::NONE,
                ..
            } => thread_id
                .is_some_and(|thread_id| self.fullscreen.output_blocks.clear_focus(thread_id)),
            _ => false,
        }
    }

    pub(super) fn handle_fullscreen_mouse_event(&mut self, mouse_event: MouseEvent) -> bool {
        if !self.chat_widget.no_modal_or_popup_active()
            && !self.chat_widget.fullscreen_bottom_mouse_active()
        {
            return false;
        }
        if let Some(action) = fullscreen_selection_copy_action(mouse_event.kind)
            && let Some(text) = self
                .selected_fullscreen_text()
                .filter(|text| !text.is_empty())
        {
            match action {
                FullscreenSelectionCopyAction::ConsumePress => return true,
                FullscreenSelectionCopyAction::CopyOnRelease => {
                    return self.copy_fullscreen_text(&text);
                }
            }
        }
        let Some(terminal_size) = self.fullscreen.mouse.hit_map().map(|map| map.terminal_size)
        else {
            return false;
        };
        let was_selecting = self.fullscreen.mouse.transcript_selection_drag().is_some();
        let result = self
            .fullscreen
            .mouse
            .handle_event(terminal_size, mouse_event);
        let Some(gesture) = result.gesture else {
            return result.interaction_changed;
        };
        if matches!(
            gesture,
            MouseGesture::Wheel {
                target: MouseScrollTarget::Transcript,
                ..
            }
        ) && !was_selecting
            && let Some((origin, _)) = self.fullscreen.mouse.transcript_selection_drag()
        {
            self.fullscreen.start_selection(origin, origin);
        }
        let thread_id = self.current_displayed_thread_id();
        let scroll_rows = match &gesture {
            MouseGesture::Wheel { direction, .. } => self.fullscreen.wheel_rows(
                *direction,
                self.config.tui_scroll_speed,
                self.config.tui_scroll_acceleration,
            ),
            _ => 0,
        };
        let agent_tree_view = self.fullscreen.agent_tree_area.map(|area| {
            (
                usize::from(area.height),
                self.fullscreen.agent_tree_row_count,
            )
        });
        let changed = match gesture {
            MouseGesture::Wheel {
                target: MouseScrollTarget::Transcript,
                direction: MouseWheelDirection::Up,
                ..
            } => scroll_rows > 0 && self.fullscreen.viewports.scroll_up(thread_id, scroll_rows),
            MouseGesture::Wheel {
                target: MouseScrollTarget::Transcript,
                direction: MouseWheelDirection::Down,
                ..
            } => {
                scroll_rows > 0
                    && self
                        .fullscreen
                        .viewports
                        .scroll_down(thread_id, scroll_rows)
            }
            MouseGesture::Wheel {
                target: MouseScrollTarget::AgentTree,
                direction: MouseWheelDirection::Up,
                ..
            } => agent_tree_view.is_some_and(|(height, rows)| {
                self.fullscreen
                    .agent_tree
                    .scroll(/*down*/ false, height, rows)
            }),
            MouseGesture::Wheel {
                target: MouseScrollTarget::AgentTree,
                direction: MouseWheelDirection::Down,
                ..
            } => agent_tree_view.is_some_and(|(height, rows)| {
                self.fullscreen
                    .agent_tree
                    .scroll(/*down*/ true, height, rows)
            }),
            MouseGesture::Wheel {
                target: MouseScrollTarget::Popup,
                direction: MouseWheelDirection::Up,
                ..
            } => self
                .chat_widget
                .scroll_fullscreen_popup(crate::bottom_pane::FullscreenPopupScrollDirection::Up),
            MouseGesture::Wheel {
                target: MouseScrollTarget::Popup,
                direction: MouseWheelDirection::Down,
                ..
            } => self
                .chat_widget
                .scroll_fullscreen_popup(crate::bottom_pane::FullscreenPopupScrollDirection::Down),
            MouseGesture::Wheel { .. } => false,
            MouseGesture::Click {
                action,
                position,
                count,
                modifiers,
            } => match action {
                MouseAction::SelectAgentThread(thread_id) => {
                    if Some(thread_id) == self.current_displayed_thread_id() {
                        return result.consumed || result.interaction_changed;
                    }
                    self.pending_agent_thread_id = Some(thread_id);
                    self.app_event_tx
                        .send(AppEvent::SelectAgentThread(thread_id));
                    true
                }
                MouseAction::ToggleAgentTree(thread_id) => {
                    self.fullscreen.agent_tree.toggle(thread_id)
                }
                MouseAction::OpenAgentPicker => {
                    self.app_event_tx.send(AppEvent::OpenAgentPicker);
                    true
                }
                MouseAction::FollowTranscriptBottom => {
                    self.fullscreen.viewports.follow_bottom(thread_id)
                }
                MouseAction::ToggleOutputBlock(id) => {
                    if Some(id.thread_id) != thread_id {
                        false
                    } else if let Some(meta) =
                        self.fullscreen.rendered_output_blocks.get(&id).cloned()
                    {
                        matches!(
                            self.fullscreen.output_blocks.toggle(&id, &meta),
                            ToggleOutputBlockResult::Updated(_)
                        )
                    } else {
                        false
                    }
                }
                MouseAction::PlaceComposerCursor => {
                    let Some(bottom_area) = self.fullscreen.bottom_area else {
                        return result.consumed || result.interaction_changed;
                    };
                    let cleared = self.fullscreen.clear_selection();
                    self.chat_widget
                        .place_composer_cursor_from_fullscreen_position(bottom_area, position)
                        || cleared
                }
                MouseAction::ScrollbarTrack(direction) => {
                    let rows = self.fullscreen.viewports.page_rows(thread_id);
                    match direction {
                        PageDirection::Up => self.fullscreen.viewports.scroll_up(thread_id, rows),
                        PageDirection::Down => {
                            self.fullscreen.viewports.scroll_down(thread_id, rows)
                        }
                    }
                }
                MouseAction::ScrollbarThumb => self.fullscreen.scrollbar.is_some_and(|scrollbar| {
                    self.fullscreen
                        .viewports
                        .scroll_to_row(thread_id, scrollbar.top_for_position(position.y))
                }),
                MouseAction::BeginTextSelection => {
                    if modifiers.contains(KeyModifiers::SHIFT)
                        && self.fullscreen.selection.is_some()
                    {
                        self.fullscreen.extend_selection(position)
                    } else if count == 2 {
                        self.fullscreen.select_word_at(position)
                    } else if count >= 3 {
                        self.fullscreen.select_line_at(position)
                    } else {
                        self.fullscreen.clear_selection()
                    }
                }
                MouseAction::SelectPopupItem(item_id) => {
                    self.chat_widget.activate_fullscreen_popup_item(&item_id)
                }
                MouseAction::ActivateLink(url) | MouseAction::OpenFilePath(url) => {
                    if link_activation_modifier_pressed(modifiers) {
                        self.app_event_tx.send(AppEvent::OpenUrlInBrowser { url });
                        true
                    } else {
                        false
                    }
                }
            },
            MouseGesture::HoverChanged { .. } => true,
            MouseGesture::DragStarted {
                action: MouseAction::ScrollbarThumb,
                position,
                ..
            }
            | MouseGesture::Dragged {
                action: MouseAction::ScrollbarThumb,
                position,
                ..
            }
            | MouseGesture::DragEnded {
                action: MouseAction::ScrollbarThumb,
                position,
                ..
            } => self.fullscreen.scrollbar.is_some_and(|scrollbar| {
                self.fullscreen
                    .viewports
                    .scroll_to_row(thread_id, scrollbar.top_for_position(position.y))
            }),
            MouseGesture::DragStarted {
                action: MouseAction::BeginTextSelection,
                origin,
                position,
            }
            | MouseGesture::DragStarted {
                action: MouseAction::ToggleOutputBlock(_),
                origin,
                position,
            } => self.fullscreen.start_selection(origin, position),
            MouseGesture::DragStarted {
                action: MouseAction::PlaceComposerCursor,
                origin,
                position,
            } => self.fullscreen.start_composer_selection(origin, position),
            MouseGesture::Dragged {
                action: MouseAction::BeginTextSelection,
                position,
                ..
            }
            | MouseGesture::Dragged {
                action: MouseAction::ToggleOutputBlock(_),
                position,
                ..
            } => self.fullscreen.update_selection(position),
            MouseGesture::Dragged {
                action: MouseAction::PlaceComposerCursor,
                position,
                ..
            } => self.fullscreen.update_composer_selection(position),
            MouseGesture::DragEnded {
                action: MouseAction::BeginTextSelection,
                position,
                ..
            }
            | MouseGesture::DragEnded {
                action: MouseAction::ToggleOutputBlock(_),
                position,
                ..
            } => {
                let changed = self.fullscreen.update_selection(position);
                if self.config.tui_copy_on_select
                    && let Some(text) = self.selected_fullscreen_text()
                    && !text.is_empty()
                {
                    self.copy_fullscreen_text(&text);
                }
                changed
            }
            MouseGesture::DragEnded {
                action: MouseAction::PlaceComposerCursor,
                position,
                ..
            } => {
                let changed = self.fullscreen.update_composer_selection(position);
                if self.config.tui_copy_on_select
                    && let Some(text) = self.selected_fullscreen_text()
                    && !text.is_empty()
                {
                    self.copy_fullscreen_text(&text);
                }
                changed
            }
            MouseGesture::DragStarted { .. }
            | MouseGesture::Dragged { .. }
            | MouseGesture::DragEnded { .. } => false,
        };
        result.interaction_changed || changed
    }

    fn copy_fullscreen_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        match self.chat_widget.copy_fullscreen_selection(text) {
            Ok(()) => self.fullscreen.copy_toast.show(text.chars().count()),
            Err(err) => self
                .chat_widget
                .add_error_message(format!("Failed to copy selection: {err}")),
        }
        true
    }
}

#[cfg(test)]
#[path = "fullscreen_interaction_tests.rs"]
mod tests;

//! Primary conversation rendering for the alternate-screen TUI mode.

use super::*;
use crossterm::cursor::SetCursorStyle;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyEventKind;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;
use ratatui::style::Stylize;
use ratatui::widgets::Clear;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;

const MOUSE_SCROLL_ROWS: usize = 3;

#[derive(Debug, Default)]
pub(super) struct FullscreenState {
    scroll_top: Option<usize>,
    last_content_height: usize,
    last_viewport_height: usize,
    unseen_rows: usize,
}

impl FullscreenState {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn current_top(&self) -> usize {
        self.scroll_top.unwrap_or_else(|| {
            self.last_content_height
                .saturating_sub(self.last_viewport_height)
        })
    }

    fn scroll_up(&mut self, rows: usize) {
        self.scroll_top = Some(self.current_top().saturating_sub(rows));
    }

    fn scroll_down(&mut self, rows: usize) {
        let max_top = self
            .last_content_height
            .saturating_sub(self.last_viewport_height);
        let next = self.current_top().saturating_add(rows).min(max_top);
        if next == max_top {
            self.follow_bottom();
        } else {
            self.scroll_top = Some(next);
        }
    }

    fn jump_top(&mut self) {
        self.scroll_top = Some(0);
    }

    fn follow_bottom(&mut self) {
        self.scroll_top = None;
        self.unseen_rows = 0;
    }

    fn page_rows(&self) -> usize {
        self.last_viewport_height.saturating_sub(1).max(1)
    }

    fn handle_key_event(&mut self, key_event: KeyEvent) -> bool {
        if !matches!(key_event.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
            return false;
        }
        match key_event {
            KeyEvent {
                code: KeyCode::PageUp,
                modifiers: KeyModifiers::NONE,
                ..
            } => self.scroll_up(self.page_rows()),
            KeyEvent {
                code: KeyCode::PageDown,
                modifiers: KeyModifiers::NONE,
                ..
            } => self.scroll_down(self.page_rows()),
            KeyEvent {
                code: KeyCode::Home,
                modifiers,
                ..
            } if modifiers.contains(KeyModifiers::CONTROL) => self.jump_top(),
            KeyEvent {
                code: KeyCode::End,
                modifiers,
                ..
            } if modifiers.contains(KeyModifiers::CONTROL) => self.follow_bottom(),
            _ => return false,
        }
        true
    }

    fn handle_mouse_event(&mut self, mouse_event: MouseEvent) -> bool {
        match mouse_event.kind {
            MouseEventKind::ScrollUp => self.scroll_up(MOUSE_SCROLL_ROWS),
            MouseEventKind::ScrollDown => self.scroll_down(MOUSE_SCROLL_ROWS),
            _ => return false,
        }
        true
    }

    fn update_layout(&mut self, content_height: usize, viewport_height: usize) -> usize {
        if self.scroll_top.is_some() && content_height > self.last_content_height {
            self.unseen_rows = self
                .unseen_rows
                .saturating_add(content_height - self.last_content_height);
        }
        self.last_content_height = content_height;
        self.last_viewport_height = viewport_height;
        let max_top = content_height.saturating_sub(viewport_height);
        match self.scroll_top {
            Some(top) => {
                let top = top.min(max_top);
                self.scroll_top = Some(top);
                top
            }
            None => max_top,
        }
    }
}

impl App {
    pub(super) fn fullscreen_enabled(&self) -> bool {
        self.config.tui_render_mode == codex_protocol::config_types::TuiRenderMode::Fullscreen
    }

    pub(super) fn handle_fullscreen_key_event(&mut self, key_event: KeyEvent) -> bool {
        self.chat_widget.no_modal_or_popup_active() && self.fullscreen.handle_key_event(key_event)
    }

    pub(super) fn handle_fullscreen_mouse_event(&mut self, mouse_event: MouseEvent) -> bool {
        self.chat_widget.no_modal_or_popup_active()
            && self.fullscreen.handle_mouse_event(mouse_event)
    }

    pub(super) fn reset_fullscreen_viewport(&mut self) {
        self.fullscreen.reset();
    }

    pub(super) async fn handle_tui_render_mode_request(
        &mut self,
        tui: &mut tui::Tui,
        app_server: &AppServerSession,
        mode: Option<codex_protocol::config_types::TuiRenderMode>,
    ) {
        let Some(mode) = mode else {
            self.chat_widget.add_info_message(
                format!("Current TUI renderer: {}", self.config.tui_render_mode),
                Some("Use /tui fullscreen or /tui inline to switch.".to_string()),
            );
            return;
        };
        if mode == self.config.tui_render_mode {
            self.chat_widget.add_info_message(
                format!("TUI renderer is already {mode}."),
                /*hint*/ None,
            );
            return;
        }
        if mode == codex_protocol::config_types::TuiRenderMode::Fullscreen
            && !tui.is_alt_screen_enabled()
        {
            self.chat_widget.add_error_message(
                "Fullscreen rendering is disabled by --no-alt-screen or tui.alternate_screen=never."
                    .to_string(),
            );
            return;
        }

        let edit = crate::config_update::replace_config_value(
            "tui.render_mode",
            serde_json::json!(mode.to_string()),
        );
        let write_response =
            match crate::config_update::write_config_batch(app_server.request_handle(), vec![edit])
                .await
            {
                Ok(response) => response,
                Err(err) => {
                    self.chat_widget
                        .add_error_message(format!("Failed to save TUI renderer: {err}"));
                    return;
                }
            };
        if write_response.status == WriteStatus::OkOverridden {
            self.chat_widget.add_error_message(
                "The TUI renderer preference was saved but is overridden by a higher-priority config layer."
                    .to_string(),
            );
            return;
        }

        self.config.tui_render_mode = mode;
        self.reset_fullscreen_viewport();
        match mode {
            codex_protocol::config_types::TuiRenderMode::Fullscreen => {
                tui.clear_pending_history_lines();
                if let Err(err) = tui.enter_alt_screen() {
                    self.config.tui_render_mode =
                        codex_protocol::config_types::TuiRenderMode::Inline;
                    self.chat_widget
                        .add_error_message(format!("Failed to enter fullscreen rendering: {err}"));
                    return;
                }
                if let Err(err) = tui.set_mouse_capture_enabled(/*enabled*/ true) {
                    let _ = tui.leave_alt_screen();
                    self.config.tui_render_mode =
                        codex_protocol::config_types::TuiRenderMode::Inline;
                    self.chat_widget.add_error_message(format!(
                        "Failed to enable fullscreen mouse reporting: {err}"
                    ));
                    return;
                }
            }
            codex_protocol::config_types::TuiRenderMode::Inline => {
                if let Err(err) = tui
                    .set_mouse_capture_enabled(/*enabled*/ false)
                    .and_then(|()| tui.leave_alt_screen())
                {
                    self.chat_widget
                        .add_error_message(format!("Failed to leave fullscreen rendering: {err}"));
                    return;
                }
                let width = self
                    .chat_widget
                    .history_wrap_width(tui.terminal.last_known_screen_size.width);
                let lines = self.render_transcript_lines_for_reflow(width).lines;
                tui.insert_history_hyperlink_lines_with_wrap_policy(
                    lines,
                    self.history_line_wrap_policy(),
                );
            }
        }
        self.chat_widget.add_info_message(
            format!("Switched TUI renderer to {mode}."),
            /*hint*/ None,
        );
        tui.frame_requester().schedule_frame();
    }

    pub(super) fn render_fullscreen_chat_frame(
        &mut self,
        tui: &mut tui::Tui,
        screen_size: Size,
    ) -> Result<Rect> {
        let mut rendered_area = Rect::default();
        tui.draw_with_resize_reflow(screen_size.height, screen_size, |frame| {
            let area = frame.area();
            rendered_area = area;
            if let Some(((x, y), cursor_style)) =
                self.render_fullscreen_chat_content(area, frame.buffer)
            {
                frame.set_cursor_style(cursor_style);
                frame.set_cursor_position((x, y));
            }
        })?;
        Ok(rendered_area)
    }

    fn render_fullscreen_chat_content(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
    ) -> Option<((u16, u16), SetCursorStyle)> {
        let width = area.width.max(1);
        let history_width = self.chat_widget.history_wrap_width(width);
        let render_mode = self.chat_widget.history_render_mode();
        let mut transcript_lines = Vec::new();
        for (index, cell) in self.transcript_cells.iter().enumerate() {
            let mut lines = cell.display_lines_for_mode(history_width, render_mode);
            if !lines.is_empty() && !cell.is_stream_continuation() && index > 0 {
                transcript_lines.push(Line::from(""));
            }
            transcript_lines.append(&mut lines);
        }
        if let Some(active_lines) = self
            .chat_widget
            .active_cell_transcript_hyperlink_lines(history_width)
        {
            let mut active_lines = crate::terminal_hyperlinks::visible_lines(active_lines);
            if !active_lines.is_empty() && !transcript_lines.is_empty() {
                transcript_lines.push(Line::from(""));
            }
            transcript_lines.append(&mut active_lines);
        }

        let bottom = self.chat_widget.fullscreen_bottom_renderable();
        let bottom_height = bottom.desired_height(width).min(area.height);
        let transcript_height = area.height.saturating_sub(bottom_height);
        let scroll_top = self
            .fullscreen
            .update_layout(transcript_lines.len(), usize::from(transcript_height));
        let visible_lines = transcript_lines
            .into_iter()
            .skip(scroll_top)
            .take(usize::from(transcript_height))
            .collect::<Vec<_>>();
        let unseen_rows = self.fullscreen.unseen_rows;
        Clear.render(area, buf);
        let transcript_area = Rect::new(area.x, area.y, area.width, transcript_height);
        Paragraph::new(visible_lines).render(transcript_area, buf);
        if unseen_rows > 0 && transcript_area.height > 0 {
            let hint = format!("↓ {unseen_rows} new rows · Ctrl+End to follow");
            Line::from(hint).dim().render(
                Rect::new(
                    transcript_area.x,
                    transcript_area.bottom().saturating_sub(1),
                    transcript_area.width,
                    1,
                ),
                buf,
            );
        }
        let bottom_area = Rect::new(
            area.x,
            area.bottom().saturating_sub(bottom_height),
            area.width,
            bottom_height,
        );
        bottom.render(bottom_area, buf);
        self.chat_widget.note_rendered_width(area.width);
        bottom
            .cursor_pos(bottom_area)
            .map(|position| (position, bottom.cursor_style(bottom_area)))
    }
}

#[cfg(test)]
#[path = "fullscreen_tests.rs"]
mod tests;

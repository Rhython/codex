//! Temporary fullscreen feedback for copying selected text.

use std::time::Duration;
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Clear;
use ratatui::widgets::Widget;
use unicode_width::UnicodeWidthStr;

const COPY_TOAST_DURATION: Duration = Duration::from_secs(/*secs*/ 3);

#[derive(Debug, Default)]
pub(super) struct FullscreenCopyToast {
    active: Option<ActiveCopyToast>,
}

#[derive(Debug)]
struct ActiveCopyToast {
    message: String,
    expires_at: Instant,
}

impl FullscreenCopyToast {
    pub(super) fn show(&mut self, char_count: usize) {
        self.show_at(char_count, Instant::now());
    }

    fn show_at(&mut self, char_count: usize, now: Instant) {
        self.active = Some(ActiveCopyToast {
            message: format!("copied {char_count} chars to clipboard"),
            expires_at: now.checked_add(COPY_TOAST_DURATION).unwrap_or(now),
        });
    }

    pub(super) fn next_deadline_delay(&self) -> Option<Duration> {
        self.next_deadline_delay_at(Instant::now())
    }

    fn next_deadline_delay_at(&self, now: Instant) -> Option<Duration> {
        self.active
            .as_ref()
            .and_then(|toast| toast.expires_at.checked_duration_since(now))
            .filter(|delay| !delay.is_zero())
    }

    pub(super) fn render(&self, composer_area: Rect, screen_area: Rect, buf: &mut Buffer) {
        let Some(toast) = self
            .active
            .as_ref()
            .filter(|toast| Instant::now() < toast.expires_at)
        else {
            return;
        };
        let Some(y) = composer_area.y.checked_sub(1) else {
            return;
        };
        if y < screen_area.y || y >= screen_area.bottom() || screen_area.width == 0 {
            return;
        }
        let width = u16::try_from(UnicodeWidthStr::width(toast.message.as_str()))
            .unwrap_or(u16::MAX)
            .min(screen_area.width);
        let area = Rect::new(screen_area.right().saturating_sub(width), y, width, 1);
        Clear.render(area, buf);
        Line::from(toast.message.as_str()).cyan().render(area, buf);
    }
}

#[cfg(test)]
#[path = "fullscreen_copy_tests.rs"]
mod tests;

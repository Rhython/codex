//! Selection endpoints track terminal rows; copying also reads rows outside the viewport.

use super::App;
use super::fullscreen::FullscreenTranscriptSnapshot;
use super::fullscreen_transcript_projection::project_fullscreen_transcript;

impl FullscreenTranscriptSnapshot {
    pub(super) fn clamped_point_at(
        &self,
        position: ratatui::layout::Position,
    ) -> Option<super::fullscreen::FullscreenTranscriptPoint> {
        let height = usize::from(self.area.height).min(self.lines.len()) as u16;
        if self.area.width == 0 || height == 0 {
            return None;
        }
        self.point_at(ratatui::layout::Position::new(
            position.x.clamp(self.area.x, self.area.right() - 1),
            position.y.clamp(self.area.y, self.area.y + height - 1),
        ))
    }
}

impl App {
    pub(super) fn selected_fullscreen_text(&mut self) -> Option<String> {
        if self.fullscreen.composer_selection.is_some() {
            return self.fullscreen.selected_text();
        }
        let selection = self.fullscreen.selection?;
        let snapshot = self.fullscreen.transcript_snapshot.as_ref()?;
        let (start, end) = selection.ordered();
        let width = self.chat_widget.history_wrap_width(snapshot.area.width);
        let mode = self.chat_widget.history_render_mode();
        let thread_id = self.current_displayed_thread_id();
        let projection = project_fullscreen_transcript(
            &self.transcript_cells,
            &self.transcript_entry_ids,
            self.chat_widget.fullscreen_active_cell(),
            self.active_transcript_entry.as_ref().map(|(_, id)| id),
            thread_id,
            width,
            mode,
            &mut self.fullscreen.output_blocks,
            |cell, _, _| cell.fullscreen_lines_for_mode(width, mode).len(),
        );
        let selected = FullscreenTranscriptSnapshot {
            area: snapshot.area,
            scroll_top: start.row,
            lines: projection
                .visible_lines(start.row, end.row.saturating_sub(start.row) + 1)
                .iter()
                .map(ToString::to_string)
                .collect(),
        };
        selected.selected_text(selection)
    }
}

#[cfg(test)]
#[path = "fullscreen_selection_tests.rs"]
mod tests;

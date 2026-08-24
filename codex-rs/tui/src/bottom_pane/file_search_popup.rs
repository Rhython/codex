use std::path::PathBuf;

use codex_file_search::FileMatch;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::WidgetRef;

use crate::render::Insets;
use crate::render::RectExt;

use super::FullscreenPopupItemId;
use super::FullscreenPopupRowHit;
use super::popup_consts::MAX_POPUP_ROWS;
use super::scroll_state::ScrollState;
use super::selection_popup_common::GenericDisplayRow;
use super::selection_popup_common::render_rows_with_hits;

/// Visual state for the file-search popup.
pub(crate) struct FileSearchPopup {
    /// Query corresponding to the `matches` currently shown.
    display_query: String,
    /// Latest query typed by the user. May differ from `display_query` when
    /// a search is still in-flight.
    pending_query: String,
    /// When `true` we are still waiting for results for `pending_query`.
    waiting: bool,
    /// Cached matches; paths relative to the search dir.
    matches: Vec<FileMatch>,
    /// Shared selection/scroll state.
    state: ScrollState,
}

impl FileSearchPopup {
    pub(crate) fn new() -> Self {
        Self {
            display_query: String::new(),
            pending_query: String::new(),
            waiting: true,
            matches: Vec::new(),
            state: ScrollState::new(),
        }
    }

    /// Update the query and reset state to *waiting*.
    pub(crate) fn set_query(&mut self, query: &str) {
        if query == self.pending_query {
            return;
        }

        self.pending_query.clear();
        self.pending_query.push_str(query);

        self.waiting = true; // waiting for new results
    }

    /// Put the popup into an "idle" state used for an empty query (just "@").
    /// Shows a hint instead of matches until the user types more characters.
    pub(crate) fn set_empty_prompt(&mut self) {
        self.display_query.clear();
        self.pending_query.clear();
        self.waiting = false;
        self.matches.clear();
        // Reset selection/scroll state when showing the empty prompt.
        self.state.reset();
    }

    /// Replace matches when a `FileSearchResult` arrives.
    /// Replace matches. Only applied when `query` matches `pending_query`.
    pub(crate) fn set_matches(&mut self, query: &str, matches: Vec<FileMatch>) {
        if query != self.pending_query {
            return; // stale
        }

        self.display_query = query.to_string();
        self.matches = matches.into_iter().take(MAX_POPUP_ROWS).collect();
        self.waiting = false;
        let len = self.matches.len();
        self.state.clamp_selection(len);
        self.state.ensure_visible(len, len.min(MAX_POPUP_ROWS));
    }

    /// Move selection cursor up.
    pub(crate) fn move_up(&mut self) {
        let len = self.matches.len();
        self.state.move_up_wrap(len);
        self.state.ensure_visible(len, len.min(MAX_POPUP_ROWS));
    }

    /// Move selection cursor down.
    pub(crate) fn move_down(&mut self) {
        let len = self.matches.len();
        self.state.move_down_wrap(len);
        self.state.ensure_visible(len, len.min(MAX_POPUP_ROWS));
    }

    pub(crate) fn selected_match(&self) -> Option<&PathBuf> {
        self.state
            .selected_idx
            .and_then(|idx| self.matches.get(idx))
            .map(|file_match| &file_match.path)
    }

    pub(crate) fn calculate_required_height(&self) -> u16 {
        // Row count depends on whether we already have matches. If no matches
        // yet (e.g. initial search or query with no results) reserve a single
        // row so the popup is still visible. When matches are present we show
        // up to MAX_RESULTS regardless of the waiting flag so the list
        // remains stable while a newer search is in-flight.

        self.matches.len().clamp(1, MAX_POPUP_ROWS) as u16
    }

    pub(crate) fn select_fullscreen_item(&mut self, item_id: &str) -> bool {
        let Some(index) = self
            .matches
            .iter()
            .position(|file_match| file_match_fullscreen_id(file_match).as_str() == item_id)
        else {
            return false;
        };
        self.state.selected_idx = Some(index);
        self.state
            .ensure_visible(self.matches.len(), MAX_POPUP_ROWS.min(self.matches.len()));
        true
    }

    pub(crate) fn render_with_fullscreen_hits(
        &self,
        area: Rect,
        buf: &mut Buffer,
    ) -> Vec<FullscreenPopupRowHit> {
        let rows_all = self.rows();
        let empty_message = if self.waiting {
            "loading..."
        } else {
            "no matches"
        };
        render_rows_with_hits(
            area.inset(Insets::tlbr(
                /*top*/ 0, /*left*/ 2, /*bottom*/ 0, /*right*/ 0,
            )),
            buf,
            &rows_all,
            &self.state,
            MAX_POPUP_ROWS,
            empty_message,
        )
        .into_iter()
        .filter_map(|hit| {
            self.matches
                .get(hit.item_index)
                .map(file_match_fullscreen_id)
                .map(|item_id| FullscreenPopupRowHit::new(hit.rect, item_id))
        })
        .collect()
    }

    fn rows(&self) -> Vec<GenericDisplayRow> {
        self.matches
            .iter()
            .map(|file_match| GenericDisplayRow {
                name: file_match.path.to_string_lossy().to_string(),
                name_prefix_spans: Vec::new(),
                match_indices: file_match
                    .indices
                    .as_ref()
                    .map(|indices| indices.iter().map(|&index| index as usize).collect()),
                display_shortcut: None,
                description: None,
                category_tag: None,
                wrap_indent: None,
                is_disabled: false,
                disabled_reason: None,
            })
            .collect()
    }
}

impl WidgetRef for &FileSearchPopup {
    fn render_ref(&self, area: Rect, buf: &mut Buffer) {
        self.render_with_fullscreen_hits(area, buf);
    }
}

fn file_match_fullscreen_id(file_match: &FileMatch) -> FullscreenPopupItemId {
    FullscreenPopupItemId::from_parts("file", &[file_match.path.to_string_lossy().as_ref()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_file_search::MatchType;
    use pretty_assertions::assert_eq;

    fn file_match(index: usize) -> FileMatch {
        FileMatch {
            score: index as u32,
            path: PathBuf::from(format!("src/file_{index:02}.rs")),
            match_type: MatchType::File,
            root: PathBuf::from("/tmp/repo"),
            indices: None,
        }
    }

    #[test]
    fn set_matches_keeps_only_the_first_page_of_results() {
        let mut popup = FileSearchPopup::new();
        popup.set_query("file");
        popup.set_matches("file", (0..(MAX_POPUP_ROWS + 2)).map(file_match).collect());

        assert_eq!(
            popup.matches,
            (0..MAX_POPUP_ROWS).map(file_match).collect::<Vec<_>>()
        );
        assert_eq!(popup.calculate_required_height(), MAX_POPUP_ROWS as u16);
    }

    #[test]
    fn fullscreen_file_hits_revalidate_path_identity() {
        let mut popup = FileSearchPopup::new();
        popup.set_query("file");
        popup.set_matches("file", (0..3).map(file_match).collect());
        let area = Rect::new(
            /*x*/ 2, /*y*/ 4, /*width*/ 40, /*height*/ 3,
        );
        let mut buf = Buffer::empty(Rect::new(0, 0, 50, 12));

        let hits = popup.render_with_fullscreen_hits(area, &mut buf);
        assert_eq!(hits.len(), 3);
        assert!(popup.select_fullscreen_item(hits[2].item_id.as_str()));
        let expected = file_match(2).path;
        assert_eq!(popup.selected_match(), Some(&expected));

        popup.set_query("other");
        popup.set_matches("other", vec![file_match(0)]);
        assert!(!popup.select_fullscreen_item(hits[2].item_id.as_str()));
    }
}

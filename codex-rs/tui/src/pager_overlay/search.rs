//! Transcript-search state and width-independent match indexing.

use std::ops::Range;
use std::sync::Arc;

use crate::history_cell::HistoryCell;
use crate::history_cell::TranscriptEntryId;
use crate::key_hint::is_plain_text_key_event;
use crate::terminal_hyperlinks::HyperlinkLine;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyEventKind;
use crossterm::event::KeyModifiers;
use ratatui::style::Modifier;
use ratatui::text::Line;
use ratatui::text::Span;
use ratatui::text::Text;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Wrap;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum SearchSource {
    Cell {
        index: usize,
        entry_id: Option<TranscriptEntryId>,
    },
    LiveTail {
        revision: u64,
    },
}

impl SearchSource {
    pub(super) fn cell(index: usize, cell: &Arc<dyn HistoryCell>) -> Self {
        Self::Cell {
            index,
            entry_id: cell.transcript_entry_id().cloned(),
        }
    }

    fn same_semantic_source(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Cell {
                    index: left_index,
                    entry_id: left_id,
                },
                Self::Cell {
                    index: right_index,
                    entry_id: right_id,
                },
            ) => match (left_id, right_id) {
                (Some(left), Some(right)) => left == right,
                _ => left_index == right_index,
            },
            (Self::LiveTail { revision: left }, Self::LiveTail { revision: right }) => {
                left == right
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SearchMatch {
    pub(super) source: SearchSource,
    line_index: usize,
    byte_range: Range<usize>,
    pub(super) source_ordinal: usize,
}

impl SearchMatch {
    fn same_semantic_match(&self, other: &Self) -> bool {
        self.source.same_semantic_source(&other.source)
            && self.line_index == other.line_index
            && self.byte_range == other.byte_range
    }
}

#[derive(Clone, Debug, Default)]
struct SearchResults {
    query: String,
    matches: Vec<SearchMatch>,
    selected: Option<usize>,
}

impl SearchResults {
    fn selected_match(&self) -> Option<&SearchMatch> {
        self.selected.and_then(|index| self.matches.get(index))
    }

    fn replace_matches(&mut self, matches: Vec<SearchMatch>, preserve_selected: bool) -> bool {
        let previous = preserve_selected
            .then(|| self.selected_match().cloned())
            .flatten();
        let previous_index = self.selected;
        self.matches = matches;
        self.selected = previous
            .as_ref()
            .and_then(|previous| {
                self.matches
                    .iter()
                    .position(|candidate| candidate.same_semantic_match(previous))
            })
            .or_else(|| {
                (!self.matches.is_empty()).then(|| {
                    previous_index
                        .unwrap_or(/*default*/ 0)
                        .min(self.matches.len().saturating_sub(1))
                })
            });
        previous.as_ref().is_some_and(|previous| {
            !self
                .selected_match()
                .is_some_and(|selected| selected.same_semantic_match(previous))
        })
    }
}

#[derive(Clone, Debug)]
struct SearchDraft {
    results: SearchResults,
    cursor: usize,
    prior_scroll_offset: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MatchDirection {
    Next,
    Previous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InputOutcome {
    Ignored,
    CursorMoved,
    QueryChanged,
    Accepted,
    Cancelled { prior_scroll_offset: usize },
}

#[derive(Clone, Debug, Default)]
pub(super) struct TranscriptSearch {
    accepted: SearchResults,
    draft: Option<SearchDraft>,
    pending_jump: bool,
    notice: Option<&'static str>,
}

impl TranscriptSearch {
    pub(super) fn begin(&mut self, prior_scroll_offset: usize) {
        self.draft = Some(SearchDraft {
            results: SearchResults::default(),
            cursor: 0,
            prior_scroll_offset,
        });
        self.pending_jump = false;
        self.notice = None;
    }

    pub(super) fn is_editing(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn accepted_query(&self) -> &str {
        &self.accepted.query
    }

    pub(super) fn draft_query(&self) -> Option<&str> {
        self.draft
            .as_ref()
            .map(|draft| draft.results.query.as_str())
    }

    pub(super) fn effective_results(&self) -> (&str, &[SearchMatch], Option<usize>) {
        let results = self
            .draft
            .as_ref()
            .map_or(&self.accepted, |draft| &draft.results);
        (&results.query, &results.matches, results.selected)
    }

    pub(super) fn effective_selected_match(&self) -> Option<&SearchMatch> {
        let results = self
            .draft
            .as_ref()
            .map_or(&self.accepted, |draft| &draft.results);
        results.selected_match()
    }

    pub(super) fn draft_cursor(&self) -> Option<usize> {
        self.draft.as_ref().map(|draft| draft.cursor)
    }

    pub(super) fn notice(&self) -> Option<&'static str> {
        self.notice
    }

    pub(super) fn handle_input_key(&mut self, event: KeyEvent) -> InputOutcome {
        if !matches!(event.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
            return InputOutcome::Ignored;
        }
        let Some(draft) = self.draft.as_mut() else {
            return InputOutcome::Ignored;
        };
        match event.code {
            KeyCode::Enter => {
                let Some(draft) = self.draft.take() else {
                    return InputOutcome::Ignored;
                };
                self.accepted = draft.results;
                self.notice = None;
                InputOutcome::Accepted
            }
            KeyCode::Esc => {
                let prior_scroll_offset = draft.prior_scroll_offset;
                self.draft = None;
                self.pending_jump = false;
                self.notice = None;
                InputOutcome::Cancelled {
                    prior_scroll_offset,
                }
            }
            KeyCode::Left => {
                draft.cursor = previous_char_boundary(&draft.results.query, draft.cursor);
                InputOutcome::CursorMoved
            }
            KeyCode::Right => {
                draft.cursor = next_char_boundary(&draft.results.query, draft.cursor);
                InputOutcome::CursorMoved
            }
            KeyCode::Home => {
                draft.cursor = 0;
                InputOutcome::CursorMoved
            }
            KeyCode::End => {
                draft.cursor = draft.results.query.len();
                InputOutcome::CursorMoved
            }
            KeyCode::Backspace => {
                let start = previous_char_boundary(&draft.results.query, draft.cursor);
                if start == draft.cursor {
                    return InputOutcome::Ignored;
                }
                draft.results.query.replace_range(start..draft.cursor, "");
                draft.cursor = start;
                InputOutcome::QueryChanged
            }
            KeyCode::Delete => {
                let end = next_char_boundary(&draft.results.query, draft.cursor);
                if end == draft.cursor {
                    return InputOutcome::Ignored;
                }
                draft.results.query.replace_range(draft.cursor..end, "");
                InputOutcome::QueryChanged
            }
            KeyCode::Char('u')
                if event.modifiers == KeyModifiers::CONTROL && !draft.results.query.is_empty() =>
            {
                draft.results.query.clear();
                draft.cursor = 0;
                InputOutcome::QueryChanged
            }
            KeyCode::Char(ch) if is_plain_text_key_event(event) => {
                draft.results.query.insert(draft.cursor, ch);
                draft.cursor += ch.len_utf8();
                InputOutcome::QueryChanged
            }
            _ => InputOutcome::Ignored,
        }
    }

    pub(super) fn insert_pasted_text(&mut self, text: &str) -> bool {
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        draft.results.query.insert_str(draft.cursor, text);
        draft.cursor += text.len();
        true
    }

    pub(super) fn set_draft_matches(&mut self, matches: Vec<SearchMatch>) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        draft
            .results
            .replace_matches(matches, /*preserve_selected*/ false);
        self.pending_jump = draft.results.selected.is_some();
        self.notice = None;
    }

    pub(super) fn refresh_accepted_matches(&mut self, matches: Vec<SearchMatch>) {
        let moved = self
            .accepted
            .replace_matches(matches, /*preserve_selected*/ true);
        if moved {
            self.pending_jump = self.accepted.selected.is_some();
            self.notice = Some("Transcript changed; match moved");
        }
    }

    pub(super) fn refresh_draft_matches(&mut self, matches: Vec<SearchMatch>) {
        if let Some(draft) = self.draft.as_mut() {
            let moved = draft
                .results
                .replace_matches(matches, /*preserve_selected*/ true);
            if moved {
                self.pending_jump = draft.results.selected.is_some();
                self.notice = Some("Transcript changed; match moved");
            }
        }
    }

    pub(super) fn navigate(&mut self, direction: MatchDirection) -> bool {
        if self.is_editing() || self.accepted.matches.is_empty() {
            return false;
        }
        let len = self.accepted.matches.len();
        self.accepted.selected = Some(match (self.accepted.selected, direction) {
            (Some(index), MatchDirection::Next) => (index + 1) % len,
            (Some(0), MatchDirection::Previous) | (None, MatchDirection::Previous) => len - 1,
            (Some(index), MatchDirection::Previous) => index - 1,
            (None, MatchDirection::Next) => 0,
        });
        self.pending_jump = true;
        self.notice = None;
        true
    }

    pub(super) fn take_pending_jump(&mut self) -> Option<SearchMatch> {
        self.pending_jump = false;
        self.effective_selected_match().cloned()
    }
}

pub(super) fn find_matches(
    cells: &[Arc<dyn HistoryCell>],
    live_tail: Option<(u64, &[HyperlinkLine])>,
    query: &str,
) -> Vec<SearchMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for (index, cell) in cells.iter().enumerate() {
        let source = SearchSource::cell(index, cell);
        let lines = cell.transcript_hyperlink_lines(u16::MAX);
        extend_matches(&mut matches, source, &lines, query);
    }
    if let Some((revision, lines)) = live_tail {
        extend_matches(
            &mut matches,
            SearchSource::LiveTail { revision },
            lines,
            query,
        );
    }
    matches
}

fn extend_matches(
    out: &mut Vec<SearchMatch>,
    source: SearchSource,
    lines: &[HyperlinkLine],
    query: &str,
) {
    let mut source_ordinal = 0;
    for (line_index, line) in lines.iter().enumerate() {
        for byte_range in case_insensitive_ranges(&line_text(&line.line), query) {
            out.push(SearchMatch {
                source: source.clone(),
                line_index,
                byte_range,
                source_ordinal,
            });
            source_ordinal += 1;
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct SearchHighlight {
    pub(super) query: Arc<str>,
    pub(super) selected_occurrence: Option<usize>,
}

pub(super) fn highlight_lines(
    mut lines: Vec<HyperlinkLine>,
    highlight: Option<&SearchHighlight>,
) -> Vec<HyperlinkLine> {
    let Some(highlight) = highlight.filter(|highlight| !highlight.query.is_empty()) else {
        return lines;
    };
    let mut occurrence = 0;
    for line in &mut lines {
        let ranges = case_insensitive_ranges(&line_text(&line.line), &highlight.query);
        line.line = highlight_line(
            &line.line,
            &ranges,
            &mut occurrence,
            highlight.selected_occurrence,
        );
    }
    lines
}

fn highlight_line(
    line: &Line<'static>,
    ranges: &[Range<usize>],
    occurrence: &mut usize,
    selected_occurrence: Option<usize>,
) -> Line<'static> {
    if ranges.is_empty() {
        return line.clone();
    }
    let mut spans = Vec::new();
    let mut line_offset = 0;
    for span in &line.spans {
        let span_start = line_offset;
        let span_end = span_start + span.content.len();
        let mut boundaries = vec![span_start, span_end];
        for range in ranges {
            let start = range.start.max(span_start).min(span_end);
            let end = range.end.max(span_start).min(span_end);
            boundaries.extend([start, end]);
        }
        boundaries.sort_unstable();
        boundaries.dedup();
        for pair in boundaries.windows(2) {
            let start = pair[0];
            let end = pair[1];
            if start == end {
                continue;
            }
            let mut style = span.style;
            if let Some((match_index, _)) = ranges
                .iter()
                .enumerate()
                .find(|(_, range)| range.start <= start && end <= range.end)
            {
                style = style.add_modifier(Modifier::UNDERLINED);
                if selected_occurrence == Some(*occurrence + match_index) {
                    style = style.add_modifier(Modifier::BOLD | Modifier::REVERSED);
                }
            }
            spans.push(Span::styled(
                span.content[start - span_start..end - span_start].to_string(),
                style,
            ));
        }
        line_offset = span_end;
    }
    *occurrence += ranges.len();
    let mut highlighted = line.clone();
    highlighted.spans = spans;
    highlighted
}

pub(super) fn occurrence_row(
    lines: &[HyperlinkLine],
    query: &str,
    target_occurrence: usize,
    width: u16,
) -> Option<usize> {
    let width = width.max(1);
    let mut preceding_rows = 0;
    let mut occurrence = 0;
    for line in lines {
        let text = line_text(&line.line);
        let ranges = case_insensitive_ranges(&text, query);
        if let Some(range) = ranges.get(target_occurrence.saturating_sub(occurrence))
            && target_occurrence < occurrence + ranges.len()
        {
            let wrapped = crate::wrapping::wrap_ranges_trim(&text, usize::from(width));
            let row = wrapped
                .iter()
                .position(|wrapped| wrapped.start <= range.start && range.start <= wrapped.end)
                .or_else(|| {
                    wrapped
                        .partition_point(|wrapped| wrapped.start <= range.start)
                        .checked_sub(1)
                })
                .unwrap_or(/*default*/ 0);
            return Some(preceding_rows + row);
        }
        occurrence += ranges.len();
        preceding_rows += Paragraph::new(Text::from(vec![line.line.clone()]))
            .wrap(Wrap { trim: false })
            .line_count(width);
    }
    None
}

pub(super) fn is_search_start(event: KeyEvent) -> bool {
    matches!(event.kind, KeyEventKind::Press | KeyEventKind::Repeat)
        && matches!(event.code, KeyCode::Char('/'))
        && !event
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

pub(super) fn match_direction(event: KeyEvent) -> Option<MatchDirection> {
    if !matches!(event.kind, KeyEventKind::Press | KeyEventKind::Repeat)
        || event
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return None;
    }
    match event.code {
        KeyCode::Char('N') => Some(MatchDirection::Previous),
        KeyCode::Char('n') if event.modifiers.contains(KeyModifiers::SHIFT) => {
            Some(MatchDirection::Previous)
        }
        KeyCode::Char('n') => Some(MatchDirection::Next),
        _ => None,
    }
}

pub(super) fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn case_insensitive_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let (lowered, mapping) = lowercase_with_source_mapping(text);
    let lowered_query = query.to_lowercase();
    if lowered_query.is_empty() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut search_from = 0;
    while search_from <= lowered.len() {
        let Some(relative_start) = lowered[search_from..].find(&lowered_query) else {
            break;
        };
        let start = search_from + relative_start;
        let end = start + lowered_query.len();
        let Some(first) = mapping.iter().find(|entry| entry.lowered.end > start) else {
            break;
        };
        let Some(last) = mapping.iter().rev().find(|entry| entry.lowered.start < end) else {
            break;
        };
        ranges.push(first.source.start..last.source.end);
        search_from = end;
    }
    ranges
}

struct LowercaseMapping {
    lowered: Range<usize>,
    source: Range<usize>,
}

fn lowercase_with_source_mapping(text: &str) -> (String, Vec<LowercaseMapping>) {
    let mut lowered = String::new();
    let mut mapping = Vec::new();
    for (source_start, ch) in text.char_indices() {
        let source_end = source_start + ch.len_utf8();
        for lowered_ch in ch.to_lowercase() {
            let lowered_start = lowered.len();
            lowered.push(lowered_ch);
            mapping.push(LowercaseMapping {
                lowered: lowered_start..lowered.len(),
                source: source_start..source_end,
            });
        }
    }
    (lowered, mapping)
}

fn previous_char_boundary(text: &str, cursor: usize) -> usize {
    text[..cursor]
        .char_indices()
        .next_back()
        .map_or(/*default*/ 0, |(index, _)| index)
}

fn next_char_boundary(text: &str, cursor: usize) -> usize {
    text[cursor..]
        .chars()
        .next()
        .map_or(cursor, |ch| cursor + ch.len_utf8())
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;

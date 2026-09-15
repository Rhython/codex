//! Typed contracts shared by fullscreen output-block projection and history cells.
//!
//! Cells expose a thread-independent [`OutputBlockKey`]. The transcript source binds that key to
//! a [`ThreadId`] to form an [`OutputBlockId`] before it reaches fullscreen state or hit maps.
//! This keeps live cells independent from app routing while ensuring stale actions from another
//! thread cannot affect the currently displayed transcript.

use std::ops::Range;

use codex_ansi_escape::ansi_escape_line;
use codex_protocol::ThreadId;
use ratatui::prelude::Line;
use ratatui::style::Stylize;

use super::HistoryCell;
use super::plain_lines;
use crate::live_wrap::take_prefix_by_width;
use crate::render::line_utils::line_to_static;

const MAX_SUMMARY_INPUT_CHARS: usize = 4096;

/// The semantic family of a structured tool or activity output block.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum OutputBlockKind {
    Exec,
    ExecGroup,
    Edit,
    Mcp,
    Search,
    Hook,
    Collaboration,
    Tool,
}

/// Stable business identity supplied by a typed history cell.
///
/// Implementations must use a protocol call/item/run id. Display text, vector indexes, and object
/// addresses are not stable keys.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct OutputBlockKey {
    pub(crate) kind: OutputBlockKind,
    pub(crate) item_id: String,
}

impl OutputBlockKey {
    pub(crate) fn new(kind: OutputBlockKind, item_id: impl Into<String>) -> Self {
        Self {
            kind,
            item_id: item_id.into(),
        }
    }
}

/// Thread-qualified output identity used by fullscreen state and input actions.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct OutputBlockId {
    pub(crate) thread_id: ThreadId,
    pub(crate) key: OutputBlockKey,
}

impl OutputBlockId {
    pub(crate) fn new(thread_id: ThreadId, key: OutputBlockKey) -> Self {
        Self { thread_id, key }
    }
}

/// Stable role of a fragment emitted from one persisted transcript item.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum TranscriptFragmentKind {
    Primary,
    LifecycleStart,
    LifecycleCompletion,
}

/// Stable identity for one source transcript entry.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum TranscriptEntryId {
    Persisted {
        thread_id: ThreadId,
        item_id: String,
        fragment: TranscriptFragmentKind,
    },
    Local {
        thread_id: Option<ThreadId>,
        serial: u64,
    },
}

/// Terminal lifecycle represented by an output block.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OutputBlockLifecycle {
    Running,
    Succeeded,
    Failed { exit_code: Option<i32> },
    Cancelled,
    Stopped,
}

/// Cheap, width-independent metadata used to resolve a fullscreen presentation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FullscreenOutputBlockMeta {
    pub(crate) key: OutputBlockKey,
    pub(crate) lifecycle: OutputBlockLifecycle,
    /// Whether the compact projection hides locally available detail.
    pub(crate) can_expand: bool,
    /// Locally retained logical body lines; layout resolves wrapped rows at the current width.
    pub(crate) available_body_lines: usize,
    /// Logical lines discarded by an upstream storage cap, not merely hidden by the UI.
    pub(crate) permanently_omitted_lines: usize,
    /// Whether this block came from the explicit user-shell shortcut.
    pub(crate) user_initiated: bool,
}

impl FullscreenOutputBlockMeta {
    pub(crate) fn new(
        key: OutputBlockKey,
        lifecycle: OutputBlockLifecycle,
        available_body_lines: usize,
        permanently_omitted_lines: usize,
        user_initiated: bool,
    ) -> Self {
        let compact_line_limit = match lifecycle {
            OutputBlockLifecycle::Running => 2,
            OutputBlockLifecycle::Succeeded => 1,
            OutputBlockLifecycle::Failed { .. }
            | OutputBlockLifecycle::Cancelled
            | OutputBlockLifecycle::Stopped => 3,
        };
        Self {
            key,
            lifecycle,
            can_expand: available_body_lines > compact_line_limit,
            available_body_lines,
            permanently_omitted_lines,
            user_initiated,
        }
    }
}

/// Disclosure marker requested for a block header.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OutputBlockDisclosure {
    None,
    Collapsed,
    Expanded,
}

impl OutputBlockDisclosure {
    pub(crate) fn marker(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Collapsed => "▸ ",
            Self::Expanded => "▾ ",
        }
    }
}

/// Read-only fullscreen projection implemented by structured activity cells.
///
/// Implementations must keep [`Self::meta`] cheap, return a stable key for the cell's entire
/// lifecycle, and ensure `body(range)` only retains the requested terminal rows. Concatenating
/// adjacent ranges must produce the same locally available projection as requesting their union.
/// Storage-level omissions are reported separately in metadata and must not be presented as
/// locally expandable rows. Inline `HistoryCell` methods must remain independent of this trait.
pub(crate) trait FullscreenOutputBlock: Send + Sync {
    fn meta(&self) -> FullscreenOutputBlockMeta;

    /// Number of commands eligible for adjacent command grouping; zero for other activity.
    fn command_count(&self) -> usize {
        0
    }

    /// Returns the number of body rows produced at `width` when the block is expanded.
    ///
    /// Most output blocks expose width-independent logical lines. Implementations whose bodies
    /// wrap styled prose can override this without changing the semantic metadata used to resolve
    /// collapsed/expanded intent.
    fn body_line_count(&self, _width: u16) -> usize {
        self.meta().available_body_lines
    }

    fn header(&self, width: u16, disclosure: OutputBlockDisclosure) -> Line<'static>;

    /// Returns the bounded number of rows a compact lifecycle preview will occupy.
    ///
    /// Implementations that wrap body lines can override this to stop after `max_lines` without
    /// materializing either the preview or the complete body.
    fn preview_line_count(&self, _width: u16, max_lines: usize) -> usize {
        self.meta().available_body_lines.min(max_lines)
    }

    /// Returns at most `max_lines` of the lifecycle-appropriate body tail.
    fn preview(&self, width: u16, max_lines: usize) -> Vec<Line<'static>>;

    /// Returns the intersection of `range` with the locally retained, wrapped body rows.
    fn body(&self, width: u16, range: Range<usize>) -> Vec<Line<'static>>;
}

/// Wraps output into terminal rows before counting or selecting a viewport range.
pub(crate) fn wrap_output_lines(
    lines: impl IntoIterator<Item = Line<'static>>,
    width: u16,
) -> impl Iterator<Item = Line<'static>> {
    let options = crate::wrapping::RtOptions::new(usize::from(width.max(1))).subsequent_indent(
        Line::from(" ".repeat(usize::from(width.saturating_sub(1).min(4)))),
    );
    lines.into_iter().flat_map(move |line| {
        crate::wrapping::word_wrap_line(&line, options.clone())
            .iter()
            .map(line_to_static)
            .collect::<Vec<_>>()
    })
}

/// Sanitizes a one-line summary and truncates it without splitting a grapheme cluster.
pub(crate) fn sanitize_and_truncate_output_summary(summary: &str, width: u16) -> String {
    let single_line = summary
        .chars()
        .take(MAX_SUMMARY_INPUT_CHARS)
        .map(|ch| {
            if matches!(ch, '\n' | '\r' | '\t') {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>();
    let sanitized = ansi_escape_line(&single_line).spans.into_iter().fold(
        String::with_capacity(single_line.len()),
        |mut sanitized, span| {
            sanitized.extend(span.content.chars().filter(|ch| !ch.is_control()));
            sanitized
        },
    );
    let sanitized = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    let max_width = usize::from(width);
    let (_, remainder, _) = take_prefix_by_width(&sanitized, max_width);
    if remainder.is_empty() {
        return sanitized;
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".to_string();
    }
    let (prefix, _, _) = take_prefix_by_width(&sanitized, max_width - 1);
    format!("{prefix}…")
}

/// A reusable typed output cell for structured tools that do not need a specialized renderer.
///
/// The caller supplies the exact inline and transcript projections, allowing new collaboration or
/// hydrated fallback cells to opt into fullscreen folding without changing their linear output.
#[derive(Debug)]
pub(crate) struct StructuredOutputHistoryCell {
    display_lines: Vec<Line<'static>>,
    raw_lines: Vec<Line<'static>>,
    transcript_lines: Vec<Line<'static>>,
    fullscreen_body_lines: Vec<Line<'static>>,
    summary: String,
    meta: FullscreenOutputBlockMeta,
    entry_id: Option<TranscriptEntryId>,
}

impl StructuredOutputHistoryCell {
    pub(crate) fn new<'a>(
        display_lines: Vec<Line<'a>>,
        transcript_lines: Vec<Line<'a>>,
        summary: impl Into<String>,
        meta: FullscreenOutputBlockMeta,
    ) -> Self {
        let display_lines = display_lines.iter().map(line_to_static).collect::<Vec<_>>();
        let transcript_lines = transcript_lines
            .iter()
            .map(line_to_static)
            .collect::<Vec<_>>();
        let raw_lines = plain_lines(transcript_lines.clone());
        let meta = FullscreenOutputBlockMeta::new(
            meta.key,
            meta.lifecycle,
            transcript_lines.len(),
            meta.permanently_omitted_lines,
            meta.user_initiated,
        );
        Self {
            display_lines,
            raw_lines,
            fullscreen_body_lines: transcript_lines.clone(),
            transcript_lines,
            summary: summary.into(),
            meta,
            entry_id: None,
        }
    }

    pub(crate) fn with_transcript_entry_id(mut self, entry_id: TranscriptEntryId) -> Self {
        self.entry_id = Some(entry_id);
        self
    }

    pub(crate) fn with_fullscreen_body_lines<'a>(
        mut self,
        fullscreen_body_lines: Vec<Line<'a>>,
    ) -> Self {
        self.fullscreen_body_lines = fullscreen_body_lines
            .iter()
            .map(line_to_static)
            .collect::<Vec<_>>();
        self.meta = FullscreenOutputBlockMeta::new(
            self.meta.key.clone(),
            self.meta.lifecycle,
            self.fullscreen_body_lines.len(),
            self.meta.permanently_omitted_lines,
            self.meta.user_initiated,
        );
        self
    }
}

impl HistoryCell for StructuredOutputHistoryCell {
    fn display_lines(&self, _width: u16) -> Vec<Line<'static>> {
        self.display_lines.clone()
    }

    fn raw_lines(&self) -> Vec<Line<'static>> {
        self.raw_lines.clone()
    }

    fn transcript_lines(&self, _width: u16) -> Vec<Line<'static>> {
        self.transcript_lines.clone()
    }

    fn fullscreen_output_block(&self) -> Option<&dyn FullscreenOutputBlock> {
        Some(self)
    }

    fn transcript_entry_id(&self) -> Option<&TranscriptEntryId> {
        self.entry_id.as_ref()
    }
}

impl FullscreenOutputBlock for StructuredOutputHistoryCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        self.meta.clone()
    }

    fn header(&self, width: u16, disclosure: OutputBlockDisclosure) -> Line<'static> {
        let status = match self.meta.lifecycle {
            OutputBlockLifecycle::Running => "◉".cyan(),
            OutputBlockLifecycle::Succeeded => "●".green(),
            OutputBlockLifecycle::Failed { .. } => "×".red(),
            OutputBlockLifecycle::Cancelled | OutputBlockLifecycle::Stopped => "■".cyan(),
        };
        let fixed_width =
            status.width() + 1 + unicode_width::UnicodeWidthStr::width(disclosure.marker());
        let summary = sanitize_and_truncate_output_summary(
            &self.summary,
            width.saturating_sub(u16::try_from(fixed_width).unwrap_or(u16::MAX)),
        );
        vec![
            status,
            " ".into(),
            disclosure.marker().dim(),
            summary.bold(),
        ]
        .into()
    }

    fn body_line_count(&self, width: u16) -> usize {
        wrap_output_lines(self.fullscreen_body_lines.iter().cloned(), width).count()
    }

    fn preview_line_count(&self, width: u16, max_lines: usize) -> usize {
        wrap_output_lines(self.fullscreen_body_lines.iter().cloned(), width)
            .take(max_lines)
            .count()
    }

    fn preview(&self, width: u16, max_lines: usize) -> Vec<Line<'static>> {
        let count = self.body_line_count(width);
        self.body(width, count.saturating_sub(max_lines)..count)
    }

    fn body(&self, width: u16, range: Range<usize>) -> Vec<Line<'static>> {
        wrap_output_lines(self.fullscreen_body_lines.iter().cloned(), width)
            .skip(range.start)
            .take(range.end.saturating_sub(range.start))
            .collect()
    }
}

#[cfg(test)]
#[path = "fullscreen_output_tests.rs"]
mod tests;

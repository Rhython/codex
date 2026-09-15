//! Fullscreen-only, viewport-lazy transcript projection.
//!
//! Source history remains linear for inline scrollback, detailed transcript review, and export.
//! This module derives compact fullscreen layout from cheap heights, then materializes lines only
//! for items intersecting the visible viewport.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::Arc;

use codex_protocol::ThreadId;
use ratatui::style::Stylize;
use ratatui::text::Line;

use super::fullscreen_output_blocks::FullscreenOutputBlocksState;
use super::fullscreen_output_blocks::ResolvedBlockPresentation;
use super::fullscreen_viewport::FullscreenItemId;
use super::fullscreen_viewport::FullscreenLayoutIndex;
use super::fullscreen_viewport::FullscreenLayoutItem;
use crate::history_cell::FullscreenOutputBlockMeta;
use crate::history_cell::HistoryCell;
use crate::history_cell::HistoryRenderMode;
use crate::history_cell::OutputBlockDisclosure;
use crate::history_cell::OutputBlockId;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::TranscriptEntryId;
use crate::history_cell::TurnDividerKind;

#[path = "fullscreen_compact.rs"]
mod compact;

const RUNNING_PREVIEW_LINES: usize = 2;
const ERROR_PREVIEW_LINES: usize = 3;

#[derive(Clone, Debug)]
pub(super) struct ProjectedOutputBlock {
    pub(super) id: OutputBlockId,
    pub(super) meta: FullscreenOutputBlockMeta,
    pub(super) header_row: usize,
    pub(super) end_row: usize,
    pub(super) expanded: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ProjectedUserPrompt {
    pub(super) id: TranscriptEntryId,
    pub(super) start_row: usize,
    pub(super) end_row: usize,
    pub(super) label: String,
}

#[derive(Debug)]
pub(super) struct FullscreenTranscriptLayout {
    items: Vec<ProjectedItem>,
    pub(super) layout: Arc<FullscreenLayoutIndex>,
    pub(super) output_blocks: Vec<ProjectedOutputBlock>,
    pub(super) user_prompts: Vec<ProjectedUserPrompt>,
    pub(super) ordered_output_keys: Vec<OutputBlockKey>,
    pub(super) retained_output_keys: Vec<OutputBlockKey>,
    pub(super) total_rows: usize,
    width: u16,
    render_mode: HistoryRenderMode,
}

pub(super) struct FullscreenTranscriptProjection<'a> {
    data: Arc<FullscreenTranscriptLayout>,
    cells: &'a [Arc<dyn HistoryCell>],
    active_cell: Option<&'a dyn HistoryCell>,
}

impl Deref for FullscreenTranscriptProjection<'_> {
    type Target = FullscreenTranscriptLayout;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

#[derive(Clone, Copy, Debug)]
enum ProjectedSourceIndex {
    Transcript(usize),
    Active,
}

#[derive(Debug)]
enum ProjectedSource {
    Cell(ProjectedSourceIndex),
    Prepared {
        lines: Vec<Line<'static>>,
        expanded: bool,
    },
    Output {
        source: ProjectedSourceIndex,
        presentation: ResolvedBlockPresentation,
        focused: bool,
        body_limit: Option<usize>,
    },
}

#[derive(Debug)]
struct ProjectedItem {
    id: FullscreenItemId,
    source: ProjectedSource,
    separator: usize,
    content_height: usize,
    is_output_block: bool,
    stream_continuation: bool,
    output: Option<(OutputBlockId, FullscreenOutputBlockMeta)>,
    user_prompt: Option<(TranscriptEntryId, String)>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn project_fullscreen_transcript<'a>(
    cells: &'a [std::sync::Arc<dyn HistoryCell>],
    entry_ids: &[TranscriptEntryId],
    active_cell: Option<&'a dyn HistoryCell>,
    active_entry_id: Option<&TranscriptEntryId>,
    thread_id: Option<ThreadId>,
    width: u16,
    render_mode: HistoryRenderMode,
    output_state: &mut FullscreenOutputBlocksState,
    mut measure_cell: impl FnMut(&dyn HistoryCell, bool, &TranscriptEntryId) -> usize,
) -> FullscreenTranscriptProjection<'a> {
    let mut items = Vec::<ProjectedItem>::new();
    let mut output_positions = HashMap::<OutputBlockId, usize>::new();

    for (source_index, (cell, is_active)) in cells
        .iter()
        .map(|cell| (cell.as_ref(), false))
        .chain(active_cell.map(|cell| (cell, true)))
        .enumerate()
    {
        let source = if is_active {
            ProjectedSourceIndex::Active
        } else {
            ProjectedSourceIndex::Transcript(source_index)
        };
        if render_mode == HistoryRenderMode::Rich
            && matches!(
                cell.fullscreen_turn_divider_kind(),
                Some(TurnDividerKind::Plain)
            )
        {
            continue;
        }
        if render_mode == HistoryRenderMode::Rich
            && let (Some(thread_id), Some(output)) = (thread_id, cell.fullscreen_output_block())
        {
            let mut meta = output.meta();
            if !meta.can_expand {
                let compact_rows = match meta.lifecycle {
                    crate::history_cell::OutputBlockLifecycle::Running => RUNNING_PREVIEW_LINES,
                    crate::history_cell::OutputBlockLifecycle::Succeeded => 1,
                    crate::history_cell::OutputBlockLifecycle::Failed { .. }
                    | crate::history_cell::OutputBlockLifecycle::Cancelled
                    | crate::history_cell::OutputBlockLifecycle::Stopped => ERROR_PREVIEW_LINES,
                };
                meta.can_expand = output.body_line_count(width) > compact_rows;
            }
            let id = OutputBlockId::new(thread_id, meta.key.clone());
            let presentation = output_state
                .presentation(&id, &meta)
                .unwrap_or(ResolvedBlockPresentation::Summary);
            let focused = output_state.is_focused(&id);
            let preview_lines = match presentation {
                ResolvedBlockPresentation::RunningPreview => {
                    output.preview_line_count(width, RUNNING_PREVIEW_LINES)
                }
                ResolvedBlockPresentation::ErrorPreview => {
                    output.preview_line_count(width, ERROR_PREVIEW_LINES)
                }
                ResolvedBlockPresentation::HeaderOnly
                | ResolvedBlockPresentation::Summary
                | ResolvedBlockPresentation::Expanded => 0,
            };
            if presentation.is_expanded() {
                meta.available_body_lines = output.body_line_count(width);
            }
            let content_height = match presentation {
                ResolvedBlockPresentation::HeaderOnly | ResolvedBlockPresentation::Summary => 1,
                ResolvedBlockPresentation::RunningPreview
                | ResolvedBlockPresentation::ErrorPreview => 1usize.saturating_add(preview_lines),
                ResolvedBlockPresentation::Expanded => 1usize
                    .saturating_add(meta.available_body_lines)
                    .saturating_add(usize::from(meta.permanently_omitted_lines > 0)),
            };
            let item = ProjectedItem {
                id: FullscreenItemId::OutputBlock(id.clone()),
                source: ProjectedSource::Output {
                    source,
                    presentation,
                    focused,
                    body_limit: None,
                },
                separator: 0,
                content_height,
                is_output_block: true,
                stream_continuation: false,
                output: Some((id.clone(), meta)),
                user_prompt: None,
            };
            if let Some(position) = output_positions.get(&id).copied() {
                items[position] = item;
            } else {
                output_positions.insert(id, items.len());
                items.push(item);
            }
            continue;
        }

        let entry_id = cell
            .transcript_entry_id()
            .cloned()
            .or_else(|| {
                (!is_active)
                    .then(|| entry_ids.get(source_index).cloned())
                    .flatten()
            })
            .or_else(|| is_active.then(|| active_entry_id.cloned()).flatten())
            .unwrap_or_else(|| TranscriptEntryId::Local {
                thread_id,
                serial: u64::try_from(source_index)
                    .unwrap_or(u64::MAX)
                    .saturating_add(1),
            });
        if render_mode == HistoryRenderMode::Rich
            && let Some(thread_id) = thread_id
            && let Some(item) = compact::edit_item(cell, &entry_id, thread_id, width, output_state)
        {
            items.push(item);
            continue;
        }
        let height = measure_cell(cell, is_active, &entry_id);
        if height == 0 {
            continue;
        }
        let id = FullscreenItemId::Entry(entry_id);
        let user_prompt = (!is_active)
            .then(|| cell.fullscreen_user_prompt_label())
            .flatten()
            .map(|label| match &id {
                FullscreenItemId::Entry(id) => (id.clone(), label),
                FullscreenItemId::OutputBlock(_) => unreachable!(),
            });
        items.push(ProjectedItem {
            id,
            source: ProjectedSource::Cell(source),
            separator: 0,
            content_height: height,
            is_output_block: false,
            stream_continuation: cell.is_stream_continuation(),
            output: None,
            user_prompt,
        });
    }

    let mut retained_output_keys = items
        .iter()
        .filter_map(|item| item.output.as_ref().map(|(id, _)| id.key.clone()))
        .collect::<Vec<_>>();
    let items = compact::group_commands(items, cells, active_cell, width, output_state);
    let mut items = items;
    let mut layout_items = Vec::with_capacity(items.len());
    let mut output_blocks = Vec::new();
    let mut user_prompts = Vec::new();
    let mut ordered_output_keys = Vec::new();
    let mut total_rows = 0usize;
    let mut previous_was_output = false;
    for (index, item) in items.iter_mut().enumerate() {
        item.separator = usize::from(
            index > 0
                && !item.stream_continuation
                && !(previous_was_output && item.is_output_block),
        );
        let header_row = total_rows.saturating_add(item.separator);
        let height = item.separator.saturating_add(item.content_height);
        total_rows = total_rows.saturating_add(height);
        layout_items.push(FullscreenLayoutItem {
            id: item.id.clone(),
            height,
        });
        if let Some((id, meta)) = &item.output {
            ordered_output_keys.push(id.key.clone());
            output_blocks.push(ProjectedOutputBlock {
                id: id.clone(),
                meta: meta.clone(),
                header_row,
                end_row: total_rows,
                expanded: matches!(
                    &item.source,
                    ProjectedSource::Output {
                        presentation: ResolvedBlockPresentation::Expanded,
                        body_limit: None,
                        ..
                    } | ProjectedSource::Prepared { expanded: true, .. }
                ),
            });
        }
        if let Some((id, label)) = &item.user_prompt {
            user_prompts.push(ProjectedUserPrompt {
                id: id.clone(),
                start_row: header_row,
                end_row: total_rows,
                label: label.clone(),
            });
        }
        previous_was_output = item.is_output_block;
    }

    retained_output_keys.extend(ordered_output_keys.iter().cloned());
    FullscreenTranscriptProjection {
        data: Arc::new(FullscreenTranscriptLayout {
            items,
            layout: Arc::new(FullscreenLayoutIndex::new(width, layout_items)),
            output_blocks,
            user_prompts,
            ordered_output_keys,
            retained_output_keys,
            total_rows,
            width,
            render_mode,
        }),
        cells,
        active_cell,
    }
}

impl<'a> FullscreenTranscriptProjection<'a> {
    pub(super) fn from_cached_layout(
        data: Arc<FullscreenTranscriptLayout>,
        cells: &'a [Arc<dyn HistoryCell>],
    ) -> Self {
        Self {
            data,
            cells,
            active_cell: None,
        }
    }

    pub(super) fn layout_data(&self) -> Arc<FullscreenTranscriptLayout> {
        Arc::clone(&self.data)
    }

    pub(super) fn sticky_prompt(&self, scroll_top: usize) -> Option<&ProjectedUserPrompt> {
        self.user_prompts
            .iter()
            .rev()
            .find(|prompt| prompt.end_row <= scroll_top)
    }
}

impl FullscreenTranscriptProjection<'_> {
    pub(super) fn visible_lines(
        &self,
        scroll_top: usize,
        viewport_height: usize,
    ) -> Vec<Line<'static>> {
        let visible_end = scroll_top.saturating_add(viewport_height);
        let mut lines = Vec::with_capacity(viewport_height);
        let visible_items = self.layout.visible_item_range(scroll_top, viewport_height);
        let mut item_start = self
            .layout
            .item_start(visible_items.start)
            .unwrap_or_default();
        for item in &self.items[visible_items] {
            let item_height = item.separator.saturating_add(item.content_height);
            let item_end = item_start.saturating_add(item_height);
            let local_start = scroll_top.saturating_sub(item_start);
            let local_end = visible_end.min(item_end).saturating_sub(item_start);
            if item.separator > 0 && local_start == 0 {
                lines.push(Line::from(""));
            }
            let content_start = local_start.saturating_sub(item.separator);
            let content_end = local_end.saturating_sub(item.separator);
            if content_end > content_start {
                lines.extend(self.item_lines(item, content_start, content_end));
            }
            item_start = item_end;
        }
        lines.truncate(viewport_height);
        lines
    }

    fn item_lines(
        &self,
        item: &ProjectedItem,
        content_start: usize,
        content_end: usize,
    ) -> Vec<Line<'static>> {
        match &item.source {
            ProjectedSource::Prepared { lines, .. } => {
                lines[content_start.min(lines.len())..content_end.min(lines.len())].to_vec()
            }
            ProjectedSource::Cell(source) => {
                let Some(cell) = self.source_cell(*source) else {
                    return Vec::new();
                };
                let all = cell.fullscreen_lines_for_mode(self.width, self.render_mode);
                let start = content_start.min(all.len());
                let end = content_end.min(all.len()).max(start);
                all[start..end].to_vec()
            }
            ProjectedSource::Output {
                source,
                presentation,
                focused,
                body_limit,
            } => {
                let Some(block) = self
                    .source_cell(*source)
                    .and_then(HistoryCell::fullscreen_output_block)
                else {
                    return Vec::new();
                };
                let meta = item.output.as_ref().map(|(_, meta)| meta);
                let disclosure = if meta.is_none_or(|meta| !meta.can_expand) {
                    OutputBlockDisclosure::None
                } else if presentation.is_expanded() && body_limit.is_none() {
                    OutputBlockDisclosure::Expanded
                } else {
                    OutputBlockDisclosure::Collapsed
                };
                let mut lines = Vec::new();
                if content_start == 0 {
                    let header = block.header(self.width, disclosure);
                    lines.push(if *focused { header.reversed() } else { header });
                }
                let body_start = content_start.saturating_sub(1);
                let body_end = content_end.saturating_sub(1);
                if body_end > body_start {
                    match presentation {
                        ResolvedBlockPresentation::HeaderOnly
                        | ResolvedBlockPresentation::Summary => {}
                        ResolvedBlockPresentation::RunningPreview
                        | ResolvedBlockPresentation::ErrorPreview => {
                            let preview_limit = match presentation {
                                ResolvedBlockPresentation::RunningPreview => RUNNING_PREVIEW_LINES,
                                ResolvedBlockPresentation::ErrorPreview => ERROR_PREVIEW_LINES,
                                ResolvedBlockPresentation::HeaderOnly
                                | ResolvedBlockPresentation::Summary
                                | ResolvedBlockPresentation::Expanded => 0,
                            };
                            let preview = block.preview(self.width, preview_limit);
                            let start = body_start.min(preview.len());
                            let end = body_end.min(preview.len()).max(start);
                            lines.extend(preview[start..end].iter().cloned());
                        }
                        ResolvedBlockPresentation::Expanded => {
                            let total = meta.map_or(0, |meta| meta.available_body_lines);
                            let available = body_limit.map_or(total, |limit| total.min(limit));
                            let range_start = body_start.min(available);
                            let range_end = body_end.min(available).max(range_start);
                            lines.extend(block.body(self.width, range_start..range_end));
                            if total > available && body_start <= available && body_end > available
                            {
                                lines.push(compact::omission_line(total - available, self.width));
                            }
                            let omission_row = available + usize::from(total > available);
                            if body_end > omission_row
                                && body_start <= omission_row
                                && let Some(omitted) = meta
                                    .map(|meta| meta.permanently_omitted_lines)
                                    .filter(|omitted| *omitted > 0)
                            {
                                lines.push(format!("… {omitted} lines unavailable").dim().into());
                            }
                        }
                    }
                }
                lines
            }
        }
    }

    fn source_cell(&self, source: ProjectedSourceIndex) -> Option<&dyn HistoryCell> {
        match source {
            ProjectedSourceIndex::Transcript(index) => self.cells.get(index).map(Arc::as_ref),
            ProjectedSourceIndex::Active => self.active_cell,
        }
    }
}

#[cfg(test)]
#[path = "fullscreen_transcript_projection_tests.rs"]
mod tests;

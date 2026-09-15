//! Compact edit previews and adjacent command groups, derived from linear history.

use super::*;
use crate::history_cell::OutputBlockKind;
use crate::history_cell::OutputBlockLifecycle;
use crate::history_cell::PatchHistoryCell;
use crate::history_cell::sanitize_and_truncate_output_summary;

const COMMAND_PREVIEW_ROWS: usize = 50;
const EDIT_PREVIEW_ROWS: usize = 20;

pub(super) fn omission_line(hidden: usize, width: u16) -> Line<'static> {
    sanitize_and_truncate_output_summary(&format!("… +{hidden} lines (expand to view)"), width)
        .dim()
        .into()
}

pub(super) fn edit_item(
    cell: &dyn HistoryCell,
    entry_id: &TranscriptEntryId,
    thread_id: ThreadId,
    width: u16,
    state: &mut FullscreenOutputBlocksState,
) -> Option<ProjectedItem> {
    cell.as_any().downcast_ref::<PatchHistoryCell>()?;
    let mut lines = cell.fullscreen_lines_for_mode(width, HistoryRenderMode::Rich);
    if lines.is_empty() {
        return None;
    }
    let body_rows = lines.len().saturating_sub(1);
    let key = match entry_id {
        TranscriptEntryId::Persisted {
            item_id, fragment, ..
        } => format!("persisted:{item_id}:{fragment:?}"),
        TranscriptEntryId::Local { serial, .. } => format!("local:{serial}"),
    };
    let id = OutputBlockId::new(thread_id, OutputBlockKey::new(OutputBlockKind::Edit, key));
    let mut meta = FullscreenOutputBlockMeta::new(
        id.key.clone(),
        OutputBlockLifecycle::Succeeded,
        body_rows,
        /*permanently_omitted_lines*/ 0,
        /*user_initiated*/ false,
    );
    meta.can_expand = body_rows > EDIT_PREVIEW_ROWS;
    let expanded = state
        .presentation(&id, &meta)
        .is_some_and(ResolvedBlockPresentation::is_expanded);
    if !expanded && meta.can_expand {
        lines.truncate(1 + EDIT_PREVIEW_ROWS);
        lines.push(omission_line(body_rows - EDIT_PREVIEW_ROWS, width));
    }
    if meta.can_expand {
        let marker = if expanded { "▾ " } else { "▸ " };
        let mut header = lines.remove(0);
        header.spans.insert(1.min(header.spans.len()), marker.dim());
        lines.insert(
            0,
            crate::line_truncation::truncate_line_with_ellipsis_if_overflow(
                header,
                usize::from(width),
            ),
        );
    }
    if state.is_focused(&id) {
        lines[0] = lines[0].clone().reversed();
    }
    Some(ProjectedItem {
        id: FullscreenItemId::OutputBlock(id.clone()),
        content_height: lines.len(),
        source: ProjectedSource::Prepared { lines, expanded },
        separator: 0,
        is_output_block: true,
        stream_continuation: false,
        output: Some((id, meta)),
        user_prompt: None,
    })
}

pub(super) fn group_commands(
    items: Vec<ProjectedItem>,
    cells: &[Arc<dyn HistoryCell>],
    active: Option<&dyn HistoryCell>,
    width: u16,
    state: &mut FullscreenOutputBlocksState,
) -> Vec<ProjectedItem> {
    let block = |item: &ProjectedItem| {
        let ProjectedSource::Output { source, .. } = &item.source else {
            return None;
        };
        match source {
            ProjectedSourceIndex::Transcript(index) => cells.get(*index).map(Arc::as_ref),
            ProjectedSourceIndex::Active => active,
        }
        .and_then(HistoryCell::fullscreen_output_block)
    };
    let eligible = |item: &ProjectedItem| {
        block(item).is_some_and(|block| {
            let meta = block.meta();
            block.command_count() > 0
                && !meta.user_initiated
                && meta.lifecycle != OutputBlockLifecycle::Running
        })
    };
    let mut source = items.into_iter().peekable();
    let mut result = Vec::new();
    while let Some(first) = source.next() {
        if !eligible(&first) {
            result.push(first);
            continue;
        }
        let mut children = vec![first];
        while source.peek().is_some_and(&eligible) {
            if let Some(next) = source.next() {
                children.push(next);
            }
        }
        let Some((first_id, first_meta)) = children[0].output.as_ref() else {
            unreachable!()
        };
        let id = OutputBlockId::new(
            first_id.thread_id,
            OutputBlockKey::new(OutputBlockKind::ExecGroup, first_id.key.item_id.clone()),
        );
        let count = children
            .iter()
            .filter_map(&block)
            .map(crate::history_cell::FullscreenOutputBlock::command_count)
            .sum::<usize>();
        let failed = children
            .iter()
            .filter(|item| {
                item.output.as_ref().is_some_and(|(_, meta)| {
                    matches!(meta.lifecycle, OutputBlockLifecycle::Failed { .. })
                })
            })
            .count();
        let mut meta = first_meta.clone();
        meta.key = id.key.clone();
        meta.can_expand = true;
        meta.available_body_lines = children
            .iter()
            .filter_map(|item| item.output.as_ref())
            .map(|(_, meta)| meta.available_body_lines)
            .sum();
        meta.permanently_omitted_lines = 0;
        meta.lifecycle = if failed > 0 {
            OutputBlockLifecycle::Failed { exit_code: None }
        } else {
            OutputBlockLifecycle::Succeeded
        };
        let expanded = state
            .presentation(&id, &meta)
            .is_some_and(ResolvedBlockPresentation::is_expanded);
        let noun = if count == 1 { "command" } else { "commands" };
        let suffix = if failed > 0 {
            format!(" · {failed} failed blocks")
        } else {
            String::new()
        };
        let summary = sanitize_and_truncate_output_summary(
            &format!("Ran {count} {noun}{suffix}"),
            width.saturating_sub(4),
        );
        let marker = if expanded { "▾ " } else { "▸ " };
        let mut header: Line = vec![
            if failed > 0 {
                "× ".red()
            } else {
                "● ".green()
            },
            marker.dim(),
            summary.bold(),
        ]
        .into();
        if state.is_focused(&id) {
            header = header.reversed();
        }
        result.push(ProjectedItem {
            id: FullscreenItemId::OutputBlock(id.clone()),
            source: ProjectedSource::Prepared {
                lines: vec![header],
                expanded,
            },
            separator: 0,
            content_height: 1,
            is_output_block: true,
            stream_continuation: false,
            output: Some((id, meta)),
            user_prompt: None,
        });
        if !expanded {
            continue;
        }
        for mut child in children {
            let Some(output) = block(&child) else {
                continue;
            };
            let rows = output.body_line_count(width);
            if let ProjectedSource::Output {
                presentation,
                body_limit,
                ..
            } = &mut child.source
            {
                if !presentation.is_expanded() {
                    *body_limit = Some(COMMAND_PREVIEW_ROWS);
                }
                *presentation = ResolvedBlockPresentation::Expanded;
                let shown = body_limit.map_or(rows, |limit| rows.min(limit));
                child.content_height = 1 + shown + usize::from(shown < rows);
            }
            if let Some((_, meta)) = &mut child.output {
                meta.available_body_lines = rows;
                meta.can_expand = rows > COMMAND_PREVIEW_ROWS;
                child.content_height += usize::from(meta.permanently_omitted_lines > 0);
            }
            result.push(child);
        }
    }
    result
}

#[cfg(test)]
#[path = "fullscreen_compact_tests.rs"]
mod tests;

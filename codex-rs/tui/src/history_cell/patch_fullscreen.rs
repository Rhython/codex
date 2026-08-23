//! Lazy ranged body rendering for fullscreen patch output blocks.

use super::PatchBodyRange;
use crate::diff_model::FileChange;
use crate::diff_render::DiffLineType;
use crate::diff_render::DiffRenderStyleContext;
use crate::diff_render::line_number_width;
use crate::diff_render::push_wrapped_diff_line_with_style_context;
use ratatui::style::Stylize;
use unicode_width::UnicodeWidthChar;

pub(super) fn body_line_count(
    changes: &std::collections::HashMap<std::path::PathBuf, FileChange>,
    width: u16,
) -> usize {
    let file_count = changes.len();
    let chrome_lines = 1usize
        .saturating_add(file_count.saturating_sub(1))
        .saturating_add(if file_count > 1 { file_count } else { 0 });
    changes.values().fold(chrome_lines, |count, change| {
        count.saturating_add(change_body_line_count(change, width))
    })
}

pub(super) fn preview_line_count(
    changes: &std::collections::HashMap<std::path::PathBuf, FileChange>,
    width: u16,
    max_lines: usize,
) -> usize {
    if max_lines == 0 {
        return 0;
    }
    let file_count = changes.len();
    let mut rows = changes.iter().collect::<Vec<_>>();
    rows.sort_by_key(|(path, _)| *path);
    let mut count = 1usize;
    for (index, (_, change)) in rows.into_iter().enumerate() {
        count = count.saturating_add(usize::from(index > 0));
        count = count.saturating_add(usize::from(file_count > 1));
        if count >= max_lines {
            return max_lines;
        }
        count = count.saturating_add(change_body_line_count_until(
            change,
            width,
            max_lines.saturating_sub(count),
        ));
        if count >= max_lines {
            return max_lines;
        }
    }
    count
}

pub(super) fn emit_change(
    change: &FileChange,
    width: u16,
    style_context: DiffRenderStyleContext,
    output: &mut PatchBodyRange,
) -> bool {
    match change {
        FileChange::Add { content } | FileChange::Delete { content } => {
            let kind = if matches!(change, FileChange::Add { .. }) {
                DiffLineType::Insert
            } else {
                DiffLineType::Delete
            };
            let number_width = line_number_width(content.lines().count());
            for (index, line) in content.lines().enumerate() {
                if !emit_line(
                    index.saturating_add(1),
                    kind,
                    line,
                    number_width,
                    width,
                    style_context,
                    output,
                ) {
                    return false;
                }
            }
        }
        FileChange::Update { unified_diff, .. } => {
            let Ok(patch) = diffy::Patch::from_str(unified_diff) else {
                return true;
            };
            let max_line_number = patch
                .hunks()
                .iter()
                .flat_map(|hunk| {
                    let mut old_line = hunk.old_range().start();
                    let mut new_line = hunk.new_range().start();
                    hunk.lines().iter().map(move |line| match line {
                        diffy::Line::Insert(_) => {
                            let current = new_line;
                            new_line = new_line.saturating_add(1);
                            current
                        }
                        diffy::Line::Delete(_) => {
                            let current = old_line;
                            old_line = old_line.saturating_add(1);
                            current
                        }
                        diffy::Line::Context(_) => {
                            let current = new_line;
                            old_line = old_line.saturating_add(1);
                            new_line = new_line.saturating_add(1);
                            current
                        }
                    })
                })
                .max()
                .unwrap_or_default();
            let number_width = line_number_width(max_line_number);
            for (hunk_index, hunk) in patch.hunks().iter().enumerate() {
                if hunk_index > 0
                    && !output.push_with(|| {
                        vec![
                            "    ".into(),
                            format!("{:width$} ", "", width = number_width.max(1)).into(),
                            "⋮".dim(),
                        ]
                        .into()
                    })
                {
                    return false;
                }
                let mut old_line = hunk.old_range().start();
                let mut new_line = hunk.new_range().start();
                for line in hunk.lines() {
                    let (line_number, kind, text) = match line {
                        diffy::Line::Insert(text) => {
                            let current = new_line;
                            new_line = new_line.saturating_add(1);
                            (current, DiffLineType::Insert, *text)
                        }
                        diffy::Line::Delete(text) => {
                            let current = old_line;
                            old_line = old_line.saturating_add(1);
                            (current, DiffLineType::Delete, *text)
                        }
                        diffy::Line::Context(text) => {
                            let current = new_line;
                            old_line = old_line.saturating_add(1);
                            new_line = new_line.saturating_add(1);
                            (current, DiffLineType::Context, *text)
                        }
                    };
                    if !emit_line(
                        line_number,
                        kind,
                        text.trim_end_matches('\n'),
                        number_width,
                        width,
                        style_context,
                        output,
                    ) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn emit_line(
    line_number: usize,
    kind: DiffLineType,
    text: &str,
    number_width: usize,
    width: u16,
    style_context: DiffRenderStyleContext,
    output: &mut PatchBodyRange,
) -> bool {
    let render_width = usize::from(width).saturating_sub(4).max(1);
    let wrapped_rows = wrapped_diff_row_count(text, render_width, number_width);
    if let Some(keep_going) = output.skip_if_before_requested(wrapped_rows) {
        return keep_going;
    }
    for mut line in push_wrapped_diff_line_with_style_context(
        line_number,
        kind,
        text,
        render_width,
        number_width,
        style_context,
    ) {
        line.spans.insert(0, "    ".into());
        if !output.push_with(|| line) {
            return false;
        }
    }
    true
}

fn change_body_line_count(change: &FileChange, width: u16) -> usize {
    match change {
        FileChange::Add { content } | FileChange::Delete { content } => {
            let number_width = line_number_width(content.lines().count());
            let render_width = usize::from(width).saturating_sub(4).max(1);
            content
                .lines()
                .map(|line| wrapped_diff_row_count(line, render_width, number_width))
                .sum()
        }
        FileChange::Update { unified_diff, .. } => {
            let Ok(patch) = diffy::Patch::from_str(unified_diff) else {
                return 0;
            };
            let number_width = update_line_number_width(&patch);
            let render_width = usize::from(width).saturating_sub(4).max(1);
            patch
                .hunks()
                .iter()
                .map(|hunk| {
                    hunk.lines()
                        .iter()
                        .map(|line| match line {
                            diffy::Line::Insert(text)
                            | diffy::Line::Delete(text)
                            | diffy::Line::Context(text) => wrapped_diff_row_count(
                                text.trim_end_matches('\n'),
                                render_width,
                                number_width,
                            ),
                        })
                        .sum::<usize>()
                })
                .sum::<usize>()
                .saturating_add(patch.hunks().len().saturating_sub(1))
        }
    }
}

fn change_body_line_count_until(change: &FileChange, width: u16, limit: usize) -> usize {
    if limit == 0 {
        return 0;
    }
    match change {
        FileChange::Add { content } | FileChange::Delete { content } => {
            let number_width = line_number_width(content.lines().count());
            let render_width = usize::from(width).saturating_sub(4).max(1);
            let mut count = 0usize;
            for line in content.lines() {
                count =
                    count.saturating_add(wrapped_diff_row_count(line, render_width, number_width));
                if count >= limit {
                    return limit;
                }
            }
            count
        }
        FileChange::Update { unified_diff, .. } => {
            let Ok(patch) = diffy::Patch::from_str(unified_diff) else {
                return 0;
            };
            let number_width = update_line_number_width(&patch);
            let render_width = usize::from(width).saturating_sub(4).max(1);
            let mut count = 0usize;
            for (hunk_index, hunk) in patch.hunks().iter().enumerate() {
                count = count.saturating_add(usize::from(hunk_index > 0));
                for line in hunk.lines() {
                    let text = match line {
                        diffy::Line::Insert(text)
                        | diffy::Line::Delete(text)
                        | diffy::Line::Context(text) => text.trim_end_matches('\n'),
                    };
                    count = count.saturating_add(wrapped_diff_row_count(
                        text,
                        render_width,
                        number_width,
                    ));
                    if count >= limit {
                        return limit;
                    }
                }
            }
            count
        }
    }
}

fn update_line_number_width(patch: &diffy::Patch<'_, str>) -> usize {
    let max_line_number = patch
        .hunks()
        .iter()
        .flat_map(|hunk| {
            let mut old_line = hunk.old_range().start();
            let mut new_line = hunk.new_range().start();
            hunk.lines().iter().map(move |line| match line {
                diffy::Line::Insert(_) => {
                    let current = new_line;
                    new_line = new_line.saturating_add(1);
                    current
                }
                diffy::Line::Delete(_) => {
                    let current = old_line;
                    old_line = old_line.saturating_add(1);
                    current
                }
                diffy::Line::Context(_) => {
                    let current = new_line;
                    old_line = old_line.saturating_add(1);
                    new_line = new_line.saturating_add(1);
                    current
                }
            })
        })
        .max()
        .unwrap_or_default();
    line_number_width(max_line_number)
}

fn wrapped_diff_row_count(text: &str, width: usize, number_width: usize) -> usize {
    let available = width
        .saturating_sub(number_width.max(1).saturating_add(2))
        .max(1);
    let mut rows = 0usize;
    let mut column = 0usize;
    for character in text.chars() {
        let character_width = character
            .width()
            .unwrap_or(if character == '\t' { 4 } else { 0 });
        if column > 0 && column.saturating_add(character_width) > available {
            rows = rows.saturating_add(1);
            column = 0;
        }
        column = column.saturating_add(character_width);
        if column >= available {
            rows = rows.saturating_add(1);
            column = 0;
        }
    }
    rows.saturating_add(usize::from(column > 0 || rows == 0))
}

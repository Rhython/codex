//! Patch summaries and image-tool transcript helpers.

use super::*;
use crate::diff_render::create_diff_preview;
use crate::diff_render::current_diff_render_style_context;
use codex_utils_path_uri::LegacyAppPathString;

#[path = "patch_fullscreen.rs"]
mod patch_fullscreen;

#[derive(Debug)]
pub(crate) struct PatchHistoryCell {
    call_id: Option<String>,
    changes: HashMap<PathBuf, FileChange>,
    cwd: PathBuf,
    fullscreen_body_line_count: usize,
    fullscreen_added_lines: usize,
    fullscreen_removed_lines: usize,
    fullscreen_lifecycle: OutputBlockLifecycle,
    inline_projection: PatchInlineProjection,
}

#[derive(Debug)]
enum PatchInlineProjection {
    Summary,
    Static(Vec<Line<'static>>),
    Hidden,
}

impl HistoryCell for PatchHistoryCell {
    fn display_lines(&self, width: u16) -> Vec<Line<'static>> {
        match &self.inline_projection {
            PatchInlineProjection::Summary => {
                create_diff_preview(&self.changes, &self.cwd, width as usize)
            }
            PatchInlineProjection::Static(lines) => lines.clone(),
            PatchInlineProjection::Hidden => Vec::new(),
        }
    }

    fn transcript_lines(&self, width: u16) -> Vec<Line<'static>> {
        create_diff_summary(&self.changes, &self.cwd, width as usize)
    }

    fn raw_lines(&self) -> Vec<Line<'static>> {
        match &self.inline_projection {
            PatchInlineProjection::Summary => plain_lines(create_diff_summary(
                &self.changes,
                &self.cwd,
                RAW_DIFF_SUMMARY_WIDTH,
            )),
            PatchInlineProjection::Static(lines) => plain_lines(lines.clone()),
            PatchInlineProjection::Hidden => Vec::new(),
        }
    }

    fn fullscreen_output_block(&self) -> Option<&dyn FullscreenOutputBlock> {
        self.call_id
            .as_ref()
            .map(|_| self as &dyn FullscreenOutputBlock)
    }
}

impl FullscreenOutputBlock for PatchHistoryCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        let mut meta = FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(
                OutputBlockKind::Patch,
                self.call_id.clone().unwrap_or_default(),
            ),
            self.fullscreen_lifecycle,
            self.fullscreen_body_line_count,
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        );
        meta.can_expand = self.fullscreen_body_line_count > 0;
        meta
    }

    fn header(&self, width: u16, disclosure: OutputBlockDisclosure) -> Line<'static> {
        let (status, action) = match self.fullscreen_lifecycle {
            OutputBlockLifecycle::Running => ("◉".cyan(), "Applying changes to"),
            OutputBlockLifecycle::Succeeded => ("●".green(), "Updated"),
            OutputBlockLifecycle::Failed { .. } => ("×".red(), "Failed to update"),
            OutputBlockLifecycle::Cancelled => ("■".cyan(), "Cancelled update of"),
            OutputBlockLifecycle::Stopped => ("■".cyan(), "Stopped update of"),
        };
        let summary = sanitize_and_truncate_output_summary(
            &format!("{action} {} files", self.changes.len()),
            width.saturating_sub(/*rhs*/ 4),
        );
        vec![
            status,
            " ".into(),
            disclosure.marker().dim(),
            summary.bold(),
        ]
        .into()
    }

    fn preview(&self, width: u16, max_lines: usize) -> Vec<Line<'static>> {
        self.body(width, 0..max_lines)
    }

    fn preview_line_count(&self, width: u16, max_lines: usize) -> usize {
        patch_fullscreen::preview_line_count(&self.changes, width, max_lines)
    }

    fn body_line_count(&self, width: u16) -> usize {
        patch_fullscreen::body_line_count(&self.changes, width)
    }

    fn body(&self, width: u16, range: std::ops::Range<usize>) -> Vec<Line<'static>> {
        fullscreen_patch_body_range(
            &self.changes,
            &self.cwd,
            self.fullscreen_added_lines,
            self.fullscreen_removed_lines,
            width,
            range,
        )
    }
}

struct PatchBodyRange {
    requested: std::ops::Range<usize>,
    next_line: usize,
    lines: Vec<Line<'static>>,
}

impl PatchBodyRange {
    fn new(requested: std::ops::Range<usize>) -> Self {
        Self {
            lines: Vec::with_capacity(requested.end.saturating_sub(requested.start).min(1024)),
            requested,
            next_line: 0,
        }
    }

    fn push_with(&mut self, line: impl FnOnce() -> Line<'static>) -> bool {
        if self.next_line >= self.requested.end {
            return false;
        }
        if self.next_line >= self.requested.start {
            self.lines.push(line());
        }
        self.next_line = self.next_line.saturating_add(1);
        self.next_line < self.requested.end
    }

    fn skip_if_before_requested(&mut self, rows: usize) -> Option<bool> {
        if self.next_line >= self.requested.end {
            return Some(false);
        }
        let end = self.next_line.saturating_add(rows);
        if end <= self.requested.start {
            self.next_line = end;
            return Some(self.next_line < self.requested.end);
        }
        None
    }
}

fn fullscreen_patch_body_range(
    changes: &HashMap<PathBuf, FileChange>,
    cwd: &Path,
    total_added: usize,
    total_removed: usize,
    width: u16,
    range: std::ops::Range<usize>,
) -> Vec<Line<'static>> {
    if range.start >= range.end {
        return Vec::new();
    }
    let mut rows = changes.iter().collect::<Vec<_>>();
    rows.sort_by_key(|(left, _)| *left);
    let file_count = rows.len();
    let mut output = PatchBodyRange::new(range);
    if !output.push_with(|| {
        let mut header = vec!["• ".dim()];
        if let [(path, change)] = rows.as_slice() {
            let verb = match change {
                FileChange::Add { .. } => "Added",
                FileChange::Delete { .. } => "Deleted",
                FileChange::Update { .. } => "Edited",
            };
            header.push(verb.bold());
            header.push(" ".into());
            header.extend(fullscreen_patch_path_spans(path, change, cwd));
            header.push(" ".into());
            header.extend(patch_line_count_spans(total_added, total_removed));
        } else {
            let noun = if file_count == 1 { "file" } else { "files" };
            header.push("Edited".bold());
            header.push(format!(" {file_count} {noun} ").into());
            header.extend(patch_line_count_spans(total_added, total_removed));
        }
        header.into()
    }) {
        return output.lines;
    }

    let mut style_context = None;
    for (index, (path, change)) in rows.into_iter().enumerate() {
        if index > 0 && !output.push_with(|| "".into()) {
            break;
        }
        if file_count > 1
            && !output.push_with(|| {
                let (added, removed) = patch_line_counts(change);
                let mut file_header = vec!["  └ ".dim()];
                file_header.extend(fullscreen_patch_path_spans(path, change, cwd));
                file_header.push(" ".into());
                file_header.extend(patch_line_count_spans(added, removed));
                file_header.into()
            })
        {
            break;
        }
        let style_context = *style_context.get_or_insert_with(current_diff_render_style_context);
        if !patch_fullscreen::emit_change(change, width, style_context, &mut output) {
            break;
        }
    }
    output.lines
}

fn fullscreen_patch_path_spans(path: &Path, change: &FileChange, cwd: &Path) -> Vec<Span<'static>> {
    let mut spans = vec![display_path_for(path, cwd).into()];
    if let FileChange::Update {
        move_path: Some(move_path),
        ..
    } = change
    {
        spans.push(format!(" → {}", display_path_for(move_path, cwd)).into());
    }
    spans
}

fn patch_line_counts(change: &FileChange) -> (usize, usize) {
    let (_, added, removed) = fullscreen_patch_change_counts(change);
    (added, removed)
}

fn fullscreen_patch_change_counts(change: &FileChange) -> (usize, usize, usize) {
    match change {
        FileChange::Add { content } => {
            let lines = content.lines().count();
            (lines, lines, 0)
        }
        FileChange::Delete { content } => {
            let lines = content.lines().count();
            (lines, 0, lines)
        }
        FileChange::Update { unified_diff, .. } => {
            let Ok(patch) = diffy::Patch::from_str(unified_diff) else {
                return (0, 0, 0);
            };
            let mut body_lines = patch.hunks().len().saturating_sub(1);
            let mut added = 0usize;
            let mut removed = 0usize;
            for line in patch.hunks().iter().flat_map(diffy::Hunk::lines) {
                body_lines = body_lines.saturating_add(1);
                match line {
                    diffy::Line::Insert(_) => added = added.saturating_add(1),
                    diffy::Line::Delete(_) => removed = removed.saturating_add(1),
                    diffy::Line::Context(_) => {}
                }
            }
            (body_lines, added, removed)
        }
    }
}

fn patch_line_count_spans(added: usize, removed: usize) -> Vec<Span<'static>> {
    vec![
        "(".into(),
        format!("+{added}").green(),
        " ".into(),
        format!("-{removed}").red(),
        ")".into(),
    ]
}

/// Create a new `PendingPatch` cell that lists the file‑level summary of
/// a proposed patch. The summary lines should already be formatted (e.g.
/// "A path/to/file.rs").
pub(crate) fn new_patch_event(
    changes: HashMap<PathBuf, FileChange>,
    cwd: &Path,
) -> PatchHistoryCell {
    new_patch_history_cell(
        /*call_id*/ None,
        changes,
        cwd,
        OutputBlockLifecycle::Succeeded,
        PatchInlineProjection::Summary,
    )
}

pub(crate) fn new_patch_event_with_id(
    call_id: String,
    changes: HashMap<PathBuf, FileChange>,
    cwd: &Path,
) -> PatchHistoryCell {
    new_patch_history_cell(
        Some(call_id),
        changes,
        cwd,
        OutputBlockLifecycle::Running,
        PatchInlineProjection::Summary,
    )
}

pub(crate) fn new_patch_completion_event(
    call_id: String,
    changes: HashMap<PathBuf, FileChange>,
    cwd: &Path,
    lifecycle: OutputBlockLifecycle,
) -> PatchHistoryCell {
    let inline_projection = if matches!(lifecycle, OutputBlockLifecycle::Failed { .. }) {
        PatchInlineProjection::Static(new_patch_apply_failure(String::new()).lines)
    } else {
        PatchInlineProjection::Hidden
    };
    new_patch_history_cell(Some(call_id), changes, cwd, lifecycle, inline_projection)
}

fn new_patch_history_cell(
    call_id: Option<String>,
    changes: HashMap<PathBuf, FileChange>,
    cwd: &Path,
    fullscreen_lifecycle: OutputBlockLifecycle,
    inline_projection: PatchInlineProjection,
) -> PatchHistoryCell {
    let (fullscreen_body_line_count, fullscreen_added_lines, fullscreen_removed_lines) =
        if call_id.is_some() {
            let file_count = changes.len();
            let chrome_lines = 1usize
                .saturating_add(file_count.saturating_sub(1))
                .saturating_add(if file_count > 1 { file_count } else { 0 });
            changes.values().fold(
                (chrome_lines, 0usize, 0usize),
                |(body_lines, added, removed), change| {
                    let (change_body_lines, change_added, change_removed) =
                        fullscreen_patch_change_counts(change);
                    (
                        body_lines.saturating_add(change_body_lines),
                        added.saturating_add(change_added),
                        removed.saturating_add(change_removed),
                    )
                },
            )
        } else {
            (0, 0, 0)
        };
    PatchHistoryCell {
        call_id,
        changes,
        cwd: cwd.to_path_buf(),
        fullscreen_body_line_count,
        fullscreen_added_lines,
        fullscreen_removed_lines,
        fullscreen_lifecycle,
        inline_projection,
    }
}

pub(crate) fn new_patch_apply_failure(stderr: String) -> PlainHistoryCell {
    let mut lines: Vec<Line<'static>> = Vec::new();

    // Failure title
    lines.push(Line::from("✘ Failed to apply patch".magenta().bold()));

    if !stderr.trim().is_empty() {
        let output = output_lines(
            Some(&CommandOutput::new(/*exit_code*/ 1, stderr)),
            OutputLinesParams {
                line_limit: TOOL_CALL_MAX_LINES,
                only_err: true,
                include_angle_pipe: true,
                include_prefix: true,
            },
        );
        lines.extend(output.lines);
    }

    PlainHistoryCell { lines }
}

pub(crate) fn new_view_image_tool_call(path: LegacyAppPathString, cwd: &Path) -> PlainHistoryCell {
    let display_path = path
        .to_inferred_path_uri()
        .and_then(|path| path.to_abs_path().ok())
        .map(|path| display_path_for(path.as_path(), cwd))
        .unwrap_or_else(|| path.into_string());

    let lines: Vec<Line<'static>> = vec![
        vec!["• ".dim(), "Viewed Image".bold()].into(),
        vec!["  └ ".dim(), display_path.dim()].into(),
    ];

    PlainHistoryCell { lines }
}

pub(crate) fn new_image_generation_call(
    call_id: String,
    status: &str,
    revised_prompt: Option<String>,
    saved_path: Option<AbsolutePathBuf>,
) -> StructuredOutputHistoryCell {
    let detail = revised_prompt.unwrap_or_else(|| call_id.clone());
    let failed = status == "failed";
    let heading = if failed {
        vec!["✗ ".red().bold(), "Image generation failed".bold()].into()
    } else {
        vec!["• ".dim(), "Generated Image:".bold()].into()
    };
    let mut lines: Vec<Line<'static>> = vec![heading, vec!["  └ ".dim(), detail.dim()].into()];
    if let Some(saved_path) = saved_path {
        let saved_path = Url::from_file_path(saved_path.as_path())
            .map(|url| url.to_string())
            .unwrap_or_else(|_| saved_path.display().to_string());
        lines.push(vec!["  └ ".dim(), "Saved to: ".dim(), saved_path.into()].into());
    }

    let fullscreen_body = lines.iter().skip(1).cloned().collect::<Vec<_>>();
    StructuredOutputHistoryCell::new(
        lines.clone(),
        lines,
        if failed {
            "Image generation failed"
        } else {
            "Generated image"
        },
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Tool, call_id),
            if failed {
                OutputBlockLifecycle::Failed { exit_code: None }
            } else {
                OutputBlockLifecycle::Succeeded
            },
            fullscreen_body.len(),
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        ),
    )
    .with_fullscreen_body_lines(fullscreen_body)
}

#[cfg(test)]
#[path = "patches_fullscreen_tests.rs"]
mod tests;

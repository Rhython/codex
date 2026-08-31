//! Patch summaries and image-tool transcript helpers.

use super::*;
use crate::diff_render::create_diff_preview;
use codex_utils_path_uri::LegacyAppPathString;

#[derive(Debug)]
pub(crate) struct PatchHistoryCell {
    changes: HashMap<PathBuf, FileChange>,
    cwd: PathBuf,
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

    fn fullscreen_lines_for_mode(&self, width: u16, mode: HistoryRenderMode) -> Vec<Line<'static>> {
        match (&self.inline_projection, mode) {
            (PatchInlineProjection::Summary, HistoryRenderMode::Rich) => {
                self.transcript_lines(width)
            }
            _ => self.display_lines_for_mode(width, mode),
        }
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
}

/// Create a new `PendingPatch` cell that lists the file‑level summary of
/// a proposed patch. The summary lines should already be formatted (e.g.
/// "A path/to/file.rs").
pub(crate) fn new_patch_event(
    changes: HashMap<PathBuf, FileChange>,
    cwd: &Path,
) -> PatchHistoryCell {
    new_patch_history_cell(changes, cwd, PatchInlineProjection::Summary)
}

pub(crate) fn new_patch_completion_event(
    changes: HashMap<PathBuf, FileChange>,
    cwd: &Path,
    lifecycle: OutputBlockLifecycle,
) -> PatchHistoryCell {
    let inline_projection = if matches!(lifecycle, OutputBlockLifecycle::Failed { .. }) {
        PatchInlineProjection::Static(new_patch_apply_failure(String::new()).lines)
    } else {
        PatchInlineProjection::Hidden
    };
    new_patch_history_cell(changes, cwd, inline_projection)
}

fn new_patch_history_cell(
    changes: HashMap<PathBuf, FileChange>,
    cwd: &Path,
    inline_projection: PatchInlineProjection,
) -> PatchHistoryCell {
    PatchHistoryCell {
        changes,
        cwd: cwd.to_path_buf(),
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
#[path = "patches_tests.rs"]
mod tests;

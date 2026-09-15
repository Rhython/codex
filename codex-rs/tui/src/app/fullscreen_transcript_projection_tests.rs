use super::*;
use crate::app::fullscreen_output_blocks::BlockFocusDirection;
use crate::app::fullscreen_output_blocks::GlobalFoldMode;
use crate::diff_model::FileChange;
use crate::history_cell::FinalMessageSeparator;
use crate::history_cell::FullscreenOutputBlockMeta;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::OutputBlockKind;
use crate::history_cell::OutputBlockLifecycle;
use crate::history_cell::PlainHistoryCell;
use crate::history_cell::StructuredOutputHistoryCell;
use crate::history_cell::UserHistoryCell;
use crate::history_cell::new_patch_completion_event;
use crate::history_cell::new_patch_event;
use pretty_assertions::assert_eq;
use ratatui::style::Modifier;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug)]
struct PanicBodyCell;

#[derive(Debug)]
struct PanicPreviewCell(OutputBlockLifecycle);

impl HistoryCell for PanicBodyCell {
    fn display_lines(&self, _width: u16) -> Vec<Line<'static>> {
        vec![Line::from("inline")]
    }

    fn raw_lines(&self) -> Vec<Line<'static>> {
        vec![Line::from("inline")]
    }

    fn fullscreen_output_block(&self) -> Option<&dyn crate::history_cell::FullscreenOutputBlock> {
        Some(self)
    }
}

impl crate::history_cell::FullscreenOutputBlock for PanicBodyCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Tool, "panic-body"),
            OutputBlockLifecycle::Succeeded,
            /*available_body_lines*/ 100_000,
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        )
    }

    fn body_line_count(&self, _width: u16) -> usize {
        panic!("collapsed success must not measure its expanded body")
    }

    fn header(
        &self,
        _width: u16,
        _disclosure: crate::history_cell::OutputBlockDisclosure,
    ) -> Line<'static> {
        Line::from("summary")
    }

    fn preview(&self, _width: u16, _max_lines: usize) -> Vec<Line<'static>> {
        panic!("collapsed success must not request a preview")
    }

    fn body(&self, _width: u16, _range: std::ops::Range<usize>) -> Vec<Line<'static>> {
        panic!("collapsed success must not materialize its body")
    }
}

impl HistoryCell for PanicPreviewCell {
    fn display_lines(&self, _width: u16) -> Vec<Line<'static>> {
        vec![Line::from("inline")]
    }

    fn raw_lines(&self) -> Vec<Line<'static>> {
        vec![Line::from("inline")]
    }

    fn fullscreen_output_block(&self) -> Option<&dyn crate::history_cell::FullscreenOutputBlock> {
        Some(self)
    }
}

impl crate::history_cell::FullscreenOutputBlock for PanicPreviewCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Tool, "panic-preview"),
            self.0,
            /*available_body_lines*/ 100_000,
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        )
    }

    fn header(
        &self,
        _width: u16,
        _disclosure: crate::history_cell::OutputBlockDisclosure,
    ) -> Line<'static> {
        Line::from("running summary")
    }

    fn preview(&self, _width: u16, _max_lines: usize) -> Vec<Line<'static>> {
        panic!("offscreen running output must not materialize its preview")
    }

    fn body(&self, _width: u16, _range: std::ops::Range<usize>) -> Vec<Line<'static>> {
        panic!("running preview must not materialize its expanded body")
    }
}

fn output_cell(item_id: &str, summary: &str, detail: &str) -> Arc<dyn HistoryCell> {
    Arc::new(StructuredOutputHistoryCell::new(
        vec![Line::from(summary)],
        vec![Line::from(detail)],
        summary,
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Tool, item_id),
            OutputBlockLifecycle::Succeeded,
            /*available_body_lines*/ 1,
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        ),
    ))
}

#[test]
fn adjacent_output_blocks_use_dense_spacing() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells = vec![
        output_cell("one", "Ran one", "detail one"),
        output_cell("two", "Ran two", "detail two"),
    ];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| cell.display_lines(/*width*/ 80).len(),
    );

    let lines = projected.visible_lines(/*scroll_top*/ 0, projected.total_rows);
    assert_eq!(lines.len(), 4);
    assert!(lines.iter().all(|line| line != &Line::from("")));
    assert_eq!(projected.output_blocks.len(), 2);
}

#[test]
fn later_lifecycle_fragment_replaces_prior_fullscreen_block() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells = vec![
        output_cell("wait-1", "Waiting for agents", "waiting"),
        output_cell("wait-1", "Waited for agents", "finished"),
    ];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| cell.display_lines(/*width*/ 80).len(),
    );

    let lines = projected.visible_lines(/*scroll_top*/ 0, projected.total_rows);
    let text = lines[0]
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert!(text.contains("Waited for agents"));
    assert!(!text.contains("Waiting for agents"));
    assert_eq!(projected.output_blocks.len(), 1);
}

#[test]
fn short_file_changes_keep_the_complete_diff_preview() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let changes = HashMap::from([(
        PathBuf::from("src/lib.rs"),
        FileChange::Add {
            content: (0..16)
                .map(|index| format!("pub fn added_{index}() {{}}\n"))
                .collect(),
        },
    )]);
    let started = new_patch_event(changes.clone(), Path::new("."));
    let completed =
        new_patch_completion_event(changes, Path::new("."), OutputBlockLifecycle::Succeeded);
    assert!(!started.display_lines(/*width*/ 80).is_empty());
    assert!(started.fullscreen_output_block().is_none());
    assert!(completed.display_lines(/*width*/ 80).is_empty());
    assert!(completed.fullscreen_output_block().is_none());
    let cells: Vec<Arc<dyn HistoryCell>> = vec![Arc::new(started), Arc::new(completed)];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| {
            cell.fullscreen_lines_for_mode(/*width*/ 80, HistoryRenderMode::Rich)
                .len()
        },
    );

    assert_eq!(projected.output_blocks.len(), 1);
    assert!(!projected.output_blocks[0].meta.can_expand);
    let lines = projected
        .visible_lines(/*scroll_top*/ 0, projected.total_rows)
        .into_iter()
        .map(|line| {
            line.spans
                .into_iter()
                .map(|span| span.content.into_owned())
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    let text = lines.join("\n");
    insta::assert_snapshot!("fullscreen_file_change_ordinary_history", text);
    assert!(text.contains("src/lib.rs"));
    assert!(text.contains("pub fn added_15() {}"));
    assert!(!text.contains("Diff preview limited"));
}

#[test]
fn conversation_content_keeps_separator_from_output_blocks() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells: Vec<Arc<dyn HistoryCell>> = vec![
        output_cell("one", "Ran one", "detail one"),
        Arc::new(PlainHistoryCell::new(vec![Line::from("answer")])),
    ];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| cell.display_lines(/*width*/ 80).len(),
    );

    let lines = projected.visible_lines(/*scroll_top*/ 0, projected.total_rows);
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[2], Line::from(""));
}

#[test]
fn collapsed_large_output_never_materializes_body() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells: Vec<Arc<dyn HistoryCell>> = vec![Arc::new(PanicBodyCell)];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| cell.display_lines(/*width*/ 80).len(),
    );

    assert_eq!(
        projected.visible_lines(/*scroll_top*/ 0, /*viewport_height*/ 24),
        vec![Line::from("summary")]
    );
}

#[test]
fn offscreen_running_output_only_materializes_preview_when_visible() {
    for lifecycle in [
        OutputBlockLifecycle::Running,
        OutputBlockLifecycle::Failed { exit_code: None },
    ] {
        let thread_id = ThreadId::new();
        let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
        let leading_lines = (0..40)
            .map(|index| Line::from(format!("leading {index}")))
            .collect();
        let cells: Vec<Arc<dyn HistoryCell>> = vec![
            Arc::new(PlainHistoryCell::new(leading_lines)),
            Arc::new(PanicPreviewCell(lifecycle)),
        ];

        let projected = project_fullscreen_transcript(
            &cells,
            &[],
            /*active_cell*/ None,
            /*active_entry_id*/ None,
            Some(thread_id),
            /*width*/ 80,
            HistoryRenderMode::Rich,
            &mut state,
            |cell, _, _| cell.display_lines(/*width*/ 80).len(),
        );

        assert_eq!(
            projected.visible_lines(/*scroll_top*/ 0, /*viewport_height*/ 2),
            vec![Line::from("leading 0"), Line::from("leading 1")]
        );
        let visible_preview = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            projected.visible_lines(
                projected.total_rows.saturating_sub(3),
                /*viewport_height*/ 3,
            )
        }));
        assert!(visible_preview.is_err());
    }
}

#[test]
fn raw_mode_bypasses_fullscreen_folding() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Collapsed);
    let cells = vec![output_cell("one", "Ran one", "full raw detail")];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Raw,
        &mut state,
        |cell, _, _| {
            cell.display_lines_for_mode(/*width*/ 80, HistoryRenderMode::Raw)
                .len()
        },
    );

    assert_eq!(
        projected.visible_lines(/*scroll_top*/ 0, /*viewport_height*/ 24),
        vec![Line::from("full raw detail")]
    );
    assert!(projected.output_blocks.is_empty());
}

#[test]
fn focused_output_header_has_visible_keyboard_focus() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells = vec![output_cell("one", "Ran one", "detail one")];
    let keys = vec![OutputBlockKey::new(OutputBlockKind::Tool, "one")];
    state.move_focus(thread_id, &keys, BlockFocusDirection::Next);

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| cell.display_lines(/*width*/ 80).len(),
    );
    let lines = projected.visible_lines(/*scroll_top*/ 0, projected.total_rows);

    assert!(lines[0].style.add_modifier.contains(Modifier::REVERSED));
}

#[test]
fn rich_projection_hides_plain_dividers_and_keeps_labeled_dividers() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells: Vec<Arc<dyn HistoryCell>> = vec![
        Arc::new(PlainHistoryCell::new(vec![Line::from("before")])),
        Arc::new(FinalMessageSeparator::new(
            /*elapsed_seconds*/ None, /*runtime_metrics*/ None,
        )),
        Arc::new(PlainHistoryCell::new(vec![Line::from("after")])),
        Arc::new(FinalMessageSeparator::new(
            Some(61),
            /*runtime_metrics*/ None,
        )),
    ];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| cell.display_lines(/*width*/ 80).len(),
    );
    let text = projected
        .visible_lines(/*scroll_top*/ 0, projected.total_rows)
        .into_iter()
        .flat_map(|line| line.spans)
        .map(|span| span.content.into_owned())
        .collect::<String>();

    assert!(!text.contains(&"─".repeat(80)));
    assert!(text.contains("Worked for 1m 1s"));
}

#[test]
fn projection_caches_bounded_user_prompt_descriptors() {
    let thread_id = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells: Vec<Arc<dyn HistoryCell>> = vec![
        Arc::new(UserHistoryCell {
            spoken: false,
            message: "  inspect\n\tthis renderer  ".to_string(),
            text_elements: Vec::new(),
            local_image_paths: Vec::new(),
            remote_image_urls: Vec::new(),
        }),
        Arc::new(PlainHistoryCell::new(vec![Line::from("work"); 20])),
    ];

    let projected = project_fullscreen_transcript(
        &cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread_id),
        /*width*/ 80,
        HistoryRenderMode::Rich,
        &mut state,
        |cell, _, _| cell.display_lines(/*width*/ 80).len(),
    );
    let prompt = projected
        .user_prompts
        .first()
        .expect("user prompt descriptor");

    assert_eq!(prompt.label, "inspect this renderer");
    assert_eq!(projected.sticky_prompt(prompt.end_row), Some(prompt));
    assert_eq!(
        projected.sticky_prompt(prompt.end_row.saturating_sub(1)),
        None
    );
}

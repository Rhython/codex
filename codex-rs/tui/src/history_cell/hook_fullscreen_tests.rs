use super::*;
use crate::history_cell::HistoryCell;
use crate::history_cell::new_active_hook_cell;
use crate::history_cell::new_completed_hook_cell;
use crate::test_support::PathBufExt;
use crate::test_support::test_path_buf;
use codex_app_server_protocol::HookExecutionMode;
use codex_app_server_protocol::HookHandlerType;
use codex_app_server_protocol::HookRunSummary;
use codex_app_server_protocol::HookScope;
use codex_app_server_protocol::HookSource;
use pretty_assertions::assert_eq;
use std::time::Instant;

#[test]
fn narrow_width_metadata_and_ranges_match_wrapped_hook_body() {
    let context = format!("{}tail-marker", "context words ".repeat(32));
    let cell = completed_hook(
        HookRunStatus::Completed,
        vec![HookOutputEntry {
            kind: HookOutputEntryKind::Context,
            text: context.clone(),
        }],
    );
    let logical_meta = cell.meta();
    let narrow_body_line_count = cell.body_line_count(/*width*/ 24);
    let full = cell.body(/*width*/ 24, 0..usize::MAX);

    assert_eq!(logical_meta.available_body_lines, 2);
    assert!(narrow_body_line_count > logical_meta.available_body_lines);
    assert!(logical_meta.can_expand);
    assert_eq!(narrow_body_line_count, full.len());
    assert!(full.iter().all(|line| line.width() <= 24));
    let compact_body = full
        .iter()
        .map(line_text)
        .collect::<String>()
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>();
    assert!(compact_body.contains("tail-marker"));

    let split = narrow_body_line_count / 2;
    assert_eq!(
        [
            cell.body(/*width*/ 24, 0..split),
            cell.body(/*width*/ 24, split..narrow_body_line_count),
        ]
        .concat(),
        full
    );
    assert_eq!(
        cell.transcript_lines(/*width*/ 24).len(),
        logical_meta.available_body_lines
    );
    assert!(
        cell.transcript_lines(/*width*/ 24)
            .iter()
            .any(|line| line_text(line).contains(&context))
    );
}

#[test]
fn one_long_running_row_remains_disclosable_without_width_scan_in_meta() {
    let mut run = hook_run(HookRunStatus::Running, Vec::new());
    run.status_message = Some(format!("{}tail-marker", "checking policy ".repeat(20)));
    run.completed_at = None;
    run.duration_ms = None;
    let mut cell = new_active_hook_cell(run, /*animations_enabled*/ false);
    cell.reveal_running_runs_now_for_test();
    cell.advance_time(Instant::now());

    let meta = cell.meta();

    assert_eq!(meta.available_body_lines, 1);
    assert!(meta.can_expand);
    assert!(cell.body_line_count(/*width*/ 20) > 1);
    let preview = cell.preview(/*width*/ 20, /*max_lines*/ 2);
    assert_eq!(
        cell.preview_line_count(/*width*/ 20, /*max_lines*/ 2),
        preview.len()
    );
    assert_eq!(preview.len(), 2);
}

#[test]
fn failed_hook_preview_is_bounded_to_the_wrapped_tail() {
    let error = (0..20)
        .map(|index| format!("diagnostic line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    let cell = completed_hook(
        HookRunStatus::Failed,
        vec![HookOutputEntry {
            kind: HookOutputEntryKind::Error,
            text: error,
        }],
    );
    let count = cell.body_line_count(/*width*/ 18);
    let preview = cell.preview(/*width*/ 18, /*max_lines*/ 3);

    assert_eq!(
        cell.preview_line_count(/*width*/ 18, /*max_lines*/ 3),
        preview.len()
    );
    assert_eq!(preview.len(), 3);
    assert_eq!(preview, cell.body(/*width*/ 18, count - 3..count));
}

fn completed_hook(status: HookRunStatus, entries: Vec<HookOutputEntry>) -> HookCell {
    new_completed_hook_cell(hook_run(status, entries), /*animations_enabled*/ false)
}

fn hook_run(status: HookRunStatus, entries: Vec<HookOutputEntry>) -> HookRunSummary {
    HookRunSummary {
        id: "hook-fullscreen".to_string(),
        event_name: HookEventName::PostToolUse,
        handler_type: HookHandlerType::Command,
        execution_mode: HookExecutionMode::Sync,
        scope: HookScope::Turn,
        source_path: test_path_buf("/tmp/hooks.json").abs(),
        source: HookSource::User,
        display_order: 0,
        status,
        status_message: None,
        started_at: 1,
        completed_at: Some(2),
        duration_ms: Some(1),
        entries,
    }
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

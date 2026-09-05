use std::time::Duration;

use codex_app_server_protocol::CommandExecutionSource as ExecCommandSource;
use codex_protocol::parse_command::ParsedCommand;
use pretty_assertions::assert_eq;
use ratatui::prelude::Line;

use super::*;
use crate::exec_cell::CommandOutput;
use crate::history_cell::HistoryCell;

fn completed_cell(call_id: &str, output: &str, exit_code: i32) -> ExecCell {
    ExecCell::new(
        ExecCall {
            call_id: call_id.to_string(),
            command: vec!["bash".into(), "-lc".into(), "printf test".into()],
            parsed: Vec::new(),
            output: Some(CommandOutput::new(exit_code, output.to_string())),
            source: ExecCommandSource::Agent,
            start_time: None,
            duration: Some(Duration::from_millis(25)),
            interaction_input: None,
        },
        /*animations_enabled*/ false,
    )
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn grouped_exec_uses_first_call_as_stable_key() {
    let mut cell = ExecCell::new(
        ExecCall {
            call_id: "first".to_string(),
            command: vec!["pwd".to_string()],
            parsed: vec![ParsedCommand::ListFiles {
                cmd: "pwd".to_string(),
                path: None,
            }],
            output: None,
            source: ExecCommandSource::Agent,
            start_time: None,
            duration: None,
            interaction_input: None,
        },
        /*animations_enabled*/ false,
    );
    assert!(cell.add_call(
        "second".to_string(),
        vec!["pwd".to_string()],
        vec![ParsedCommand::ListFiles {
            cmd: "pwd".to_string(),
            path: None,
        }],
        ExecCommandSource::Agent,
        /*interaction_input*/ None,
    ));

    assert_eq!(
        cell.meta().key,
        OutputBlockKey::new(OutputBlockKind::Exec, "first")
    );
}

#[test]
fn completed_exec_metadata_and_summary_are_structured() {
    let cell = completed_cell("call", "one\ntwo\nthree\n", /*exit_code*/ 1);
    let meta = cell.meta();

    assert_eq!(
        meta,
        FullscreenOutputBlockMeta {
            key: OutputBlockKey::new(OutputBlockKind::Exec, "call"),
            lifecycle: OutputBlockLifecycle::Failed { exit_code: Some(1) },
            can_expand: true,
            available_body_lines: 5,
            permanently_omitted_lines: 0,
            user_initiated: false,
        }
    );
    assert_eq!(
        line_text(&cell.header(/*width*/ 80, OutputBlockDisclosure::Collapsed)),
        "× ▸ Exited 1 · 3 lines · 25ms"
    );
}

#[test]
fn running_exec_uses_whole_seconds_but_completed_exec_keeps_precise_duration() {
    assert_eq!(format_running_duration(Duration::from_millis(1_456)), "1s");

    let mut cell = completed_cell("call", "done", /*exit_code*/ 0);
    cell.calls[0].duration = Some(Duration::from_millis(1_456));
    assert_eq!(
        line_text(&cell.header(/*width*/ 80, OutputBlockDisclosure::Collapsed)),
        "● ▸ Ran 1 command · 1 line · 1.46s"
    );
}

#[test]
fn ranged_body_concatenates_to_the_full_available_projection() {
    let cell = completed_cell("call", "one\ntwo\nthree\nfour", /*exit_code*/ 0);
    let line_count = cell.meta().available_body_lines;
    let full = cell.body(/*width*/ 40, 0..line_count);
    let chunks = [
        cell.body(/*width*/ 40, 0..2),
        cell.body(/*width*/ 40, 2..4),
        cell.body(/*width*/ 40, 4..line_count),
    ]
    .concat();

    assert_eq!(chunks, full);
    assert_eq!(cell.body(/*width*/ 40, line_count..usize::MAX), Vec::new());
}

#[test]
fn failed_preview_is_bounded_to_the_diagnostic_tail() {
    let cell = completed_cell(
        "call",
        "setup\nwarning\nerror: broken\nhelp: fix it",
        /*exit_code*/ 2,
    );
    let preview = cell.preview(/*width*/ 80, /*max_lines*/ 3);

    assert_eq!(preview.len(), 3);
    assert!(line_text(&preview[0]).contains("error: broken"));
    assert!(line_text(&preview[1]).contains("help: fix it"));
    assert!(line_text(&preview[2]).contains("✗ (2)"));
}

#[test]
fn folding_contract_does_not_change_inline_projection() {
    let cell = completed_cell(
        "call",
        &(1..=8).map(|n| format!("line {n}\n")).collect::<String>(),
        0,
    );
    let inline_before = cell.display_lines(/*width*/ 40);
    let _meta = cell.meta();
    let _header = cell.header(/*width*/ 40, OutputBlockDisclosure::Collapsed);
    let _body = cell.body(/*width*/ 40, 0..2);

    assert_eq!(cell.display_lines(/*width*/ 40), inline_before);
    assert!(
        inline_before
            .iter()
            .map(line_text)
            .any(|line| line.contains("ctrl + t to view transcript"))
    );
}

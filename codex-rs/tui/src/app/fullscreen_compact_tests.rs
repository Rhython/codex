use super::*;
use crate::app::fullscreen_output_blocks::GlobalFoldMode;
use crate::app::fullscreen_output_blocks::OutputBlockIntent;
use crate::diff_model::FileChange;
use crate::exec_cell::CommandOutput;
use crate::exec_cell::ExecCall;
use crate::exec_cell::ExecCell;
use crate::history_cell::PlainHistoryCell;
use crate::history_cell::new_patch_event;
use codex_app_server_protocol::CommandExecutionSource;
use pretty_assertions::assert_eq;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

fn command(id: &str, rows: usize) -> Arc<dyn HistoryCell> {
    Arc::new(ExecCell::new(
        ExecCall {
            call_id: id.into(),
            command: vec!["echo test".into()],
            parsed: Vec::new(),
            output: Some(CommandOutput::new(
                /*exit_code*/ 0,
                (1..=rows).map(|row| format!("output {row}\n")).collect(),
            )),
            source: CommandExecutionSource::Agent,
            start_time: None,
            duration: Some(Duration::from_millis(25)),
            interaction_input: None,
        },
        /*animations_enabled*/ false,
    ))
}

fn project<'a>(
    cells: &'a [Arc<dyn HistoryCell>],
    thread: ThreadId,
    state: &mut FullscreenOutputBlocksState,
    width: u16,
) -> FullscreenTranscriptProjection<'a> {
    project_fullscreen_transcript(
        cells,
        &[],
        /*active_cell*/ None,
        /*active_entry_id*/ None,
        Some(thread),
        width,
        HistoryRenderMode::Rich,
        state,
        |cell, _, _| {
            cell.fullscreen_lines_for_mode(width, HistoryRenderMode::Rich)
                .len()
        },
    )
}

fn text(projection: &FullscreenTranscriptProjection<'_>) -> String {
    projection
        .visible_lines(/*scroll_top*/ 0, projection.total_rows)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn adjacent_commands_have_nested_previews_and_independent_expansion() {
    let thread = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells = vec![command("first", /*rows*/ 53), command("second", /*rows*/ 2)];
    let collapsed = project(&cells, thread, &mut state, /*width*/ 60);
    insta::assert_snapshot!("commands_collapsed", text(&collapsed));
    assert_eq!(collapsed.output_blocks.len(), 1);
    let group = &collapsed.output_blocks[0];
    state.toggle(&group.id, &group.meta);
    let preview = project(&cells, thread, &mut state, /*width*/ 60);
    insta::assert_snapshot!("commands_preview", text(&preview));
    let child = &preview.output_blocks[1];
    state.toggle(&child.id, &child.meta);
    let expanded = project(&cells, thread, &mut state, /*width*/ 60);
    insta::assert_snapshot!("commands_child_expanded", text(&expanded));
    assert!(text(&expanded).contains("output 53"));
    // A folded group keeps its children's manual intent through retention and later growth.
    state.toggle(&group.id, &group.meta);
    let folded = project(&cells, thread, &mut state, /*width*/ 60);
    state.retain_blocks(thread, folded.retained_output_keys.iter().cloned());
    state.toggle(&group.id, &group.meta);
    let mut more = cells.clone();
    more.push(command("third", /*rows*/ 1));
    let grown = project(&more, thread, &mut state, /*width*/ 60);
    assert_eq!(grown.output_blocks[0].id, group.id);
    assert!(text(&grown).contains("output 53"));
    assert!(text(&grown).contains("Ran 3 commands"));
}

#[test]
fn conversation_breaks_command_groups() {
    let thread = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells = vec![
        command("first", /*rows*/ 2),
        Arc::new(PlainHistoryCell::new(vec!["Explanation".into()])) as Arc<dyn HistoryCell>,
        command("second", /*rows*/ 2),
    ];
    let projection = project(&cells, thread, &mut state, /*width*/ 60);
    insta::assert_snapshot!("commands_separated_by_message", text(&projection));
    assert_eq!(projection.output_blocks.len(), 2);
}

#[test]
fn edits_preview_twenty_rows_and_expand_without_losing_content() {
    let thread = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let cells: Vec<Arc<dyn HistoryCell>> = vec![Arc::new(new_patch_event(
        HashMap::from([(
            PathBuf::from("src/lib.rs"),
            FileChange::Add {
                content: (1..=32).map(|row| format!("// line {row}\n")).collect(),
            },
        )]),
        Path::new("."),
    ))];
    let preview = project(&cells, thread, &mut state, /*width*/ 60);
    insta::assert_snapshot!("edit_preview", text(&preview));
    assert_eq!(preview.total_rows, 22);
    let edit = &preview.output_blocks[0];
    state.toggle(&edit.id, &edit.meta);
    let expanded = project(&cells, thread, &mut state, /*width*/ 60);
    insta::assert_snapshot!("edit_expanded", text(&expanded));
    assert!(text(&expanded).contains("// line 32"));
    state.set_intent(&edit.id, OutputBlockIntent::UserCollapsed);
    assert_eq!(
        text(&project(&cells, thread, &mut state, /*width*/ 60)),
        text(&preview)
    );
}

#[test]
fn wrapped_command_rows_match_scrolling_and_resize() {
    let thread = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Expanded);
    let cells: Vec<Arc<dyn HistoryCell>> = vec![Arc::new(ExecCell::new(
        ExecCall {
            call_id: "long".into(),
            command: vec!["echo 中文输出以及很长的连续字符串".into()],
            parsed: Vec::new(),
            output: Some(CommandOutput::new(
                /*exit_code*/ 0,
                "\u{1b}[31m长行内容abcdefghijklmnopqrstuvwxyz0123456789\u{1b}[0m".into(),
            )),
            source: CommandExecutionSource::Agent,
            start_time: None,
            duration: Some(Duration::from_millis(25)),
            interaction_input: None,
        },
        /*animations_enabled*/ false,
    ))];
    for width in [20, 40] {
        let projection = project(&cells, thread, &mut state, width);
        let all = projection.visible_lines(/*scroll_top*/ 0, projection.total_rows);
        assert!(all.iter().all(|line| line.width() <= usize::from(width)));
        let scrolled = (0..projection.total_rows)
            .flat_map(|row| projection.visible_lines(row, /*viewport_height*/ 1))
            .collect::<Vec<_>>();
        assert_eq!(scrolled, all);
        insta::assert_snapshot!(format!("command_wrapped_{width}"), text(&projection));
    }
}

#[test]
fn running_long_command_remains_expandable_and_separate() {
    let thread = ThreadId::new();
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let mut running = command("running", /*rows*/ 0);
    let cell = Arc::get_mut(&mut running)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<ExecCell>()
        .unwrap();
    cell.calls[0].command = vec!["very_long_command_without_spaces".repeat(4)];
    cell.calls[0].output = None;
    cell.calls[0].duration = None;
    let cells = vec![command("done", /*rows*/ 1), running];
    let preview = project(&cells, thread, &mut state, /*width*/ 20);
    assert_eq!(preview.output_blocks.len(), 2);
    let active = &preview.output_blocks[1];
    assert!(active.meta.can_expand);
    state.toggle(&active.id, &active.meta);
    let expanded = project(&cells, thread, &mut state, /*width*/ 20);
    assert!(expanded.total_rows > preview.total_rows);
    assert_eq!(expanded.output_blocks[1].id, active.id);
}

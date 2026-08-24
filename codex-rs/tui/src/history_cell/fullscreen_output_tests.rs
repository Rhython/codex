use pretty_assertions::assert_eq;
use ratatui::prelude::Line;

use super::*;

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn summary_sanitization_is_single_line_and_grapheme_safe() {
    assert_eq!(
        sanitize_and_truncate_output_summary("hello\n\x1b[31m世界😀", /*width*/ 9),
        "hello 世…"
    );
    assert_eq!(
        sanitize_and_truncate_output_summary("👩\u{200d}💻abc", /*width*/ 3),
        "👩\u{200d}💻…"
    );
}

#[test]
fn structured_cell_preserves_inline_and_ranges_full_body() {
    let meta = FullscreenOutputBlockMeta {
        key: OutputBlockKey::new(OutputBlockKind::Collaboration, "wait-1"),
        lifecycle: OutputBlockLifecycle::Succeeded,
        can_expand: true,
        available_body_lines: 3,
        permanently_omitted_lines: 0,
        user_initiated: false,
    };
    let cell = StructuredOutputHistoryCell::new(
        vec![Line::from("inline")],
        vec![Line::from("one"), Line::from("two"), Line::from("three")],
        "Waited for 2 agents",
        meta.clone(),
    );

    assert_eq!(cell.display_lines(/*width*/ 80), vec![Line::from("inline")]);
    assert_eq!(cell.meta(), meta);
    assert_eq!(
        [cell.body(/*width*/ 80, 0..1), cell.body(/*width*/ 80, 1..3)].concat(),
        cell.body(/*width*/ 80, 0..usize::MAX)
    );
    assert_eq!(
        line_text(&cell.header(/*width*/ 80, OutputBlockDisclosure::Collapsed)),
        "● ▸ Waited for 2 agents"
    );
}

#[test]
fn structured_cell_can_separate_detailed_transcript_from_card_body() {
    let meta = FullscreenOutputBlockMeta::new(
        OutputBlockKey::new(OutputBlockKind::Collaboration, "wait-1"),
        OutputBlockLifecycle::Succeeded,
        /*available_body_lines*/ 2,
        /*permanently_omitted_lines*/ 0,
        /*user_initiated*/ false,
    );
    let cell = StructuredOutputHistoryCell::new(
        vec![Line::from("Finished waiting")],
        vec![Line::from("Finished waiting"), Line::from("agent result")],
        "Waited for agent",
        meta,
    )
    .with_fullscreen_body_lines(vec![Line::from("agent result")]);

    assert_eq!(
        cell.transcript_lines(/*width*/ 80),
        vec![Line::from("Finished waiting"), Line::from("agent result")]
    );
    assert_eq!(
        cell.body(/*width*/ 80, 0..usize::MAX),
        vec![Line::from("agent result")]
    );
    assert_eq!(cell.meta().available_body_lines, 1);
}

#[test]
fn output_block_id_is_thread_qualified() {
    let key = OutputBlockKey::new(OutputBlockKind::Exec, "call-1");
    let first = OutputBlockId::new(ThreadId::from_u128(1), key.clone());
    let second = OutputBlockId::new(ThreadId::from_u128(2), key);

    assert_ne!(first, second);
}

use std::sync::Arc;

use codex_protocol::ThreadId;
use pretty_assertions::assert_eq;
use ratatui::text::Line;

use super::super::test_support::make_test_app;
use crate::history_cell::HistoryCell;
use crate::history_cell::PlainHistoryCell;

fn cell(label: &str) -> Arc<dyn HistoryCell> {
    Arc::new(PlainHistoryCell::new(vec![Line::from(label.to_string())]))
}

#[tokio::test]
async fn prepend_remove_and_consolidate_keep_identity_vector_aligned() {
    let mut app = make_test_app().await;
    let first = cell("first");
    let second = cell("second");
    app.push_transcript_cell(first);
    app.push_transcript_cell(second);
    let original_ids = app.transcript_entry_ids.clone();

    app.insert_transcript_cells(0, vec![cell("older")]);
    assert_eq!(&app.transcript_entry_ids[1..], original_ids);

    app.remove_transcript_cell(0);
    assert_eq!(app.transcript_entry_ids, original_ids);

    app.consolidate_transcript_cells(0..2, cell("combined"));
    assert_eq!(app.transcript_entry_ids, vec![original_ids[0].clone()]);
    assert_eq!(app.transcript_cells.len(), app.transcript_entry_ids.len());
}

#[tokio::test]
async fn thread_replay_reuses_local_entry_ids_by_source_order() {
    let mut app = make_test_app().await;
    let thread_id = ThreadId::new();
    app.active_thread_id = Some(thread_id);
    app.push_transcript_cell(cell("first"));
    app.push_transcript_cell(cell("second"));
    let original_ids = app.transcript_entry_ids.clone();

    app.stash_transcript_entry_ids_for_thread(Some(thread_id));
    app.clear_transcript_cells();
    app.begin_transcript_identity_replay(Some(thread_id));
    app.push_transcript_cell(cell("first replay"));
    app.push_transcript_cell(cell("second replay"));
    app.finish_transcript_identity_replay();

    assert_eq!(app.transcript_entry_ids, original_ids);
}

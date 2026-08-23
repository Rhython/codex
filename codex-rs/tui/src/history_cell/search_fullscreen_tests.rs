use pretty_assertions::assert_eq;

use super::*;
use crate::history_cell::HistoryCell;

#[test]
fn single_query_search_is_a_header_only_block() {
    let cell = WebSearchCell::new(
        "search-1".to_string(),
        "fullscreen TUI".to_string(),
        Some(WebSearchAction::Search {
            query: Some("fullscreen TUI".to_string()),
            queries: None,
        }),
        /*animations_enabled*/ false,
    );

    assert_eq!(
        cell.meta(),
        FullscreenOutputBlockMeta {
            key: OutputBlockKey::new(OutputBlockKind::Search, "search-1"),
            lifecycle: OutputBlockLifecycle::Running,
            can_expand: false,
            available_body_lines: 0,
            permanently_omitted_lines: 0,
            user_initiated: false,
        }
    );
}

#[test]
fn multiple_queries_expand_as_one_stable_block() {
    let queries = vec!["one".to_string(), "two".to_string(), "three".to_string()];
    let mut cell = WebSearchCell::new(
        "search-1".to_string(),
        "one".to_string(),
        Some(WebSearchAction::Search {
            query: None,
            queries: Some(queries.clone()),
        }),
        /*animations_enabled*/ false,
    );
    let inline = cell.display_lines(/*width*/ 80);
    cell.complete();

    assert_eq!(cell.meta().available_body_lines, 3);
    assert!(cell.meta().can_expand);
    let body = cell.body(/*width*/ 80, 0..usize::MAX);
    assert_eq!(
        body.iter()
            .map(|line| line.spans.last().expect("query span").content.to_string())
            .collect::<Vec<_>>(),
        queries
    );
    // Completing the activity is the only inline-visible state change; querying the folding
    // contract itself does not mutate either projection.
    let completed_inline = cell.display_lines(/*width*/ 80);
    let _ = cell.header(/*width*/ 80, OutputBlockDisclosure::Collapsed);
    assert_eq!(cell.display_lines(/*width*/ 80), completed_inline);
    assert_ne!(completed_inline, inline);
}

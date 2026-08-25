use super::*;
use pretty_assertions::assert_eq;

fn navigation_with_tree() -> (AgentNavigationState, ThreadId, ThreadId, ThreadId) {
    let main = ThreadId::new();
    let parent = ThreadId::new();
    let child = ThreadId::new();
    let mut navigation = AgentNavigationState::default();
    navigation.upsert(main, None, None, /*is_closed*/ false);
    navigation.upsert(
        parent,
        Some("parent".to_string()),
        None,
        /*is_closed*/ false,
    );
    navigation.set_agent_path(parent, Some("/root/parent".to_string()));
    navigation.mark_running(parent);
    navigation.upsert(
        child,
        Some("child".to_string()),
        None,
        /*is_closed*/ false,
    );
    navigation.set_agent_path(child, Some("/root/parent/child".to_string()));
    navigation.mark_running(child);
    (navigation, main, parent, child)
}

#[test]
fn only_main_normalizes_to_hidden_tree() {
    let main = ThreadId::new();
    let mut navigation = AgentNavigationState::default();
    navigation.upsert(main, None, None, /*is_closed*/ false);
    let mut state = FullscreenAgentTreeState::default();

    assert_eq!(
        state.rows(&navigation, Some(main), Some(main), |_, status| status),
        Vec::new()
    );
}

#[test]
fn tree_uses_path_hierarchy_and_fold_state() {
    let (navigation, main, parent, child) = navigation_with_tree();
    let mut state = FullscreenAgentTreeState::default();
    let rows = state.rows(&navigation, Some(main), Some(child), |_, status| status);

    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].descendant_count, 2);
    assert_eq!(rows[1].depth, 1);
    assert_eq!(rows[1].descendant_count, 1);
    assert_eq!(rows[2].depth, 2);
    assert!(rows[2].is_selected);

    state.toggle(parent);
    let folded = state.rows(&navigation, Some(main), Some(child), |_, status| status);
    assert_eq!(
        folded.iter().map(|row| row.thread_id).collect::<Vec<_>>(),
        vec![main, parent]
    );
}

#[test]
fn working_rows_show_elapsed_time_without_resetting_on_repeated_updates() {
    let (mut navigation, main, parent, _) = navigation_with_tree();
    let start = Instant::now();
    navigation.mark_stopped(parent);
    navigation.mark_running_at(parent, start);
    navigation.mark_running_at(parent, start + Duration::from_secs(5));
    let mut state = FullscreenAgentTreeState::default();

    let rows = state.rows_at(
        &navigation,
        Some(main),
        Some(main),
        &mut |_, status| status,
        start + Duration::from_secs(65),
    );
    let parent_row = rows
        .iter()
        .find(|row| row.thread_id == parent)
        .expect("parent row");

    assert_eq!(parent_row.elapsed, Some(Duration::from_secs(65)));
    let area = Rect::new(0, 0, /*width*/ 50, /*height*/ 1);
    let mut buffer = Buffer::empty(area);
    render_agent_tree(std::slice::from_ref(parent_row), area, 0, &mut buffer);
    let rendered = buffer
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect::<String>();
    insta::assert_snapshot!(rendered);
}

#[test]
fn finished_selection_restarts_the_full_retention_window() {
    let (mut navigation, main, parent, child) = navigation_with_tree();
    navigation.mark_stopped(parent);
    navigation.mark_stopped(child);
    let mut state = FullscreenAgentTreeState::default();
    let start = Instant::now();

    let selected = state.rows_at(
        &navigation,
        Some(main),
        Some(parent),
        &mut |_, status| status,
        start,
    );
    assert!(selected.iter().any(|row| row.thread_id == parent));
    let switched = state.rows_at(
        &navigation,
        Some(main),
        Some(main),
        &mut |_, status| status,
        start + Duration::from_secs(60),
    );
    assert!(switched.iter().any(|row| row.thread_id == parent));
    let retained = state.rows_at(
        &navigation,
        Some(main),
        Some(main),
        &mut |_, status| status,
        start + Duration::from_secs(89),
    );
    assert!(retained.iter().any(|row| row.thread_id == parent));
    let expired = state.rows_at(
        &navigation,
        Some(main),
        Some(main),
        &mut |_, status| status,
        start + Duration::from_secs(91),
    );
    assert!(!expired.iter().any(|row| row.thread_id == parent));
}

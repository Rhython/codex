use super::*;
use pretty_assertions::assert_eq;

fn ephemeral(id: u64, height: usize) -> FullscreenLayoutItem {
    FullscreenLayoutItem {
        id: FullscreenItemId::Entry(crate::history_cell::TranscriptEntryId::Local {
            thread_id: None,
            serial: id,
        }),
        height,
    }
}

#[test]
fn pinned_anchor_survives_height_change_above_it() {
    let mut state = FullscreenViewports::default();
    let thread_id = None;
    let first = FullscreenLayoutIndex::new(
        /*width*/ 80,
        vec![ephemeral(1, 10), ephemeral(2, 10), ephemeral(3, 10)],
    );
    assert_eq!(
        state.update_layout(thread_id, first, /*viewport_height*/ 10),
        20
    );
    assert!(state.scroll_up(thread_id, /*rows*/ 5));

    let reflowed = FullscreenLayoutIndex::new(
        /*width*/ 80,
        vec![ephemeral(1, 15), ephemeral(2, 10), ephemeral(3, 10)],
    );
    assert_eq!(
        state.update_layout(thread_id, reflowed, /*viewport_height*/ 10),
        20
    );
}

#[test]
fn pinned_viewport_counts_new_semantic_items_not_rows() {
    let mut state = FullscreenViewports::default();
    let thread_id = None;
    let first =
        FullscreenLayoutIndex::new(/*width*/ 80, vec![ephemeral(1, 10), ephemeral(2, 10)]);
    state.update_layout(thread_id, first, /*viewport_height*/ 10);
    state.scroll_up(thread_id, /*rows*/ 5);

    let appended = FullscreenLayoutIndex::new(
        /*width*/ 80,
        vec![ephemeral(1, 10), ephemeral(2, 10), ephemeral(3, 40)],
    );
    state.update_layout(thread_id, appended, /*viewport_height*/ 10);
    assert_eq!(state.unseen_items(thread_id), 1);
}

#[test]
fn reaching_bottom_restores_follow_and_clears_unseen() {
    let mut state = FullscreenViewports::default();
    let thread_id = None;
    let first =
        FullscreenLayoutIndex::new(/*width*/ 80, vec![ephemeral(1, 20), ephemeral(2, 20)]);
    state.update_layout(thread_id, first, /*viewport_height*/ 10);
    state.scroll_up(thread_id, /*rows*/ 10);
    let appended = FullscreenLayoutIndex::new(
        /*width*/ 80,
        vec![ephemeral(1, 20), ephemeral(2, 20), ephemeral(3, 5)],
    );
    state.update_layout(thread_id, appended, /*viewport_height*/ 10);

    assert!(state.follow_bottom(thread_id));
    assert_eq!(state.unseen_items(thread_id), 0);
    let stable = FullscreenLayoutIndex::new(
        /*width*/ 80,
        vec![ephemeral(1, 20), ephemeral(2, 20), ephemeral(3, 5)],
    );
    assert_eq!(
        state.update_layout(thread_id, stable, /*viewport_height*/ 10),
        35
    );
}

#[test]
fn thread_viewports_are_independent() {
    let first_thread = Some(ThreadId::new());
    let second_thread = Some(ThreadId::new());
    let layout = || {
        FullscreenLayoutIndex::new(/*width*/ 80, vec![ephemeral(1, 20), ephemeral(2, 20)])
    };
    let mut state = FullscreenViewports::default();
    state.update_layout(first_thread, layout(), /*viewport_height*/ 10);
    state.update_layout(second_thread, layout(), /*viewport_height*/ 10);
    state.scroll_up(first_thread, /*rows*/ 8);

    assert_eq!(
        state.update_layout(first_thread, layout(), /*viewport_height*/ 10),
        22
    );
    assert_eq!(
        state.update_layout(second_thread, layout(), /*viewport_height*/ 10),
        30
    );
}

#[test]
fn disabled_auto_scroll_shows_initial_tail_then_pins_it() {
    let mut state = FullscreenViewports::default();
    state.set_auto_scroll(/*auto_scroll*/ false);
    let thread_id = None;
    let first =
        FullscreenLayoutIndex::new(/*width*/ 80, vec![ephemeral(1, 20), ephemeral(2, 20)]);
    assert_eq!(
        state.update_layout(thread_id, first, /*viewport_height*/ 10),
        30
    );

    let appended = FullscreenLayoutIndex::new(
        /*width*/ 80,
        vec![ephemeral(1, 20), ephemeral(2, 20), ephemeral(3, 10)],
    );
    assert_eq!(
        state.update_layout(thread_id, appended, /*viewport_height*/ 10),
        30
    );
    assert_eq!(state.unseen_items(thread_id), 1);
}

#[test]
fn visible_item_range_uses_prefix_index_boundaries() {
    let layout = FullscreenLayoutIndex::new(
        /*width*/ 80,
        (0..10_000).map(|id| ephemeral(id, /*height*/ 1)).collect(),
    );

    assert_eq!(layout.visible_item_range(5_000, 5), 5_000..5_005);
    assert_eq!(layout.item_start(5_000), Some(5_000));
}

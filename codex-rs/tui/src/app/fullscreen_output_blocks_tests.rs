use pretty_assertions::assert_eq;

use super::*;
use crate::diff_model::FileChange;
use crate::history_cell::FullscreenOutputBlock;
use crate::history_cell::OutputBlockKind;
use crate::history_cell::new_patch_completion_event;
use crate::history_cell::new_patch_event_with_id;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;

fn meta(key: OutputBlockKey, lifecycle: OutputBlockLifecycle) -> FullscreenOutputBlockMeta {
    FullscreenOutputBlockMeta {
        key,
        lifecycle,
        can_expand: true,
        available_body_lines: 10,
        permanently_omitted_lines: 0,
        user_initiated: false,
    }
}

fn key(item_id: &str) -> OutputBlockKey {
    OutputBlockKey::new(OutputBlockKind::Exec, item_id)
}

#[test]
fn auto_resolution_tracks_lifecycle() {
    let block_key = key("call");
    let cases = [
        (
            OutputBlockLifecycle::Running,
            ResolvedBlockPresentation::RunningPreview,
        ),
        (
            OutputBlockLifecycle::Succeeded,
            ResolvedBlockPresentation::Summary,
        ),
        (
            OutputBlockLifecycle::Failed { exit_code: Some(1) },
            ResolvedBlockPresentation::ErrorPreview,
        ),
        (
            OutputBlockLifecycle::Cancelled,
            ResolvedBlockPresentation::ErrorPreview,
        ),
        (
            OutputBlockLifecycle::Stopped,
            ResolvedBlockPresentation::ErrorPreview,
        ),
    ];

    for (lifecycle, expected) in cases {
        assert_eq!(
            resolve_output_block_presentation(
                GlobalFoldMode::Auto,
                OutputBlockIntent::Auto,
                &meta(block_key.clone(), lifecycle),
            ),
            expected
        );
    }
}

#[test]
fn manual_intent_survives_streaming_and_completion() {
    let thread_id = ThreadId::from_u128(1);
    let block_key = key("call");
    let id = OutputBlockId::new(thread_id, block_key.clone());
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let running = meta(block_key.clone(), OutputBlockLifecycle::Running);
    let completed = meta(block_key, OutputBlockLifecycle::Succeeded);

    assert_eq!(
        state.toggle(&id, &running),
        ToggleOutputBlockResult::Updated(ResolvedBlockPresentation::Expanded)
    );
    assert_eq!(
        state.presentation(&id, &completed),
        Some(ResolvedBlockPresentation::Expanded)
    );
    assert_eq!(
        state.toggle(&id, &completed),
        ToggleOutputBlockResult::Updated(ResolvedBlockPresentation::Summary)
    );
    assert_eq!(
        state.presentation(&id, &running),
        Some(ResolvedBlockPresentation::RunningPreview)
    );
}

#[test]
fn per_block_intent_overrides_global_mode() {
    let thread_id = ThreadId::from_u128(1);
    let block_key = key("call");
    let id = OutputBlockId::new(thread_id, block_key.clone());
    let meta = meta(block_key, OutputBlockLifecycle::Succeeded);
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Expanded);

    assert_eq!(
        state.presentation(&id, &meta),
        Some(ResolvedBlockPresentation::Expanded)
    );
    state.set_intent(&id, OutputBlockIntent::UserCollapsed);
    assert_eq!(
        state.presentation(&id, &meta),
        Some(ResolvedBlockPresentation::Summary)
    );
    state.set_global_mode(thread_id, GlobalFoldMode::Collapsed);
    state.set_intent(&id, OutputBlockIntent::UserExpanded);
    assert_eq!(
        state.presentation(&id, &meta),
        Some(ResolvedBlockPresentation::Expanded)
    );
}

#[test]
fn manual_intent_lru_is_bounded_and_thread_isolated() {
    let first_thread = ThreadId::from_u128(1);
    let second_thread = ThreadId::from_u128(2);
    let mut state = FullscreenOutputBlocksState::with_capacities(
        GlobalFoldMode::Auto,
        /*thread_capacity*/ 2,
        /*manual_intent_capacity*/ 2,
    );
    for item_id in ["one", "two", "three"] {
        state.set_intent(
            &OutputBlockId::new(first_thread, key(item_id)),
            OutputBlockIntent::UserExpanded,
        );
    }
    let first = meta(key("one"), OutputBlockLifecycle::Succeeded);
    let third = meta(key("three"), OutputBlockLifecycle::Succeeded);

    assert_eq!(
        state.presentation(&OutputBlockId::new(first_thread, key("one")), &first),
        Some(ResolvedBlockPresentation::Summary)
    );
    assert_eq!(
        state.presentation(&OutputBlockId::new(first_thread, key("three")), &third),
        Some(ResolvedBlockPresentation::Expanded)
    );
    assert_eq!(
        state.presentation(&OutputBlockId::new(second_thread, key("three")), &third),
        Some(ResolvedBlockPresentation::Summary)
    );
}

#[test]
fn cleanup_removes_intent_and_focus_without_resurrecting_block() {
    let thread_id = ThreadId::from_u128(1);
    let first = key("one");
    let second = key("two");
    let first_id = OutputBlockId::new(thread_id, first.clone());
    let first_meta = meta(first.clone(), OutputBlockLifecycle::Succeeded);
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    state.set_intent(&first_id, OutputBlockIntent::UserExpanded);
    state.move_focus(
        thread_id,
        &[first, second.clone()],
        BlockFocusDirection::Next,
    );

    state.retain_blocks(thread_id, [second]);

    assert_eq!(state.focused_block(thread_id), None);
    assert_eq!(
        state.presentation(&first_id, &first_meta),
        Some(ResolvedBlockPresentation::Summary)
    );
}

#[test]
fn stale_identity_and_short_body_are_not_toggleable() {
    let thread_id = ThreadId::from_u128(1);
    let id = OutputBlockId::new(thread_id, key("one"));
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);
    let mismatched = meta(key("two"), OutputBlockLifecycle::Succeeded);
    let mut short = meta(key("one"), OutputBlockLifecycle::Succeeded);
    short.can_expand = false;
    short.available_body_lines = 1;

    assert_eq!(
        state.toggle(&id, &mismatched),
        ToggleOutputBlockResult::StaleIdentity
    );
    assert_eq!(
        state.toggle(&id, &short),
        ToggleOutputBlockResult::NotExpandable
    );
    assert_eq!(
        state.presentation(&id, &short),
        Some(ResolvedBlockPresentation::Expanded)
    );
}

#[test]
fn narrow_running_and_failed_patch_metadata_remains_toggleable() {
    let changes = HashMap::from([(
        PathBuf::from("a.rs"),
        FileChange::Add {
            content: format!("let output = \"{}\";", "long-output-".repeat(20)),
        },
    )]);
    let running = new_patch_event_with_id(
        "patch-running-toggle".to_string(),
        changes.clone(),
        Path::new("."),
    );
    let failed = new_patch_completion_event(
        "patch-failed-toggle".to_string(),
        changes,
        Path::new("."),
        OutputBlockLifecycle::Failed { exit_code: None },
    );
    let thread_id = ThreadId::from_u128(1);
    let mut state = FullscreenOutputBlocksState::new(GlobalFoldMode::Auto);

    for cell in [&running, &failed] {
        let meta = cell.meta();
        let id = OutputBlockId::new(thread_id, meta.key.clone());
        let compact = state
            .presentation(&id, &meta)
            .expect("matching patch identity");

        assert!(meta.can_expand);
        assert_eq!(
            state.toggle(&id, &meta),
            ToggleOutputBlockResult::Updated(ResolvedBlockPresentation::Expanded)
        );
        assert_eq!(
            state.toggle(&id, &meta),
            ToggleOutputBlockResult::Updated(compact)
        );
    }
}

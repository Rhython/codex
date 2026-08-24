use super::*;
use pretty_assertions::assert_eq;

#[test]
fn single_file_long_diff_reports_the_complete_fullscreen_body() {
    let original = (0..32)
        .map(|line| format!("old line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let modified = (0..32)
        .map(|line| format!("new line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let changes = HashMap::from([(
        PathBuf::from("src/long.rs"),
        FileChange::Update {
            unified_diff: diffy::create_patch(&original, &modified).to_string(),
            move_path: None,
        },
    )]);
    let cell = new_patch_event_with_id("patch-1".to_string(), changes, Path::new("."));
    let block = cell
        .fullscreen_output_block()
        .expect("identified patch is foldable");
    let meta = block.meta();
    let body = block.body(/*width*/ 24, 0..usize::MAX);

    assert_eq!(meta.available_body_lines, body.len());
    assert!(meta.can_expand);
    assert_eq!(
        block.body(
            /*width*/ 24,
            meta.available_body_lines.saturating_sub(1)..meta.available_body_lines,
        ),
        body.last().cloned().into_iter().collect::<Vec<_>>()
    );
}

#[test]
fn multi_file_body_ranges_concatenate_to_the_complete_projection() {
    let changes = HashMap::from([
        (
            PathBuf::from("src/alpha.rs"),
            FileChange::Add {
                content: "alpha one\nalpha two\n".to_string(),
            },
        ),
        (
            PathBuf::from("src/beta.rs"),
            FileChange::Delete {
                content: "beta one\nbeta two\nbeta three\n".to_string(),
            },
        ),
    ]);
    let cell = new_patch_event_with_id("patch-2".to_string(), changes, Path::new("."));
    let block = cell
        .fullscreen_output_block()
        .expect("identified patch is foldable");
    let meta = block.meta();
    let full = block.body(/*width*/ 18, 0..usize::MAX);
    let first_end = 3.min(meta.available_body_lines);
    let second_end = 7.min(meta.available_body_lines);
    let ranged = [
        block.body(/*width*/ 18, 0..first_end),
        block.body(/*width*/ 18, first_end..second_end),
        block.body(/*width*/ 18, second_end..meta.available_body_lines),
    ]
    .concat();

    assert_eq!(meta.available_body_lines, full.len());
    assert_eq!(ranged, full);
}

#[test]
fn small_patch_range_stops_at_the_requested_logical_rows() {
    let content = (0..2_000)
        .map(|line| format!("pub const VALUE_{line}: usize = {line};"))
        .collect::<Vec<_>>()
        .join("\n");
    let changes = HashMap::from([(
        PathBuf::from("src/generated.rs"),
        FileChange::Add { content },
    )]);
    let cell = new_patch_event_with_id("patch-small-range".to_string(), changes, Path::new("."));

    let prefix = cell.body(/*width*/ 20, 0..8);

    assert_eq!(prefix.len(), 8);
    assert!(line_text(&prefix[0]).contains("Added src/generated.rs"));
    let compact_prefix = prefix
        .iter()
        .skip(1)
        .map(line_text)
        .collect::<String>()
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>();
    assert!(compact_prefix.contains("pubconstVALUE_0"));
}

#[test]
fn narrow_patch_body_height_and_ranges_follow_wrapped_diff_rows() {
    let changes = HashMap::from([(
        PathBuf::from("a.rs"),
        FileChange::Add {
            content: format!("let message = \"{}tail\";", "wrapped-content-".repeat(12)),
        },
    )]);
    let cell = new_patch_event_with_id("patch-wrapped".to_string(), changes, Path::new("."));
    let narrow_count = cell.body_line_count(/*width*/ 24);
    let wide_count = cell.body_line_count(/*width*/ 160);
    let narrow = cell.body(/*width*/ 24, 0..usize::MAX);

    assert!(narrow_count > wide_count);
    assert_eq!(narrow_count, narrow.len());
    assert_eq!(
        cell.preview_line_count(/*width*/ 24, /*max_lines*/ 3),
        cell.preview(/*width*/ 24, /*max_lines*/ 3).len()
    );
    assert!(narrow.iter().all(|line| line.width() <= 24));
    let split = narrow_count / 2;
    assert_eq!(
        [
            cell.body(/*width*/ 24, 0..split),
            cell.body(/*width*/ 24, split..narrow_count),
        ]
        .concat(),
        narrow
    );
}

#[test]
fn running_and_failed_narrow_patches_disclose_hidden_wrapped_rows() {
    let changes = HashMap::from([(
        PathBuf::from("a.rs"),
        FileChange::Add {
            content: format!(
                "let diagnostic = \"{}tail\";",
                "very-long-output-".repeat(16)
            ),
        },
    )]);
    let running = new_patch_event_with_id(
        "patch-running-narrow".to_string(),
        changes.clone(),
        Path::new("."),
    );
    let failed = new_patch_completion_event(
        "patch-failed-narrow".to_string(),
        changes,
        Path::new("."),
        OutputBlockLifecycle::Failed { exit_code: None },
    );

    for (cell, preview_limit) in [(&running, 2usize), (&failed, 3usize)] {
        let meta = cell.meta();
        let body_line_count = cell.body_line_count(/*width*/ 18);
        let preview_line_count = cell.preview_line_count(/*width*/ 18, preview_limit);
        let preview = cell.preview(/*width*/ 18, preview_limit);

        assert!(meta.can_expand);
        assert!(body_line_count > preview_limit);
        assert_eq!(preview_line_count, preview_limit);
        assert_eq!(preview.len(), preview_limit);
        assert!(body_line_count > preview.len());
    }
}

#[test]
fn lifecycle_fragments_keep_identity_and_preserve_inline_output_contract() {
    let changes = HashMap::from([(
        PathBuf::from("src/lib.rs"),
        FileChange::Add {
            content: "pub fn added() {}\n".to_string(),
        },
    )]);
    let started = new_patch_event_with_id(
        "patch-lifecycle".to_string(),
        changes.clone(),
        Path::new("."),
    );
    let succeeded = new_patch_completion_event(
        "patch-lifecycle".to_string(),
        changes.clone(),
        Path::new("."),
        OutputBlockLifecycle::Succeeded,
    );
    let failed = new_patch_completion_event(
        "patch-lifecycle".to_string(),
        changes.clone(),
        Path::new("."),
        OutputBlockLifecycle::Failed { exit_code: None },
    );
    let stopped = new_patch_completion_event(
        "patch-lifecycle".to_string(),
        changes,
        Path::new("."),
        OutputBlockLifecycle::Stopped,
    );

    let started_meta = started.meta();
    let succeeded_meta = succeeded.meta();
    let failed_meta = failed.meta();
    let stopped_meta = stopped.meta();
    assert_eq!(
        [
            started_meta.lifecycle,
            succeeded_meta.lifecycle,
            failed_meta.lifecycle,
            stopped_meta.lifecycle,
        ],
        [
            OutputBlockLifecycle::Running,
            OutputBlockLifecycle::Succeeded,
            OutputBlockLifecycle::Failed { exit_code: None },
            OutputBlockLifecycle::Stopped,
        ]
    );
    assert_eq!(
        [
            started_meta.key,
            succeeded_meta.key,
            failed_meta.key,
            stopped_meta.key,
        ],
        std::array::from_fn(|_| { OutputBlockKey::new(OutputBlockKind::Patch, "patch-lifecycle") })
    );
    assert!(!started.display_lines(/*width*/ 80).is_empty());
    assert!(succeeded.display_lines(/*width*/ 80).is_empty());
    assert!(stopped.display_lines(/*width*/ 80).is_empty());
    assert_eq!(
        failed
            .display_lines(/*width*/ 80)
            .into_iter()
            .flat_map(|line| line.spans)
            .map(|span| span.content.into_owned())
            .collect::<String>(),
        "✘ Failed to apply patch"
    );
}

#[test]
fn image_generation_is_typed_only_for_fullscreen_and_keeps_inline_lines() {
    let completed = new_image_generation_call(
        "image-call".to_string(),
        "completed",
        Some("A small blue square".to_string()),
        /*saved_path*/ None,
    );
    let failed = new_image_generation_call(
        "failed-image-call".to_string(),
        "failed",
        /*revised_prompt*/ None,
        /*saved_path*/ None,
    );

    assert_eq!(
        completed
            .display_lines(/*width*/ 80)
            .iter()
            .map(line_text)
            .collect::<Vec<_>>(),
        vec!["• Generated Image:", "  └ A small blue square"]
    );
    assert_eq!(
        completed.meta(),
        FullscreenOutputBlockMeta {
            key: OutputBlockKey::new(OutputBlockKind::Tool, "image-call"),
            lifecycle: OutputBlockLifecycle::Succeeded,
            can_expand: false,
            available_body_lines: 1,
            permanently_omitted_lines: 0,
            user_initiated: false,
        }
    );
    assert_eq!(
        completed
            .body(/*width*/ 20, 0..usize::MAX)
            .iter()
            .map(line_text)
            .collect::<Vec<_>>(),
        vec!["  └ A small blue square"]
    );
    assert_eq!(
        failed.meta().lifecycle,
        OutputBlockLifecycle::Failed { exit_code: None }
    );
    assert_eq!(
        failed.meta().key,
        OutputBlockKey::new(OutputBlockKind::Tool, "failed-image-call")
    );
    assert_eq!(
        failed
            .display_lines(/*width*/ 80)
            .iter()
            .map(line_text)
            .collect::<Vec<_>>(),
        vec!["✗ Image generation failed", "  └ failed-image-call"]
    );
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

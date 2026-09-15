use super::*;
use pretty_assertions::assert_eq;

#[test]
fn patch_cells_keep_the_ordinary_history_projection() {
    let changes = HashMap::from([(
        PathBuf::from("src/lib.rs"),
        FileChange::Add {
            content: "pub fn added() {}\n".to_string(),
        },
    )]);
    let started = new_patch_event(changes.clone(), Path::new("."));
    let succeeded = new_patch_completion_event(
        changes.clone(),
        Path::new("."),
        OutputBlockLifecycle::Succeeded,
    );
    let failed = new_patch_completion_event(
        changes,
        Path::new("."),
        OutputBlockLifecycle::Failed { exit_code: None },
    );

    assert!(started.fullscreen_output_block().is_none());
    assert!(!started.display_lines(/*width*/ 80).is_empty());
    assert!(succeeded.fullscreen_output_block().is_none());
    assert!(succeeded.display_lines(/*width*/ 80).is_empty());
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
fn image_generation_keeps_its_fullscreen_output_contract() {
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
        vec!["  └ A small blue", "    square"]
    );
    assert_eq!(
        failed.meta().lifecycle,
        OutputBlockLifecycle::Failed { exit_code: None }
    );
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

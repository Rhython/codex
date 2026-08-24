use super::*;
use pretty_assertions::assert_eq;

fn write_attempt(codex_home: &Path, name: &str, pid: u32) -> PathBuf {
    let directory = attempt_directory(codex_home);
    std::fs::create_dir_all(&directory).expect("create attempt directory");
    let path = directory.join(name);
    std::fs::write(&path, format!("{}\n{pid}\n", env!("CARGO_PKG_VERSION")))
        .expect("write attempt");
    path
}

#[test]
#[serial_test::serial]
fn stale_attempts_trigger_fallback_and_success_clears_failures() {
    let temp = tempfile::tempdir().expect("tempdir");
    clear_for_explicit_retry(temp.path());
    assert!(!should_fallback(temp.path()));

    mark_starting(temp.path());
    assert_eq!(unfinished_attempts(temp.path()), 0);

    write_attempt(temp.path(), "stale-1", /*pid*/ 0);
    assert!(!should_fallback(temp.path()));
    write_attempt(temp.path(), "stale-2", /*pid*/ 0);
    assert!(should_fallback(temp.path()));

    mark_started();
    assert!(!should_fallback(temp.path()));
    assert!(attempt_records(temp.path()).is_empty());
}

#[test]
#[serial_test::serial]
fn marker_from_another_version_does_not_trigger_fallback() {
    let temp = tempfile::tempdir().expect("tempdir");
    std::fs::write(legacy_marker_path(temp.path()), "older-version\n9\n").expect("write marker");
    let directory = attempt_directory(temp.path());
    std::fs::create_dir_all(&directory).expect("create attempt directory");
    std::fs::write(directory.join("old"), "older-version\n0\n").expect("write attempt");

    assert_eq!(legacy_attempts(&legacy_marker_path(temp.path())), 0);
    assert_eq!(unfinished_attempts(temp.path()), 0);
    assert!(!should_fallback(temp.path()));
}

#[test]
#[serial_test::serial]
fn first_presented_frame_keeps_marker_until_stability_window_or_clean_exit() {
    let temp = tempfile::tempdir().expect("tempdir");
    clear_for_explicit_retry(temp.path());
    mark_starting(temp.path());

    assert_eq!(mark_frame_presented(), Some(STABLE_WINDOW));
    assert_eq!(attempt_records(temp.path()).len(), 1);

    mark_started();
    assert!(attempt_records(temp.path()).is_empty());
}

#[test]
#[serial_test::serial]
fn successful_process_does_not_delete_another_live_process_marker() {
    let temp = tempfile::tempdir().expect("tempdir");
    clear_for_explicit_retry(temp.path());
    let other = write_attempt(temp.path(), "other-live", std::process::id());
    mark_starting(temp.path());

    mark_started();

    assert!(other.exists());
    assert_eq!(unfinished_attempts(temp.path()), 0);
}

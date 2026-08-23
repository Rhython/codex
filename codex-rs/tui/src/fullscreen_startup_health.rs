//! Crash-loop protection for saved fullscreen startup preferences.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

const ATTEMPT_DIR: &str = "fullscreen-startup-health.d";
const LEGACY_MARKER_FILE: &str = "fullscreen-startup-health";
const MAX_UNFINISHED_STARTS: usize = 2;
const STABLE_WINDOW: Duration = Duration::from_secs(2);

static PENDING_MARKER: OnceLock<Mutex<Option<PendingMarker>>> = OnceLock::new();

struct PendingMarker {
    path: PathBuf,
    first_presented_at: Option<Instant>,
}

pub(crate) fn should_fallback(codex_home: &Path) -> bool {
    unfinished_attempts(codex_home) >= MAX_UNFINISHED_STARTS
}

pub(crate) fn mark_starting(codex_home: &Path) {
    clear_own_pending_marker();
    let directory = attempt_directory(codex_home);
    if let Err(err) = std::fs::create_dir_all(&directory) {
        tracing::warn!(error = %err, "failed to create fullscreen startup health directory");
        return;
    }
    let pid = std::process::id();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = directory.join(format!("{pid}-{nonce}"));
    let contents = format!("{}\n{pid}\n", env!("CARGO_PKG_VERSION"));
    if let Err(err) = std::fs::write(&path, contents) {
        tracing::warn!(error = %err, "failed to write fullscreen startup health marker");
        return;
    }
    if let Ok(mut pending) = pending_marker().lock() {
        *pending = Some(PendingMarker {
            path,
            first_presented_at: None,
        });
    }
}

/// Record a successfully flushed fullscreen frame.
///
/// The first frame starts a short stability window. Callers should schedule another frame after
/// the returned delay; once that frame arrives at or after the deadline, this process's marker and
/// stale failures from the same version are cleared. `None` means no further health-check frame is
/// needed.
pub(crate) fn mark_frame_presented() -> Option<Duration> {
    let mut pending = pending_marker().lock().ok()?;
    let marker = pending.as_mut()?;
    let now = Instant::now();
    let Some(first_presented_at) = marker.first_presented_at else {
        marker.first_presented_at = Some(now);
        return Some(STABLE_WINDOW);
    };
    let elapsed = now.saturating_duration_since(first_presented_at);
    if elapsed < STABLE_WINDOW {
        return Some(STABLE_WINDOW.saturating_sub(elapsed));
    }
    let path = pending.take()?.path;
    drop(pending);
    mark_path_stable(&path);
    None
}

/// Mark a normal user-requested exit as a successful fullscreen startup.
pub(crate) fn mark_started() {
    let path = pending_marker()
        .lock()
        .ok()
        .and_then(|mut pending| pending.take().map(|marker| marker.path));
    if let Some(path) = path {
        mark_path_stable(&path);
    }
}

pub(crate) fn clear_for_explicit_retry(codex_home: &Path) {
    clear_own_pending_marker();
    clear_stale_attempts(codex_home);
    clear_marker_file(&legacy_marker_path(codex_home));
}

fn mark_path_stable(path: &Path) {
    clear_marker_file(path);
    if let Some(codex_home) = path.parent().and_then(Path::parent) {
        clear_stale_attempts(codex_home);
        clear_marker_file(&legacy_marker_path(codex_home));
    }
}

fn clear_own_pending_marker() {
    let path = pending_marker()
        .lock()
        .ok()
        .and_then(|mut pending| pending.take().map(|marker| marker.path));
    if let Some(path) = path {
        clear_marker_file(&path);
    }
}

fn unfinished_attempts(codex_home: &Path) -> usize {
    let stale_records = attempt_records(codex_home)
        .into_iter()
        .filter(|(_, pid)| !process_exists(*pid))
        .count();
    stale_records.saturating_add(legacy_attempts(&legacy_marker_path(codex_home)))
}

fn clear_stale_attempts(codex_home: &Path) {
    for (path, pid) in attempt_records(codex_home) {
        if !process_exists(pid) {
            clear_marker_file(&path);
        }
    }
}

fn attempt_records(codex_home: &Path) -> Vec<(PathBuf, u32)> {
    let Ok(entries) = std::fs::read_dir(attempt_directory(codex_home)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let contents = std::fs::read_to_string(entry.path()).ok()?;
            let mut lines = contents.lines();
            if lines.next() != Some(env!("CARGO_PKG_VERSION")) {
                return None;
            }
            let pid = lines.next()?.parse::<u32>().ok()?;
            Some((entry.path(), pid))
        })
        .collect()
}

fn attempt_directory(codex_home: &Path) -> PathBuf {
    codex_home.join(ATTEMPT_DIR)
}

fn legacy_marker_path(codex_home: &Path) -> PathBuf {
    codex_home.join(LEGACY_MARKER_FILE)
}

fn legacy_attempts(path: &Path) -> usize {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return 0;
    };
    let mut lines = contents.lines();
    if lines.next() != Some(env!("CARGO_PKG_VERSION")) {
        return 0;
    }
    lines
        .next()
        .and_then(|attempts| attempts.parse::<usize>().ok())
        .unwrap_or(0)
}

fn clear_marker_file(path: &Path) {
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %err, path = %path.display(), "failed to clear fullscreen startup health marker");
    }
}

#[cfg(unix)]
fn process_exists(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: signal 0 performs existence/permission checking and does not signal the process.
    let result = unsafe { libc::kill(pid as i32, 0) };
    result == 0 || std::io::Error::last_os_error().kind() == std::io::ErrorKind::PermissionDenied
}

#[cfg(windows)]
fn process_exists(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Threading::OpenProcess;
    use windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;

    // SAFETY: a non-zero OpenProcess handle is owned here and closed before returning.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle != 0 {
        // SAFETY: `handle` is a valid owned process handle from OpenProcess.
        unsafe { CloseHandle(handle) };
        true
    } else {
        // Access denied still proves that a process owns the PID.
        (unsafe { GetLastError() }) == ERROR_ACCESS_DENIED
    }
}

#[cfg(not(any(unix, windows)))]
fn process_exists(_pid: u32) -> bool {
    false
}

fn pending_marker() -> &'static Mutex<Option<PendingMarker>> {
    PENDING_MARKER.get_or_init(|| Mutex::new(None))
}

#[cfg(test)]
#[path = "fullscreen_startup_health_tests.rs"]
mod tests;

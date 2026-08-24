use std::io;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use pretty_assertions::assert_eq;
use ratatui::layout::Position;
use ratatui::layout::Rect;

use super::AltScreenIo;
use super::enter_alt_screen_io;
use super::finish_mouse_capture_update;
use super::leave_alt_screen_io;
use super::synchronize_after_forced_restore;
use crate::custom_terminal::Terminal as CustomTerminal;
use crate::test_backend::VT100Backend;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AltScreenOperation {
    DisableMouse,
    EnableMouse,
    DisableScroll,
    EnableScroll,
    Leave,
    Enter,
    Prepare,
    Restore,
    Invalidate,
}

#[derive(Default)]
struct FakeAltScreenIo {
    fail_on: Vec<AltScreenOperation>,
    operations: Vec<AltScreenOperation>,
}

impl FakeAltScreenIo {
    fn execute(&mut self, operation: AltScreenOperation) -> Result<(), io::Error> {
        self.operations.push(operation);
        if self.fail_on.contains(&operation) {
            Err(io::Error::other(format!("failed {operation:?}")))
        } else {
            Ok(())
        }
    }
}

impl AltScreenIo for FakeAltScreenIo {
    fn disable_mouse_capture(&mut self) -> Result<(), io::Error> {
        self.execute(AltScreenOperation::DisableMouse)
    }

    fn enable_mouse_capture(&mut self) -> Result<(), io::Error> {
        self.execute(AltScreenOperation::EnableMouse)
    }

    fn disable_alternate_scroll(&mut self) -> Result<(), io::Error> {
        self.execute(AltScreenOperation::DisableScroll)
    }

    fn enable_alternate_scroll(&mut self) -> Result<(), io::Error> {
        self.execute(AltScreenOperation::EnableScroll)
    }

    fn leave_alternate_screen(&mut self) -> Result<(), io::Error> {
        self.execute(AltScreenOperation::Leave)
    }

    fn enter_alternate_screen(&mut self) -> Result<(), io::Error> {
        self.execute(AltScreenOperation::Enter)
    }

    fn prepare_fullscreen_viewport(&mut self) -> Result<(), io::Error> {
        self.execute(AltScreenOperation::Prepare)
    }

    fn restore_inline_viewport(&mut self) {
        self.operations.push(AltScreenOperation::Restore);
    }

    fn invalidate_viewport(&mut self) {
        self.operations.push(AltScreenOperation::Invalidate);
    }
}

#[test]
fn failed_alt_screen_leave_reasserts_fullscreen_modes() {
    for (failed, expected) in [
        (
            AltScreenOperation::DisableMouse,
            vec![
                AltScreenOperation::DisableMouse,
                AltScreenOperation::EnableMouse,
            ],
        ),
        (
            AltScreenOperation::DisableScroll,
            vec![
                AltScreenOperation::DisableMouse,
                AltScreenOperation::DisableScroll,
                AltScreenOperation::EnableScroll,
                AltScreenOperation::EnableMouse,
            ],
        ),
        (
            AltScreenOperation::Leave,
            vec![
                AltScreenOperation::DisableMouse,
                AltScreenOperation::DisableScroll,
                AltScreenOperation::Leave,
                AltScreenOperation::Enter,
                AltScreenOperation::EnableScroll,
                AltScreenOperation::EnableMouse,
            ],
        ),
    ] {
        let mut io = FakeAltScreenIo {
            fail_on: vec![failed],
            ..Default::default()
        };
        let mut mouse_capture_active = true;

        let error = leave_alt_screen_io(&mut io, &mut mouse_capture_active)
            .expect_err("transition should fail");

        assert_eq!(error.to_string(), format!("failed {failed:?}"));
        assert!(mouse_capture_active);
        assert_eq!(io.operations, expected);
    }
}

#[test]
fn successful_alt_screen_leave_commits_disabled_mouse_state() {
    let mut io = FakeAltScreenIo::default();
    let mut mouse_capture_active = true;

    leave_alt_screen_io(&mut io, &mut mouse_capture_active).expect("transition should succeed");

    assert!(!mouse_capture_active);
    assert_eq!(
        io.operations,
        vec![
            AltScreenOperation::DisableMouse,
            AltScreenOperation::DisableScroll,
            AltScreenOperation::Leave,
        ]
    );
}

#[test]
fn failed_enter_with_failed_leave_retains_ownership_for_rollback() {
    let mut io = FakeAltScreenIo {
        fail_on: vec![AltScreenOperation::Prepare, AltScreenOperation::Leave],
        ..Default::default()
    };

    let enter_error = enter_alt_screen_io(&mut io).expect_err("viewport preparation should fail");

    assert_eq!(enter_error.source.to_string(), "failed Prepare");
    assert!(enter_error.ownership_retained());
    assert_eq!(
        io.operations,
        vec![
            AltScreenOperation::Enter,
            AltScreenOperation::EnableScroll,
            AltScreenOperation::Prepare,
            AltScreenOperation::DisableScroll,
            AltScreenOperation::Leave,
            AltScreenOperation::Enter,
            AltScreenOperation::EnableScroll,
            AltScreenOperation::Invalidate,
        ]
    );

    let mut mouse_capture_active = false;
    let rollback_error = leave_alt_screen_io(&mut io, &mut mouse_capture_active)
        .expect_err("first-frame rollback leave should fail");

    assert_eq!(rollback_error.to_string(), "failed Leave");
    assert_eq!(
        &io.operations[8..],
        &[
            AltScreenOperation::DisableScroll,
            AltScreenOperation::Leave,
            AltScreenOperation::Enter,
            AltScreenOperation::EnableScroll,
        ]
    );
}

#[test]
fn failed_enter_with_successful_compensation_restores_inline_ownership() {
    let mut io = FakeAltScreenIo {
        fail_on: vec![AltScreenOperation::Prepare],
        ..Default::default()
    };

    let error = enter_alt_screen_io(&mut io).expect_err("viewport preparation should fail");

    assert!(!error.ownership_retained());
    assert_eq!(
        io.operations,
        vec![
            AltScreenOperation::Enter,
            AltScreenOperation::EnableScroll,
            AltScreenOperation::Prepare,
            AltScreenOperation::DisableScroll,
            AltScreenOperation::Leave,
            AltScreenOperation::Restore,
        ]
    );
}

#[test]
fn failed_mouse_enable_is_tracked_as_maybe_active_for_cleanup() {
    let mut mouse_capture_active = false;

    let error = finish_mouse_capture_update(
        &mut mouse_capture_active,
        /*enabled*/ true,
        Err(io::Error::other("enable flush failed")),
    )
    .expect_err("enable should fail");

    assert_eq!(error.to_string(), "enable flush failed");
    assert!(mouse_capture_active);
}

#[test]
fn forced_restore_synchronizes_inactive_state_before_real_reentry() {
    let inline_viewport = Rect::new(
        /*x*/ 0, /*y*/ 2, /*width*/ 20, /*height*/ 4,
    );
    let fullscreen_viewport = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 20, /*height*/ 6,
    );
    let backend = VT100Backend::new(fullscreen_viewport.width, fullscreen_viewport.height);
    let mut terminal =
        CustomTerminal::with_options_and_cursor_position(backend, Position { x: 0, y: 0 })
            .expect("terminal");
    terminal.set_viewport_area(fullscreen_viewport);
    let mut alt_saved_viewport = Some(inline_viewport);
    let mut alt_screen_depth = 1;
    let mut mouse_capture_active = true;
    let alt_screen_active = AtomicBool::new(true);

    synchronize_after_forced_restore(
        &mut terminal,
        Some(inline_viewport),
        &mut alt_saved_viewport,
        &mut alt_screen_depth,
        &mut mouse_capture_active,
        &alt_screen_active,
    );

    assert_eq!(terminal.viewport_area, inline_viewport);
    assert_eq!(alt_saved_viewport, None);
    assert_eq!(alt_screen_depth, 0);
    assert!(!mouse_capture_active);
    assert!(!alt_screen_active.load(Ordering::Relaxed));
}

#[tokio::test]
async fn forced_restore_runs_external_work_before_real_reentry_and_mouse_restore() {
    let mut tui = crate::tui::test_support::make_test_tui().expect("test tui");
    tui.enter_alt_screen().expect("initial enter");
    tui.set_mouse_capture_enabled(/*enabled*/ true)
        .expect("initial mouse capture");
    let original_depth = tui.alt_screen_depth;
    let inline_viewport = tui.alt_saved_viewport;

    synchronize_after_forced_restore(
        &mut tui.terminal,
        inline_viewport,
        &mut tui.alt_saved_viewport,
        &mut tui.alt_screen_depth,
        &mut tui.mouse_capture_active,
        &tui.alt_screen_active,
    );
    let external_work_ran = true;
    tui.restore_alt_screen_after_external(original_depth, /*mouse_capture_active*/ true)
        .expect("real re-entry and mouse restore");

    assert!(external_work_ran);
    assert!(tui.is_alt_screen_active());
    assert_eq!(tui.alt_screen_depth, original_depth);
    assert!(tui.mouse_capture_active);
}

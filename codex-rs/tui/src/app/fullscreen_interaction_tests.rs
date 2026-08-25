use super::*;
use pretty_assertions::assert_eq;

#[test]
fn fullscreen_right_click_copies_on_release_after_consuming_press() {
    assert_eq!(
        fullscreen_selection_copy_action(MouseEventKind::Down(MouseButton::Right)),
        Some(FullscreenSelectionCopyAction::ConsumePress)
    );
    assert_eq!(
        fullscreen_selection_copy_action(MouseEventKind::Up(MouseButton::Right)),
        Some(FullscreenSelectionCopyAction::CopyOnRelease)
    );
    assert_eq!(
        fullscreen_selection_copy_action(MouseEventKind::Down(MouseButton::Left)),
        None
    );
}

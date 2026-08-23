use super::*;
use crate::history_cell::OutputBlockId;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::OutputBlockKind;
use crossterm::event::KeyModifiers;
use pretty_assertions::assert_eq;

fn size() -> Size {
    Size::new(/*width*/ 80, /*height*/ 24)
}

fn mouse(kind: MouseEventKind, position: Position) -> MouseEvent {
    MouseEvent {
        kind,
        column: position.x,
        row: position.y,
        modifiers: KeyModifiers::NONE,
    }
}

fn action(name: &str) -> MouseAction {
    MouseAction::SelectPopupItem(name.to_string())
}

fn state_with_region(region: MouseHitRegion) -> MouseInteractionState {
    let mut state = MouseInteractionState::default();
    let mut map = MouseHitMap::new(/*frame_id*/ 1, size());
    assert!(map.push(region));
    assert_eq!(
        state.present_hit_map(map),
        HitMapUpdate::Presented {
            interaction_changed: false
        }
    );
    state
}

#[test]
fn hit_map_uses_layer_then_registration_order() {
    let mut map = MouseHitMap::new(/*frame_id*/ 7, size());
    let rect = Rect::new(
        /*x*/ 3, /*y*/ 4, /*width*/ 10, /*height*/ 2,
    );
    assert!(map.push(MouseHitRegion::click(
        rect,
        InteractionLayer::TranscriptContent,
        action("transcript"),
    )));
    assert!(map.push(MouseHitRegion::click(
        rect,
        InteractionLayer::Popup,
        action("first popup"),
    )));
    assert!(map.push(MouseHitRegion::click(
        rect,
        InteractionLayer::Popup,
        action("last popup"),
    )));

    assert_eq!(
        map.hit_at(Position::new(/*x*/ 4, /*y*/ 5))
            .and_then(|region| region.action.as_ref()),
        Some(&action("last popup"))
    );
}

#[test]
fn hit_map_rejects_empty_and_out_of_bounds_regions() {
    let mut map = MouseHitMap::new(/*frame_id*/ 1, size());

    assert!(!map.push(MouseHitRegion::click(
        Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 0, /*height*/ 1
        ),
        InteractionLayer::Popup,
        action("empty"),
    )));
    assert!(!map.push(MouseHitRegion::click(
        Rect::new(
            /*x*/ 75, /*y*/ 0, /*width*/ 6, /*height*/ 1
        ),
        InteractionLayer::Popup,
        action("outside"),
    )));
    assert!(map.regions().is_empty());
}

#[test]
fn click_requires_release_over_the_same_stable_action() {
    let target = action("agent");
    let region = MouseHitRegion::click(
        Rect::new(
            /*x*/ 10, /*y*/ 5, /*width*/ 8, /*height*/ 1,
        ),
        InteractionLayer::AgentStrip,
        target.clone(),
    );
    let mut state = state_with_region(region);

    let down = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 11, /*y*/ 5),
        ),
    );
    assert!(down.consumed);
    assert_eq!(state.pressed_action(), Some(&target));

    let up = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Up(MouseButton::Left),
            Position::new(/*x*/ 30, /*y*/ 5),
        ),
    );
    assert_eq!(
        up,
        MouseEventResult {
            consumed: true,
            interaction_changed: true,
            stale_frame: false,
            gesture: None,
        }
    );
    assert_eq!(state.pressed_action(), None);
}

#[test]
fn release_far_from_press_does_not_click_without_motion_events() {
    let region = MouseHitRegion::click(
        Rect::new(
            /*x*/ 10, /*y*/ 5, /*width*/ 20, /*height*/ 1,
        ),
        InteractionLayer::AgentStrip,
        action("wide target"),
    );
    let mut state = state_with_region(region);

    state.handle_event(
        size(),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 11, /*y*/ 5),
        ),
    );
    let up = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Up(MouseButton::Left),
            Position::new(/*x*/ 20, /*y*/ 5),
        ),
    );

    assert_eq!(up.gesture, None);
    assert!(up.consumed);
}

#[test]
fn output_block_actions_are_qualified_by_thread() {
    let key = OutputBlockKey::new(OutputBlockKind::Exec, "call-1");

    assert_ne!(
        MouseAction::ToggleOutputBlock(OutputBlockId::new(thread_id(/*value*/ 1), key.clone(),)),
        MouseAction::ToggleOutputBlock(OutputBlockId::new(thread_id(/*value*/ 2), key)),
    );
}

fn thread_id(value: u128) -> ThreadId {
    ThreadId::from_u128(value)
}

#[test]
fn stable_target_survives_a_new_presented_frame() {
    let target = action("agent");
    let rect = Rect::new(
        /*x*/ 10, /*y*/ 5, /*width*/ 8, /*height*/ 1,
    );
    let mut state = state_with_region(MouseHitRegion::click(
        rect,
        InteractionLayer::AgentStrip,
        target.clone(),
    ));
    state.handle_event(
        size(),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 11, /*y*/ 5),
        ),
    );

    let mut next_map = MouseHitMap::new(/*frame_id*/ 2, size());
    next_map.push(MouseHitRegion::click(
        rect,
        InteractionLayer::AgentStrip,
        target.clone(),
    ));
    assert_eq!(
        state.present_hit_map(next_map),
        HitMapUpdate::Presented {
            interaction_changed: false
        }
    );

    let up = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Up(MouseButton::Left),
            Position::new(/*x*/ 11, /*y*/ 5),
        ),
    );
    assert_eq!(
        up.gesture,
        Some(MouseGesture::Click {
            action: target,
            position: Position::new(/*x*/ 11, /*y*/ 5),
            count: 1,
            modifiers: KeyModifiers::NONE,
        })
    );
}

#[test]
fn disappeared_or_relayered_target_cancels_press() {
    let target = action("agent");
    let rect = Rect::new(
        /*x*/ 10, /*y*/ 5, /*width*/ 8, /*height*/ 1,
    );
    let mut state = state_with_region(MouseHitRegion::click(
        rect,
        InteractionLayer::AgentStrip,
        target.clone(),
    ));
    state.handle_event(
        size(),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 11, /*y*/ 5),
        ),
    );

    let mut next_map = MouseHitMap::new(/*frame_id*/ 2, size());
    next_map.push(MouseHitRegion::click(
        rect,
        InteractionLayer::ModalOverlay,
        target,
    ));
    assert_eq!(
        state.present_hit_map(next_map),
        HitMapUpdate::Presented {
            interaction_changed: true
        }
    );
    assert_eq!(state.pressed_action(), None);
}

#[test]
fn stale_frame_and_resize_events_do_not_activate_targets() {
    let mut state = state_with_region(MouseHitRegion::click(
        Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 10, /*height*/ 1,
        ),
        InteractionLayer::AgentStrip,
        action("agent"),
    ));
    let now = Instant::now();

    let stale = state.handle_event_for_frame(
        /*frame_id*/ 0,
        size(),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 1, /*y*/ 0),
        ),
        now,
    );
    assert!(stale.stale_frame);
    assert!(!stale.consumed);

    let resized = state.handle_event_for_frame(
        /*frame_id*/ 1,
        Size::new(/*width*/ 100, /*height*/ 24),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 1, /*y*/ 0),
        ),
        now,
    );
    assert!(resized.stale_frame);
    assert_eq!(state.frame_id(), None);
}

#[test]
fn explicit_size_invalidation_and_surface_change_clear_interaction_state() {
    let target = action("target");
    let mut state = state_with_region(MouseHitRegion::click(
        Rect::new(
            /*x*/ 1, /*y*/ 1, /*width*/ 8, /*height*/ 1,
        ),
        InteractionLayer::Popup,
        target.clone(),
    ));
    assert_eq!(state.mode(), MouseMode::Full);
    assert!(!state.invalidate_for_size(size()));

    state.handle_event(
        size(),
        mouse(MouseEventKind::Moved, Position::new(/*x*/ 2, /*y*/ 1)),
    );
    state.handle_event(
        size(),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 2, /*y*/ 1),
        ),
    );
    assert_eq!(state.hovered_action(), Some(&target));
    assert_eq!(state.pressed_action(), Some(&target));
    assert!(state.cancel_interaction());
    assert_eq!(state.hovered_action(), None);
    assert_eq!(state.pressed_action(), None);

    assert!(state.invalidate_for_size(Size::new(/*width*/ 100, /*height*/ 24)));
    assert_eq!(state.frame_id(), None);
}

#[test]
fn drag_crosses_threshold_and_emits_start_updates_and_end() {
    let target = MouseAction::ScrollbarThumb;
    let mut state = state_with_region(MouseHitRegion::click_and_drag(
        Rect::new(
            /*x*/ 70, /*y*/ 2, /*width*/ 1, /*height*/ 10,
        ),
        InteractionLayer::TranscriptChrome,
        target.clone(),
    ));
    state.handle_event(
        size(),
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(/*x*/ 70, /*y*/ 3),
        ),
    );

    let below_threshold = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Drag(MouseButton::Left),
            Position::new(/*x*/ 70, /*y*/ 4),
        ),
    );
    assert_eq!(below_threshold.gesture, None);

    let started = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Drag(MouseButton::Left),
            Position::new(/*x*/ 70, /*y*/ 5),
        ),
    );
    assert_eq!(
        started.gesture,
        Some(MouseGesture::DragStarted {
            action: target.clone(),
            origin: Position::new(/*x*/ 70, /*y*/ 3),
            position: Position::new(/*x*/ 70, /*y*/ 5),
        })
    );

    let dragged = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Drag(MouseButton::Left),
            Position::new(/*x*/ 70, /*y*/ 7),
        ),
    );
    assert!(matches!(
        dragged.gesture,
        Some(MouseGesture::Dragged { .. })
    ));

    let ended = state.handle_event(
        size(),
        mouse(
            MouseEventKind::Up(MouseButton::Left),
            Position::new(/*x*/ 70, /*y*/ 20),
        ),
    );
    assert_eq!(
        ended.gesture,
        Some(MouseGesture::DragEnded {
            action: target,
            origin: Position::new(/*x*/ 70, /*y*/ 3),
            position: Position::new(/*x*/ 70, /*y*/ 20),
        })
    );
}

#[test]
fn hover_changes_only_when_the_semantic_target_changes() {
    let target = action("hover");
    let mut state = state_with_region(MouseHitRegion::hover(
        Rect::new(
            /*x*/ 2, /*y*/ 2, /*width*/ 5, /*height*/ 1,
        ),
        InteractionLayer::Popup,
        target.clone(),
    ));

    let entered = state.handle_event(
        size(),
        mouse(MouseEventKind::Moved, Position::new(/*x*/ 3, /*y*/ 2)),
    );
    assert_eq!(
        entered.gesture,
        Some(MouseGesture::HoverChanged {
            action: Some(target),
            position: Position::new(/*x*/ 3, /*y*/ 2),
        })
    );
    let coalesced = state.handle_event(
        size(),
        mouse(MouseEventKind::Moved, Position::new(/*x*/ 4, /*y*/ 2)),
    );
    assert_eq!(coalesced.gesture, None);
    assert!(!coalesced.interaction_changed);

    let left = state.handle_event(
        size(),
        mouse(MouseEventKind::Moved, Position::new(/*x*/ 20, /*y*/ 2)),
    );
    assert_eq!(
        left.gesture,
        Some(MouseGesture::HoverChanged {
            action: None,
            position: Position::new(/*x*/ 20, /*y*/ 2),
        })
    );
}

#[test]
fn scroll_mode_only_routes_wheel_to_one_highest_surface() {
    let mut state = MouseInteractionState::new(MouseMode::Scroll);
    assert_eq!(state.mode(), MouseMode::Scroll);
    let mut map = MouseHitMap::new(/*frame_id*/ 1, size());
    map.push(MouseHitRegion::scroll_surface(
        Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 80, /*height*/ 20,
        ),
        InteractionLayer::TranscriptContent,
        MouseScrollTarget::Transcript,
    ));
    map.push(MouseHitRegion::scroll_surface(
        Rect::new(
            /*x*/ 10, /*y*/ 5, /*width*/ 20, /*height*/ 5,
        ),
        InteractionLayer::Popup,
        MouseScrollTarget::Popup,
    ));
    state.present_hit_map(map);

    assert_eq!(
        state
            .handle_event(
                size(),
                mouse(MouseEventKind::ScrollDown, Position::new(/*x*/ 12, /*y*/ 6),),
            )
            .gesture,
        Some(MouseGesture::Wheel {
            target: MouseScrollTarget::Popup,
            direction: MouseWheelDirection::Down,
            position: Position::new(/*x*/ 12, /*y*/ 6),
        })
    );
    assert_eq!(
        state
            .handle_event(
                size(),
                mouse(
                    MouseEventKind::Down(MouseButton::Left),
                    Position::new(/*x*/ 12, /*y*/ 6),
                )
            )
            .gesture,
        None
    );
    assert_eq!(state.pressed_action(), None);
}

#[test]
fn repeated_clicks_are_counted_by_stable_target() {
    let target = action("click target");
    let mut state = state_with_region(MouseHitRegion::click(
        Rect::new(
            /*x*/ 1, /*y*/ 1, /*width*/ 5, /*height*/ 1,
        ),
        InteractionLayer::Popup,
        target,
    ));
    let start = Instant::now();

    let click_at = |state: &mut MouseInteractionState, at: Instant| {
        state.handle_event_for_frame(
            /*frame_id*/ 1,
            size(),
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                Position::new(/*x*/ 2, /*y*/ 1),
            ),
            at,
        );
        state.handle_event_for_frame(
            /*frame_id*/ 1,
            size(),
            mouse(
                MouseEventKind::Up(MouseButton::Left),
                Position::new(/*x*/ 2, /*y*/ 1),
            ),
            at,
        )
    };

    let first = click_at(&mut state, start);
    let second = click_at(&mut state, start + Duration::from_millis(/*millis*/ 100));
    let third = click_at(&mut state, start + Duration::from_millis(/*millis*/ 200));
    assert!(matches!(
        first.gesture,
        Some(MouseGesture::Click { count: 1, .. })
    ));
    assert!(matches!(
        second.gesture,
        Some(MouseGesture::Click { count: 2, .. })
    ));
    assert!(matches!(
        third.gesture,
        Some(MouseGesture::Click { count: 3, .. })
    ));
}

//! Frame-scoped mouse hit testing and gesture recognition for fullscreen rendering.
//!
//! Rendering owns geometry. It publishes a complete [`MouseHitMap`] only after the matching
//! terminal frame is presented successfully. This module then recognizes gestures against that
//! immutable map; it never reconstructs layout from labels or transcript content.

use crate::history_cell::OutputBlockId;
use codex_protocol::ThreadId;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::layout::Size;
use std::time::Duration;
use std::time::Instant;

const DEFAULT_DRAG_THRESHOLD_CELLS: u16 = 1;
const DEFAULT_MULTI_CLICK_INTERVAL: Duration = Duration::from_millis(/*millis*/ 500);

/// Fullscreen mouse capability selected after configuration and terminal capability checks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum MouseMode {
    /// Mouse reporting is disabled and every event is left to the terminal.
    Off,
    /// Only wheel events are routed; click, drag, and hover state is disabled.
    Scroll,
    /// Wheel, click, drag, and hover gestures are routed through the hit map.
    #[default]
    Full,
}

/// Paint-order-independent interaction priority, declared from lowest to highest.
// This is the complete cross-surface contract; each frame only constructs layers that are active.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum InteractionLayer {
    Background,
    TranscriptContent,
    TranscriptChrome,
    Composer,
    AgentStrip,
    ActiveBottomView,
    Popup,
    ModalOverlay,
}

/// Stable direction used by scrollbar-track actions.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PageDirection {
    Up,
    Down,
}

/// Stable action attached to a rendered hit region.
//
// Keep geometry out of this enum. A frame may move or resize a target without changing the
// semantic action used to validate a press/release pair.
#[allow(dead_code)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum MouseAction {
    SelectAgentThread(ThreadId),
    ToggleAgentTree(ThreadId),
    OpenAgentPicker,
    FollowTranscriptBottom,
    ScrollbarTrack(PageDirection),
    ScrollbarThumb,
    SelectPopupItem(String),
    PlaceComposerCursor,
    BeginTextSelection,
    ActivateLink(String),
    OpenFilePath(String),
    ToggleOutputBlock(OutputBlockId),
}

/// Scroll owner selected from the highest applicable region under the pointer.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MouseScrollTarget {
    Transcript,
    AgentTree,
    Composer,
    ActiveBottomView,
    Popup,
    ModalOverlay,
}

/// Direction reported by a terminal wheel event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MouseWheelDirection {
    Up,
    Down,
    Left,
    Right,
}

/// Gesture behavior supported by an actionable region.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MouseRegionBehavior {
    Click,
    Drag,
    ClickAndDrag,
    HoverOnly,
}

impl MouseRegionBehavior {
    fn accepts_press(self) -> bool {
        matches!(self, Self::Click | Self::Drag | Self::ClickAndDrag)
    }

    fn accepts_click(self) -> bool {
        matches!(self, Self::Click | Self::ClickAndDrag)
    }

    fn accepts_drag(self) -> bool {
        matches!(self, Self::Drag | Self::ClickAndDrag)
    }
}

/// A rectangle emitted by layout for one logical interaction target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct MouseHitRegion {
    pub(crate) rect: Rect,
    pub(crate) layer: InteractionLayer,
    pub(crate) action: Option<MouseAction>,
    pub(crate) behavior: MouseRegionBehavior,
    pub(crate) scroll_target: Option<MouseScrollTarget>,
}

impl MouseHitRegion {
    pub(crate) fn click(rect: Rect, layer: InteractionLayer, action: MouseAction) -> Self {
        Self {
            rect,
            layer,
            action: Some(action),
            behavior: MouseRegionBehavior::Click,
            scroll_target: None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn drag(rect: Rect, layer: InteractionLayer, action: MouseAction) -> Self {
        Self {
            rect,
            layer,
            action: Some(action),
            behavior: MouseRegionBehavior::Drag,
            scroll_target: None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn click_and_drag(rect: Rect, layer: InteractionLayer, action: MouseAction) -> Self {
        Self {
            rect,
            layer,
            action: Some(action),
            behavior: MouseRegionBehavior::ClickAndDrag,
            scroll_target: None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn hover(rect: Rect, layer: InteractionLayer, action: MouseAction) -> Self {
        Self {
            rect,
            layer,
            action: Some(action),
            behavior: MouseRegionBehavior::HoverOnly,
            scroll_target: None,
        }
    }

    pub(crate) fn scroll_surface(
        rect: Rect,
        layer: InteractionLayer,
        scroll_target: MouseScrollTarget,
    ) -> Self {
        Self {
            rect,
            layer,
            action: None,
            behavior: MouseRegionBehavior::HoverOnly,
            scroll_target: Some(scroll_target),
        }
    }

    pub(crate) fn with_scroll_target(mut self, scroll_target: MouseScrollTarget) -> Self {
        self.scroll_target = Some(scroll_target);
        self
    }

    fn contains(&self, position: Position) -> bool {
        position.x >= self.rect.x
            && position.x < self.rect.right()
            && position.y >= self.rect.y
            && position.y < self.rect.bottom()
    }
}

/// Complete hit geometry for one successfully presented frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct MouseHitMap {
    pub(crate) frame_id: u64,
    pub(crate) terminal_size: Size,
    regions: Vec<MouseHitRegion>,
}

impl MouseHitMap {
    pub(crate) fn new(frame_id: u64, terminal_size: Size) -> Self {
        Self {
            frame_id,
            terminal_size,
            regions: Vec::new(),
        }
    }

    /// Registers a visible region contained by the terminal viewport.
    ///
    /// Empty or partially out-of-bounds regions indicate a layout bug and are rejected instead of
    /// creating an invisible or ambiguous click target.
    pub(crate) fn push(&mut self, region: MouseHitRegion) -> bool {
        if region.rect.is_empty() || !rect_fits_size(region.rect, self.terminal_size) {
            return false;
        }
        self.regions.push(region);
        true
    }

    pub(crate) fn extend(&mut self, regions: impl IntoIterator<Item = MouseHitRegion>) -> usize {
        regions
            .into_iter()
            .filter(|region| self.push(region.clone()))
            .count()
    }

    #[cfg(test)]
    pub(crate) fn regions(&self) -> &[MouseHitRegion] {
        &self.regions
    }

    pub(crate) fn hit_at(&self, position: Position) -> Option<&MouseHitRegion> {
        self.regions
            .iter()
            .enumerate()
            .filter(|(_, region)| region.contains(position))
            .max_by_key(|(index, region)| (region.layer, *index))
            .map(|(_, region)| region)
    }

    fn scroll_target_at(&self, position: Position) -> Option<MouseScrollTarget> {
        self.regions
            .iter()
            .enumerate()
            .filter(|(_, region)| region.contains(position) && region.scroll_target.is_some())
            .max_by_key(|(index, region)| (region.layer, *index))
            .and_then(|(_, region)| region.scroll_target)
    }

    fn contains_action(&self, layer: InteractionLayer, action: &MouseAction) -> bool {
        self.regions.iter().any(|region| {
            region.layer == layer && region.action.as_ref().is_some_and(|value| value == action)
        })
    }
}

fn rect_fits_size(rect: Rect, size: Size) -> bool {
    rect.right() <= size.width && rect.bottom() <= size.height
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MouseTarget {
    layer: InteractionLayer,
    action: MouseAction,
}

impl MouseTarget {
    fn from_region(region: &MouseHitRegion) -> Option<Self> {
        Some(Self {
            layer: region.layer,
            action: region.action.clone()?,
        })
    }
}

#[derive(Clone, Debug)]
struct PressedMouseTarget {
    target: MouseTarget,
    behavior: MouseRegionBehavior,
    button: MouseButton,
    origin: Position,
    last_position: Position,
    dragging: bool,
}

#[derive(Clone, Debug)]
struct LastClick {
    target: MouseTarget,
    button: MouseButton,
    position: Position,
    at: Instant,
    count: u8,
}

/// Semantic gesture emitted after validating a raw mouse event against the presented frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum MouseGesture {
    Click {
        action: MouseAction,
        position: Position,
        count: u8,
        modifiers: KeyModifiers,
    },
    DragStarted {
        action: MouseAction,
        origin: Position,
        position: Position,
    },
    Dragged {
        action: MouseAction,
        origin: Position,
        position: Position,
    },
    DragEnded {
        action: MouseAction,
        origin: Position,
        position: Position,
    },
    HoverChanged {
        action: Option<MouseAction>,
        position: Position,
    },
    Wheel {
        target: MouseScrollTarget,
        direction: MouseWheelDirection,
        position: Position,
    },
}

/// Result of routing one raw mouse event.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct MouseEventResult {
    pub(crate) consumed: bool,
    pub(crate) interaction_changed: bool,
    pub(crate) stale_frame: bool,
    pub(crate) gesture: Option<MouseGesture>,
}

/// Result of atomically publishing a newly presented hit map.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HitMapUpdate {
    RejectedStale,
    Presented { interaction_changed: bool },
}

/// Frame-aware press/release, drag, and hover state for fullscreen mouse input.
#[derive(Debug)]
pub(crate) struct MouseInteractionState {
    mode: MouseMode,
    presented: Option<MouseHitMap>,
    pressed: Option<PressedMouseTarget>,
    hovered: Option<MouseTarget>,
    hover_position: Option<Position>,
    last_click: Option<LastClick>,
    drag_threshold_cells: u16,
    multi_click_interval: Duration,
}

impl Default for MouseInteractionState {
    fn default() -> Self {
        Self::new(MouseMode::Full)
    }
}

impl MouseInteractionState {
    pub(crate) fn new(mode: MouseMode) -> Self {
        Self {
            mode,
            presented: None,
            pressed: None,
            hovered: None,
            hover_position: None,
            last_click: None,
            drag_threshold_cells: DEFAULT_DRAG_THRESHOLD_CELLS,
            multi_click_interval: DEFAULT_MULTI_CLICK_INTERVAL,
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn mode(&self) -> MouseMode {
        self.mode
    }

    pub(crate) fn set_mode(&mut self, mode: MouseMode) -> bool {
        if self.mode == mode {
            return false;
        }
        self.mode = mode;
        self.cancel_gesture_state()
    }

    pub(crate) fn frame_id(&self) -> Option<u64> {
        self.presented.as_ref().map(|map| map.frame_id)
    }

    pub(crate) fn hit_map(&self) -> Option<&MouseHitMap> {
        self.presented.as_ref()
    }

    pub(crate) fn hovered_action(&self) -> Option<&MouseAction> {
        self.hovered.as_ref().map(|target| &target.action)
    }

    pub(crate) fn pressed_action(&self) -> Option<&MouseAction> {
        self.pressed.as_ref().map(|pressed| &pressed.target.action)
    }

    /// Captured transcript drag coordinates survive wheel scrolling and replacement hit maps.
    pub(crate) fn transcript_selection_drag(&self) -> Option<(Position, Position)> {
        self.pressed
            .as_ref()
            .filter(|pressed| {
                pressed.dragging
                    && matches!(
                        pressed.target.action,
                        MouseAction::BeginTextSelection | MouseAction::ToggleOutputBlock(_)
                    )
            })
            .map(|pressed| (pressed.origin, pressed.last_position))
    }

    /// Publishes the hit map for a successful frame commit.
    ///
    /// Older or duplicate frame ids cannot replace the currently presented map. A valid new map
    /// reconciles semantic press and hover targets so streaming redraws do not cancel a click when
    /// the same stable action remains under the pointer.
    pub(crate) fn present_hit_map(&mut self, map: MouseHitMap) -> HitMapUpdate {
        if self
            .presented
            .as_ref()
            .is_some_and(|presented| map.frame_id <= presented.frame_id)
        {
            return HitMapUpdate::RejectedStale;
        }

        let previous_pressed = self.pressed_action().cloned();
        let previous_hovered = self.hovered_action().cloned();
        self.reconcile_pressed(&map);
        self.hovered = self
            .hover_position
            .and_then(|position| map.hit_at(position).and_then(MouseTarget::from_region));
        self.presented = Some(map);
        HitMapUpdate::Presented {
            interaction_changed: previous_pressed != self.pressed_action().cloned()
                || previous_hovered != self.hovered_action().cloned(),
        }
    }

    /// Invalidates hit geometry after resize or an out-of-band terminal transition.
    pub(crate) fn invalidate(&mut self) -> bool {
        let had_state = self.presented.take().is_some();
        self.last_click = None;
        self.hover_position = None;
        self.cancel_gesture_state() || had_state
    }

    /// Invalidates a map whose dimensions no longer match the terminal.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn invalidate_for_size(&mut self, terminal_size: Size) -> bool {
        if self
            .presented
            .as_ref()
            .is_some_and(|map| map.terminal_size != terminal_size)
        {
            return self.invalidate();
        }
        false
    }

    /// Cancels a pending press/drag and hover when the active interaction surface changes.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn cancel_interaction(&mut self) -> bool {
        self.last_click = None;
        self.cancel_gesture_state()
    }

    pub(crate) fn handle_event(
        &mut self,
        terminal_size: Size,
        event: MouseEvent,
    ) -> MouseEventResult {
        let Some(frame_id) = self.frame_id() else {
            return MouseEventResult::default();
        };
        self.handle_event_for_frame(frame_id, terminal_size, event, Instant::now())
    }

    fn handle_event_for_frame(
        &mut self,
        frame_id: u64,
        terminal_size: Size,
        event: MouseEvent,
        now: Instant,
    ) -> MouseEventResult {
        if self.mode == MouseMode::Off {
            return MouseEventResult::default();
        }
        let Some(map) = self.presented.as_ref() else {
            return MouseEventResult::default();
        };
        if map.frame_id != frame_id {
            return MouseEventResult {
                stale_frame: true,
                ..MouseEventResult::default()
            };
        }
        if map.terminal_size != terminal_size {
            let interaction_changed = self.invalidate();
            return MouseEventResult {
                interaction_changed,
                stale_frame: true,
                ..MouseEventResult::default()
            };
        }

        let position = Position::new(event.column, event.row);
        match event.kind {
            MouseEventKind::ScrollUp => self.handle_wheel(position, MouseWheelDirection::Up),
            MouseEventKind::ScrollDown => self.handle_wheel(position, MouseWheelDirection::Down),
            MouseEventKind::ScrollLeft => self.handle_wheel(position, MouseWheelDirection::Left),
            MouseEventKind::ScrollRight => self.handle_wheel(position, MouseWheelDirection::Right),
            MouseEventKind::Down(button) if self.mode == MouseMode::Full => {
                self.handle_down(position, button)
            }
            MouseEventKind::Up(button) if self.mode == MouseMode::Full => {
                self.handle_up(position, button, event.modifiers, now)
            }
            MouseEventKind::Drag(button) if self.mode == MouseMode::Full => {
                self.handle_drag(position, button)
            }
            MouseEventKind::Moved if self.mode == MouseMode::Full => self.handle_move(position),
            _ => MouseEventResult::default(),
        }
    }

    fn handle_wheel(
        &mut self,
        position: Position,
        direction: MouseWheelDirection,
    ) -> MouseEventResult {
        let target = self
            .presented
            .as_ref()
            .and_then(|map| map.scroll_target_at(position));
        let captures_transcript = self.pressed.as_ref().is_some_and(|pressed| {
            matches!(
                pressed.target.action,
                MouseAction::BeginTextSelection | MouseAction::ToggleOutputBlock(_)
            )
        });
        let target = if captures_transcript
            && !matches!(
                target,
                Some(
                    MouseScrollTarget::Popup
                        | MouseScrollTarget::ModalOverlay
                        | MouseScrollTarget::ActiveBottomView
                )
            ) {
            Some(MouseScrollTarget::Transcript)
        } else {
            target
        };
        let Some(target) = target else {
            return MouseEventResult::default();
        };
        let interaction_changed = if target == MouseScrollTarget::Transcript
            && matches!(
                direction,
                MouseWheelDirection::Up | MouseWheelDirection::Down
            )
            && let Some(pressed) = self.pressed.as_mut().filter(|pressed| {
                matches!(
                    pressed.target.action,
                    MouseAction::BeginTextSelection | MouseAction::ToggleOutputBlock(_)
                )
            }) {
            pressed.dragging = true;
            pressed.last_position = position;
            // Capture the transcript, so the source block may scroll completely offscreen.
            pressed.target.action = MouseAction::BeginTextSelection;
            pressed.behavior = MouseRegionBehavior::Drag;
            self.last_click = None;
            true
        } else {
            self.pressed.take().is_some()
        };
        MouseEventResult {
            consumed: true,
            interaction_changed,
            stale_frame: false,
            gesture: Some(MouseGesture::Wheel {
                target,
                direction,
                position,
            }),
        }
    }

    fn handle_down(&mut self, position: Position, button: MouseButton) -> MouseEventResult {
        if button != MouseButton::Left {
            return MouseEventResult::default();
        }
        let Some(region) = self
            .presented
            .as_ref()
            .and_then(|map| map.hit_at(position))
            .filter(|region| region.behavior.accepts_press())
        else {
            let interaction_changed = self.pressed.take().is_some();
            return MouseEventResult {
                interaction_changed,
                ..MouseEventResult::default()
            };
        };
        let Some(target) = MouseTarget::from_region(region) else {
            return MouseEventResult::default();
        };
        self.pressed = Some(PressedMouseTarget {
            target,
            behavior: region.behavior,
            button,
            origin: position,
            last_position: position,
            dragging: false,
        });
        MouseEventResult {
            consumed: true,
            interaction_changed: true,
            ..MouseEventResult::default()
        }
    }

    fn handle_up(
        &mut self,
        position: Position,
        button: MouseButton,
        modifiers: KeyModifiers,
        now: Instant,
    ) -> MouseEventResult {
        let Some(pressed) = self.pressed.take() else {
            return MouseEventResult::default();
        };
        if pressed.button != button {
            self.pressed = Some(pressed);
            return MouseEventResult::default();
        }

        if pressed.dragging && pressed.behavior.accepts_drag() {
            self.last_click = None;
            return MouseEventResult {
                consumed: true,
                interaction_changed: true,
                stale_frame: false,
                gesture: Some(MouseGesture::DragEnded {
                    action: pressed.target.action,
                    origin: pressed.origin,
                    position,
                }),
            };
        }

        let is_same_target = self
            .presented
            .as_ref()
            .and_then(|map| map.hit_at(position))
            .and_then(MouseTarget::from_region)
            .is_some_and(|target| target == pressed.target);
        let stayed_within_click_threshold =
            cell_distance(pressed.origin, position) <= self.drag_threshold_cells;
        if !pressed.dragging
            && stayed_within_click_threshold
            && pressed.behavior.accepts_click()
            && is_same_target
        {
            let count = self.next_click_count(&pressed.target, button, position, now);
            let action = pressed.target.action.clone();
            self.last_click = Some(LastClick {
                target: pressed.target,
                button,
                position,
                at: now,
                count,
            });
            return MouseEventResult {
                consumed: true,
                interaction_changed: true,
                stale_frame: false,
                gesture: Some(MouseGesture::Click {
                    action,
                    position,
                    count,
                    modifiers,
                }),
            };
        }

        self.last_click = None;
        MouseEventResult {
            consumed: true,
            interaction_changed: true,
            ..MouseEventResult::default()
        }
    }

    fn handle_drag(&mut self, position: Position, button: MouseButton) -> MouseEventResult {
        let Some(pressed) = self.pressed.as_mut() else {
            return MouseEventResult::default();
        };
        if pressed.button != button {
            return MouseEventResult::default();
        }

        pressed.last_position = position;
        if !pressed.dragging && cell_distance(pressed.origin, position) <= self.drag_threshold_cells
        {
            return MouseEventResult {
                consumed: true,
                ..MouseEventResult::default()
            };
        }

        if !pressed.dragging {
            pressed.dragging = true;
            self.last_click = None;
            return MouseEventResult {
                consumed: true,
                interaction_changed: true,
                stale_frame: false,
                gesture: pressed
                    .behavior
                    .accepts_drag()
                    .then(|| MouseGesture::DragStarted {
                        action: pressed.target.action.clone(),
                        origin: pressed.origin,
                        position,
                    }),
            };
        }

        MouseEventResult {
            consumed: true,
            interaction_changed: false,
            stale_frame: false,
            gesture: pressed
                .behavior
                .accepts_drag()
                .then(|| MouseGesture::Dragged {
                    action: pressed.target.action.clone(),
                    origin: pressed.origin,
                    position,
                }),
        }
    }

    fn handle_move(&mut self, position: Position) -> MouseEventResult {
        self.hover_position = Some(position);
        let hovered = self
            .presented
            .as_ref()
            .and_then(|map| map.hit_at(position))
            .and_then(MouseTarget::from_region);
        if hovered == self.hovered {
            return MouseEventResult {
                consumed: hovered.is_some(),
                ..MouseEventResult::default()
            };
        }
        self.hovered = hovered;
        MouseEventResult {
            consumed: self.hovered.is_some(),
            interaction_changed: true,
            stale_frame: false,
            gesture: Some(MouseGesture::HoverChanged {
                action: self.hovered_action().cloned(),
                position,
            }),
        }
    }

    fn reconcile_pressed(&mut self, map: &MouseHitMap) {
        let Some(pressed) = self.pressed.as_ref() else {
            return;
        };
        let target_remains = if pressed.dragging {
            map.contains_action(pressed.target.layer, &pressed.target.action)
        } else {
            map.hit_at(pressed.last_position)
                .and_then(MouseTarget::from_region)
                .is_some_and(|target| target == pressed.target)
        };
        if !target_remains {
            self.pressed = None;
        }
    }

    fn next_click_count(
        &self,
        target: &MouseTarget,
        button: MouseButton,
        position: Position,
        now: Instant,
    ) -> u8 {
        self.last_click
            .as_ref()
            .filter(|last| {
                last.target == *target
                    && last.button == button
                    && cell_distance(last.position, position) <= self.drag_threshold_cells
                    && now.saturating_duration_since(last.at) <= self.multi_click_interval
            })
            .map_or(
                /*default*/ 1,
                |last| {
                    if last.count < 3 { last.count + 1 } else { 1 }
                },
            )
    }

    fn cancel_gesture_state(&mut self) -> bool {
        let had_pressed = self.pressed.take().is_some();
        let had_hover = self.hovered.take().is_some();
        self.hover_position = None;
        had_pressed || had_hover
    }
}

fn cell_distance(first: Position, second: Position) -> u16 {
    first.x.abs_diff(second.x).max(first.y.abs_diff(second.y))
}

#[cfg(test)]
#[path = "fullscreen_mouse_tests.rs"]
mod tests;

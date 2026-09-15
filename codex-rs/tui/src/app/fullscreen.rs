//! Primary conversation rendering for the alternate-screen TUI mode.

use super::fullscreen_agent_tree::FullscreenAgentTreeState;
use super::fullscreen_copy::FullscreenCopyToast;
use super::fullscreen_mouse::HitMapUpdate;
use super::fullscreen_mouse::InteractionLayer;
use super::fullscreen_mouse::MouseAction;
use super::fullscreen_mouse::MouseHitMap;
use super::fullscreen_mouse::MouseHitRegion;
use super::fullscreen_mouse::MouseInteractionState;
use super::fullscreen_mouse::MouseMode;
use super::fullscreen_mouse::MouseWheelDirection;
use super::fullscreen_mouse::PageDirection;
use super::fullscreen_output_blocks::FullscreenOutputBlocksState;
use super::fullscreen_output_blocks::GlobalFoldMode;
use super::fullscreen_transcript_projection::FullscreenTranscriptLayout;
use super::fullscreen_viewport::FullscreenViewports;
use super::*;
use codex_protocol::config_types::TuiFullscreenOutputBlocksMode;
use codex_protocol::config_types::TuiFullscreenRepaintMode;
use codex_protocol::config_types::TuiMouseMode;
use crossterm::cursor::SetCursorStyle;
use crossterm::event::KeyModifiers;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use ratatui::style::Stylize;
use ratatui::widgets::Widget;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const WHEEL_BURST_INTERVAL: Duration = Duration::from_millis(180);
const WHEEL_ACCELERATION_STEP: f64 = 0.25;
const MAX_WHEEL_ACCELERATION_STEPS: u8 = 4;

#[derive(Debug)]
pub(super) struct FullscreenState {
    pub(super) viewports: FullscreenViewports,
    pub(super) output_blocks: FullscreenOutputBlocksState,
    pub(super) mouse: MouseInteractionState,
    pub(super) frame_id: u64,
    pub(super) rendered_output_blocks:
        HashMap<crate::history_cell::OutputBlockId, crate::history_cell::FullscreenOutputBlockMeta>,
    pub(super) rendered_output_block_rows: HashMap<crate::history_cell::OutputBlockId, usize>,
    pub(super) ordered_output_keys: Vec<crate::history_cell::OutputBlockKey>,
    pub(super) wheel_remainder: f64,
    pub(super) last_wheel: Option<(MouseWheelDirection, Instant)>,
    pub(super) wheel_acceleration_steps: u8,
    pub(super) bottom_area: Option<Rect>,
    pub(super) scrollbar: Option<FullscreenScrollbar>,
    pub(super) height_cache_key: Option<(u16, crate::history_cell::HistoryRenderMode)>,
    pub(super) height_cache: HashMap<crate::history_cell::TranscriptEntryId, usize>,
    pub(super) transcript_layout_cache: Option<(
        FullscreenTranscriptLayoutCacheKey,
        Arc<FullscreenTranscriptLayout>,
    )>,
    pub(super) selection: Option<FullscreenTranscriptSelection>,
    pub(super) transcript_snapshot: Option<FullscreenTranscriptSnapshot>,
    pub(super) composer_selection: Option<FullscreenTranscriptSelection>,
    pub(super) composer_snapshot: Option<FullscreenTranscriptSnapshot>,
    pub(super) copy_toast: FullscreenCopyToast,
    pub(super) agent_tree: FullscreenAgentTreeState,
    pub(super) agent_tree_area: Option<Rect>,
    pub(super) agent_tree_row_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct FullscreenTranscriptLayoutCacheKey {
    pub(super) width: u16,
    pub(super) render_mode: crate::history_cell::HistoryRenderMode,
    pub(super) thread_id: Option<codex_protocol::ThreadId>,
    pub(super) output_revision: u64,
}

impl Default for FullscreenState {
    fn default() -> Self {
        Self {
            viewports: FullscreenViewports::default(),
            output_blocks: FullscreenOutputBlocksState::new(GlobalFoldMode::Auto),
            mouse: MouseInteractionState::default(),
            frame_id: 0,
            rendered_output_blocks: HashMap::new(),
            rendered_output_block_rows: HashMap::new(),
            ordered_output_keys: Vec::new(),
            wheel_remainder: 0.0,
            last_wheel: None,
            wheel_acceleration_steps: 0,
            bottom_area: None,
            scrollbar: None,
            height_cache_key: None,
            height_cache: HashMap::new(),
            transcript_layout_cache: None,
            selection: None,
            transcript_snapshot: None,
            composer_selection: None,
            composer_snapshot: None,
            copy_toast: FullscreenCopyToast::default(),
            agent_tree: FullscreenAgentTreeState::default(),
            agent_tree_area: None,
            agent_tree_row_count: 0,
        }
    }
}

impl FullscreenState {
    pub(super) fn from_config(config: &Config) -> Self {
        let mut state = Self::default();
        state.configure(config);
        state
    }

    fn configure(&mut self, config: &Config) {
        self.mouse.set_mode(mouse_mode(config.tui_mouse_mode));
        self.viewports.set_auto_scroll(config.tui_auto_scroll);
        self.output_blocks =
            FullscreenOutputBlocksState::new(global_fold_mode(config.tui_fullscreen_output_blocks));
    }

    pub(super) fn reset_viewports(&mut self) {
        self.viewports.reset_all();
        self.invalidate_layout();
    }

    pub(super) fn invalidate_layout(&mut self) {
        self.mouse.invalidate();
        self.rendered_output_blocks.clear();
        self.rendered_output_block_rows.clear();
        self.ordered_output_keys.clear();
        self.bottom_area = None;
        self.scrollbar = None;
        self.height_cache.clear();
        self.height_cache_key = None;
        self.transcript_layout_cache = None;
        self.selection = None;
        self.transcript_snapshot = None;
        self.composer_selection = None;
        self.composer_snapshot = None;
        self.agent_tree_area = None;
        self.agent_tree_row_count = 0;
    }

    pub(super) fn invalidate_transcript_layout(&mut self) {
        self.transcript_layout_cache = None;
    }

    pub(super) fn next_frame_id(&mut self) -> u64 {
        self.frame_id = self.frame_id.wrapping_add(1).max(1);
        self.frame_id
    }

    pub(super) fn present_hit_map(&mut self, map: MouseHitMap) -> bool {
        matches!(
            self.mouse.present_hit_map(map),
            HitMapUpdate::Presented {
                interaction_changed: true
            }
        )
    }

    pub(super) fn wheel_rows(
        &mut self,
        direction: MouseWheelDirection,
        base_speed: f64,
        acceleration_enabled: bool,
    ) -> usize {
        self.wheel_rows_at(direction, base_speed, acceleration_enabled, Instant::now())
    }

    fn wheel_rows_at(
        &mut self,
        direction: MouseWheelDirection,
        base_speed: f64,
        acceleration_enabled: bool,
        now: Instant,
    ) -> usize {
        let same_burst = self.last_wheel.is_some_and(|(previous_direction, at)| {
            previous_direction == direction
                && now.saturating_duration_since(at) <= WHEEL_BURST_INTERVAL
        });
        if self
            .last_wheel
            .is_some_and(|(previous_direction, _)| previous_direction != direction)
        {
            self.wheel_remainder = 0.0;
        }
        self.wheel_acceleration_steps = if same_burst {
            self.wheel_acceleration_steps
                .saturating_add(1)
                .min(MAX_WHEEL_ACCELERATION_STEPS)
        } else {
            0
        };
        let multiplier = if acceleration_enabled {
            1.0 + f64::from(self.wheel_acceleration_steps) * WHEEL_ACCELERATION_STEP
        } else {
            1.0
        };
        self.wheel_remainder += base_speed * multiplier;
        let rows = self.wheel_remainder.floor() as usize;
        self.wheel_remainder -= rows as f64;
        self.last_wheel = Some((direction, now));
        rows
    }

    pub(super) fn start_selection(
        &mut self,
        origin: ratatui::layout::Position,
        position: ratatui::layout::Position,
    ) -> bool {
        let Some(snapshot) = self.transcript_snapshot.as_ref() else {
            return false;
        };
        let Some(anchor) = snapshot.point_at(origin) else {
            return false;
        };
        let Some(focus) = snapshot.point_at(position) else {
            return false;
        };
        self.selection = Some(FullscreenTranscriptSelection { anchor, focus });
        self.composer_selection = None;
        true
    }

    pub(super) fn update_selection(&mut self, position: ratatui::layout::Position) -> bool {
        let Some(snapshot) = self.transcript_snapshot.as_ref() else {
            return false;
        };
        let Some(focus) = snapshot.clamped_point_at(position) else {
            return false;
        };
        let Some(selection) = self.selection.as_mut() else {
            return false;
        };
        let changed = selection.focus != focus;
        selection.focus = focus;
        changed
    }

    pub(super) fn extend_selection(&mut self, position: ratatui::layout::Position) -> bool {
        let Some(focus) = self
            .transcript_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.point_at(position))
        else {
            return false;
        };
        let Some(selection) = self.selection.as_mut() else {
            return false;
        };
        let changed = selection.focus != focus;
        selection.focus = focus;
        changed
    }

    pub(super) fn select_word_at(&mut self, position: ratatui::layout::Position) -> bool {
        let Some(snapshot) = self.transcript_snapshot.as_ref() else {
            return false;
        };
        let Some(point) = snapshot.point_at(position) else {
            return false;
        };
        let Some(line) = snapshot
            .lines
            .get(point.row.saturating_sub(snapshot.scroll_top))
        else {
            return false;
        };
        let Some((start, end)) = word_display_range(line, point.column) else {
            return false;
        };
        self.selection = Some(FullscreenTranscriptSelection {
            anchor: FullscreenTranscriptPoint {
                row: point.row,
                column: start,
            },
            focus: FullscreenTranscriptPoint {
                row: point.row,
                column: end,
            },
        });
        self.composer_selection = None;
        true
    }

    pub(super) fn select_line_at(&mut self, position: ratatui::layout::Position) -> bool {
        let Some(snapshot) = self.transcript_snapshot.as_ref() else {
            return false;
        };
        let Some(point) = snapshot.point_at(position) else {
            return false;
        };
        let Some(line) = snapshot
            .lines
            .get(point.row.saturating_sub(snapshot.scroll_top))
        else {
            return false;
        };
        let end = u16::try_from(UnicodeWidthStr::width(line.as_str()).saturating_sub(1))
            .unwrap_or(u16::MAX);
        self.selection = Some(FullscreenTranscriptSelection {
            anchor: FullscreenTranscriptPoint {
                row: point.row,
                column: 0,
            },
            focus: FullscreenTranscriptPoint {
                row: point.row,
                column: end,
            },
        });
        self.composer_selection = None;
        true
    }

    pub(super) fn start_composer_selection(
        &mut self,
        origin: ratatui::layout::Position,
        position: ratatui::layout::Position,
    ) -> bool {
        let Some(snapshot) = self.composer_snapshot.as_ref() else {
            return false;
        };
        let Some(anchor) = snapshot.point_at(origin) else {
            return false;
        };
        let Some(focus) = snapshot.point_at(position) else {
            return false;
        };
        self.composer_selection = Some(FullscreenTranscriptSelection { anchor, focus });
        self.selection = None;
        true
    }

    pub(super) fn update_composer_selection(
        &mut self,
        position: ratatui::layout::Position,
    ) -> bool {
        let Some(focus) = self
            .composer_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.point_at(position))
        else {
            return false;
        };
        let Some(selection) = self.composer_selection.as_mut() else {
            return false;
        };
        let changed = selection.focus != focus;
        selection.focus = focus;
        changed
    }

    pub(super) fn selected_text(&self) -> Option<String> {
        if let (Some(snapshot), Some(selection)) =
            (self.composer_snapshot.as_ref(), self.composer_selection)
        {
            return snapshot.selected_text(selection);
        }
        let (Some(snapshot), Some(selection)) = (self.transcript_snapshot.as_ref(), self.selection)
        else {
            return None;
        };
        snapshot.selected_text(selection)
    }

    pub(super) fn clear_selection(&mut self) -> bool {
        let had_selection = self.selection.is_some() || self.composer_selection.is_some();
        self.selection = None;
        self.composer_selection = None;
        had_selection
    }
}

fn mouse_mode(mode: TuiMouseMode) -> MouseMode {
    match mode {
        TuiMouseMode::Full => MouseMode::Full,
        TuiMouseMode::Scroll => MouseMode::Scroll,
        TuiMouseMode::Off => MouseMode::Off,
    }
}

pub(super) fn link_activation_modifier_pressed(modifiers: KeyModifiers) -> bool {
    #[cfg(target_os = "macos")]
    {
        modifiers.contains(KeyModifiers::SUPER)
    }
    #[cfg(not(target_os = "macos"))]
    {
        modifiers.contains(KeyModifiers::CONTROL)
    }
}

fn global_fold_mode(mode: TuiFullscreenOutputBlocksMode) -> GlobalFoldMode {
    match mode {
        TuiFullscreenOutputBlocksMode::Auto => GlobalFoldMode::Auto,
        TuiFullscreenOutputBlocksMode::Collapsed => GlobalFoldMode::Collapsed,
        TuiFullscreenOutputBlocksMode::Expanded => GlobalFoldMode::Expanded,
    }
}

fn rollback_render_mode(alt_screen_active: bool) -> codex_protocol::config_types::TuiRenderMode {
    if alt_screen_active {
        codex_protocol::config_types::TuiRenderMode::Fullscreen
    } else {
        codex_protocol::config_types::TuiRenderMode::Inline
    }
}

pub(super) struct FullscreenContentRender {
    pub(super) cursor: Option<((u16, u16), SetCursorStyle)>,
    pub(super) rendered_output_blocks:
        HashMap<crate::history_cell::OutputBlockId, crate::history_cell::FullscreenOutputBlockMeta>,
    pub(super) rendered_output_block_rows: HashMap<crate::history_cell::OutputBlockId, usize>,
    pub(super) ordered_output_keys: Vec<crate::history_cell::OutputBlockKey>,
    pub(super) bottom_area: Rect,
    pub(super) scrollbar: Option<FullscreenScrollbar>,
    pub(super) transcript_snapshot: FullscreenTranscriptSnapshot,
    pub(super) composer_snapshot: Option<FullscreenTranscriptSnapshot>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct FullscreenScrollbar {
    track: Rect,
    thumb: Rect,
    content_height: usize,
    viewport_height: usize,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct FullscreenTranscriptPoint {
    pub(super) row: usize,
    pub(super) column: u16,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct FullscreenTranscriptSelection {
    pub(super) anchor: FullscreenTranscriptPoint,
    pub(super) focus: FullscreenTranscriptPoint,
}

impl FullscreenTranscriptSelection {
    pub(super) fn ordered(self) -> (FullscreenTranscriptPoint, FullscreenTranscriptPoint) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct FullscreenTranscriptSnapshot {
    pub(super) area: Rect,
    pub(super) scroll_top: usize,
    pub(super) lines: Vec<String>,
}

impl FullscreenTranscriptSnapshot {
    pub(super) fn point_at(
        &self,
        position: ratatui::layout::Position,
    ) -> Option<FullscreenTranscriptPoint> {
        if position.x < self.area.x
            || position.x >= self.area.right()
            || position.y < self.area.y
            || position.y >= self.area.bottom()
        {
            return None;
        }
        Some(FullscreenTranscriptPoint {
            row: self
                .scroll_top
                .saturating_add(usize::from(position.y.saturating_sub(self.area.y))),
            column: position.x.saturating_sub(self.area.x),
        })
    }

    pub(super) fn selected_text(&self, selection: FullscreenTranscriptSelection) -> Option<String> {
        let (start, end) = selection.ordered();
        if start.row < self.scroll_top
            || end.row >= self.scroll_top.saturating_add(self.lines.len())
        {
            return None;
        }
        let mut selected = Vec::new();
        for row in start.row..=end.row {
            let line = self.lines.get(row.saturating_sub(self.scroll_top))?;
            let start_col = if row == start.row {
                usize::from(start.column)
            } else {
                0
            };
            let end_col = if row == end.row {
                usize::from(end.column)
            } else {
                UnicodeWidthStr::width(line.as_str()).saturating_sub(1)
            };
            selected.push(text_in_display_range(line, start_col, end_col));
        }
        Some(selected.join("\n"))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum SelectionCharacterClass {
    Word,
    Whitespace,
    Punctuation,
}

fn selection_character_class(grapheme: &str) -> SelectionCharacterClass {
    if grapheme.chars().all(char::is_whitespace) {
        SelectionCharacterClass::Whitespace
    } else if grapheme
        .chars()
        .all(|character| character.is_alphanumeric() || character == '_')
    {
        SelectionCharacterClass::Word
    } else {
        SelectionCharacterClass::Punctuation
    }
}

fn word_display_range(line: &str, column: u16) -> Option<(u16, u16)> {
    let mut graphemes = Vec::new();
    let mut display_start = 0usize;
    for grapheme in UnicodeSegmentation::graphemes(line, true) {
        let width = UnicodeWidthStr::width(grapheme).max(1);
        let display_end = display_start.saturating_add(width);
        graphemes.push((
            display_start,
            display_end,
            selection_character_class(grapheme),
        ));
        display_start = display_end;
    }
    let clicked = graphemes
        .iter()
        .position(|(start, end, _)| usize::from(column) >= *start && usize::from(column) < *end)
        .or_else(|| (!graphemes.is_empty()).then_some(graphemes.len() - 1))?;
    let class = graphemes[clicked].2;
    let mut start = clicked;
    let mut end = clicked;
    while start > 0 && graphemes[start - 1].2 == class {
        start -= 1;
    }
    while end + 1 < graphemes.len() && graphemes[end + 1].2 == class {
        end += 1;
    }
    Some((
        u16::try_from(graphemes[start].0).unwrap_or(u16::MAX),
        u16::try_from(graphemes[end].1.saturating_sub(1)).unwrap_or(u16::MAX),
    ))
}

fn text_in_display_range(line: &str, start: usize, end: usize) -> String {
    let mut selected = String::new();
    let mut display_start = 0usize;
    for grapheme in UnicodeSegmentation::graphemes(line, true) {
        let display_end = display_start.saturating_add(UnicodeWidthStr::width(grapheme).max(1));
        if display_end > start && display_start <= end {
            selected.push_str(grapheme);
        }
        display_start = display_end;
        if display_start > end {
            break;
        }
    }
    selected
}

pub(super) fn render_fullscreen_scrollbar(
    area: Rect,
    content_height: usize,
    scroll_top: usize,
    buf: &mut Buffer,
    hit_map: &mut MouseHitMap,
) -> Option<FullscreenScrollbar> {
    let viewport_height = usize::from(area.height);
    if area.width < 2 || area.height < 2 || content_height <= viewport_height {
        return None;
    }
    let track = Rect::new(area.right().saturating_sub(1), area.y, 1, area.height);
    for y in track.y..track.bottom() {
        "│".dim().render(Rect::new(track.x, y, 1, 1), buf);
    }
    let thumb_height = viewport_height
        .saturating_mul(viewport_height)
        .div_ceil(content_height)
        .clamp(1, viewport_height) as u16;
    let travel = area.height.saturating_sub(thumb_height);
    let max_top = content_height.saturating_sub(viewport_height);
    let thumb_offset = if travel == 0 || max_top == 0 {
        0
    } else {
        scroll_top
            .min(max_top)
            .saturating_mul(usize::from(travel))
            .div_ceil(max_top)
            .min(usize::from(travel)) as u16
    };
    let thumb = Rect::new(
        track.x,
        track.y.saturating_add(thumb_offset),
        1,
        thumb_height,
    );
    for y in thumb.y..thumb.bottom() {
        "█".cyan().render(Rect::new(thumb.x, y, 1, 1), buf);
    }
    if thumb.y > track.y {
        hit_map.push(MouseHitRegion::click(
            Rect::new(track.x, track.y, 1, thumb.y.saturating_sub(track.y)),
            InteractionLayer::TranscriptChrome,
            MouseAction::ScrollbarTrack(PageDirection::Up),
        ));
    }
    if thumb.bottom() < track.bottom() {
        hit_map.push(MouseHitRegion::click(
            Rect::new(
                track.x,
                thumb.bottom(),
                1,
                track.bottom().saturating_sub(thumb.bottom()),
            ),
            InteractionLayer::TranscriptChrome,
            MouseAction::ScrollbarTrack(PageDirection::Down),
        ));
    }
    hit_map.push(MouseHitRegion::click_and_drag(
        thumb,
        InteractionLayer::TranscriptChrome,
        MouseAction::ScrollbarThumb,
    ));
    Some(FullscreenScrollbar {
        track,
        thumb,
        content_height,
        viewport_height,
    })
}

pub(super) fn render_fullscreen_selection(
    selection: FullscreenTranscriptSelection,
    snapshot: &FullscreenTranscriptSnapshot,
    buf: &mut Buffer,
) {
    if snapshot.area.is_empty() {
        return;
    }
    let (start, end) = selection.ordered();
    for screen_row in 0..snapshot.area.height {
        let global_row = snapshot.scroll_top.saturating_add(usize::from(screen_row));
        if global_row < start.row || global_row > end.row {
            continue;
        }
        let start_col = if global_row == start.row {
            start.column
        } else {
            0
        };
        let end_col = if global_row == end.row {
            end.column
        } else {
            snapshot.area.width.saturating_sub(1)
        };
        for column in
            start_col.min(snapshot.area.width)..=end_col.min(snapshot.area.width.saturating_sub(1))
        {
            let cell = &mut buf[(
                snapshot.area.x.saturating_add(column),
                snapshot.area.y.saturating_add(screen_row),
            )];
            cell.modifier.insert(Modifier::REVERSED);
        }
    }
}

pub(super) fn register_fullscreen_link_regions(
    area: Rect,
    buf: &Buffer,
    hit_map: &mut MouseHitMap,
) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let symbol = buf[(x, y)].symbol();
            let Some((destination, visible)) = crate::custom_terminal::osc8_hyperlink_parts(symbol)
            else {
                continue;
            };
            let Some(action) = safe_link_mouse_action(destination) else {
                continue;
            };
            let width = crate::width::display_width(visible)
                .max(1)
                .min(usize::from(area.right().saturating_sub(x))) as u16;
            hit_map.push(MouseHitRegion::click(
                Rect::new(x, y, width, 1),
                InteractionLayer::TranscriptContent,
                action,
            ));
        }
    }
}

fn safe_link_mouse_action(destination: &str) -> Option<MouseAction> {
    let url = url::Url::parse(destination).ok()?;
    match url.scheme() {
        "http" | "https" => Some(MouseAction::ActivateLink(destination.to_string())),
        "file" => {
            if url
                .host_str()
                .is_some_and(|host| !host.is_empty() && !host.eq_ignore_ascii_case("localhost"))
            {
                return None;
            }
            Some(MouseAction::OpenFilePath(destination.to_string()))
        }
        _ => None,
    }
}

impl FullscreenScrollbar {
    pub(super) fn top_for_position(self, row: u16) -> usize {
        let max_top = self.content_height.saturating_sub(self.viewport_height);
        let travel = self.track.height.saturating_sub(self.thumb.height);
        if travel == 0 || max_top == 0 {
            return 0;
        }
        let relative = row
            .saturating_sub(self.track.y)
            .saturating_sub(self.thumb.height / 2)
            .min(travel);
        usize::from(relative)
            .saturating_mul(max_top)
            .div_ceil(usize::from(travel))
            .min(max_top)
    }
}

impl App {
    pub(super) fn fullscreen_enabled(&self) -> bool {
        self.config.tui_render_mode == codex_protocol::config_types::TuiRenderMode::Fullscreen
    }

    pub(super) fn reset_fullscreen_viewport(&mut self) {
        self.fullscreen.reset_viewports();
    }

    pub(super) fn reflow_fullscreen_viewport(&mut self) {
        self.fullscreen.invalidate_layout();
    }

    pub(super) async fn handle_tui_render_mode_request(
        &mut self,
        tui: &mut tui::Tui,
        app_server: &AppServerSession,
        mode: Option<codex_protocol::config_types::TuiRenderMode>,
    ) {
        let Some(mode) = mode else {
            self.chat_widget.add_info_message(
                format!(
                    "Current TUI renderer: {} · mouse: {} · repaint: {} · output blocks: {}",
                    self.config.tui_render_mode,
                    self.config.tui_mouse_mode,
                    self.config.tui_fullscreen_repaint,
                    self.config.tui_fullscreen_output_blocks,
                ),
                Some("Use /tui fullscreen or /tui inline to switch.".to_string()),
            );
            return;
        };
        if mode == self.config.tui_render_mode {
            self.chat_widget.add_info_message(
                format!("TUI renderer is already {mode}."),
                /*hint*/ None,
            );
            return;
        }
        if mode == codex_protocol::config_types::TuiRenderMode::Fullscreen
            && !tui.is_alt_screen_enabled()
        {
            self.chat_widget.add_error_message(
                "Fullscreen rendering is disabled by --no-alt-screen or tui.alternate_screen=never."
                    .to_string(),
            );
            return;
        }
        if mode == codex_protocol::config_types::TuiRenderMode::Fullscreen
            && let Some(reason) = crate::fullscreen_compatibility_fallback_reason()
        {
            self.chat_widget.add_error_message(format!(
                "Fullscreen rendering is unavailable in this terminal: {reason}"
            ));
            return;
        }

        let edit = crate::config_update::replace_config_value(
            "tui.render_mode",
            serde_json::json!(mode.to_string()),
        );
        let write_response =
            match crate::config_update::write_config_batch(app_server.request_handle(), vec![edit])
                .await
            {
                Ok(response) => response,
                Err(err) => {
                    self.chat_widget
                        .add_error_message(format!("Failed to save TUI renderer: {err}"));
                    return;
                }
            };
        if write_response.status == WriteStatus::OkOverridden {
            self.chat_widget.add_error_message(
                "The TUI renderer preference was saved but is overridden by a higher-priority config layer."
                    .to_string(),
            );
            return;
        }

        self.config.tui_render_mode = mode;
        self.reset_fullscreen_viewport();
        match mode {
            codex_protocol::config_types::TuiRenderMode::Fullscreen => {
                crate::fullscreen_startup_health::clear_for_explicit_retry(
                    self.config.codex_home.as_path(),
                );
                crate::fullscreen_startup_health::mark_starting(self.config.codex_home.as_path());
                tui.set_fullscreen_repaint_mode(self.config.tui_fullscreen_repaint);
                tui.clear_pending_history_lines();
                if let Err(err) = tui.enter_alt_screen() {
                    self.rollback_failed_fullscreen_transition(tui, app_server)
                        .await;
                    self.chat_widget
                        .add_error_message(format!("Failed to enter fullscreen rendering: {err}"));
                    return;
                }
                let mouse_capture_enabled =
                    !matches!(self.config.tui_mouse_mode, TuiMouseMode::Off);
                if let Err(err) = tui.set_mouse_capture_enabled(mouse_capture_enabled) {
                    self.rollback_failed_fullscreen_transition(tui, app_server)
                        .await;
                    self.chat_widget.add_error_message(format!(
                        "Failed to enable fullscreen mouse reporting: {err}"
                    ));
                    return;
                }
                let screen_size = tui.terminal.last_known_screen_size;
                if let Err(err) = self.render_fullscreen_chat_frame(tui, screen_size) {
                    self.rollback_failed_fullscreen_transition(tui, app_server)
                        .await;
                    self.chat_widget.add_error_message(format!(
                        "Failed to present the first fullscreen frame: {err}"
                    ));
                    return;
                }
            }
            codex_protocol::config_types::TuiRenderMode::Inline => {
                tui.set_fullscreen_repaint_mode(TuiFullscreenRepaintMode::Auto);
                if let Err(err) = tui.leave_alt_screen() {
                    self.config.tui_render_mode =
                        codex_protocol::config_types::TuiRenderMode::Fullscreen;
                    tui.set_fullscreen_repaint_mode(self.config.tui_fullscreen_repaint);
                    let _ = tui.set_mouse_capture_enabled(!matches!(
                        self.config.tui_mouse_mode,
                        TuiMouseMode::Off
                    ));
                    self.restore_saved_tui_render_mode(
                        app_server,
                        codex_protocol::config_types::TuiRenderMode::Fullscreen,
                    )
                    .await;
                    self.chat_widget
                        .add_error_message(format!("Failed to leave fullscreen rendering: {err}"));
                    return;
                }
                let width = self
                    .chat_widget
                    .history_wrap_width(tui.terminal.last_known_screen_size.width);
                let lines = self.render_transcript_lines_for_reflow(width).lines;
                tui.insert_history_hyperlink_lines_with_wrap_policy(
                    lines,
                    self.history_line_wrap_policy(),
                );
            }
        }
        self.chat_widget.add_info_message(
            format!("Switched TUI renderer to {mode}."),
            /*hint*/ None,
        );
        tui.frame_requester().schedule_frame();
    }

    async fn rollback_failed_fullscreen_transition(
        &mut self,
        tui: &mut tui::Tui,
        app_server: &AppServerSession,
    ) {
        let leave_result = tui.leave_alt_screen();
        let recovered_mode = rollback_render_mode(tui.is_alt_screen_active());
        self.config.tui_render_mode = recovered_mode;
        match recovered_mode {
            codex_protocol::config_types::TuiRenderMode::Fullscreen => {
                tui.set_fullscreen_repaint_mode(self.config.tui_fullscreen_repaint);
                let _ = tui.set_mouse_capture_enabled(!matches!(
                    self.config.tui_mouse_mode,
                    TuiMouseMode::Off
                ));
                if let Err(err) = leave_result {
                    self.chat_widget.add_error_message(format!(
                        "Failed to restore inline terminal state; remaining in fullscreen: {err}"
                    ));
                }
            }
            codex_protocol::config_types::TuiRenderMode::Inline => {
                tui.set_fullscreen_repaint_mode(TuiFullscreenRepaintMode::Auto);
                self.restore_saved_tui_render_mode(app_server, recovered_mode)
                    .await;
            }
        }
    }

    async fn restore_saved_tui_render_mode(
        &mut self,
        app_server: &AppServerSession,
        mode: codex_protocol::config_types::TuiRenderMode,
    ) {
        let edit = crate::config_update::replace_config_value(
            "tui.render_mode",
            serde_json::json!(mode.to_string()),
        );
        if let Err(err) =
            crate::config_update::write_config_batch(app_server.request_handle(), vec![edit]).await
        {
            tracing::warn!(error = %err, %mode, "failed to restore saved TUI render mode");
            self.chat_widget.add_error_message(format!(
                "Failed to restore the saved TUI renderer after terminal setup failed: {err}"
            ));
        }
    }
}

#[cfg(test)]
#[path = "fullscreen_tests.rs"]
mod tests;

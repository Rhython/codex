//! Pure model, responsive layout, and rendering for the fullscreen agent strip.
//!
//! Thread lifecycle remains owned by [`super::agent_navigation::AgentNavigationState`]. This
//! module derives a compact presentation from that state and emits exact absolute hit rectangles
//! alongside the rendered line.

use super::agent_navigation::AgentNavigationState;
use super::fullscreen_mouse::InteractionLayer;
use super::fullscreen_mouse::MouseAction;
use super::fullscreen_mouse::MouseHitRegion;
use super::fullscreen_mouse::MouseScrollTarget;
use codex_protocol::ThreadId;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::text::Span;
use ratatui::widgets::Widget;
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const STRIP_PREFIX: &str = "Agents  ";
const ITEM_SEPARATOR: &str = "  ";
const ELLIPSIS: &str = "…";

/// Semantic liveness or attention state rendered beside an agent.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AgentStripStatus {
    Running,
    Waiting,
    NeedsAttention,
    Failed,
    Stopped,
    Closed,
}

impl AgentStripStatus {
    fn is_always_visible(self) -> bool {
        matches!(self, Self::Running | Self::NeedsAttention | Self::Failed)
    }

    fn is_priority(self) -> bool {
        matches!(self, Self::NeedsAttention | Self::Failed)
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Running => "●",
            Self::Waiting => "◌",
            Self::NeedsAttention => "!",
            Self::Failed => "×",
            Self::Stopped => "○",
            Self::Closed => "•",
        }
    }
}

/// Stable identity of the primary and currently displayed threads.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct AgentStripIdentity {
    pub(crate) primary_thread_id: Option<ThreadId>,
    pub(crate) displayed_thread_id: Option<ThreadId>,
}

/// One stable-order source row used to build the strip model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AgentStripSource {
    pub(crate) thread_id: ThreadId,
    pub(crate) agent_nickname: Option<String>,
    pub(crate) agent_role: Option<String>,
    pub(crate) agent_path: Option<String>,
    pub(crate) status: AgentStripStatus,
    pub(crate) is_displayed: bool,
    pub(crate) is_primary: bool,
}

/// Render-ready item with stable identity and labels for both responsive tiers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AgentStripItem {
    pub(crate) thread_id: ThreadId,
    pub(crate) label: String,
    pub(crate) compact_label: String,
    pub(crate) status: AgentStripStatus,
    pub(crate) is_displayed: bool,
    pub(crate) is_primary: bool,
}

/// Filtered agent-strip model in canonical keyboard/picker traversal order.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct AgentStripModel {
    items: Vec<AgentStripItem>,
}

impl AgentStripModel {
    /// Derives the model while allowing the owner to overlay attention or failure status.
    ///
    /// `resolve_status` receives the normal liveness state. It should only override that value
    /// from authoritative UI state, such as a pending approval associated with the thread id.
    pub(crate) fn from_navigation_with_status(
        navigation: &AgentNavigationState,
        identity: AgentStripIdentity,
        mut resolve_status: impl FnMut(ThreadId, AgentStripStatus) -> AgentStripStatus,
    ) -> Self {
        let sources = navigation
            .ordered_threads()
            .into_iter()
            .map(|(thread_id, entry)| {
                let status = if entry.is_closed {
                    AgentStripStatus::Closed
                } else if entry.is_running {
                    AgentStripStatus::Running
                } else if navigation.is_stopped(thread_id) {
                    AgentStripStatus::Stopped
                } else {
                    AgentStripStatus::Waiting
                };
                AgentStripSource {
                    thread_id,
                    agent_nickname: entry.agent_nickname.clone(),
                    agent_role: entry.agent_role.clone(),
                    agent_path: entry.agent_path.clone(),
                    status: resolve_status(thread_id, status),
                    is_displayed: identity.displayed_thread_id == Some(thread_id),
                    is_primary: identity.primary_thread_id == Some(thread_id),
                }
            });
        Self::from_sources(sources)
    }

    /// Builds a model from first-seen sources, preserving their stable order after hoisting Main.
    pub(crate) fn from_sources(sources: impl IntoIterator<Item = AgentStripSource>) -> Self {
        let mut seen = HashSet::new();
        let mut subagent_ordinal = 0usize;
        let mut items = sources
            .into_iter()
            .filter(|source| seen.insert(source.thread_id))
            .filter_map(|source| {
                let fallback_ordinal = if source.is_primary {
                    0
                } else {
                    subagent_ordinal = subagent_ordinal.saturating_add(/*rhs*/ 1);
                    subagent_ordinal
                };
                let is_candidate =
                    source.is_primary || source.is_displayed || source.status.is_always_visible();
                is_candidate.then(|| item_from_source(source, fallback_ordinal))
            })
            .collect::<Vec<_>>();

        if let Some(primary_index) = items.iter().position(|item| item.is_primary) {
            let primary = items.remove(primary_index);
            items.insert(/*index*/ 0, primary);
        }
        Self { items }
    }

    #[cfg(test)]
    pub(crate) fn items(&self) -> &[AgentStripItem] {
        &self.items
    }

    /// The strip does not consume a row until at least one subagent is a visible candidate.
    pub(crate) fn is_visible(&self) -> bool {
        self.items.iter().any(|item| !item.is_primary)
    }
}

fn item_from_source(source: AgentStripSource, fallback_ordinal: usize) -> AgentStripItem {
    let compact_label = if source.is_primary {
        "Main".to_string()
    } else {
        source
            .agent_path
            .as_deref()
            .and_then(agent_path_tail)
            .or_else(|| clean_label(source.agent_nickname.as_deref()))
            .or_else(|| clean_label(source.agent_role.as_deref()))
            .unwrap_or_else(|| format!("Agent {fallback_ordinal}"))
    };
    let role = clean_label(source.agent_role.as_deref());
    let label = if source.is_primary {
        compact_label.clone()
    } else if let Some(role) = role.filter(|role| role != &compact_label) {
        format!("{compact_label} [{role}]")
    } else {
        compact_label.clone()
    };
    AgentStripItem {
        thread_id: source.thread_id,
        label,
        compact_label,
        status: source.status,
        is_displayed: source.is_displayed,
        is_primary: source.is_primary,
    }
}

fn agent_path_tail(path: &str) -> Option<String> {
    clean_label(
        path.rsplit(['/', '\\'])
            .find(|segment| !segment.trim().is_empty()),
    )
}

fn clean_label(label: Option<&str>) -> Option<String> {
    let label = label?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!label.is_empty()).then_some(label)
}

/// Visual interaction state sampled while constructing a complete logical frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AgentStripVisualState<'a> {
    pub(crate) hovered_action: Option<&'a MouseAction>,
    pub(crate) pressed_action: Option<&'a MouseAction>,
    pub(crate) pending_thread_id: Option<ThreadId>,
}

/// Responsive tier selected for diagnostics and snapshot assertions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AgentStripLayoutMode {
    Full,
    Compact,
    Overflow,
    Summary,
}

/// One complete rendered strip line and the exact regions generated from it.
#[derive(Clone, Debug)]
pub(crate) struct AgentStripLayout {
    area: Rect,
    line: Line<'static>,
    hit_regions: Vec<MouseHitRegion>,
    #[cfg_attr(not(test), allow(dead_code))]
    visible_thread_ids: Vec<ThreadId>,
    #[cfg_attr(not(test), allow(dead_code))]
    hidden_count: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    mode: AgentStripLayoutMode,
}

impl AgentStripLayout {
    pub(crate) fn render(&self, buf: &mut Buffer) {
        self.line.clone().render(self.area, buf);
    }

    pub(crate) fn hit_regions(&self) -> &[MouseHitRegion] {
        &self.hit_regions
    }

    #[cfg(test)]
    pub(crate) fn visible_thread_ids(&self) -> &[ThreadId] {
        &self.visible_thread_ids
    }

    #[cfg(test)]
    pub(crate) fn hidden_count(&self) -> usize {
        self.hidden_count
    }

    #[cfg(test)]
    pub(crate) fn mode(&self) -> AgentStripLayoutMode {
        self.mode
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LabelTier {
    Full,
    Compact,
}

#[derive(Debug, Eq, PartialEq)]
enum LayoutPlan {
    Items {
        mode: AgentStripLayoutMode,
        tier: LabelTier,
        visible_indices: Vec<usize>,
        hidden_count: usize,
    },
    Summary,
}

/// Produces a one-row strip layout, or `None` when only Main would be shown.
pub(crate) fn layout_agent_strip(
    model: &AgentStripModel,
    area: Rect,
    visual: AgentStripVisualState<'_>,
) -> Option<AgentStripLayout> {
    if !model.is_visible() || area.is_empty() {
        return None;
    }
    let row_area = Rect::new(area.x, area.y, area.width, /*height*/ 1);
    match choose_layout(model, usize::from(row_area.width)) {
        LayoutPlan::Items {
            mode,
            tier,
            visible_indices,
            hidden_count,
        } => Some(layout_items(
            model,
            row_area,
            visual,
            mode,
            tier,
            &visible_indices,
            hidden_count,
        )),
        LayoutPlan::Summary => layout_summary(model, row_area, visual),
    }
}

fn choose_layout(model: &AgentStripModel, available_width: usize) -> LayoutPlan {
    let all_indices = (0..model.items.len()).collect::<Vec<_>>();
    if items_width(
        model,
        &all_indices,
        LabelTier::Full,
        /*hidden_count*/ 0,
    ) <= available_width
    {
        return LayoutPlan::Items {
            mode: AgentStripLayoutMode::Full,
            tier: LabelTier::Full,
            visible_indices: all_indices,
            hidden_count: 0,
        };
    }
    if items_width(
        model,
        &all_indices,
        LabelTier::Compact,
        /*hidden_count*/ 0,
    ) <= available_width
    {
        return LayoutPlan::Items {
            mode: AgentStripLayoutMode::Compact,
            tier: LabelTier::Compact,
            visible_indices: all_indices,
            hidden_count: 0,
        };
    }

    let mut visible_indices = model
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            (item.is_primary || item.is_displayed || item.status.is_priority()).then_some(index)
        })
        .collect::<Vec<_>>();
    let required_hidden_count = model.items.len().saturating_sub(visible_indices.len());
    if items_width(
        model,
        &visible_indices,
        LabelTier::Compact,
        required_hidden_count,
    ) > available_width
    {
        return LayoutPlan::Summary;
    }

    for index in 0..model.items.len() {
        if visible_indices.contains(&index) {
            continue;
        }
        let insertion_index = visible_indices.partition_point(|visible| *visible < index);
        visible_indices.insert(insertion_index, index);
        let hidden_count = model.items.len().saturating_sub(visible_indices.len());
        if items_width(model, &visible_indices, LabelTier::Compact, hidden_count) > available_width
        {
            visible_indices.remove(insertion_index);
        }
    }

    let hidden_count = model.items.len().saturating_sub(visible_indices.len());
    LayoutPlan::Items {
        mode: AgentStripLayoutMode::Overflow,
        tier: LabelTier::Compact,
        visible_indices,
        hidden_count,
    }
}

fn items_width(
    model: &AgentStripModel,
    visible_indices: &[usize],
    tier: LabelTier,
    hidden_count: usize,
) -> usize {
    let item_width = visible_indices
        .iter()
        .map(|index| rendered_item_width(&model.items[*index], tier))
        .sum::<usize>();
    let segment_count = visible_indices.len() + usize::from(hidden_count > 0);
    UnicodeWidthStr::width(STRIP_PREFIX)
        + item_width
        + if hidden_count.gt(/*other*/ &0) {
            UnicodeWidthStr::width(format!("+{hidden_count}").as_str())
        } else {
            0
        }
        + segment_count.saturating_sub(/*rhs*/ 1) * UnicodeWidthStr::width(ITEM_SEPARATOR)
}

fn rendered_item_width(item: &AgentStripItem, tier: LabelTier) -> usize {
    let label = item_label(item, tier);
    UnicodeWidthStr::width(item.status.symbol())
        + 1
        + UnicodeWidthStr::width(label)
        + if item.is_displayed { 2 } else { 0 }
}

fn item_label(item: &AgentStripItem, tier: LabelTier) -> &str {
    match tier {
        LabelTier::Full => &item.label,
        LabelTier::Compact => &item.compact_label,
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_items(
    model: &AgentStripModel,
    area: Rect,
    visual: AgentStripVisualState<'_>,
    mode: AgentStripLayoutMode,
    tier: LabelTier,
    visible_indices: &[usize],
    hidden_count: usize,
) -> AgentStripLayout {
    let mut spans = vec![STRIP_PREFIX.dim()];
    let mut hit_regions = Vec::new();
    let mut visible_thread_ids = Vec::new();
    let mut x = area.x.saturating_add(display_width_u16(STRIP_PREFIX));
    for (visible_position, index) in visible_indices.iter().copied().enumerate() {
        if visible_position > 0 {
            spans.push(ITEM_SEPARATOR.into());
            x = x.saturating_add(display_width_u16(ITEM_SEPARATOR));
        }
        let item = &model.items[index];
        let action = MouseAction::SelectAgentThread(item.thread_id);
        let rendered_width = rendered_item_width(item, tier) as u16;
        let hovered = visual.hovered_action == Some(&action);
        let pressed = visual.pressed_action == Some(&action);
        spans.extend(item_spans(
            item,
            tier,
            hovered,
            pressed,
            visual.pending_thread_id,
        ));
        hit_regions.push(
            MouseHitRegion::click(
                Rect::new(x, area.y, rendered_width, /*height*/ 1),
                InteractionLayer::AgentStrip,
                action,
            )
            .with_scroll_target(MouseScrollTarget::Transcript),
        );
        visible_thread_ids.push(item.thread_id);
        x = x.saturating_add(rendered_width);
    }

    if hidden_count > 0 {
        if !visible_indices.is_empty() {
            spans.push(ITEM_SEPARATOR.into());
            x = x.saturating_add(display_width_u16(ITEM_SEPARATOR));
        }
        let overflow = format!("+{hidden_count}");
        let action = MouseAction::OpenAgentPicker;
        let hovered = visual.hovered_action == Some(&action);
        let pressed = visual.pressed_action == Some(&action);
        spans.push(interaction_style(overflow.clone().cyan(), hovered, pressed));
        let overflow_width = display_width_u16(&overflow);
        hit_regions.push(
            MouseHitRegion::click(
                Rect::new(x, area.y, overflow_width, /*height*/ 1),
                InteractionLayer::AgentStrip,
                action,
            )
            .with_scroll_target(MouseScrollTarget::Transcript),
        );
    }

    AgentStripLayout {
        area,
        line: spans.into(),
        hit_regions,
        visible_thread_ids,
        hidden_count,
        mode,
    }
}

fn layout_summary(
    model: &AgentStripModel,
    area: Rect,
    visual: AgentStripVisualState<'_>,
) -> Option<AgentStripLayout> {
    let subagent_count = model.items.iter().filter(|item| !item.is_primary).count();
    let displayed_label = model
        .items
        .iter()
        .find(|item| item.is_displayed)
        .map(|item| item.compact_label.as_str());
    let summary = displayed_label.map_or_else(
        || format!("Agents {subagent_count}"),
        |label| format!("Agents {subagent_count} · {label}"),
    );
    let summary = truncate_to_width(&summary, usize::from(area.width));
    if summary.is_empty() {
        return None;
    }
    let action = MouseAction::OpenAgentPicker;
    let hovered = visual.hovered_action == Some(&action);
    let pressed = visual.pressed_action == Some(&action);
    let span = interaction_style(summary.clone().cyan(), hovered, pressed);
    let hit_region = MouseHitRegion::click(
        Rect::new(
            area.x,
            area.y,
            display_width_u16(&summary),
            /*height*/ 1,
        ),
        InteractionLayer::AgentStrip,
        action,
    )
    .with_scroll_target(MouseScrollTarget::Transcript);
    Some(AgentStripLayout {
        area,
        line: vec![span].into(),
        hit_regions: vec![hit_region],
        visible_thread_ids: Vec::new(),
        hidden_count: model.items.len(),
        mode: AgentStripLayoutMode::Summary,
    })
}

fn item_spans(
    item: &AgentStripItem,
    tier: LabelTier,
    hovered: bool,
    pressed: bool,
    pending_thread_id: Option<ThreadId>,
) -> Vec<Span<'static>> {
    let pending = pending_thread_id == Some(item.thread_id);
    let mut spans = Vec::new();
    if item.is_displayed {
        spans.push(interaction_style("[".cyan().bold(), hovered, pressed));
    }
    let symbol = match item.status {
        AgentStripStatus::Running => item.status.symbol().green(),
        AgentStripStatus::NeedsAttention => item.status.symbol().cyan().bold(),
        AgentStripStatus::Failed => item.status.symbol().red().bold(),
        AgentStripStatus::Waiting | AgentStripStatus::Stopped | AgentStripStatus::Closed => {
            item.status.symbol().dim()
        }
    };
    spans.push(interaction_style(symbol, hovered, pressed));
    spans.push(interaction_style(" ".into(), hovered, pressed));
    let label = item_label(item, tier).to_string();
    let label = if item.is_displayed {
        label.cyan().bold()
    } else if pending {
        label.italic().dim()
    } else {
        label.into()
    };
    spans.push(interaction_style(label, hovered, pressed));
    if item.is_displayed {
        spans.push(interaction_style("]".cyan().bold(), hovered, pressed));
    }
    spans
}

fn interaction_style(mut span: Span<'static>, hovered: bool, pressed: bool) -> Span<'static> {
    if hovered {
        span = span.underlined();
    }
    if pressed {
        span = span.reversed();
    }
    span
}

fn truncate_to_width(text: &str, max_width: usize) -> String {
    if UnicodeWidthStr::width(text) <= max_width {
        return text.to_string();
    }
    let ellipsis_width = UnicodeWidthStr::width(ELLIPSIS);
    if max_width < ellipsis_width {
        return String::new();
    }
    let content_width = max_width.saturating_sub(ellipsis_width);
    let mut width = 0usize;
    let mut truncated = String::new();
    for grapheme in text.graphemes(/*is_extended*/ true) {
        let grapheme_width = UnicodeWidthStr::width(grapheme);
        if width.saturating_add(grapheme_width) > content_width {
            break;
        }
        truncated.push_str(grapheme);
        width = width.saturating_add(grapheme_width);
    }
    truncated.push_str(ELLIPSIS);
    truncated
}

fn display_width_u16(text: &str) -> u16 {
    UnicodeWidthStr::width(text).min(usize::from(u16::MAX)) as u16
}

#[cfg(test)]
#[path = "fullscreen_agent_strip_tests.rs"]
mod tests;

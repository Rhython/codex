//! Fullscreen-only multi-agent tree presentation.

use super::agent_navigation::AgentNavigationState;
use super::fullscreen_mouse::InteractionLayer;
use super::fullscreen_mouse::MouseAction;
use super::fullscreen_mouse::MouseHitRegion;
use super::fullscreen_mouse::MouseScrollTarget;
use crate::status_indicator_widget::fmt_elapsed_compact;
use codex_protocol::ThreadId;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Widget;
use std::collections::HashMap;
use std::collections::HashSet;
use std::time::Duration;
use std::time::Instant;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const FINISHED_AGENT_RETENTION: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AgentTreeStatus {
    Working,
    NeedsInput,
    Ready,
    Finished,
}

impl AgentTreeStatus {
    fn label(self, elapsed: Option<Duration>) -> String {
        match self {
            Self::Working => elapsed.map_or_else(
                || "● Working".to_string(),
                |elapsed| format!("● Working ({})", fmt_elapsed_compact(elapsed.as_secs())),
            ),
            Self::NeedsInput => "! Needs input".to_string(),
            Self::Ready => "○ Ready".to_string(),
            Self::Finished => "✓ Finished".to_string(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AgentTreeRow {
    pub(crate) thread_id: ThreadId,
    pub(crate) agent_path: String,
    pub(crate) depth: usize,
    pub(crate) status: AgentTreeStatus,
    pub(crate) elapsed: Option<Duration>,
    pub(crate) is_selected: bool,
    pub(crate) is_expanded: bool,
    pub(crate) descendant_count: usize,
    pub(crate) has_attention: bool,
}

#[derive(Clone, Debug)]
struct AgentTreeNode {
    thread_id: ThreadId,
    path: String,
    status: AgentTreeStatus,
    elapsed: Option<Duration>,
    is_primary: bool,
    is_selected: bool,
}

#[derive(Clone, Copy, Debug)]
struct LifecycleState {
    status: AgentTreeStatus,
    deadline: Option<Instant>,
}

#[derive(Debug, Default)]
pub(crate) struct FullscreenAgentTreeState {
    collapsed: HashSet<ThreadId>,
    lifecycle: HashMap<ThreadId, LifecycleState>,
    scroll: usize,
    next_deadline: Option<Instant>,
}

impl FullscreenAgentTreeState {
    pub(crate) fn rows(
        &mut self,
        navigation: &AgentNavigationState,
        primary_thread_id: Option<ThreadId>,
        displayed_thread_id: Option<ThreadId>,
        mut status_for: impl FnMut(ThreadId, AgentTreeStatus) -> AgentTreeStatus,
    ) -> Vec<AgentTreeRow> {
        self.rows_at(
            navigation,
            primary_thread_id,
            displayed_thread_id,
            &mut status_for,
            Instant::now(),
        )
    }

    fn rows_at(
        &mut self,
        navigation: &AgentNavigationState,
        primary_thread_id: Option<ThreadId>,
        displayed_thread_id: Option<ThreadId>,
        status_for: &mut impl FnMut(ThreadId, AgentTreeStatus) -> AgentTreeStatus,
        now: Instant,
    ) -> Vec<AgentTreeRow> {
        let mut nodes = navigation
            .ordered_threads()
            .into_iter()
            .map(|(thread_id, entry)| {
                let is_primary = primary_thread_id == Some(thread_id);
                let base_status = if entry.is_running {
                    AgentTreeStatus::Working
                } else if entry.is_closed || navigation.is_stopped(thread_id) {
                    AgentTreeStatus::Finished
                } else {
                    AgentTreeStatus::Ready
                };
                let status = status_for(thread_id, base_status);
                AgentTreeNode {
                    thread_id,
                    path: if is_primary {
                        "main".to_string()
                    } else {
                        entry
                            .agent_path
                            .clone()
                            .filter(|path| !path.trim().is_empty())
                            .or_else(|| entry.agent_nickname.clone())
                            .unwrap_or_else(|| thread_id.to_string())
                    },
                    status,
                    elapsed: if status == AgentTreeStatus::Working {
                        navigation.running_elapsed_at(thread_id, now)
                    } else {
                        None
                    },
                    is_primary,
                    is_selected: displayed_thread_id == Some(thread_id),
                }
            })
            .collect::<Vec<_>>();
        if let Some(primary_index) = nodes.iter().position(|node| node.is_primary) {
            let primary = nodes.remove(primary_index);
            nodes.insert(0, primary);
        }

        for node in &nodes {
            let previous = self.lifecycle.get(&node.thread_id).copied();
            let deadline = match node.status {
                AgentTreeStatus::Finished if node.is_primary || node.is_selected => None,
                AgentTreeStatus::Finished
                    if previous.is_none_or(|state| state.status != AgentTreeStatus::Finished) =>
                {
                    Some(now + FINISHED_AGENT_RETENTION)
                }
                AgentTreeStatus::Finished => previous
                    .and_then(|state| state.deadline)
                    .or_else(|| Some(now + FINISHED_AGENT_RETENTION)),
                AgentTreeStatus::Working | AgentTreeStatus::NeedsInput | AgentTreeStatus::Ready => {
                    None
                }
            };
            self.lifecycle.insert(
                node.thread_id,
                LifecycleState {
                    status: node.status,
                    deadline,
                },
            );
        }
        self.lifecycle
            .retain(|thread_id, _| nodes.iter().any(|node| node.thread_id == *thread_id));
        self.next_deadline = self
            .lifecycle
            .values()
            .filter_map(|state| state.deadline)
            .filter(|deadline| *deadline > now)
            .min();
        if nodes
            .iter()
            .any(|node| node.status == AgentTreeStatus::Working)
        {
            let next_elapsed_tick = now + Duration::from_secs(1);
            self.next_deadline = Some(self.next_deadline.map_or(next_elapsed_tick, |deadline| {
                deadline.min(next_elapsed_tick)
            }));
        }

        let retained = nodes
            .iter()
            .filter(|node| {
                node.is_primary
                    || node.is_selected
                    || self
                        .lifecycle
                        .get(&node.thread_id)
                        .and_then(|state| state.deadline)
                        .is_none_or(|deadline| deadline > now)
            })
            .map(|node| node.thread_id)
            .collect::<HashSet<_>>();
        let path_to_id = nodes
            .iter()
            .map(|node| (node.path.as_str(), node.thread_id))
            .collect::<HashMap<_, _>>();
        let primary = nodes
            .iter()
            .find(|node| node.is_primary)
            .map(|node| node.thread_id);
        let parents = nodes
            .iter()
            .map(|node| {
                let parent = parent_path(&node.path)
                    .and_then(|path| path_to_id.get(path).copied())
                    .or(primary)
                    .filter(|parent| *parent != node.thread_id);
                (node.thread_id, parent)
            })
            .collect::<HashMap<_, _>>();
        let mut included = retained.clone();
        for thread_id in &retained {
            let mut parent = parents.get(thread_id).copied().flatten();
            while let Some(parent_id) = parent {
                included.insert(parent_id);
                parent = parents.get(&parent_id).copied().flatten();
            }
        }
        if included.iter().all(|thread_id| Some(*thread_id) == primary) {
            self.scroll = 0;
            return Vec::new();
        }

        let mut rows = Vec::new();
        if let Some(root_id) = primary {
            self.append_rows(root_id, 0, &nodes, &parents, &included, &mut rows);
        }
        rows
    }

    fn append_rows(
        &self,
        thread_id: ThreadId,
        depth: usize,
        nodes: &[AgentTreeNode],
        parents: &HashMap<ThreadId, Option<ThreadId>>,
        included: &HashSet<ThreadId>,
        rows: &mut Vec<AgentTreeRow>,
    ) {
        let Some(node) = nodes.iter().find(|node| node.thread_id == thread_id) else {
            return;
        };
        let descendants = descendant_ids(thread_id, parents, included);
        let has_attention = descendants.iter().any(|id| {
            nodes
                .iter()
                .any(|node| node.thread_id == *id && node.status == AgentTreeStatus::NeedsInput)
        });
        let expanded = !self.collapsed.contains(&thread_id);
        rows.push(AgentTreeRow {
            thread_id,
            agent_path: node.path.clone(),
            depth,
            status: node.status,
            elapsed: node.elapsed,
            is_selected: node.is_selected,
            is_expanded: expanded,
            descendant_count: descendants.len(),
            has_attention,
        });
        if !expanded {
            return;
        }
        for child in nodes.iter().filter(|candidate| {
            included.contains(&candidate.thread_id)
                && parents.get(&candidate.thread_id) == Some(&Some(thread_id))
        }) {
            self.append_rows(
                child.thread_id,
                depth.saturating_add(1),
                nodes,
                parents,
                included,
                rows,
            );
        }
    }

    pub(crate) fn toggle(&mut self, thread_id: ThreadId) -> bool {
        if !self.collapsed.remove(&thread_id) {
            self.collapsed.insert(thread_id);
        }
        true
    }

    pub(crate) fn scroll(&mut self, down: bool, visible_height: usize, row_count: usize) -> bool {
        let max_scroll = row_count.saturating_sub(visible_height);
        let next = if down {
            self.scroll.saturating_add(1).min(max_scroll)
        } else {
            self.scroll.saturating_sub(1)
        };
        let changed = next != self.scroll;
        self.scroll = next;
        changed
    }

    pub(crate) fn visible_scroll(&mut self, rows: &[AgentTreeRow], visible_height: usize) -> usize {
        let max_scroll = rows.len().saturating_sub(visible_height);
        self.scroll = self.scroll.min(max_scroll);
        if let Some(selected) = rows.iter().position(|row| row.is_selected) {
            if selected < self.scroll {
                self.scroll = selected;
            } else if selected >= self.scroll.saturating_add(visible_height) {
                self.scroll = selected.saturating_add(1).saturating_sub(visible_height);
            }
        }
        self.scroll
    }

    pub(crate) fn next_deadline_delay(&self) -> Option<Duration> {
        self.next_deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
    }
}

pub(crate) fn render_agent_tree(
    rows: &[AgentTreeRow],
    area: Rect,
    scroll: usize,
    buf: &mut Buffer,
) -> Vec<MouseHitRegion> {
    let mut regions = Vec::new();
    for (offset, row) in rows
        .iter()
        .skip(scroll)
        .take(usize::from(area.height))
        .enumerate()
    {
        let y = area
            .y
            .saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
        let prefix = if row.is_selected { "› " } else { "  " };
        let branch = if row.depth == 0 {
            String::new()
        } else {
            format!("{}└─ ", "  ".repeat(row.depth.saturating_sub(1)))
        };
        let disclosure = if row.descendant_count == 0 {
            "  "
        } else if row.is_expanded {
            "▾ "
        } else {
            "▸ "
        };
        let count = if row.descendant_count > 0 {
            format!(" (+{})", row.descendant_count)
        } else {
            Default::default()
        };
        let status = if row.has_attention && !row.is_expanded {
            AgentTreeStatus::NeedsInput
        } else {
            row.status
        };
        let status_label = status.label(row.elapsed);
        let fixed_width = UnicodeWidthStr::width(prefix)
            + UnicodeWidthStr::width(branch.as_str())
            + UnicodeWidthStr::width(disclosure)
            + UnicodeWidthStr::width(count.as_str())
            + UnicodeWidthStr::width(status_label.as_str())
            + 1;
        let label = truncate_tail(
            &row.agent_path,
            usize::from(area.width).saturating_sub(fixed_width),
        );
        let left = format!("{prefix}{branch}{disclosure}{label}{count}");
        let padding = usize::from(area.width)
            .saturating_sub(UnicodeWidthStr::width(left.as_str()))
            .saturating_sub(UnicodeWidthStr::width(status_label.as_str()));
        let line = Line::from(vec![
            if row.is_selected {
                left.cyan().bold()
            } else {
                left.into()
            },
            " ".repeat(padding).into(),
            match status {
                AgentTreeStatus::Working => status_label.green(),
                AgentTreeStatus::NeedsInput => status_label.cyan().bold(),
                AgentTreeStatus::Ready | AgentTreeStatus::Finished => status_label.dim(),
            },
        ]);
        line.render(Rect::new(area.x, y, area.width, 1), buf);
        let row_action = MouseAction::SelectAgentThread(row.thread_id);
        regions.push(
            MouseHitRegion::click(
                Rect::new(area.x, y, area.width, 1),
                InteractionLayer::AgentStrip,
                row_action,
            )
            .with_scroll_target(MouseScrollTarget::AgentTree),
        );
        if row.descendant_count > 0 {
            let disclosure_x = area.x.saturating_add(
                u16::try_from(
                    UnicodeWidthStr::width(prefix) + UnicodeWidthStr::width(branch.as_str()),
                )
                .unwrap_or(u16::MAX),
            );
            regions.push(
                MouseHitRegion::click(
                    Rect::new(disclosure_x, y, /*width*/ 1, /*height*/ 1),
                    InteractionLayer::AgentStrip,
                    MouseAction::ToggleAgentTree(row.thread_id),
                )
                .with_scroll_target(MouseScrollTarget::AgentTree),
            );
        }
    }
    regions
}

fn parent_path(path: &str) -> Option<&str> {
    let path = path.trim_end_matches('/');
    path.rsplit_once('/')
        .map(|(parent, _)| parent)
        .filter(|parent| !parent.is_empty())
}

fn descendant_ids(
    thread_id: ThreadId,
    parents: &HashMap<ThreadId, Option<ThreadId>>,
    included: &HashSet<ThreadId>,
) -> Vec<ThreadId> {
    included
        .iter()
        .copied()
        .filter(|candidate| {
            let mut parent = parents.get(candidate).copied().flatten();
            while let Some(parent_id) = parent {
                if parent_id == thread_id {
                    return true;
                }
                parent = parents.get(&parent_id).copied().flatten();
            }
            false
        })
        .collect()
}

fn truncate_tail(text: &str, width: usize) -> String {
    if UnicodeWidthStr::width(text) <= width {
        return text.to_string();
    }
    let ellipsis_width = UnicodeWidthStr::width("…");
    let mut suffix = String::new();
    for grapheme in text.graphemes(true).rev() {
        if UnicodeWidthStr::width(suffix.as_str())
            .saturating_add(UnicodeWidthStr::width(grapheme))
            .saturating_add(ellipsis_width)
            > width
        {
            break;
        }
        suffix.insert_str(0, grapheme);
    }
    format!("…{suffix}")
}

#[cfg(test)]
#[path = "fullscreen_agent_tree_tests.rs"]
mod tests;

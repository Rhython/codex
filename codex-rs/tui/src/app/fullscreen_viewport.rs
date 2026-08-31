//! Semantic per-thread viewport state for the fullscreen transcript.
//!
//! Rendered row numbers are derived from the latest layout and never used as cross-frame identity.
//! A pinned viewport instead records the stable item at its top plus an intra-item row. Reflow,
//! output-block folding, and prepended history can then rebuild row positions without moving the
//! content the user was reading.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use codex_protocol::ThreadId;

use crate::history_cell::OutputBlockId;
use crate::history_cell::TranscriptEntryId;

const MAX_THREAD_VIEWPORTS: usize = 64;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum FullscreenItemId {
    Entry(TranscriptEntryId),
    OutputBlock(OutputBlockId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct FullscreenLayoutItem {
    pub(super) id: FullscreenItemId,
    /// Includes any semantic separator rendered immediately before this item.
    pub(super) height: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct FullscreenLayoutIndex {
    width: u16,
    items: Vec<FullscreenLayoutItem>,
    starts: Vec<usize>,
    total_height: usize,
}

impl FullscreenLayoutIndex {
    pub(super) fn new(width: u16, items: Vec<FullscreenLayoutItem>) -> Self {
        let mut starts = Vec::with_capacity(items.len());
        let mut total_height = 0usize;
        for item in &items {
            starts.push(total_height);
            total_height = total_height.saturating_add(item.height);
        }
        Self {
            width,
            items,
            starts,
            total_height,
        }
    }

    fn top_for_item(&self, id: &FullscreenItemId, intra_item_row: usize) -> Option<usize> {
        let index = self.items.iter().position(|item| &item.id == id)?;
        let item = &self.items[index];
        Some(self.starts[index].saturating_add(intra_item_row.min(item.height.saturating_sub(1))))
    }

    fn anchor_for_top(&self, top: usize) -> Option<ViewportAnchor> {
        if self.items.is_empty() {
            return None;
        }
        let top = top.min(self.total_height.saturating_sub(1));
        let index = self
            .starts
            .partition_point(|start| *start <= top)
            .saturating_sub(1)
            .min(self.items.len() - 1);
        Some(ViewportAnchor::Item {
            id: self.items[index].id.clone(),
            intra_item_row: top.saturating_sub(self.starts[index]),
        })
    }

    pub(super) fn visible_item_range(
        &self,
        top: usize,
        viewport_height: usize,
    ) -> std::ops::Range<usize> {
        if self.items.is_empty() || viewport_height == 0 {
            return 0..0;
        }
        let top = top.min(self.total_height.saturating_sub(1));
        let start = self
            .starts
            .partition_point(|item_start| *item_start <= top)
            .saturating_sub(1)
            .min(self.items.len() - 1);
        let visible_end = top.saturating_add(viewport_height);
        let end = self
            .starts
            .partition_point(|item_start| *item_start < visible_end)
            .max(start.saturating_add(1))
            .min(self.items.len());
        start..end
    }

    pub(super) fn item_start(&self, index: usize) -> Option<usize> {
        self.starts.get(index).copied()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
enum ViewportAnchor {
    #[default]
    FollowBottom,
    Item {
        id: FullscreenItemId,
        intra_item_row: usize,
    },
}

#[derive(Clone, Debug, Default)]
struct ThreadViewportState {
    anchor: ViewportAnchor,
    last_layout: Arc<FullscreenLayoutIndex>,
    last_viewport_height: usize,
    unseen_items: usize,
}

#[derive(Debug)]
pub(super) struct FullscreenViewports {
    threads: HashMap<Option<ThreadId>, ThreadViewportState>,
    auto_scroll: bool,
    thread_switch_replay_in_progress: bool,
}

impl Default for FullscreenViewports {
    fn default() -> Self {
        Self {
            threads: HashMap::new(),
            auto_scroll: true,
            thread_switch_replay_in_progress: false,
        }
    }
}

impl FullscreenViewports {
    pub(super) fn set_auto_scroll(&mut self, auto_scroll: bool) {
        self.auto_scroll = auto_scroll;
    }

    pub(super) fn reset_all(&mut self) {
        self.threads.clear();
    }

    pub(super) fn follow_thread_bottom(&mut self, thread_id: ThreadId) {
        self.follow_bottom(Some(thread_id));
    }

    pub(super) fn begin_thread_switch_replay(&mut self, thread_id: ThreadId) {
        self.follow_thread_bottom(thread_id);
        self.thread_switch_replay_in_progress = true;
    }

    pub(super) fn thread_switch_frames_deferred(&self) -> bool {
        self.thread_switch_replay_in_progress
    }

    pub(super) fn finish_thread_switch_replay(&mut self) -> bool {
        std::mem::take(&mut self.thread_switch_replay_in_progress)
    }

    pub(super) fn update_layout(
        &mut self,
        thread_id: Option<ThreadId>,
        layout: impl Into<Arc<FullscreenLayoutIndex>>,
        viewport_height: usize,
    ) -> usize {
        let layout = layout.into();
        let auto_scroll = self.auto_scroll;
        let state = self.thread_mut(thread_id);
        if Arc::ptr_eq(&state.last_layout, &layout) && state.last_viewport_height == viewport_height
        {
            return if matches!(state.anchor, ViewportAnchor::FollowBottom) {
                layout.total_height.saturating_sub(viewport_height)
            } else {
                current_top(state)
            };
        }
        if !matches!(state.anchor, ViewportAnchor::FollowBottom)
            && state.last_layout.width == layout.width
        {
            let previous_ids = state
                .last_layout
                .items
                .iter()
                .map(|item| &item.id)
                .collect::<HashSet<_>>();
            let inserted = layout
                .items
                .iter()
                .filter(|item| !previous_ids.contains(&item.id))
                .count();
            if inserted > 0 {
                state.unseen_items = state.unseen_items.saturating_add(inserted);
            } else if layout.total_height > state.last_layout.total_height {
                // A streaming item grew while the user was pinned.
                state.unseen_items = state.unseen_items.max(1);
            }
        }

        let max_top = layout.total_height.saturating_sub(viewport_height);
        let old_top = current_top(state);
        let top = match &state.anchor {
            ViewportAnchor::FollowBottom => max_top,
            ViewportAnchor::Item { id, intra_item_row } => layout
                .top_for_item(id, *intra_item_row)
                .unwrap_or(old_top)
                .min(max_top),
        };
        if !matches!(state.anchor, ViewportAnchor::FollowBottom) && top == max_top && auto_scroll {
            state.anchor = ViewportAnchor::FollowBottom;
            state.unseen_items = 0;
        } else if !matches!(state.anchor, ViewportAnchor::FollowBottom) || !auto_scroll {
            state.anchor = layout
                .anchor_for_top(top)
                .unwrap_or(ViewportAnchor::FollowBottom);
        }
        state.last_layout = layout;
        state.last_viewport_height = viewport_height;
        top
    }

    pub(super) fn scroll_up(&mut self, thread_id: Option<ThreadId>, rows: usize) -> bool {
        let state = self.thread_mut(thread_id);
        let top = current_top(state).saturating_sub(rows);
        let Some(anchor) = state.last_layout.anchor_for_top(top) else {
            return false;
        };
        let changed = state.anchor != anchor;
        state.anchor = anchor;
        changed
    }

    pub(super) fn scroll_down(&mut self, thread_id: Option<ThreadId>, rows: usize) -> bool {
        let state = self.thread_mut(thread_id);
        let max_top = state
            .last_layout
            .total_height
            .saturating_sub(state.last_viewport_height);
        let top = current_top(state).saturating_add(rows).min(max_top);
        if top == max_top {
            let changed = !matches!(state.anchor, ViewportAnchor::FollowBottom);
            state.anchor = ViewportAnchor::FollowBottom;
            state.unseen_items = 0;
            return changed;
        }
        let Some(anchor) = state.last_layout.anchor_for_top(top) else {
            return false;
        };
        let changed = state.anchor != anchor;
        state.anchor = anchor;
        changed
    }

    pub(super) fn jump_top(&mut self, thread_id: Option<ThreadId>) -> bool {
        let state = self.thread_mut(thread_id);
        let Some(anchor) = state.last_layout.anchor_for_top(0) else {
            return false;
        };
        let changed = state.anchor != anchor;
        state.anchor = anchor;
        changed
    }

    pub(super) fn scroll_to_row(&mut self, thread_id: Option<ThreadId>, top: usize) -> bool {
        let state = self.thread_mut(thread_id);
        let max_top = state
            .last_layout
            .total_height
            .saturating_sub(state.last_viewport_height);
        let Some(anchor) = state.last_layout.anchor_for_top(top.min(max_top)) else {
            return false;
        };
        let changed = state.anchor != anchor;
        state.anchor = anchor;
        changed
    }

    pub(super) fn follow_bottom(&mut self, thread_id: Option<ThreadId>) -> bool {
        let state = self.thread_mut(thread_id);
        let changed =
            !matches!(state.anchor, ViewportAnchor::FollowBottom) || state.unseen_items != 0;
        state.anchor = ViewportAnchor::FollowBottom;
        state.unseen_items = 0;
        changed
    }

    pub(super) fn page_rows(&self, thread_id: Option<ThreadId>) -> usize {
        self.threads
            .get(&thread_id)
            .map(|state| state.last_viewport_height.saturating_sub(1).max(1))
            .unwrap_or(1)
    }

    pub(super) fn half_page_rows(&self, thread_id: Option<ThreadId>) -> usize {
        self.threads
            .get(&thread_id)
            .map(|state| (state.last_viewport_height.saturating_add(1) / 2).max(1))
            .unwrap_or(1)
    }

    pub(super) fn unseen_items(&self, thread_id: Option<ThreadId>) -> usize {
        self.threads
            .get(&thread_id)
            .map(|state| state.unseen_items)
            .unwrap_or(0)
    }

    pub(super) fn is_pinned(&self, thread_id: Option<ThreadId>) -> bool {
        self.threads
            .get(&thread_id)
            .is_some_and(|state| !matches!(state.anchor, ViewportAnchor::FollowBottom))
    }

    fn thread_mut(&mut self, thread_id: Option<ThreadId>) -> &mut ThreadViewportState {
        if !self.threads.contains_key(&thread_id)
            && self.threads.len() >= MAX_THREAD_VIEWPORTS
            && let Some(evicted) = self.threads.keys().next().copied()
        {
            self.threads.remove(&evicted);
        }
        self.threads.entry(thread_id).or_default()
    }
}

fn current_top(state: &ThreadViewportState) -> usize {
    let max_top = state
        .last_layout
        .total_height
        .saturating_sub(state.last_viewport_height);
    match &state.anchor {
        ViewportAnchor::FollowBottom => max_top,
        ViewportAnchor::Item { id, intra_item_row } => state
            .last_layout
            .top_for_item(id, *intra_item_row)
            .unwrap_or(max_top)
            .min(max_top),
    }
}

#[cfg(test)]
#[path = "fullscreen_viewport_tests.rs"]
mod tests;

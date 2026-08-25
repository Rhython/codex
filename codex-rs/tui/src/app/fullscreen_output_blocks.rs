//! Pure presentation state and resolver for fullscreen output-block folding.

use std::collections::HashSet;
use std::collections::VecDeque;

use codex_protocol::ThreadId;

use crate::history_cell::FullscreenOutputBlockMeta;
use crate::history_cell::OutputBlockId;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::OutputBlockLifecycle;

pub(super) const DEFAULT_MANUAL_INTENT_CAPACITY: usize = 2048;
const DEFAULT_THREAD_CAPACITY: usize = 64;
const USER_SHELL_AUTO_EXPAND_LINE_LIMIT: usize = 50;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum GlobalFoldMode {
    #[default]
    Auto,
    Collapsed,
    Expanded,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum OutputBlockIntent {
    #[default]
    Auto,
    UserCollapsed,
    UserExpanded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ResolvedBlockPresentation {
    HeaderOnly,
    Summary,
    RunningPreview,
    ErrorPreview,
    Expanded,
}

impl ResolvedBlockPresentation {
    pub(super) fn is_expanded(self) -> bool {
        matches!(self, Self::Expanded)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ToggleOutputBlockResult {
    Updated(ResolvedBlockPresentation),
    NotExpandable,
    StaleIdentity,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BlockFocusDirection {
    Previous,
    Next,
}

/// Resolves global policy and per-block intent without mutating presentation state.
pub(super) fn resolve_output_block_presentation(
    global_mode: GlobalFoldMode,
    intent: OutputBlockIntent,
    meta: &FullscreenOutputBlockMeta,
) -> ResolvedBlockPresentation {
    if meta.available_body_lines == 0 {
        return ResolvedBlockPresentation::HeaderOnly;
    }

    match intent {
        OutputBlockIntent::UserExpanded => ResolvedBlockPresentation::Expanded,
        OutputBlockIntent::UserCollapsed => compact_presentation(meta),
        OutputBlockIntent::Auto => match global_mode {
            GlobalFoldMode::Expanded => ResolvedBlockPresentation::Expanded,
            GlobalFoldMode::Collapsed => compact_presentation(meta),
            GlobalFoldMode::Auto => auto_presentation(meta),
        },
    }
}

fn auto_presentation(meta: &FullscreenOutputBlockMeta) -> ResolvedBlockPresentation {
    if meta.user_initiated
        && matches!(meta.lifecycle, OutputBlockLifecycle::Succeeded)
        && meta.available_body_lines <= USER_SHELL_AUTO_EXPAND_LINE_LIMIT
    {
        return ResolvedBlockPresentation::Expanded;
    }

    match meta.lifecycle {
        OutputBlockLifecycle::Running => ResolvedBlockPresentation::RunningPreview,
        OutputBlockLifecycle::Succeeded if meta.available_body_lines <= 1 => {
            ResolvedBlockPresentation::Expanded
        }
        OutputBlockLifecycle::Succeeded => ResolvedBlockPresentation::Summary,
        OutputBlockLifecycle::Failed { .. }
        | OutputBlockLifecycle::Cancelled
        | OutputBlockLifecycle::Stopped => ResolvedBlockPresentation::ErrorPreview,
    }
}

fn compact_presentation(meta: &FullscreenOutputBlockMeta) -> ResolvedBlockPresentation {
    if !meta.can_expand {
        return auto_presentation(meta);
    }
    match meta.lifecycle {
        OutputBlockLifecycle::Running => ResolvedBlockPresentation::RunningPreview,
        OutputBlockLifecycle::Succeeded => ResolvedBlockPresentation::Summary,
        OutputBlockLifecycle::Failed { .. }
        | OutputBlockLifecycle::Cancelled
        | OutputBlockLifecycle::Stopped => ResolvedBlockPresentation::ErrorPreview,
    }
}

#[derive(Debug)]
pub(super) struct FullscreenOutputBlocksState {
    threads: BoundedLru<ThreadId, ThreadFoldState>,
    initial_global_mode: GlobalFoldMode,
    manual_intent_capacity: usize,
}

impl FullscreenOutputBlocksState {
    pub(super) fn new(initial_global_mode: GlobalFoldMode) -> Self {
        Self::with_capacities(
            initial_global_mode,
            DEFAULT_THREAD_CAPACITY,
            DEFAULT_MANUAL_INTENT_CAPACITY,
        )
    }

    fn with_capacities(
        initial_global_mode: GlobalFoldMode,
        thread_capacity: usize,
        manual_intent_capacity: usize,
    ) -> Self {
        Self {
            threads: BoundedLru::new(thread_capacity.max(1)),
            initial_global_mode,
            manual_intent_capacity,
        }
    }

    pub(super) fn presentation(
        &mut self,
        id: &OutputBlockId,
        meta: &FullscreenOutputBlockMeta,
    ) -> Option<ResolvedBlockPresentation> {
        if id.key != meta.key {
            return None;
        }
        let state = self.thread_mut(id.thread_id);
        let intent = state
            .manual_intents
            .get(&id.key)
            .copied()
            .unwrap_or(OutputBlockIntent::Auto);
        Some(resolve_output_block_presentation(
            state.global_mode,
            intent,
            meta,
        ))
    }

    pub(super) fn toggle(
        &mut self,
        id: &OutputBlockId,
        meta: &FullscreenOutputBlockMeta,
    ) -> ToggleOutputBlockResult {
        if id.key != meta.key {
            return ToggleOutputBlockResult::StaleIdentity;
        }
        if !meta.can_expand {
            return ToggleOutputBlockResult::NotExpandable;
        }

        let state = self.thread_mut(id.thread_id);
        let current_intent = state
            .manual_intents
            .get(&id.key)
            .copied()
            .unwrap_or(OutputBlockIntent::Auto);
        let current = resolve_output_block_presentation(state.global_mode, current_intent, meta);
        let next = if current.is_expanded() {
            OutputBlockIntent::UserCollapsed
        } else {
            OutputBlockIntent::UserExpanded
        };
        state.manual_intents.insert(id.key.clone(), next);
        state.revision = state.revision.wrapping_add(1);
        ToggleOutputBlockResult::Updated(resolve_output_block_presentation(
            state.global_mode,
            next,
            meta,
        ))
    }

    #[cfg(test)]
    pub(super) fn set_global_mode(&mut self, thread_id: ThreadId, mode: GlobalFoldMode) {
        let state = self.thread_mut(thread_id);
        if state.global_mode != mode {
            state.global_mode = mode;
            state.revision = state.revision.wrapping_add(1);
        }
    }

    #[cfg(test)]
    pub(super) fn set_intent(&mut self, id: &OutputBlockId, intent: OutputBlockIntent) {
        let state = self.thread_mut(id.thread_id);
        let changed = match intent {
            OutputBlockIntent::Auto => state.manual_intents.remove(&id.key).is_some(),
            OutputBlockIntent::UserCollapsed | OutputBlockIntent::UserExpanded => {
                state.manual_intents.insert(id.key.clone(), intent) != Some(intent)
            }
        };
        if changed {
            state.revision = state.revision.wrapping_add(1);
        }
    }

    pub(super) fn focused_block(&mut self, thread_id: ThreadId) -> Option<OutputBlockId> {
        self.thread_mut(thread_id)
            .focused_block
            .clone()
            .map(|key| OutputBlockId::new(thread_id, key))
    }

    pub(super) fn is_focused(&self, id: &OutputBlockId) -> bool {
        self.threads
            .entries
            .iter()
            .find(|(thread_id, _)| thread_id == &id.thread_id)
            .and_then(|(_, state)| state.focused_block.as_ref())
            == Some(&id.key)
    }

    pub(super) fn revision(&self, thread_id: ThreadId) -> u64 {
        self.threads
            .entries
            .iter()
            .find(|(candidate, _)| *candidate == thread_id)
            .map(|(_, state)| state.revision)
            .unwrap_or_default()
    }

    pub(super) fn clear_focus(&mut self, thread_id: ThreadId) -> bool {
        let state = self.thread_mut(thread_id);
        let changed = state.focused_block.take().is_some();
        if changed {
            state.revision = state.revision.wrapping_add(1);
        }
        changed
    }

    pub(super) fn move_focus(
        &mut self,
        thread_id: ThreadId,
        ordered_keys: &[OutputBlockKey],
        direction: BlockFocusDirection,
    ) -> Option<OutputBlockId> {
        let state = self.thread_mut(thread_id);
        if ordered_keys.is_empty() {
            if state.focused_block.take().is_some() {
                state.revision = state.revision.wrapping_add(1);
            }
            return None;
        }

        let current_index = state
            .focused_block
            .as_ref()
            .and_then(|focused| ordered_keys.iter().position(|key| key == focused));
        let next_index = match (direction, current_index) {
            (BlockFocusDirection::Next, Some(index)) => {
                index.saturating_add(1).min(ordered_keys.len() - 1)
            }
            (BlockFocusDirection::Previous, Some(index)) => index.saturating_sub(1),
            (BlockFocusDirection::Next, None) => 0,
            (BlockFocusDirection::Previous, None) => ordered_keys.len() - 1,
        };
        let key = ordered_keys[next_index].clone();
        if state.focused_block.as_ref() != Some(&key) {
            state.focused_block = Some(key.clone());
            state.revision = state.revision.wrapping_add(1);
        }
        Some(OutputBlockId::new(thread_id, key))
    }

    pub(super) fn retain_blocks(
        &mut self,
        thread_id: ThreadId,
        retained: impl IntoIterator<Item = OutputBlockKey>,
    ) {
        let retained = retained.into_iter().collect::<HashSet<_>>();
        let Some(state) = self.threads.get_mut(&thread_id) else {
            return;
        };
        let removed = state.manual_intents.retain(|key, _| retained.contains(key));
        let removed_focus = state
            .focused_block
            .as_ref()
            .is_some_and(|key| !retained.contains(key));
        if removed_focus {
            state.focused_block = None;
        }
        if removed || removed_focus {
            state.revision = state.revision.wrapping_add(1);
        }
    }

    fn thread_mut(&mut self, thread_id: ThreadId) -> &mut ThreadFoldState {
        if self.threads.get_mut(&thread_id).is_none() {
            self.threads.insert(
                thread_id,
                ThreadFoldState {
                    global_mode: self.initial_global_mode,
                    manual_intents: BoundedLru::new(self.manual_intent_capacity),
                    focused_block: None,
                    revision: 0,
                },
            );
        }
        let Some(state) = self.threads.get_mut(&thread_id) else {
            unreachable!("thread state inserted immediately above");
        };
        state
    }
}

#[derive(Debug)]
struct ThreadFoldState {
    global_mode: GlobalFoldMode,
    manual_intents: BoundedLru<OutputBlockKey, OutputBlockIntent>,
    focused_block: Option<OutputBlockKey>,
    revision: u64,
}

#[derive(Debug)]
struct BoundedLru<K, V> {
    capacity: usize,
    entries: VecDeque<(K, V)>,
}

impl<K: Eq, V> BoundedLru<K, V> {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::with_capacity(capacity),
        }
    }

    fn get(&mut self, key: &K) -> Option<&V> {
        let index = self.entries.iter().position(|(entry, _)| entry == key)?;
        let entry = self.entries.remove(index)?;
        self.entries.push_back(entry);
        self.entries.back().map(|(_, value)| value)
    }

    fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let index = self.entries.iter().position(|(entry, _)| entry == key)?;
        let entry = self.entries.remove(index)?;
        self.entries.push_back(entry);
        self.entries.back_mut().map(|(_, value)| value)
    }

    fn insert(&mut self, key: K, value: V) -> Option<V> {
        if self.capacity == 0 {
            return None;
        }
        let previous = self
            .entries
            .iter()
            .position(|(entry, _)| entry == &key)
            .and_then(|index| self.entries.remove(index))
            .map(|(_, value)| value);
        self.entries.push_back((key, value));
        if self.entries.len() > self.capacity {
            self.entries.pop_front();
        }
        previous
    }

    #[cfg(test)]
    fn remove(&mut self, key: &K) -> Option<V> {
        let index = self.entries.iter().position(|(entry, _)| entry == key)?;
        self.entries.remove(index).map(|(_, value)| value)
    }

    /// Retains matching entries and returns whether anything was removed.
    fn retain(&mut self, mut predicate: impl FnMut(&K, &V) -> bool) -> bool {
        let old_len = self.entries.len();
        self.entries.retain(|(key, value)| predicate(key, value));
        old_len != self.entries.len()
    }
}

#[cfg(test)]
#[path = "fullscreen_output_blocks_tests.rs"]
mod tests;

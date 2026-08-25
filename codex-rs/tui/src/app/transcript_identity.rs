//! Stable identities for source transcript entries.
//!
//! Inline rendering keeps the existing linear cell vector. A parallel identity vector gives
//! fullscreen viewport anchors a source-owned key that survives wrapping, folding, pagination,
//! and stream consolidation without relying on `Arc` addresses.

use std::sync::Arc;

use super::App;
use crate::history_cell::HistoryCell;
use crate::history_cell::TranscriptEntryId;

const MAX_THREAD_IDENTITY_STATES: usize = 64;

impl App {
    fn allocate_local_transcript_entry_id(&mut self) -> TranscriptEntryId {
        self.next_transcript_entry_serial =
            self.next_transcript_entry_serial.wrapping_add(1).max(1);
        TranscriptEntryId::Local {
            thread_id: self.current_displayed_thread_id(),
            serial: self.next_transcript_entry_serial,
        }
    }

    fn allocate_transcript_entry_id(&mut self, cell: &dyn HistoryCell) -> TranscriptEntryId {
        let replay_entry_id = self.replay_transcript_entry_ids.pop_front();
        if let Some(entry_id) = cell.transcript_entry_id() {
            return entry_id.clone();
        }
        let pointer = cell_pointer(cell);
        if self
            .active_transcript_entry
            .as_ref()
            .is_some_and(|(active_pointer, _)| *active_pointer == pointer)
            && let Some((_, entry_id)) = self.active_transcript_entry.take()
        {
            return entry_id;
        }
        if let Some(entry_id) = replay_entry_id {
            return entry_id;
        }
        self.allocate_local_transcript_entry_id()
    }

    pub(super) fn active_transcript_entry_id(
        &mut self,
        pointer: u64,
        explicit: Option<TranscriptEntryId>,
    ) -> TranscriptEntryId {
        if let Some(explicit) = explicit {
            return explicit;
        }
        if let Some((active_pointer, entry_id)) = self.active_transcript_entry.as_ref()
            && *active_pointer == pointer
        {
            return entry_id.clone();
        }
        let entry_id = self.allocate_local_transcript_entry_id();
        self.active_transcript_entry = Some((pointer, entry_id.clone()));
        entry_id
    }

    pub(super) fn clear_active_transcript_entry_id(&mut self) {
        self.active_transcript_entry = None;
    }

    pub(super) fn stash_transcript_entry_ids_for_thread(
        &mut self,
        thread_id: Option<codex_protocol::ThreadId>,
    ) {
        let Some(thread_id) = thread_id else {
            return;
        };
        self.ensure_transcript_entry_ids();
        if !self.transcript_entry_ids_by_thread.contains_key(&thread_id)
            && self.transcript_entry_ids_by_thread.len() >= MAX_THREAD_IDENTITY_STATES
            && let Some(evicted) = self.transcript_entry_ids_by_thread.keys().next().copied()
        {
            self.transcript_entry_ids_by_thread.remove(&evicted);
        }
        self.transcript_entry_ids_by_thread
            .insert(thread_id, self.transcript_entry_ids.clone());
    }

    pub(super) fn begin_transcript_identity_replay(
        &mut self,
        thread_id: Option<codex_protocol::ThreadId>,
    ) {
        let replay_ids = thread_id
            .and_then(|thread_id| self.transcript_entry_ids_by_thread.remove(&thread_id))
            .unwrap_or_default();
        for entry_id in &replay_ids {
            self.fullscreen.height_cache.remove(entry_id);
        }
        self.replay_transcript_entry_ids = replay_ids.into();
    }

    pub(super) fn finish_transcript_identity_replay(&mut self) {
        self.replay_transcript_entry_ids.clear();
    }

    pub(super) fn ensure_transcript_entry_ids(&mut self) {
        let mut layout_changed = self.transcript_entry_ids.len() != self.transcript_cells.len();
        self.transcript_entry_ids
            .truncate(self.transcript_cells.len());
        let known = self.transcript_entry_ids.len();
        let missing = self.transcript_cells[known..].to_vec();
        layout_changed |= !missing.is_empty();
        for cell in missing {
            let entry_id = self.allocate_transcript_entry_id(cell.as_ref());
            self.transcript_entry_ids.push(entry_id);
        }
        for index in 0..self.transcript_entry_ids.len() {
            if let Some(persisted) = self.transcript_cells[index].transcript_entry_id()
                && self.transcript_entry_ids[index] != *persisted
            {
                self.fullscreen
                    .height_cache
                    .remove(&self.transcript_entry_ids[index]);
                self.transcript_entry_ids[index] = persisted.clone();
                layout_changed = true;
            }
        }
        if layout_changed {
            self.fullscreen.invalidate_transcript_layout();
        }
    }

    pub(super) fn push_transcript_cell(&mut self, cell: Arc<dyn HistoryCell>) {
        let entry_id = self.allocate_transcript_entry_id(cell.as_ref());
        self.transcript_cells.push(cell);
        self.transcript_entry_ids.push(entry_id);
        self.fullscreen.invalidate_transcript_layout();
    }

    pub(super) fn insert_transcript_cells(
        &mut self,
        index: usize,
        cells: Vec<Arc<dyn HistoryCell>>,
    ) {
        self.ensure_transcript_entry_ids();
        let index = index.min(self.transcript_cells.len());
        let entry_ids = cells
            .iter()
            .map(|cell| self.allocate_transcript_entry_id(cell.as_ref()))
            .collect::<Vec<_>>();
        self.transcript_cells.splice(index..index, cells);
        self.transcript_entry_ids.splice(index..index, entry_ids);
        self.fullscreen.invalidate_transcript_layout();
    }

    pub(super) fn remove_transcript_cell(&mut self, index: usize) -> Arc<dyn HistoryCell> {
        self.ensure_transcript_entry_ids();
        let entry_id = self.transcript_entry_ids.remove(index);
        self.fullscreen.height_cache.remove(&entry_id);
        let cell = self.transcript_cells.remove(index);
        self.fullscreen.invalidate_transcript_layout();
        cell
    }

    pub(super) fn consolidate_transcript_cells(
        &mut self,
        range: std::ops::Range<usize>,
        cell: Arc<dyn HistoryCell>,
    ) {
        self.ensure_transcript_entry_ids();
        let start = range.start.min(self.transcript_cells.len());
        let end = range.end.min(self.transcript_cells.len()).max(start);
        let entry_id = cell
            .transcript_entry_id()
            .cloned()
            .or_else(|| self.transcript_entry_ids.get(start).cloned())
            .unwrap_or_else(|| self.allocate_transcript_entry_id(cell.as_ref()));
        self.fullscreen.height_cache.remove(&entry_id);
        self.transcript_cells
            .splice(start..end, std::iter::once(cell));
        self.transcript_entry_ids
            .splice(start..end, std::iter::once(entry_id));
        self.fullscreen.invalidate_transcript_layout();
    }

    pub(super) fn clear_transcript_cells(&mut self) {
        self.transcript_cells.clear();
        self.transcript_entry_ids.clear();
        self.active_transcript_entry = None;
        self.fullscreen.invalidate_transcript_layout();
    }
}

pub(super) fn cell_pointer(cell: &dyn HistoryCell) -> u64 {
    (cell as *const dyn HistoryCell as *const () as usize) as u64
}

#[cfg(test)]
#[path = "transcript_identity_tests.rs"]
mod tests;

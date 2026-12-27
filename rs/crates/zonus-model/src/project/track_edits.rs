//! Deleting and reordering tracks: the graph side of `ProjectTrackEdits.cpp` (duplicating one is in
//! `duplicate.rs`).
//!
//! Every edit here is ONE undo step, and every one ends by normalising the order, so a folder's
//! descendants always sit right after it.

use std::collections::BTreeSet;

use zonus_box::{Uuid, Value, uuid_to_string};

use super::Project;
use crate::schema::{self, key};

fn ids_value(ids: &[Uuid]) -> Vec<Value> {
    ids.iter().map(|u| uuid_to_string(*u).into()).collect()
}

impl Project {
    /// The root's track list as stored, dangling ids included (C++ edits it as such).
    fn stored_track_ids(&self) -> Vec<Uuid> {
        self.root_box()
            .map(|r| schema::child_ids(r, key::TRACKS))
            .unwrap_or_default()
    }

    fn parent_str(&self, id: Uuid) -> String {
        self.graph
            .get_box(id)
            .map(|b| b.get(key::PARENT).to_text())
            .unwrap_or_default()
    }

    /// The first index an ordinary track may take: below the master, which is pinned first.
    fn first_reorderable_index(&self) -> usize {
        self.tracks()
            .iter()
            .take_while(|t| self.caps(**t).is_some_and(|c| !c.can_be_reordered()))
            .count()
    }

    /// The order C++'s `jlimit (jmin (first, size - 1), size - 1, wanted)` gives.
    fn clamp_track_index(&self, wanted: i64, size: usize) -> usize {
        let last = size as i64 - 1;
        let low = (self.first_reorderable_index() as i64).min(last);
        wanted.clamp(low, last).max(0) as usize
    }

    /// Re-groups the track list so every folder is immediately followed by its descendants, each
    /// parent's children in their current relative order; a track whose parent is gone is appended
    /// so none is lost. No transaction of its own.
    pub(super) fn normalize_track_order(&mut self) {
        let ids = self.stored_track_ids();
        let parents: Vec<String> = ids.iter().map(|id| self.parent_str(*id)).collect();
        let exists: Vec<bool> = ids.iter().map(|id| self.graph.contains(*id)).collect();
        let mut result: Vec<Uuid> = Vec::with_capacity(ids.len());
        fn emit(
            parent: &str,
            ids: &[Uuid],
            parents: &[String],
            exists: &[bool],
            out: &mut Vec<Uuid>,
        ) {
            for (i, id) in ids.iter().enumerate() {
                // `contains` guards against parent cycles.
                if exists[i] && parents[i] == parent && !out.contains(id) {
                    out.push(*id);
                    emit(&uuid_to_string(*id), ids, parents, exists, out);
                }
            }
        }
        emit("", &ids, &parents, &exists, &mut result);
        for id in &ids {
            if !result.contains(id) {
                result.push(*id);
            }
        }
        let root = self.root;
        self.graph.set(root, key::TRACKS, ids_value(&result));
    }

    /// Deletes a track. Its children go to its own parent rather than keeping a dangling link. The
    /// master cannot be deleted.
    pub fn remove_track(&mut self, track: Uuid) {
        let Some(caps) = self.caps(track) else {
            return;
        };
        if caps.is_master() {
            return;
        }
        let me = uuid_to_string(track);
        let my_parent = self.parent_str(track);
        // Its devices' state onto their boxes first: an undo builds them again from those boxes.
        self.snapshot_plugin_states_for(track);
        let ids = self.stored_track_ids();
        let root = self.root;
        self.graph.begin_transaction();
        for u in &ids {
            if self.graph.contains(*u) && self.parent_str(*u) == me {
                self.graph.set(*u, key::PARENT, my_parent.as_str());
            }
        }
        let remaining: Vec<Uuid> = ids.into_iter().filter(|u| *u != track).collect();
        self.graph.set(root, key::TRACKS, ids_value(&remaining));
        self.graph.delete_box(track);
        self.normalize_track_order();
        self.graph.commit_transaction();
    }

    /// Deletes several tracks in one undo step. Children of a deleted track go to the nearest
    /// SURVIVING ancestor. The master is skipped.
    pub fn remove_tracks(&mut self, tracks: &[Uuid]) {
        let deleted: BTreeSet<String> = tracks
            .iter()
            .filter(|t| self.caps(**t).is_some_and(|c| !c.is_master()))
            .map(|t| uuid_to_string(*t))
            .collect();
        if deleted.is_empty() {
            return;
        }
        let doomed: Vec<Uuid> = tracks
            .iter()
            .copied()
            .filter(|t| deleted.contains(&uuid_to_string(*t)))
            .collect();
        for &t in tracks {
            if self.track_box(t).is_some() {
                self.snapshot_plugin_states_for(t);
            }
        }
        let root = self.root;
        self.graph.begin_transaction();
        for u in self.stored_track_ids() {
            if !self.graph.contains(u) {
                continue;
            }
            let mut p = self.parent_str(u);
            if !deleted.contains(&p) {
                continue;
            }
            while !p.is_empty() && deleted.contains(&p) {
                p = self.parent_str(zonus_box::uuid_from_str(&p));
            }
            self.graph.set(u, key::PARENT, p);
        }
        let remaining: Vec<Uuid> = self
            .stored_track_ids()
            .into_iter()
            .filter(|u| !deleted.contains(&uuid_to_string(*u)))
            .collect();
        self.graph.set(root, key::TRACKS, ids_value(&remaining));
        for t in doomed {
            if self.graph.contains(t) {
                self.graph.delete_box(t);
            }
        }
        self.normalize_track_order();
        self.graph.commit_transaction();
    }

    /// Moves a track to `new_index`, never above the master; a folder's subtree follows it.
    pub fn move_track(&mut self, track: Uuid, new_index: i64) {
        if !self.caps(track).is_some_and(|c| c.can_be_reordered()) {
            return;
        }
        let mut ids = self.stored_track_ids();
        let Some(cur) = ids.iter().position(|u| *u == track) else {
            return;
        };
        let to = self.clamp_track_index(new_index, ids.len());
        if to == cur {
            return;
        }
        ids.remove(cur);
        ids.insert(to, track);
        let root = self.root;
        self.graph.begin_transaction();
        self.graph.set(root, key::TRACKS, ids_value(&ids));
        self.normalize_track_order();
        self.graph.commit_transaction();
    }

    /// Moves a track and sets its parent in one undo step (a header drag). Never onto itself,
    /// never under the master, never above it.
    pub fn move_track_to(&mut self, track: Uuid, new_index: i64, parent: Uuid) {
        let Some(caps) = self.caps(track) else {
            return;
        };
        if caps.is_master() {
            return;
        }
        let mut parent = if parent == track { Uuid::nil() } else { parent };
        if self
            .graph
            .get_box(parent)
            .is_some_and(|b| b.get(key::IS_MASTER).to_bool())
        {
            parent = Uuid::nil();
        }
        let mut ids = self.stored_track_ids();
        let Some(cur) = ids.iter().position(|u| *u == track) else {
            return;
        };
        let to = self.clamp_track_index(new_index, ids.len());
        let root = self.root;
        self.graph.begin_transaction();
        ids.remove(cur);
        ids.insert(to.min(ids.len()), track);
        self.graph.set(root, key::TRACKS, ids_value(&ids));
        let p = if parent.is_nil() {
            String::new()
        } else {
            uuid_to_string(parent)
        };
        self.graph.set(track, key::PARENT, p);
        self.normalize_track_order();
        self.graph.commit_transaction();
    }

    /// Puts `ids` at `index` (or the end), never above the master, then normalises. No transaction
    /// of its own: the caller's step (a paste, an import) holds it.
    pub fn place_tracks_at(&mut self, ids: &[Uuid], index: i64) {
        let mut order = self.stored_track_ids();
        for id in ids {
            if let Some(i) = order.iter().position(|u| u == id) {
                order.remove(i);
            }
        }
        let mut at = if index < 0 || index as usize > order.len() {
            order.len()
        } else {
            index as usize
        };
        at = at.max(self.first_reorderable_index().min(order.len()));
        for id in ids {
            order.insert(at, *id);
            at += 1;
        }
        let root = self.root;
        self.graph.set(root, key::TRACKS, ids_value(&order));
        self.normalize_track_order();
    }

    /// `desired`, or "<desired> 2", "<desired> 3", ... when a track already has it.
    pub fn unique_track_name(&self, desired: &str) -> String {
        let taken: Vec<String> = self.tracks().iter().map(|t| self.track_name(*t)).collect();
        if !taken.iter().any(|n| n == desired) {
            return desired.to_string();
        }
        (2..)
            .map(|n| format!("{desired} {n}"))
            .find(|c| !taken.contains(c))
            .expect("an unused name exists")
    }
}

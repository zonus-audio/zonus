//! Timeline markers and regions (`ProjectMarkers.cpp`): an array on the root box, every edit
//! re-writing the whole list in one step through `set_markers`. Stored in seconds and read back at
//! the project's rate, so a marker stays on the audio it annotates across tempo edits.

use std::collections::BTreeSet;

use super::Project;
use super::track_props::trimmed;
use crate::marker_list::MarkerList;
use crate::schema::{self, key};
use crate::timeline::Marker;

impl Project {
    /// The marker list as of the last committed change, at the current rate (see `tempo_cache`).
    pub fn markers(&self) -> MarkerList {
        let now = (self.graph.sync_count(), self.time_conv().rate().to_bits());
        if let Some((at, list)) = self.marker_cache.borrow().as_ref()
            && *at == now
        {
            return list.clone();
        }
        let list = MarkerList::new(self.read_markers());
        *self.marker_cache.borrow_mut() = Some((now, list.clone()));
        list
    }

    /// An old project without a `markers` key has none; no default marker is made up.
    fn read_markers(&self) -> Vec<Marker> {
        let Some(root) = self.root_box() else {
            return Vec::new();
        };
        let tc = self.time_conv();
        let field = |v: &zonus_box::Value, k: &str| {
            v.as_object()
                .and_then(|o| o.get(k))
                .cloned()
                .unwrap_or_default()
        };
        root.get(key::MARKERS)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .map(|v| {
                let start_sec = field(v, "startSec").to_double();
                Marker {
                    start: tc.to_samples(start_sec),
                    length: tc.span_length(start_sec, field(v, "lengthSec").to_double()),
                    name: field(v, "name").to_text(),
                    colour: crate::schema::colour_argb(&field(v, "colour")),
                }
            })
            .collect()
    }

    /// Replaces the whole list, sorted by start, as one undo step.
    pub fn set_markers(&mut self, list: Vec<Marker>) {
        if self.root_box().is_none() {
            return;
        }
        let canonical = MarkerList::new(list);
        let value = schema::markers_to_value(&self.time_conv(), canonical.markers());
        let root = self.root;
        self.graph.begin_transaction();
        self.graph.set(root, key::MARKERS, value);
        self.graph.commit_transaction();
    }

    /// Adds a marker (a region when `length > 0`) after any at the same start; returns its index.
    pub fn add_marker(&mut self, start: i64, name: &str, colour: u32, length: i64) -> i32 {
        let mut list = self.markers().markers().to_vec();
        let start = start.max(0);
        let idx = list.iter().take_while(|m| m.start <= start).count();
        list.insert(
            idx,
            Marker {
                start,
                length: length.max(0),
                name: name.to_string(),
                colour,
            },
        );
        self.set_markers(list);
        idx as i32
    }

    /// Runs `f` on marker `index` and writes the list back; out of range does nothing.
    fn edit_marker(&mut self, index: i32, f: impl FnOnce(&mut Marker)) {
        let mut list = self.markers().markers().to_vec();
        let Some(m) = usize::try_from(index).ok().and_then(|i| list.get_mut(i)) else {
            return;
        };
        f(m);
        self.set_markers(list);
    }

    pub fn remove_marker(&mut self, index: i32) {
        let mut list = self.markers().markers().to_vec();
        if let Ok(i) = usize::try_from(index)
            && i < list.len()
        {
            list.remove(i);
            self.set_markers(list);
        }
    }

    /// Removes several in one step; no valid index, no step.
    pub fn remove_markers(&mut self, indices: &[i32]) {
        let list = self.markers().markers().to_vec();
        let remove: BTreeSet<i32> = indices.iter().copied().collect();
        let kept: Vec<Marker> = list
            .iter()
            .enumerate()
            .filter(|(i, _)| !remove.contains(&(*i as i32)))
            .map(|(_, m)| m.clone())
            .collect();
        if kept.len() != list.len() {
            self.set_markers(kept);
        }
    }

    pub fn move_marker(&mut self, index: i32, start: i64) {
        self.edit_marker(index, |m| m.start = start.max(0));
    }

    /// A group drag: every valid index moves by `delta`, clamped at the origin, one step.
    pub fn move_markers(&mut self, indices: &[i32], delta: i64) {
        if delta == 0 {
            return;
        }
        let mut list = self.markers().markers().to_vec();
        let mut changed = false;
        for &i in indices {
            if let Some(m) = usize::try_from(i).ok().and_then(|i| list.get_mut(i)) {
                m.start = (m.start + delta).max(0);
                changed = true;
            }
        }
        if changed {
            self.set_markers(list);
        }
    }

    /// Trimmed; empty is allowed (a bare flag). The same name writes nothing.
    pub fn rename_marker(&mut self, index: i32, name: &str) {
        let name = trimmed(name);
        let same = usize::try_from(index)
            .ok()
            .and_then(|i| self.markers().markers().get(i).map(|m| m.name == name));
        if same == Some(false) {
            self.edit_marker(index, |m| m.name = name);
        }
    }

    /// Packed ARGB; 0 is the default colour.
    pub fn set_marker_colour(&mut self, index: i32, colour: u32) {
        self.edit_marker(index, |m| m.colour = colour);
    }

    /// Moves and resizes a region in one step, both clamped at 0.
    pub fn set_marker_region(&mut self, index: i32, start: i64, length: i64) {
        self.edit_marker(index, |m| {
            m.start = start.max(0);
            m.length = length.max(0);
        });
    }
}

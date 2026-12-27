//! The marker list (the port of `model/MarkerList`): what the project reads off the root's
//! `markers`, sorted by start with equal starts in their stored order. A plain value: the box graph
//! owns the data, undo and persistence.

use crate::timeline::Marker;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkerList {
    items: Vec<Marker>,
}

impl MarkerList {
    /// Sorted by start, stably.
    pub fn new(mut items: Vec<Marker>) -> Self {
        items.sort_by_key(|m| m.start);
        Self { items }
    }

    pub fn markers(&self) -> &[Marker] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The default name for the next marker, shared by every way of adding one.
    pub fn suggest_name(&self) -> String {
        format!("Marker {}", self.items.len() + 1)
    }

    /// The first marker starting strictly after `pos` ("next marker"), or -1.
    pub fn index_after(&self, pos: i64) -> i32 {
        self.items
            .iter()
            .position(|m| m.start > pos)
            .map_or(-1, |i| i as i32)
    }

    /// The last marker starting strictly before `pos` ("previous marker"), or -1.
    pub fn index_before(&self, pos: i64) -> i32 {
        self.items
            .iter()
            .rposition(|m| m.start < pos)
            .map_or(-1, |i| i as i32)
    }
}

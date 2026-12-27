//! A strip dragged by its name to another place in the mixer (C++ `MixerView::stripsMouseDrag`'s
//! reorder, `commitReorder`, `paintReorderMarker`), and the order Tab walks when strips are named
//! in place (`renameNextStrip`).
//!
//! Armed on the press and started only past 4 px, so a click on a name is a click. Where a
//! drop lands depends on the layout in effect: the default layout is the project, so the track
//! itself moves (one undo step, the arrangement follows); a named layout is a view of its own, so
//! only its entry moves. The move is by track, not by row on screen, so the hidden and cue-mix
//! filters cannot shift it by one.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::track_layouts::{Scope, move_entry, reconcile};

use crate::geometry::Rect;
use crate::mixer_sends::DRAG_SLACK;

/// A name pressed: the strip it is, and where it would land once it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripReorder {
    pub from: usize,
    /// None until the pointer has moved past the slack: still a click.
    pub to: Option<usize>,
    start_x: i32,
}

impl StripReorder {
    pub fn arm(from: usize, x: i32) -> Self {
        Self {
            from,
            to: None,
            start_x: x,
        }
    }

    /// The pointer at `x` over the strips `strips` (left to right): the row whose centre it is left
    /// of, else the last. True when the target changed.
    pub fn drag_to(&mut self, x: i32, strips: &[Rect]) -> bool {
        if self.to.is_none() && (x - self.start_x).abs() < DRAG_SLACK {
            return false;
        }
        let last = strips.len().saturating_sub(1);
        let to = strips
            .iter()
            .position(|r| x < r.x + r.w / 2)
            .unwrap_or(last);
        let changed = self.to != Some(to);
        self.to = Some(to);
        changed
    }

    /// Where the dragged strip would land: a 3 px line at the target's leading edge (its right
    /// edge when moving right).
    pub fn marker(&self, strips: &[Rect]) -> Option<Rect> {
        let to = self.to?;
        let t = strips.get(to)?;
        let x = if to > self.from { t.right() } else { t.x };
        Some(Rect::new(x - 1, t.y, 3, t.h))
    }
}

/// The strip of `from` dropped where `to` stands (both tracks). True when something moved.
pub fn commit(p: &mut Project, from: Uuid, to: Uuid) -> bool {
    if from == to {
        return false;
    }
    if let Some(mut l) = p.active_track_layout(Scope::Mixer) {
        l.entries = reconcile(&l, &p.track_box_ids_in_order());
        let at = |t: Uuid| {
            l.entries
                .iter()
                .position(|e| !e.is_separator() && e.track == t)
        };
        let (Some(a), Some(b)) = (at(from), at(to)) else {
            return false;
        };
        move_entry(&mut l.entries, a as i32, b as i32);
        p.save_track_layout(&l);
        return true;
    }
    let Some(target) = p.tracks().iter().position(|t| *t == to) else {
        return false;
    };
    let before = p.tracks();
    p.move_track(from, target as i64);
    p.tracks() != before
}

/// The strips Tab names, in their order on screen: those whose track can be renamed.
pub fn rename_order(p: &Project, strips: &[Uuid]) -> Vec<Uuid> {
    strips
        .iter()
        .copied()
        .filter(|t| p.caps(*t).is_some_and(|c| c.can_be_renamed()))
        .collect()
}

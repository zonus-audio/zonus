//! Tab and ⇧Tab in a name field (C++ `ValueEntry::onTab` and its owners' `renameNext`): the name
//! typed is kept, then the next name of the same kind opens, where the eye goes next -- the track
//! names down the column, a track's clips in time, a folder's takes down its rows, a comp's chips
//! to the right, the markers and the tempo points along the timeline. The end is the end: Tab
//! there has committed, and stops. A clip's numbers and a comp result's name have no next.

use std::collections::BTreeSet;

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::arrangement::{Arrangement, ClipKind};
use crate::arrangement_folds::first_take_on;
use crate::clip_hit::spans;

/// The item after (or before) `from` in `order`; None at either end, or when `from` is not in it.
pub fn step<T: PartialEq + Copy>(order: &[T], from: T, forward: bool) -> Option<T> {
    let at = order.iter().position(|x| *x == from)?;
    let next = if forward {
        at.checked_add(1)?
    } else {
        at.checked_sub(1)?
    };
    order.get(next).copied()
}

/// The index after (or before) `index` in a list of `len`.
pub fn next_index(len: usize, index: usize, forward: bool) -> Option<usize> {
    let order: Vec<usize> = (0..len).collect();
    step(&order, index, forward)
}

/// The next track name down (or up) the header column: in row order, among the tracks that can be
/// renamed and show a name slot.
pub fn next_track(a: &Arrangement, from: Uuid, forward: bool) -> Option<Uuid> {
    let order: Vec<Uuid> = a
        .lanes()
        .iter()
        .filter(|l| !l.small)
        .map(|l| &a.rows.tracks[l.index])
        .filter(|t| t.caps.can_be_renamed() && a.track_name_rect(t.id).is_some())
        .map(|t| t.id)
        .collect();
    step(&order, from, forward)
}

/// The next clip of `from`'s track in time, audio and MIDI alike (a comp result is not one), with
/// that track.
pub fn next_clip(project: &Project, from: Uuid, forward: bool) -> Option<(Uuid, Uuid)> {
    let track = project.track_of_clip(from).or_else(|| {
        let t = project.track_of_midi_clip(from);
        (!t.is_nil()).then_some(t)
    })?;
    let mut clips: Vec<_> = spans(project, track)
        .into_iter()
        .filter(|s| s.kind != ClipKind::Comp)
        .collect();
    clips.sort_by_key(|s| s.start);
    let order: Vec<Uuid> = clips.iter().map(|s| s.id).collect();
    step(&order, from, forward).map(|c| (c, track))
}

/// The next take down (or up) its folder: one a row, the row's first, in row order.
pub fn next_take(project: &Project, from: Uuid, forward: bool) -> Option<Uuid> {
    let cg = project.comp_of_take(from)?;
    let rows: BTreeSet<i32> = (project.take_ids(cg).into_iter().enumerate())
        .map(|(i, take)| match project.take_lane(take) {
            -1 => i as i32,
            l => l,
        })
        .collect();
    let order: Vec<Uuid> = (rows.into_iter())
        .filter_map(|k| first_take_on(project, cg, k))
        .collect();
    step(&order, from, forward)
}

/// The next chip of comp group `comp` to the right (or left).
pub fn next_chip(project: &Project, comp: Uuid, index: usize, forward: bool) -> Option<usize> {
    next_index(project.comps(comp).len(), index, forward)
}

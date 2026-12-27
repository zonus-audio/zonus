//! Committing a hand's edit to a track send -- its level, pan or mute -- the way a fader commits
//! (`model/SendEdits`): a move made while an envelope is reading the control is NOT committed, or it
//! would silently overwrite the manual value underneath. Every send control comes through here.
//! The index is the runtime send list's (`Project::sends`), as in C++.

use zonus_box::Uuid;

use crate::automation_target as target;
use crate::project::Project;

fn key_for(p: &Project, track: Uuid, index: i32, key_of: fn(Uuid) -> String) -> Option<String> {
    let sends = p.sends(track);
    usize::try_from(index)
        .ok()
        .and_then(|i| sends.get(i))
        .map(|s| key_of(s.target))
}

fn reading(p: &Project, track: Uuid, index: i32, key_of: fn(Uuid) -> String) -> bool {
    key_for(p, track, index, key_of)
        .is_some_and(|k| p.track_box(track).is_some() && p.is_automation_reading_now(track, &k))
}

/// Is an envelope driving this send's level right now? False for a send that does not exist.
pub fn gain_is_reading(p: &Project, track: Uuid, index: i32) -> bool {
    reading(p, track, index, target::send_gain_key)
}

pub fn pan_is_reading(p: &Project, track: Uuid, index: i32) -> bool {
    reading(p, track, index, target::send_pan_key)
}

pub fn mute_is_reading(p: &Project, track: Uuid, index: i32) -> bool {
    reading(p, track, index, target::send_mute_key)
}

fn exists(p: &Project, track: Uuid, index: i32) -> bool {
    usize::try_from(index).is_ok_and(|i| i < p.sends(track).len())
}

/// One undo step, unless the envelope is driving the control; whether it was committed.
pub fn commit_gain(p: &mut Project, track: Uuid, index: i32, gain: f32) -> bool {
    if !exists(p, track, index) || gain_is_reading(p, track, index) {
        return false;
    }
    p.set_send_gain(track, index, gain);
    true
}

pub fn commit_pan(p: &mut Project, track: Uuid, index: i32, pan: f32) -> bool {
    if !exists(p, track, index) || pan_is_reading(p, track, index) {
        return false;
    }
    p.set_send_pan(track, index, pan);
    true
}

pub fn commit_mute(p: &mut Project, track: Uuid, index: i32, muted: bool) -> bool {
    if !exists(p, track, index) || mute_is_reading(p, track, index) {
        return false;
    }
    p.set_send_mute(track, index, muted);
    true
}

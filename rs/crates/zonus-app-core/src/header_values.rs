//! The pan's and the fader's numbers in a track's header: what each shows, where the field that
//! types it goes, and what a typed one means. The numbers read and parse as the mixer's read-outs
//! do (`strip_math`).

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::{Arrangement, METER_RESERVE};
use crate::name_tab::step;
use crate::strip_math::{
    fader_top_gain, gain_db_label, pan_label, parse_db_to_gain, parse_pan_label,
};
use crate::track_layout::TrackState;
use crate::track_slots::Slot;

/// The number beside a control, or the number itself; None for a slot that has none.
pub fn value_of(slot: Slot) -> Option<Slot> {
    match slot {
        Slot::Pan | Slot::PanValue => Some(Slot::PanValue),
        Slot::Fader | Slot::GainValue => Some(Slot::GainValue),
        _ => None,
    }
}

/// What `value` reads for a track in `state`.
pub fn label(state: &TrackState, value: Slot) -> String {
    if value == Slot::PanValue {
        pan_label(state.pan)
    } else {
        gain_db_label(state.gain)
    }
}

/// Whether an envelope plays `track`'s `value` now, so typing one would change nothing heard.
pub fn is_read(project: &Project, track: Uuid, value: Slot) -> bool {
    let k = if value == Slot::PanValue {
        key::PAN
    } else {
        key::GAIN
    };
    project.is_automation_reading_now(track, k)
}

/// `text` typed as `track`'s `value`, one undo step. False when it changed nothing: it is no
/// number, or it is what the number read already -- which is rounded, so writing it back would
/// move the control under a hand that only walked past with Tab.
pub fn commit(
    project: &mut Project,
    track: Uuid,
    state: &TrackState,
    value: Slot,
    text: &str,
) -> bool {
    if text.trim() == label(state, value) || is_read(project, track, value) {
        return false;
    }
    if value == Slot::PanValue {
        let Some(pan) = parse_pan_label(text) else {
            return false;
        };
        project.set_track_pan(track, pan.clamp(-1.0, 1.0));
    } else {
        let Some(gain) = parse_db_to_gain(text) else {
            return false;
        };
        project.set_track_gain(track, gain.clamp(0.0, fader_top_gain()));
    }
    true
}

impl Arrangement {
    /// Whether an envelope plays `track`'s `value`, as the headers last showed it.
    pub(crate) fn envelope_holds(&self, track: Uuid, value: Slot) -> bool {
        (self.automated.iter()).any(|(id, a)| {
            *id == track
                && if value == Slot::PanValue {
                    a.pan.is_some()
                } else {
                    a.gain.is_some()
                }
        })
    }

    /// Where the field for `track`'s `value` goes, in the header column: over the number, or over
    /// its control where the column is too narrow for the number. None when neither shows.
    pub fn value_rect(&self, track: Uuid, value: Slot) -> Option<(f32, f32, f32, f32)> {
        const W: i32 = 52;
        const H: i32 = 20;
        let slots = self.track_slots(track)?;
        let control = if value == Slot::PanValue {
            Slot::Pan
        } else {
            Slot::Fader
        };
        let r = [value, control]
            .into_iter()
            .map(|s| slots.get(s))
            .find(|r| !r.is_empty())?;
        let right = self.header_width() - METER_RESERVE - W;
        let x = (r.x + (r.w - W) / 2).min(right).max(0);
        // Level with the number, which sits beside the fader's groove, under its scale.
        let y = r.y + r.h - H - 1;
        Some((x as f32, y as f32, W as f32, H as f32))
    }

    /// The next track down (or up) the column whose `value` can be typed.
    pub fn next_value(&self, p: &Project, from: Uuid, value: Slot, forward: bool) -> Option<Uuid> {
        let order: Vec<Uuid> = (self.lanes().iter())
            .map(|l| self.rows.tracks[l.index].id)
            .filter(|id| {
                *id == from || (self.value_rect(*id, value).is_some() && !is_read(p, *id, value))
            })
            .collect();
        step(&order, from, forward)
    }
}

//! What an incoming message means (the decoding half of the C++ `ControlSurface.h`): pure
//! functions over the raw bytes, a mapping and the target's present value, so every rule
//! is pinned by a test without a device, a window or a callback.

use super::{
    Address, AddressKind, ButtonMode, Mapping, MappingState, Takeover, TargetKind, ValueMode,
    claim_key, is_continuous_target,
};
use crate::fader_law::{fader_range, fader_top_gain};

fn status(b: &[u8]) -> u8 {
    b.first().copied().unwrap_or(0)
}
fn data(b: &[u8], i: usize) -> u8 {
    b.get(i).copied().unwrap_or(0) & 0x7f
}
fn is_note_on(b: &[u8]) -> bool {
    status(b) & 0xf0 == 0x90 && data(b, 2) != 0
}
fn is_note_off(b: &[u8]) -> bool {
    status(b) & 0xf0 == 0x80 || (status(b) & 0xf0 == 0x90 && data(b, 2) == 0)
}

/// The address a message occupies, `None`-kinded for anything not mappable (clock, sysex...). A
/// note-OFF answers with its note's own address on purpose: the address is CLAIMED, so the off has
/// to be recognised or it escapes into an instrument left holding a note.
pub fn address_of(b: &[u8]) -> Address {
    let s = status(b);
    let (kind, number) = match s & 0xf0 {
        0xb0 => (AddressKind::Controller, data(b, 1)),
        0x80 | 0x90 => (AddressKind::Note, data(b, 1)),
        0xe0 => (AddressKind::PitchBend, 0),
        0xc0 => (AddressKind::ProgramChange, data(b, 1)),
        0xd0 => (AddressKind::ChannelPressure, 0),
        _ => return Address::default(),
    };
    Address {
        kind,
        channel: i32::from(s & 0x0f) + 1,
        number: i32::from(number),
    }
}

/// The claim key a live message occupies, or -1: what the engine's MIDI-thread gate tests.
pub fn claim_key_of(b: &[u8]) -> i32 {
    claim_key(&address_of(b))
}

/// The 0..127 a message carries. Pitch bend is fourteen bits scaled down: nothing this surface
/// drives has more than seven bits of meaning.
pub fn raw_value(b: &[u8]) -> i32 {
    match status(b) & 0xf0 {
        0xb0 => i32::from(data(b, 2)),
        0x90 if is_note_on(b) => i32::from(data(b, 2)),
        0x80 | 0x90 => 0,
        0xe0 => (i32::from(data(b, 1)) | (i32::from(data(b, 2)) << 7)) >> 7,
        0xd0 => i32::from(data(b, 1)),
        0xc0 => 127, // a push, not a position
        _ => 0,
    }
}

/// Whether this message is the PRESS. Only a press acts: a verb fired on both edges fires twice
/// per push, which on a toggle means nothing happens at all.
pub fn is_press(b: &[u8]) -> bool {
    if is_note_on(b) {
        return true;
    }
    if is_note_off(b) {
        return false;
    }
    if status(b) & 0xf0 == 0xc0 {
        return true;
    }
    raw_value(b) >= 64 // a switch sending a CC: >= 64 is down
}

/// 0..127 to 0..1 travel.
pub fn normalised_from(raw: i32) -> f32 {
    (raw as f32 / 127.0).clamp(0.0, 1.0)
}

/// 0..127 to -1..1 with 64 EXACTLY centre, where a detent sits: the two halves scale differently on
/// purpose.
pub fn pan_from(raw: i32) -> f32 {
    let v = raw.clamp(0, 127);
    if v <= 64 {
        (v - 64) as f32 / 64.0
    } else {
        (v - 64) as f32 / 63.0
    }
}

/// A target's model value as 0..1 travel, through the mixer's own fader law for gain. A remapped
/// controller passes through untouched: bending a linear sweep into a fader curve on the way to a
/// plug-in that applies its own is two curves nobody asked for.
pub fn to_norm(k: TargetKind, model: f32) -> f32 {
    match k {
        TargetKind::SendCc => model.clamp(0.0, 1.0),
        TargetKind::TrackPan => (model * 0.5 + 0.5).clamp(0.0, 1.0),
        _ => fader_range().convert_to_0to1(model.clamp(0.0, fader_top_gain())),
    }
}

pub fn from_norm(k: TargetKind, norm: f32) -> f32 {
    match k {
        TargetKind::SendCc => norm.clamp(0.0, 1.0),
        TargetKind::TrackPan => (norm * 2.0 - 1.0).clamp(-1.0, 1.0),
        _ => fader_range().convert_from_0to1(norm.clamp(0.0, 1.0)),
    }
}

/// How many steps a relative encoder moved. 64 is no movement in EVERY encoding, two's complement
/// included: no encoder means "from the top to silence" by it, and a pot left in the wrong mode
/// sends exactly 64.
pub fn relative_delta(mode: ValueMode, raw: i32) -> i32 {
    if raw == 64 {
        return 0;
    }
    match mode {
        ValueMode::Relative2s => {
            if raw < 64 {
                raw
            } else {
                raw - 128
            }
        }
        ValueMode::RelativeSignBit => {
            if raw < 64 {
                raw
            } else {
                -(raw - 64)
            }
        }
        ValueMode::RelativeOffset => raw - 64,
        ValueMode::Absolute => 0,
    }
}

/// One encoder detent: 127 of them cross the fader, as the steps of an absolute control do.
pub const RELATIVE_STEP: f32 = 1.0 / 127.0;
/// How close an absolute control must land to count as picked up, when it has not crossed.
pub const PICKUP_TOLERANCE: i32 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoolOp {
    #[default]
    Toggle,
    SetFalse,
    SetTrue,
}

/// What should happen; `kind` `None` means nothing (unmapped, a toggle's release, a pickup not
/// caught up yet).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action {
    pub kind: TargetKind,
    pub command_id: i32,
    pub strip: i32,
    /// Gain targets: linear gain. Pan: -1..1. `SendCc`: 0..1.
    pub value: f32,
    pub bool_op: BoolOp,
    pub cc_number: i32,
    pub cc_channel: i32,
}

impl Default for Action {
    fn default() -> Self {
        Self {
            kind: TargetKind::None,
            command_id: 0,
            strip: 0,
            value: 0.0,
            bool_op: BoolOp::Toggle,
            cc_number: 1,
            cc_channel: 1,
        }
    }
}

/// What an incoming message means (C++ `resolve`). `current` is the target's model value (linear
/// gain, or -1..1 pan), read only by pickup and the relative modes; `state` is pickup's memory,
/// reset by the caller on a bank change.
pub fn resolve(m: &Mapping, msg: &[u8], current: f32, state: &mut MappingState) -> Action {
    let mut a = Action::default();
    let raw = raw_value(msg);

    if is_continuous_target(m.target.kind) {
        let norm;
        if m.value_mode == ValueMode::Absolute {
            // Pickup compares in the HARDWARE's units -- one tolerance means the same travel all
            // along the taper -- and accepts a CROSSING, since a fast sweep may never land inside.
            if m.takeover == Takeover::Pickup && !state.caught_up {
                // To nearest, ties to even.
                let model_raw =
                    f64::from(to_norm(m.target.kind, current) * 127.0).round_ties_even() as i32;
                let crossed = state.last_raw >= 0
                    && ((state.last_raw <= model_raw && raw >= model_raw)
                        || (state.last_raw >= model_raw && raw <= model_raw));
                let on_it = (raw - model_raw).abs() <= PICKUP_TOLERANCE;
                state.last_raw = raw;
                if !(crossed || on_it) {
                    return a;
                }
                state.caught_up = true;
            } else {
                state.last_raw = raw;
            }
            if m.target.kind == TargetKind::TrackPan {
                a.kind = m.target.kind;
                a.strip = m.target.strip;
                a.value = pan_from(raw);
                return a;
            }
            norm = normalised_from(raw);
        } else {
            let delta = relative_delta(m.value_mode, raw);
            if delta == 0 {
                return a;
            }
            norm = (to_norm(m.target.kind, current) + delta as f32 * RELATIVE_STEP).clamp(0.0, 1.0);
        }
        a.kind = m.target.kind;
        a.strip = m.target.strip;
        a.value = from_norm(m.target.kind, norm);
        a.cc_number = m.target.cc_number;
        a.cc_channel = m.target.cc_channel;
        return a;
    }

    // --- buttons ---------------------------------------------------------------------------------
    let down = is_press(msg);
    // A verb has no state to hold: only the press means anything, the release is swallowed.
    if matches!(
        m.target.kind,
        TargetKind::Command
            | TargetKind::TrackSelect
            | TargetKind::BankLeft
            | TargetKind::BankRight
    ) {
        if !down {
            return a;
        }
        a.kind = m.target.kind;
        a.command_id = m.target.command_id;
        a.strip = m.target.strip;
        return a;
    }
    if m.target.kind == TargetKind::None {
        return a;
    }
    // Mute / solo / arm HAVE a state: the button mode decides what a push does.
    a.kind = m.target.kind;
    a.strip = m.target.strip;
    if m.button_mode == ButtonMode::Direct {
        a.bool_op = if down {
            BoolOp::SetTrue
        } else {
            BoolOp::SetFalse
        };
        return a;
    }
    if !down {
        a.kind = TargetKind::None; // a toggle acts once per push, on the way down
        return a;
    }
    a.bool_op = BoolOp::Toggle;
    a
}

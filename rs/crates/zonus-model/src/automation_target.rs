//! An automation target's key, built and read in one place (`model/AutomationTarget.h`), and how a
//! lane is armed. Almost every target is a literal (box, property) pair; a send is the exception,
//! named by the composite `send.<targetUuid>.<field>` because a send has no property of its own.

use zonus_box::{Uuid, uuid_from_str, uuid_to_string};

use crate::schema::key;

/// How a lane is armed: persisted on the lane, NOT undoable. Absent reads as `Read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMode {
    Read = 0,
    Touch = 1,
    Latch = 2,
    Write = 3,
}

impl AutoMode {
    /// A stored value, clamped to the four modes.
    pub fn from_stored(v: i32) -> Self {
        match v.clamp(0, 3) {
            0 => Self::Read,
            1 => Self::Touch,
            2 => Self::Latch,
            _ => Self::Write,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Touch => "Touch",
            Self::Latch => "Latch",
            Self::Write => "Write",
        }
    }
}

pub const SEND_PREFIX: &str = "send.";
pub const GAIN_FIELD: &str = ".gain";
pub const PAN_FIELD: &str = ".pan";
pub const MUTE_FIELD: &str = ".mute";
pub const CC_PREFIX: &str = "cc.";

pub fn send_gain_key(target: Uuid) -> String {
    format!("{SEND_PREFIX}{}{GAIN_FIELD}", uuid_to_string(target))
}

pub fn send_pan_key(target: Uuid) -> String {
    format!("{SEND_PREFIX}{}{PAN_FIELD}", uuid_to_string(target))
}

pub fn send_mute_key(target: Uuid) -> String {
    format!("{SEND_PREFIX}{}{MUTE_FIELD}", uuid_to_string(target))
}

/// A MIDI controller envelope, `cc.<0..127>`; the channel is the track's, not the key's.
pub fn cc_key(controller: i32) -> String {
    format!("{CC_PREFIX}{}", controller.clamp(0, 127))
}

pub fn is_cc(k: &str) -> bool {
    k.starts_with(CC_PREFIX)
}

/// The controller a key names, or -1: digits only, 0..=127 ("cc.banana" is not controller 0).
pub fn parse_cc(k: &str) -> i32 {
    let Some(digits) = k.strip_prefix(CC_PREFIX) else {
        return -1;
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return -1;
    }
    // `String::getIntValue` reads at most an int; a longer run of digits is out of range anyway.
    digits
        .parse::<i64>()
        .ok()
        .filter(|n| (0..=127).contains(n))
        .map_or(-1, |n| n as i32)
}

pub fn is_device_param(k: &str) -> bool {
    k.starts_with(key::PARAM_PREFIX)
}

pub fn is_send(k: &str) -> bool {
    k.starts_with(SEND_PREFIX)
}

/// `send.<uuid>.<field>` split into its target and field; `None` for anything else, a malformed or
/// non-canonical uuid included (one that does not read back to the same text names no send).
pub fn parse_send(k: &str) -> Option<(Uuid, &'static str)> {
    if !is_send(k) {
        return None;
    }
    let dot = k.rfind('.')?;
    if dot < SEND_PREFIX.len() {
        return None;
    }
    let id_text = &k[SEND_PREFIX.len()..dot];
    let id = uuid_from_str(id_text);
    if id.is_nil() || uuid_to_string(id) != id_text {
        return None;
    }
    let field = match &k[dot..] {
        GAIN_FIELD => GAIN_FIELD,
        PAN_FIELD => PAN_FIELD,
        MUTE_FIELD => MUTE_FIELD,
        _ => return None,
    };
    Some((id, field))
}

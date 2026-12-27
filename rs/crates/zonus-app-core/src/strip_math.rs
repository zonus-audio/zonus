//! The mixer strip's read-outs and its fader law (the C++ `sdk/ui/MixerStripMath`): pure, so the
//! skins draw whatever these return and the tests hold them to it. The device SDK keeps its own
//! copy for the devices' editors (P4); the app's is `zonus_model::fader_law`, re-exported here.

use zonus_model::typed_value::number;

use crate::typed_number::round_to_int;

// The fader law itself lives in the model, whose control-surface mapping needs it too: one law,
// so a slider, a drawn header fader and a MIDI fader put unity in the same place.
pub use zonus_model::fader_law::{
    FADER_MID_DB, FADER_TOP_DB, SkewedRange, db_to_gain, fader_mid_gain, fader_range,
    fader_top_gain,
};

/// The fader law as the model's axis (C++ `setFaderRange`): what a volume envelope interpolates
/// and is drawn on.
pub fn fader_axis() -> zonus_model::automation_curve::ValueRange {
    let r = fader_range();
    zonus_model::automation_curve::ValueRange {
        start: f64::from(r.start),
        end: f64::from(r.end),
        skew: f64::from(r.skew),
        symmetric_skew: false,
    }
}

/// The bar falls to 82% each tick unless a higher peak arrives.
pub const BAR_DECAY: f32 = 0.82;
/// The peak-hold marker falls much more slowly.
pub const HOLD_DECAY: f32 = 0.985;

/// One GUI tick of the bar: up to `peak` at once, else decay.
pub fn decay_bar(previous: f32, peak: f32) -> f32 {
    peak.max(previous * BAR_DECAY)
}
/// One GUI tick of the peak-hold marker.
pub fn update_hold(previous_hold: f32, peak: f32) -> f32 {
    peak.max(previous_hold * HOLD_DECAY)
}

/// `v` with one decimal place.
fn one_decimal(v: f32) -> String {
    format!("{v:.1}")
}

/// "0.0", "+2.9", "-6.0", "-inf"; no unit (the skin appends one).
pub fn gain_db_label(linear: f32) -> String {
    if linear <= 1.0e-5 {
        return "-inf".into();
    }
    let db = 20.0 * linear.log10();
    if db.abs() < 0.05 {
        return "0.0".into(); // never "-0.0"
    }
    format!("{}{}", if db > 0.0 { "+" } else { "" }, one_decimal(db))
}

/// "-14.0", or "-inf" below the measurement floor (-70 LUFS).
pub fn lufs_label(lufs: f32) -> String {
    if lufs <= -70.0 {
        "-inf".into()
    } else {
        one_decimal(lufs)
    }
}

/// "C" / "L##" / "R##"; a hair off centre is still "C".
pub fn pan_label(pan: f32) -> String {
    let amount = round_to_int(f64::from(pan.abs() * 100.0));
    if amount == 0 {
        return "C".into();
    }
    format!("{}{amount}", if pan < 0.0 { "L" } else { "R" })
}

/// A typed dB read-out ("-6", "+2.9", "0.0 dB", "-inf") as a linear gain; None when the text
/// is not one. A comma serves as the decimal point. Not clamped to any fader range.
pub fn parse_db_to_gain(text: &str) -> Option<f32> {
    let mut s = text.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("-inf") {
        return Some(0.0);
    }
    if s.ends_with("db") {
        s = s[..s.len() - 2].trim().to_string();
    }
    number(&s).map(|db| db_to_gain(db as f32))
}

/// "mono" at 0, "100%" at normal, "200%" wide.
pub fn width_label(width: f32) -> String {
    match round_to_int(f64::from(width * 100.0)) {
        0 => "mono".into(),
        pct => format!("{pct}%"),
    }
}

pub fn parse_width_label(text: &str) -> Option<f32> {
    let mut s = text.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("mono") {
        return Some(0.0);
    }
    if s.ends_with('%') {
        s = s[..s.len() - 1].trim().to_string();
    }
    number(&s).map(|pct| ((pct / 100.0) as f32).clamp(0.0, 2.0))
}

/// "C", "L50", "R30", or a plain signed percentage (negative is left).
pub fn parse_pan_label(text: &str) -> Option<f32> {
    let s = text.trim().to_uppercase();
    if s.is_empty() {
        return None;
    }
    if s == "C" {
        return Some(0.0);
    }
    let (mut sign, rest) = match s.chars().next() {
        Some('L') => (-1.0f32, &s[1..]),
        Some('R') => (1.0, &s[1..]),
        _ => (0.0, s.as_str()),
    };
    let v = number(rest)?;
    if sign == 0.0 {
        sign = if v < 0.0 { -1.0 } else { 1.0 };
    }
    Some((sign * (v.abs() / 100.0) as f32).clamp(-1.0, 1.0))
}

/// How near its default, as a fraction of its travel, a knob's drag catches on it: zonus-ui's
/// detent, so the app's painted knobs catch as its widgets do.
pub const KNOB_CATCH: f32 = 0.02;

/// `value` on a knob whose travel is `span` wide, put on `home` when within `KNOB_CATCH` of it.
pub fn caught(value: f32, home: f32, span: f32) -> f32 {
    if (value - home).abs() < KNOB_CATCH * span {
        home
    } else {
        value
    }
}

/// A pan (-1..1) dragged `up` pixels (negative is down) from `start`, `pixels` for the whole
/// sweep, caught on the centre.
pub fn dragged_pan(start: f32, up: f32, pixels: f32) -> f32 {
    caught(
        (start + up / pixels.max(1.0) * 2.0).clamp(-1.0, 1.0),
        0.0,
        2.0,
    )
}

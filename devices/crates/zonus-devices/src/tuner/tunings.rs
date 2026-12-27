//! The tunings poly mode knows (C++ `TunerTunings.h`): what "every string at once" is measured
//! against. Append-only, since a session stores the index; strings lowest first, as MIDI notes.

pub const MAX_STRINGS: usize = 8;

#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    pub name: &'static str,
    pub count: usize,
    /// Lowest string first; entries past `count` unused.
    pub midi: [i32; MAX_STRINGS],
}

const fn t(name: &'static str, count: usize, midi: [i32; MAX_STRINGS]) -> Tuning {
    Tuning { name, count, midi }
}

pub const ALL: [Tuning; 14] = [
    t("Guitar Standard", 6, [40, 45, 50, 55, 59, 64, 0, 0]),
    t("Guitar Drop D", 6, [38, 45, 50, 55, 59, 64, 0, 0]),
    t("Guitar Eb Standard", 6, [39, 44, 49, 54, 58, 63, 0, 0]),
    t("Guitar D Standard", 6, [38, 43, 48, 53, 57, 62, 0, 0]),
    t("Guitar Drop C", 6, [36, 43, 48, 53, 57, 62, 0, 0]),
    t("Guitar DADGAD", 6, [38, 45, 50, 55, 57, 62, 0, 0]),
    t("Guitar Open G", 6, [38, 43, 50, 55, 59, 62, 0, 0]),
    t("Guitar Open D", 6, [38, 45, 50, 54, 57, 62, 0, 0]),
    t("Guitar Open E", 6, [40, 47, 52, 56, 59, 64, 0, 0]),
    t("7-String Standard", 7, [35, 40, 45, 50, 55, 59, 64, 0]),
    t("8-String Standard", 8, [30, 35, 40, 45, 50, 55, 59, 64]),
    t("Bass Standard", 4, [28, 33, 38, 43, 0, 0, 0, 0]),
    t("Bass Drop D", 4, [26, 33, 38, 43, 0, 0, 0, 0]),
    t("5-String Bass", 5, [23, 28, 33, 38, 43, 0, 0, 0]),
];

pub const NAMES: [&str; 14] = [
    "Guitar Standard",
    "Guitar Drop D",
    "Guitar Eb Standard",
    "Guitar D Standard",
    "Guitar Drop C",
    "Guitar DADGAD",
    "Guitar Open G",
    "Guitar Open D",
    "Guitar Open E",
    "7-String Standard",
    "8-String Standard",
    "Bass Standard",
    "Bass Drop D",
    "5-String Bass",
];

/// The tuning at `index`, clamped.
pub fn at(index: i32) -> &'static Tuning {
    &ALL[index.clamp(0, ALL.len() as i32 - 1) as usize]
}

/// The fundamental string `string` should sound at: its MIDI note raised by `capo`, against `ref_a`.
pub fn string_hz(t: &Tuning, string: usize, capo: i32, ref_a: f32) -> f32 {
    ref_a * 2.0f32.powf((t.midi[string] + capo - 69) as f32 / 12.0)
}

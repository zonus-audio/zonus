//! Settings > Metronome (the C++ `MetronomeSettingsTab`), without its widgets: when the click
//! sounds, how often, what each accent sounds like and looks like as MIDI, and the user's accent
//! patterns. Where the click GOES is a bus binding (Audio Settings > Channels & Busses).
//!
//! The page reads the settings it edits on every view, so a control never shows a value it did not
//! load; every edit goes through [`apply`] into `UiSettings`, which the app then saves and hands to
//! the engine (`metronome_settings::click_config`).

use std::path::Path;

use zonus_model::click_notes::{Accent, Pattern, SOUNDING_ACCENTS};
use zonus_model::timeline::TimeSignature;

use crate::click_fill::accent_title;
use crate::metronome_accents::{accent_in, accent_in_mut, resolve_click_sample};
use crate::ui_settings::UiSettings;

/// "Click on": clicks per felt beat, so it means the same in 6/8 as in 4/4; the subdivision is the
/// index + 1.
pub const SUBDIVISIONS: [&str; 4] = [
    "The beat",
    "Eighths (2 per beat)",
    "Triplets (3 per beat)",
    "Sixteenths (4 per beat)",
];

/// "Every": counted within the bar, so half time in 4/4 is beats 1 and 3 wherever playback started.
pub const STRIDES: [(i32, &str); 3] = [
    (1, "Beat"),
    (2, "2nd beat (half time)"),
    (4, "4th beat (one a bar in 4/4)"),
];

/// The grid's column titles.
pub const COLUMNS: [&str; 6] = [
    "Level",
    "Sound",
    "Pitch (Hz)",
    "Length (ms)",
    "MIDI note",
    "Velocity",
];

/// Each number cell's range and step: (min, max, step).
pub const LEVEL: (f64, f64, f64) = (0.0, 1.0, 0.01);
pub const HZ: (f64, f64, f64) = (100.0, 4000.0, 1.0);
pub const LENGTH: (f64, f64, f64) = (5.0, 200.0, 1.0);
pub const NOTE: (f64, f64, f64) = (0.0, 127.0, 1.0);
pub const VELOCITY: (f64, f64, f64) = (1.0, 127.0, 1.0);
pub const CHANNEL: (f64, f64, f64) = (1.0, 16.0, 1.0);

/// One accent's row of the grid.
#[derive(Clone, Debug, PartialEq)]
pub struct AccentRow {
    pub accent: Accent,
    pub title: &'static str,
    pub level: f64,
    /// "Tone", or the file's name, "(missing)" after it when it is gone.
    pub sample: String,
    pub sample_tip: String,
    pub missing: bool,
    /// Pitch and length mean something only for the tone: greyed, not hidden, for a file.
    pub tone: bool,
    pub hz: f64,
    pub length: f64,
    pub note: f64,
    pub velocity: f64,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MetronomeView {
    pub during_playback: bool,
    pub during_recording: bool,
    pub subdivision: usize,
    pub stride: usize,
    pub rows: Vec<AccentRow>,
    pub midi_channel: f64,
}

/// An edit on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum MetronomeEdit {
    DuringPlayback(bool),
    DuringRecording(bool),
    Subdivision(usize),
    Stride(usize),
    Level(Accent, f64),
    Hz(Accent, f64),
    Length(Accent, f64),
    Note(Accent, f64),
    Velocity(Accent, f64),
    MidiChannel(f64),
    /// A file name in the click folder, or None for the tone.
    Sample(Accent, Option<String>),
    /// The user's pattern for a signature, or None to reset it.
    Pattern(TimeSignature, Option<Pattern>),
}

pub fn stride_index(stride: i32) -> usize {
    STRIDES.iter().position(|(s, _)| *s == stride).unwrap_or(0)
}

/// The page as `ui` holds it; samples looked up in `sample_folder`.
pub fn view(ui: &UiSettings, sample_folder: Option<&Path>) -> MetronomeView {
    MetronomeView {
        during_playback: ui.metronome_during_playback,
        during_recording: ui.metronome_during_recording,
        subdivision: (ui.metronome_subdivision.clamp(1, 4) - 1) as usize,
        stride: stride_index(ui.metronome_stride),
        rows: SOUNDING_ACCENTS
            .iter()
            .map(|&a| {
                let x = accent_in(&ui.metronome_accents, a);
                let file = sample_folder.and_then(|f| resolve_click_sample(&x.sample_file, f));
                let missing =
                    !x.sample_file.is_empty() && !file.as_ref().is_some_and(|p| p.is_file());
                let stem = file
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| x.sample_file.clone());
                AccentRow {
                    accent: a,
                    title: accent_title(a),
                    level: f64::from(x.sound.level),
                    sample: if x.sample_file.is_empty() {
                        "Tone".into()
                    } else if missing {
                        format!("{stem} (missing)")
                    } else {
                        stem
                    },
                    sample_tip: match (&file, missing) {
                        (None, _) => "The tone: pitch and length below".into(),
                        (Some(p), true) => {
                            format!("Not found: {} - the tone plays instead", p.display())
                        }
                        (Some(p), false) => p.display().to_string(),
                    },
                    missing,
                    tone: x.sample_file.is_empty(),
                    hz: x.sound.hz,
                    length: f64::from(x.sound.length_ms),
                    note: f64::from(x.midi_note),
                    velocity: f64::from(x.midi_velocity),
                }
            })
            .collect(),
        midi_channel: f64::from(ui.metronome_midi_channel),
    }
}

/// `edit` stored in `ui`; false when it named nothing (an index out of range).
pub fn apply(ui: &mut UiSettings, edit: MetronomeEdit) -> bool {
    let round = |v: f64, (lo, hi, _): (f64, f64, f64)| v.clamp(lo, hi).round() as i32;
    match edit {
        MetronomeEdit::DuringPlayback(on) => ui.metronome_during_playback = on,
        MetronomeEdit::DuringRecording(on) => ui.metronome_during_recording = on,
        MetronomeEdit::Subdivision(i) if i < SUBDIVISIONS.len() => {
            ui.metronome_subdivision = i as i32 + 1;
        }
        MetronomeEdit::Stride(i) if i < STRIDES.len() => ui.metronome_stride = STRIDES[i].0,
        MetronomeEdit::Subdivision(_) | MetronomeEdit::Stride(_) => return false,
        MetronomeEdit::Level(a, v) => {
            accent_in_mut(&mut ui.metronome_accents, a).sound.level =
                v.clamp(LEVEL.0, LEVEL.1) as f32;
        }
        MetronomeEdit::Hz(a, v) => {
            accent_in_mut(&mut ui.metronome_accents, a).sound.hz = v.clamp(HZ.0, HZ.1).round();
        }
        MetronomeEdit::Length(a, v) => {
            accent_in_mut(&mut ui.metronome_accents, a).sound.length_ms = round(v, LENGTH);
        }
        MetronomeEdit::Note(a, v) => {
            accent_in_mut(&mut ui.metronome_accents, a).midi_note = round(v, NOTE)
        }
        MetronomeEdit::Velocity(a, v) => {
            accent_in_mut(&mut ui.metronome_accents, a).midi_velocity = round(v, VELOCITY);
        }
        MetronomeEdit::MidiChannel(v) => ui.metronome_midi_channel = round(v, CHANNEL),
        MetronomeEdit::Sample(a, name) => {
            accent_in_mut(&mut ui.metronome_accents, a).sample_file = name.unwrap_or_default();
        }
        MetronomeEdit::Pattern(sig, Some(p)) => {
            ui.metronome_patterns.set(sig, &p);
        }
        MetronomeEdit::Pattern(sig, None) => ui.metronome_patterns.remove(sig),
    }
    true
}

/// The `ui.json` keys of the metronome, taken from `from` (what the page writes over the file as
/// it is now).
pub fn take_metronome_keys(to: &mut UiSettings, from: &UiSettings) {
    to.metronome_during_playback = from.metronome_during_playback;
    to.metronome_during_recording = from.metronome_during_recording;
    to.metronome_subdivision = from.metronome_subdivision;
    to.metronome_stride = from.metronome_stride;
    to.metronome_accents = from.metronome_accents.clone();
    to.metronome_patterns = from.metronome_patterns.clone();
    to.metronome_midi_channel = from.metronome_midi_channel;
}

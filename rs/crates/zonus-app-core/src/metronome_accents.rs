//! The click's sound per accent and the MIDI it writes (the C++ `model/MetronomeAccents`): a
//! preference about how somebody likes to hear, so it lives in `UiSettings`, not in a project.

use std::path::{Path, PathBuf};

use zonus_box::{Object, Value};
use zonus_model::click_notes::{
    self as click, Accent, NUM_SOUNDING_ACCENTS, SOUNDING_ACCENTS, Sound, Voice,
};

/// One accent: its tone, its MIDI note and velocity, and a sample to play instead of the tone.
#[derive(Clone, Debug, PartialEq)]
pub struct MetronomeAccent {
    pub sound: Sound,
    pub midi_note: i32,
    pub midi_velocity: i32,
    /// A file name inside the click-sample folder (where it was copied when chosen), or an absolute
    /// path; empty for the tone.
    pub sample_file: String,
}

pub type MetronomeAccents = [MetronomeAccent; NUM_SOUNDING_ACCENTS];

/// What the click sounds like with nothing chosen: the engine's tones and the voice's notes.
pub fn default_accents() -> MetronomeAccents {
    let voice = Voice::default();
    std::array::from_fn(|i| MetronomeAccent {
        sound: click::default_sound(SOUNDING_ACCENTS[i]),
        midi_note: voice.notes[i],
        midi_velocity: voice.velocities[i],
        sample_file: String::new(),
    })
}

pub fn accent_in(all: &MetronomeAccents, a: Accent) -> &MetronomeAccent {
    &all[click::slot_of(a)]
}

pub fn accent_in_mut(all: &mut MetronomeAccents, a: Accent) -> &mut MetronomeAccent {
    &mut all[click::slot_of(a)]
}

/// The MIDI voice the accents describe, on `channel`.
pub fn voice_from(all: &MetronomeAccents, channel: i32) -> Voice {
    let mut v = Voice::default();
    for (i, a) in all.iter().enumerate() {
        v.notes[i] = a.midi_note;
        v.velocities[i] = a.midi_velocity;
    }
    v.channel = channel;
    v
}

pub fn accents_to_value(all: &MetronomeAccents) -> Value {
    let mut o = Object::new();
    for a in SOUNDING_ACCENTS {
        let x = accent_in(all, a);
        let mut e = Object::new()
            .with("level", f64::from(x.sound.level))
            .with("hz", x.sound.hz)
            .with("lengthMs", x.sound.length_ms)
            .with("midiNote", x.midi_note)
            .with("midiVelocity", x.midi_velocity);
        if !x.sample_file.is_empty() {
            e = e.with("sample", x.sample_file.as_str());
        }
        o = o.with(click::name_of(a), e);
    }
    o.into()
}

/// Every value clamped on the way in; an accent the file does not name keeps its default.
pub fn accents_from_value(v: &Value) -> MetronomeAccents {
    let mut out = default_accents();
    for a in SOUNDING_ACCENTS {
        let e = v.get(click::name_of(a));
        if !e.is_object() {
            continue;
        }
        let x = accent_in_mut(&mut out, a);
        if e.has_property("level") {
            x.sound.level = (e.get("level").to_double() as f32).clamp(0.0, 2.0);
        }
        if e.has_property("hz") {
            x.sound.hz = e.get("hz").to_double().clamp(20.0, 12000.0);
        }
        if e.has_property("lengthMs") {
            x.sound.length_ms = e.get("lengthMs").to_int().clamp(1, 500);
        }
        if e.has_property("midiNote") {
            x.midi_note = e.get("midiNote").to_int().clamp(0, 127);
        }
        if e.has_property("midiVelocity") {
            x.midi_velocity = e.get("midiVelocity").to_int().clamp(1, 127);
        }
        if e.has_property("sample") {
            x.sample_file = e.get("sample").to_text();
        }
    }
    out
}

/// A file from before the accents (flat keys): read once, gone at the next save. The subdivision is
/// derived exactly as the engine used to, so nothing anybody hears changes on upgrade.
pub fn accents_from_legacy(v: &Value) -> MetronomeAccents {
    let mut out = default_accents();
    let level = |k: &str| (v.get(k).to_double() as f32).clamp(0.0, 2.0);
    let hz = |k: &str| v.get(k).to_double().clamp(20.0, 12000.0);
    {
        let down = accent_in_mut(&mut out, Accent::Downbeat);
        if v.has_property("metronomeDownbeatLevel") {
            down.sound.level = level("metronomeDownbeatLevel");
        }
        if v.has_property("metronomeDownbeatHz") {
            down.sound.hz = hz("metronomeDownbeatHz");
        }
        if v.has_property("metronomeMidiDownbeatNote") {
            down.midi_note = v.get("metronomeMidiDownbeatNote").to_int().clamp(0, 127);
        }
        if v.has_property("metronomeMidiDownbeatVel") {
            down.midi_velocity = v.get("metronomeMidiDownbeatVel").to_int().clamp(1, 127);
        }
    }
    {
        let beat = accent_in_mut(&mut out, Accent::Beat);
        if v.has_property("metronomeBeatLevel") {
            beat.sound.level = level("metronomeBeatLevel");
        }
        if v.has_property("metronomeBeatHz") {
            beat.sound.hz = hz("metronomeBeatHz");
        }
        if v.has_property("metronomeMidiBeatNote") {
            beat.midi_note = v.get("metronomeMidiBeatNote").to_int().clamp(0, 127);
        }
        if v.has_property("metronomeMidiBeatVel") {
            beat.midi_velocity = v.get("metronomeMidiBeatVel").to_int().clamp(1, 127);
        }
    }
    if v.has_property("metronomeToneMs") {
        let ms = v.get("metronomeToneMs").to_int().clamp(1, 500);
        for x in out.iter_mut() {
            x.sound.length_ms = ms;
        }
    }
    let beat = accent_in(&out, Accent::Beat).clone();
    let sub = accent_in_mut(&mut out, Accent::Subdivision);
    sub.sound.level = beat.sound.level * click::SUBDIVISION_LEVEL;
    sub.sound.hz = beat.sound.hz;
    sub.midi_note = beat.midi_note;
    sub.midi_velocity = click::subdivision_velocity_for(beat.midi_velocity);
    out
}

/// Where chosen click samples are copied: the settings folder's `Metronome`.
pub fn click_sample_folder(settings_dir: &Path) -> PathBuf {
    settings_dir.join("Metronome")
}

/// A stored name as a file: inside `folder`, or as it is when absolute; None for the tone.
pub fn resolve_click_sample(name: &str, folder: &Path) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let p = Path::new(name);
    Some(if p.is_absolute() {
        p.to_path_buf()
    } else {
        folder.join(name)
    })
}

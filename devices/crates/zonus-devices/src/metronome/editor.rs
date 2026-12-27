//! The metronome's editor: a panel of knobs (C++ `KnobPanelView`), the right editor rather than a
//! smaller ambition: the device has no hidden state to draw. The three choices are lists; the
//! controls of one source are greyed, not hidden, while the other is chosen.

use crate::knob_panel::{KnobPanel, KnobSpec};

use super::{midi_only, tempo_only};

fn hz(v: f64) -> String {
    format!("{} Hz", v.round() as i64)
}

fn percent(v: f64) -> String {
    format!("{}%", (v as f32 * 100.0).round() as i64)
}

fn whole(v: f64) -> String {
    format!("{}", v.round() as i64)
}

fn ms(v: f64) -> String {
    format!("{} ms", v.round() as i64)
}

const fn knob(key: &'static str, caption: &'static str, format: fn(f64) -> String) -> KnobSpec {
    KnobSpec {
        key,
        caption,
        format: Some(format),
        parse: None,
        bipolar: false,
        choice: false,
        enabled_when: None,
    }
}

/// Four sounds, the app metronome's four accents. The accent's note matters only on the MIDI
/// source; its sound is live on both, since a MIDI clip is what brings it.
static KNOBS: [KnobSpec; 14] = [
    KnobSpec::choice("source", "Source", None),
    knob("downHz", "Downbeat", hz),
    knob("downLevel", "Down Lvl", percent),
    knob("accentHz", "Accent", hz),
    knob("accentLevel", "Accent Lvl", percent),
    knob("beatHz", "Beat", hz),
    knob("beatLevel", "Beat Lvl", percent),
    knob("subHz", "Subdiv", hz),
    knob("subLevel", "Subdiv Lvl", percent),
    knob("lengthMs", "Length", ms),
    KnobSpec::choice("subdiv", "Clicks / beat", None).when(tempo_only),
    KnobSpec::choice("stride", "Every", None).when(tempo_only),
    knob("downNote", "Down note", whole).when(midi_only),
    knob("accentNote", "Accent note", whole).when(midi_only),
];

pub static EDITOR: KnobPanel = KnobPanel { knobs: &KNOBS };

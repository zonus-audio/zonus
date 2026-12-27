//! The Arpeggiator (C++ `ArpDevice`), modelled on Ableton Live's: the suite's MIDI effect. It takes
//! the keys held and plays a figure of them on a grid of the song's beats; the audio passes through
//! untouched. The figure and its timing are `zonus-arp`, the C++ device's pattern engine, which FM
//! Six plays too.
//!
//! As the C++ device does it, to the event: the block's incoming notes are taken first (a key down
//! or up, an all-notes-off ending what sounds), then the figure runs sample by sample; what passes
//! through (a controller, a bend) and what the device plays go out in time order, a passed-through
//! event before a played one on the same sample.
//!
//! Class A but for its three random orders, drawn from
//! a generator seeded by the clock, so no two instances agree.

use zonus_arp::pattern::{Shape, Style, Transpose};
use zonus_arp::{Arp, Event, Retrigger, Settings};
use zonus_device_sdk::{Block, DeviceDef, MidiEvent, ParamSpec, Processor};

pub mod editor;

pub const DIV: usize = 0;
pub const DMOD: usize = 1;
pub const STYLE: usize = 2;
pub const OCTAVES: usize = 3;
pub const OFFSET: usize = 4;
pub const GATE: usize = 5;
pub const SWING: usize = 6;
pub const HOLD: usize = 7;
pub const RETRIG: usize = 8;
pub const RETRIG_BEATS: usize = 9;
pub const REPEATS: usize = 10;
pub const TRANS_MODE: usize = 11;
pub const TRANS_DIST: usize = 12;
pub const TRANS_STEPS: usize = 13;
pub const TRANS_ROOT: usize = 14;
pub const VEL_DECAY: usize = 15;
pub const VEL_TARGET: usize = 16;

pub const DIVISIONS: [&str; 6] = ["1/1", "1/2", "1/4", "1/8", "1/16", "1/32"];
pub const MODIFIERS: [&str; 3] = ["Straight", "Dotted", "Triplet"];
pub const RETRIGGERS: [&str; 3] = ["Off", "Note", "Beat"];
pub const TRANSPOSE_MODES: [&str; 4] = ["Off", "Shift", "Major", "Minor"];
pub const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// The held chord the editor draws, published each block: its size in the first slot, then the
/// notes in the order played, as many as fit.
pub const HELD_COUNT_SLOT: usize = 0;
pub const HELD_SLOTS: usize = 32;
const SLOTS: usize = 1 + HELD_SLOTS;

// Every list is append-only: a preset stores the index (`DeviceContract.inc` pins them).
static PARAMS: [ParamSpec; 17] = [
    ParamSpec::choice("div", "Rate", &DIVISIONS, 3),
    ParamSpec::choice("dmod", "Rate Mod", &MODIFIERS, 0),
    ParamSpec::choice("style", "Style", &zonus_arp::pattern::STYLES, 0),
    ParamSpec::int("octaves", "Octaves", 1, 4, 1),
    ParamSpec::int("offset", "Offset", 0, 16, 0),
    ParamSpec::float("gate", "Gate", 0.05, 0.98, 0.5).with_step(0.001),
    ParamSpec::float("swing", "Swing", 0.25, 0.75, 0.5).with_step(0.001),
    ParamSpec::bool("hold", "Hold", false),
    // Note, as Live defaults.
    ParamSpec::choice("retrig", "Retrigger", &RETRIGGERS, 1),
    ParamSpec::int("retrigbeats", "Retrigger Beats", 1, 16, 4),
    // 0 is for ever.
    ParamSpec::int("repeats", "Repeats", 0, 16, 0),
    ParamSpec::choice("transmode", "Transpose", &TRANSPOSE_MODES, 0),
    ParamSpec::int("transdist", "Distance", -12, 12, 0),
    ParamSpec::int("transsteps", "Steps", 1, 8, 1),
    ParamSpec::choice("transroot", "Root", &ROOTS, 0),
    ParamSpec::float("veldecay", "Vel Decay", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::int("veltarget", "Vel Target", 1, 127, 40),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "arp",
    name: "Arpeggiator",
    category: "MIDI",
    features: &["note-effect", "stereo"],
    midi_in: true,
    midi_out: true,
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/arp.json")),
    create: || Box::new(ArpDevice::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: SLOTS,
    ..DeviceDef::DEFAULTS
};

fn whole(v: f64) -> i32 {
    v.round() as i32
}

/// The figure's shape from the parameters (what the editor draws and the device plays).
pub fn shape(p: &[f64]) -> Shape {
    Shape {
        style: Style::from_index(whole(p[STYLE])),
        octaves: whole(p[OCTAVES]),
        offset: whole(p[OFFSET]),
        transpose: Transpose::from_index(whole(p[TRANS_MODE]).clamp(0, 3)),
        distance: whole(p[TRANS_DIST]),
        steps: whole(p[TRANS_STEPS]),
        root: whole(p[TRANS_ROOT]),
    }
}

/// Every setting of the figure and its timing, as the C++ device reads its parameters.
pub fn settings(p: &[f64]) -> Settings {
    Settings {
        division: whole(p[DIV]),
        modifier: whole(p[DMOD]),
        shape: shape(p),
        gate: p[GATE] as f32,
        swing: p[SWING] as f32,
        hold: p[HOLD] as f32 >= 0.5,
        retrigger: match whole(p[RETRIG]) {
            1 => Retrigger::Note,
            2 => Retrigger::Beat,
            _ => Retrigger::Off,
        },
        retrigger_beats: whole(p[RETRIG_BEATS]),
        repeats: whole(p[REPEATS]),
        velocity_decay: p[VEL_DECAY] as f32,
        velocity_target: whole(p[VEL_TARGET]),
        ..Settings::default()
    }
}

/// The most events a piece carries out: what the host's list takes.
const MAX_EVENTS: usize = 8192;

pub struct ArpDevice {
    sr: f64,
    arp: Arp,
    /// What one sample of the figure starts or ends.
    played: Vec<Event>,
    /// What goes out before the figure runs: passed through, or ended by an all-notes-off.
    early: Vec<MidiEvent>,
}

impl Default for ArpDevice {
    fn default() -> Self {
        Self::with_arp(Arp::new())
    }
}

impl ArpDevice {
    /// A device whose random orders are drawn from a generator seeded with `seed`.
    pub fn with_seed(seed: i64) -> Self {
        Self::with_arp(Arp::with_seed(seed))
    }

    fn with_arp(arp: Arp) -> Self {
        Self {
            sr: 44100.0,
            arp,
            played: Vec::with_capacity(256),
            early: Vec::with_capacity(MAX_EVENTS),
        }
    }
}

/// An arpeggiator event as the MIDI it says, `offset` frames into the piece.
fn to_midi(e: &Event, offset: u32) -> MidiEvent {
    let data = match *e {
        Event::On {
            note,
            velocity,
            channel,
            ..
        } => [
            0x90 | channel,
            note.clamp(0, 127) as u8,
            velocity.clamp(1, 127) as u8,
        ],
        // A note off at velocity 0.
        Event::Off { note, channel } => [0x80 | channel, note.clamp(0, 127) as u8, 0],
    };
    MidiEvent { offset, data }
}

impl Processor for ArpDevice {
    fn activate(&mut self, sample_rate: f64, _max_frames: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            44100.0
        };
        self.arp.reset();
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let s = settings(p);
        // Notes are consumed; everything else passes along, so a controller or a bend does not
        // stop arriving when an arpeggiator is inserted.
        self.early.clear();
        for k in 0..block.midi().len() {
            let m = block.midi()[k];
            let (note, velocity) = (i32::from(m.data[1]), i32::from(m.data[2]));
            if m.is_note_on() {
                self.arp
                    .note_on_channel(m.channel(), note, velocity, s.hold);
            } else if m.is_note_off() {
                self.arp.note_off(note, s.hold);
            } else if m.is_all_notes_off() {
                // The transport halted, or something panicked: what sounds ends here, and the
                // message goes on, for whatever downstream holds notes this device never sent.
                self.played.clear();
                self.arp.all_off(&mut self.played);
                for e in &self.played {
                    if self.early.len() < self.early.capacity() {
                        self.early.push(to_midi(e, m.offset));
                    }
                }
                if self.early.len() < self.early.capacity() {
                    self.early.push(m);
                }
            } else if self.early.len() < self.early.capacity() {
                self.early.push(m);
            }
        }
        let t = block.transport();
        self.arp
            .begin(&s, self.sr, t.tempo, block.position_beats(), t.playing);
        let mut next = 0;
        for i in 0..block.frames() {
            self.played.clear();
            self.arp.tick(i, &s, &mut self.played);
            if self.played.is_empty() {
                continue;
            }
            while next < self.early.len() && self.early[next].offset as usize <= i {
                block.send_midi(self.early[next]);
                next += 1;
            }
            for k in 0..self.played.len() {
                block.send_midi(to_midi(&self.played[k], i as u32));
            }
        }
        for k in next..self.early.len() {
            block.send_midi(self.early[k]);
        }
        let held = self.arp.held_notes();
        block.set_meter(HELD_COUNT_SLOT, held.len() as f32);
        for (k, n) in held.take(HELD_SLOTS).enumerate() {
            block.set_meter(1 + k, n as f32);
        }
    }
}

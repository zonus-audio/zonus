//! Logic's mixer: the channel strips, what is inserted and sent on each, and where it plays. A
//! strip names a bus or an output by its place in one run of words, whose lengths are how many
//! strips of each kind the project holds, so those are counted first, unused ones included.

use std::collections::BTreeMap;

use super::super::session::{FxFormat, ImportedFx};
use super::chunks::{Chunk, fixed_at, u8_at, u16_at, u32_at};

/// The object every channel strip belongs to.
const MIXER: u32 = 0x24;
/// An unused strip is 140 bytes; one with settings is longer.
const USED_STRIP: usize = 150;

/// A fader at 0 dB, as Logic counts its travel.
const UNITY: f64 = 90.0;

const MONO_INPUT: u8 = 0x41;
const MONO_OUTPUT: u8 = 0x44;
const STEREO_INPUT: u8 = 0x49;
const STEREO_OUTPUT: u8 = 0x4c;
const BUS: u8 = 0x45;

/// Input words from here on are the further outputs of a multi-output instrument.
const INSTRUMENT_OUTPUTS: u16 = 256;

/// A fader position as linear gain: Logic's taper is 40 dB a decade of travel, 0 dB at 90.
pub(super) fn fader_gain(position: f64) -> f64 {
    (position.max(0.0) / UNITY).powi(2)
}

/// A pan knob, 0 to 127 with 64 the centre.
pub(super) fn pan_of(knob: f64) -> f64 {
    ((knob - 64.0) / 63.0).clamp(-1.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Audio,
    Aux,
    Instrument,
    Output,
    Master,
    /// A folder stack's own strip.
    Folder,
    Other,
}

/// Where a strip plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Output {
    /// The first output pair, which is the master here.
    Main,
    /// Another hardware pair, 0-based.
    Pair(u16),
    /// A bus, 0-based.
    Bus(u16),
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BusSend {
    pub bus: u16,
    pub gain: f64,
    pub pre_fader: bool,
    pub bypassed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Strip {
    pub kind: Kind,
    /// Its label in the mixer ("Aux 3").
    pub label: String,
    pub gain: f64,
    pub pan: f64,
    pub muted: bool,
    pub soloed: bool,
    pub output: Output,
    /// The bus an aux listens to.
    pub listens: Option<u16>,
    /// An aux fed by a further output of an instrument.
    pub instrument_output: bool,
    pub sends: Vec<BusSend>,
    /// Sends to something that is not a bus of this project.
    pub unknown_sends: usize,
    pub fx: Vec<ImportedFx>,
}

/// How many strips of a kind the project holds, which its routing words count through.
struct Counts([u16; 256]);

impl Counts {
    /// `word` past the strips of `kind` is a bus.
    fn bus(&self, word: u16, kind: u8) -> Option<u16> {
        word.checked_sub(self.0[usize::from(kind)])
            .filter(|bus| *bus < self.0[usize::from(BUS)])
    }
}

/// Every strip with settings, by the index a track object names it by: its place among all strips
/// put in order of their kinds. That is the order they are stored in only until one is added later,
/// which is stored at the end.
pub(super) fn read_strips(chunks: &[Chunk<'_>]) -> BTreeMap<u32, Strip> {
    let of_mixer = |tag: &'static [u8; 4]| {
        chunks
            .iter()
            .filter(move |c| &c.tag == tag && c.key == MIXER)
    };
    let mut counts = Counts([0; 256]);
    for c in of_mixer(b"AuCO") {
        let n = &mut counts.0[usize::from(u8_at(c.data, 4))];
        *n = n.saturating_add(1);
    }
    let mut strips = BTreeMap::new();
    for c in of_mixer(b"AuCO").filter(|c| c.data.len() > USED_STRIP) {
        strips.insert(c.part, read_strip(c.data, &counts));
    }
    // MIDI effects come before the instrument whichever slot holds them.
    let mut slots: Vec<&Chunk<'_>> = of_mixer(b"AuCU").collect();
    slots.sort_by_key(|c| (c.part, u16_at(c.data, 4) != MIDI_EFFECT, c.slot));
    for c in slots {
        let Some(strip) = strips.get_mut(&c.part) else {
            continue;
        };
        match u16_at(c.data, 4) {
            SEND => match counts.bus(u16_at(c.data, 20), MONO_OUTPUT) {
                Some(bus) => strip.sends.push(BusSend {
                    bus,
                    gain: fader_gain(fixed_at(c.data, 24)),
                    pre_fader: u8_at(c.data, 18) != 0,
                    bypassed: u8_at(c.data, 19) != 0,
                }),
                None => strip.unknown_sends += 1,
            },
            PLUG_IN | MIDI_EFFECT => strip.fx.extend(read_plug_in(c.data)),
            _ => {}
        }
    }
    let mut order: Vec<(u8, u32)> = of_mixer(b"AuCO")
        .map(|c| (u8_at(c.data, 4), c.part))
        .collect();
    order.sort_unstable();
    (0..)
        .zip(order)
        .filter_map(|(place, (_, part))| Some((place, strips.remove(&part)?)))
        .collect()
}

const SEND: u16 = 0;
const PLUG_IN: u16 = 1;
const MIDI_EFFECT: u16 = 2;

fn read_strip(d: &[u8], counts: &Counts) -> Strip {
    let kind = match (u8_at(d, 4), u16_at(d, 6)) {
        (0x40, _) => Kind::Audio,
        (0x42, _) => Kind::Aux,
        (0x43, _) => Kind::Instrument,
        (STEREO_OUTPUT, _) => Kind::Output,
        (0x46, 0) => Kind::Master,
        (0x46, _) => Kind::Folder,
        _ => Kind::Other,
    };
    let (out, input) = (u16_at(d, 92), u16_at(d, 94));
    let output = match out {
        0 => Output::Main,
        n if n < counts.0[usize::from(STEREO_OUTPUT)] => Output::Pair(n),
        n => counts
            .bus(n, STEREO_OUTPUT)
            .map_or(Output::Unknown, Output::Bus),
    };
    let inputs = if u8_at(d, 86) == 0 {
        MONO_INPUT
    } else {
        STEREO_INPUT
    };
    let instrument_output = kind == Kind::Aux && input >= INSTRUMENT_OUTPUTS;
    let label = d.get(60..76).unwrap_or_default();
    let end = label.iter().position(|c| *c == 0).unwrap_or(label.len());
    Strip {
        kind,
        label: String::from_utf8_lossy(&label[..end]).trim().to_string(),
        gain: fader_gain(fixed_at(d, 116)),
        pan: pan_of(f64::from(u8_at(d, 89))),
        muted: u8_at(d, 90) & 1 != 0,
        soloed: u8_at(d, 88) & 1 != 0,
        output,
        listens: (kind == Kind::Aux && !instrument_output)
            .then(|| counts.bus(input, inputs))
            .flatten(),
        instrument_output,
        sends: Vec::new(),
        unknown_sends: 0,
        fx: Vec::new(),
    }
}

/// A plug-in of Logic's own: its short name, its maker's code and its type's. Its settings are
/// Logic's alone and are not kept.
fn read_plug_in(d: &[u8]) -> Option<ImportedFx> {
    let text = d.get(120..132)?;
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    let name = String::from_utf8_lossy(&text[..end]).trim().to_string();
    if name.is_empty() {
        return None;
    }
    let maker: String = (d.get(132..136)?.iter().rev())
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| char::from(*c))
        .collect();
    Some(ImportedFx {
        format: FxFormat::Logic,
        display_name: name.clone(),
        key: format!("{maker}:{}", u32_at(d, 140)),
        name,
        bypassed: u8_at(d, 112) != 0,
        chunk: String::new(),
    })
}

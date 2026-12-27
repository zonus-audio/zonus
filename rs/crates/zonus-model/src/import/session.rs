//! A session read out of another DAW's project file, described in our terms (the C++
//! `ImportedSession`): the seam between what a foreign format says and what Zonus does with it. A
//! format reader produces one; the session import turns any of them into a box graph.
//!
//! Shaped like our document, not theirs: sends live on the source track, tempo points are
//! beat-anchored and meter points bar-anchored. It keeps two things in the source domain, time in
//! SECONDS and LINEAR gain, because converting to samples needs a rate the reader has no business
//! knowing.

use crate::timeline::{FadeCurve, MeterPoint, TempoPoint};

/// A send, on the track it leaves from.
#[derive(Clone, Debug, PartialEq)]
pub struct Send {
    /// Index into `tracks`.
    pub target_track: i32,
    pub gain: f64,
    pub pan: f64,
    /// 0 post-fader, 1 pre-fader, 2 pre-FX.
    pub tap: i32,
    pub muted: bool,
    pub phase_invert: bool,
    /// `src_count` channels from `src_first` (0 = all from there), landing from `dst_first`.
    pub src_first: i32,
    pub src_count: i32,
    pub dst_first: i32,
}

impl Default for Send {
    fn default() -> Self {
        Self {
            target_track: -1,
            gain: 1.0,
            pan: 0.0,
            tap: 0,
            muted: false,
            phase_invert: false,
            src_first: 0,
            src_count: 0,
            dst_first: 0,
        }
    }
}

/// A send straight to a named hardware output bus.
#[derive(Clone, Debug, PartialEq)]
pub struct HwSend {
    pub bus: String,
    pub gain: f64,
    pub pan: f64,
    pub tap: i32,
    pub muted: bool,
    pub phase_invert: bool,
    /// The track's channels it carries; 0 / 0 is all from 1.
    pub src_first: i32,
    pub src_count: i32,
}

impl Default for HwSend {
    fn default() -> Self {
        Self {
            bus: String::new(),
            gain: 1.0,
            pan: 0.0,
            tap: 0,
            muted: false,
            phase_invert: false,
            src_first: 0,
            src_count: 0,
        }
    }
}

/// An output bus the session needs, declared even when nothing here can play it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputBus {
    pub name: String,
    /// 1 mono, 2 a pair, more a run of that many channels.
    pub width: i32,
}

/// One audio clip. Times in seconds on the source timeline; `source_file` absolute, already
/// resolved against the project's directory (it may not exist).
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub source_file: String,
    pub position: f64,
    pub length: f64,
    /// Into the source.
    pub offset: f64,
    pub gain: f64,
    pub phase_invert: bool,
    pub muted: bool,
    pub loop_enabled: bool,
    pub reversed: bool,
    pub fade_in: f64,
    pub fade_out: f64,
    pub fade_in_curve: FadeCurve,
    pub fade_out_curve: FadeCurve,
    /// Output length / input length, as we store it.
    pub stretch_ratio: f64,
    /// Semitones.
    pub transpose: f64,
    /// Packed ARGB; 0 inherits the track's.
    pub colour: u32,
    /// The comp lane it sits in; -1 an ordinary clip.
    pub lane: i32,
    /// 0 normal, 1 downmix, 2 single, 3 pair (`AudioClip::ChannelMode`), and the first channel.
    pub channel_mode: i32,
    pub channel_index: i32,
    /// The source DAW's downmix averages only the first pair; named once the media is wider.
    pub downmix_first_pair_only: bool,
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            name: String::new(),
            source_file: String::new(),
            position: 0.0,
            length: 0.0,
            offset: 0.0,
            gain: 1.0,
            phase_invert: false,
            muted: false,
            loop_enabled: false,
            reversed: false,
            fade_in: 0.0,
            fade_out: 0.0,
            fade_in_curve: FadeCurve::Linear,
            fade_out_curve: FadeCurve::Linear,
            stretch_ratio: 1.0,
            transpose: 0.0,
            colour: 0,
            lane: -1,
            channel_mode: 0,
            channel_index: 0,
            downmix_first_pair_only: false,
        }
    }
}

/// One stretch of a comp: from `start` to `end` (seconds), lane `lane` plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompSegment {
    pub start: f64,
    pub end: f64,
    pub lane: i32,
    /// The crossfade written at each edge.
    pub fade_in: f64,
    pub fade_out: f64,
}

/// One alternative comp over the shared lanes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompVariant {
    /// The source's lane name ("C1"); "" lets ours name it.
    pub name: String,
    pub segments: Vec<CompSegment>,
}

/// A track comped from fixed lanes: the takes are its clips with a `lane`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comp {
    pub num_lanes: i32,
    /// Index into `variants`.
    pub active: i32,
    pub variants: Vec<CompVariant>,
}

/// A take folder: a stretch of the track with takes of its own and the comps made from them. A track
/// holds any number of them, unlike the one [`Comp`] over a whole track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeFolder {
    pub start: f64,
    pub length: f64,
    pub muted: bool,
    pub fade_in: f64,
    pub fade_out: f64,
    /// The lane that plays while the active comp has no segments.
    pub active_lane: i32,
    /// Each with its `lane`, placed on the timeline as a clip is.
    pub takes: Vec<Clip>,
    pub comp: Comp,
}

/// A note in quarter-note beats, in the clip's note domain.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiNote {
    pub start_beat: f64,
    pub length_beats: f64,
    pub note: i32,
    pub velocity: i32,
    pub channel: i32,
}

impl Default for MidiNote {
    fn default() -> Self {
        Self {
            start_beat: 0.0,
            length_beats: 0.25,
            note: 60,
            velocity: 100,
            channel: 1,
        }
    }
}

/// One node of an automation envelope: seconds, the property's own units, and the shape of the
/// segment that follows (`automation_curve`'s numbers).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvelopePoint {
    pub time: f64,
    pub value: f64,
    pub shape: i32,
    /// `bend` only.
    pub tension: f64,
}

/// An automation envelope on a track, keyed as the graph spells the property.
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    pub key: String,
    pub enabled: bool,
    pub points: Vec<EnvelopePoint>,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            key: String::new(),
            enabled: true,
            points: Vec::new(),
        }
    }
}

/// A channel message that is not a note (`engine::ClipEvent`'s kinds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MidiEventKind {
    #[default]
    Controller,
    PitchBend,
    ProgramChange,
    ChannelPressure,
    PolyPressure,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MidiEvent {
    pub start_beat: f64,
    pub kind: MidiEventKind,
    /// 1..=16
    pub channel: i32,
    pub a: i32,
    pub b: i32,
}

impl Default for MidiEvent {
    fn default() -> Self {
        Self {
            start_beat: 0.0,
            kind: MidiEventKind::Controller,
            channel: 1,
            a: 0,
            b: 0,
        }
    }
}

/// A clip whose media is notes; its span is musical.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MidiClip {
    pub name: String,
    pub start_beat: f64,
    pub length_beats: f64,
    /// The first visible beat within the note list.
    pub window_offset_beats: f64,
    /// The unit a looped clip repeats; 0 not looped.
    pub loop_length_beats: f64,
    pub muted: bool,
    pub notes: Vec<MidiNote>,
    pub events: Vec<MidiEvent>,
}

/// The plug-in format an FX entry names (REAPER's `<VST>` chunk holds VST2 and VST3 alike).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxFormat {
    Vst2,
    Vst3,
    Au,
    Clap,
    Lv2,
    Js,
    /// Logic's own, which no other host can load.
    Logic,
}

impl FxFormat {
    /// Lower-case, as a placeholder's identifier spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            FxFormat::Vst2 => "vst2",
            FxFormat::Vst3 => "vst3",
            FxFormat::Au => "au",
            FxFormat::Clap => "clap",
            FxFormat::Lv2 => "lv2",
            FxFormat::Js => "js",
            FxFormat::Logic => "logic",
        }
    }
}

/// One plug-in of a chain the source session holds, without its settings: what identifies it,
/// whether it was bypassed, and the source's own chunk, kept whole so a later converter can restore
/// its settings without importing again.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedFx {
    pub format: FxFormat,
    /// As the source wrote it ("VST3i: Zebra2 (u-he)", "JS: analysis/loudness_meter").
    pub name: String,
    /// Without the format's prefix ("Zebra2 (u-he)", "analysis/loudness_meter").
    pub display_name: String,
    /// What a scan knows it by: VST3 the class id's hex, AU "type,subtype,manufacturer" as
    /// four-character codes, CLAP its id, LV2 its URI, JS its path below the Effects folder, VST2 its
    /// file name, Logic's own its maker's code and type number ("EMAG:236").
    pub key: String,
    /// Bypassed in the source, or offline there.
    pub bypassed: bool,
    /// The source's chunk, every line from its header to its closing `>`; empty where the source's
    /// settings are of no use outside it.
    pub chunk: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub name: String,
    pub gain: f64,
    pub pan: f64,
    pub muted: bool,
    pub soloed: bool,
    pub solo_safe: bool,
    pub phase_invert: bool,
    /// Feeds its folder or the master.
    pub master_send: bool,
    /// Index into `tracks`; -1 top level.
    pub parent: i32,
    /// 2..=64.
    pub channels: i32,
    /// Its parent feed: `parent_count` channels (0 = as many as fit) landing from
    /// `parent_channel`.
    pub parent_channel: i32,
    pub parent_count: i32,
    /// 0 the default lane height.
    pub height_px: i32,
    /// 0 expanded, 1 small children, 2 collapsed.
    pub folder_collapse: i32,
    pub colour: u32,
    pub sends: Vec<Send>,
    pub hw_sends: Vec<HwSend>,
    pub clips: Vec<Clip>,
    pub midi_clips: Vec<MidiClip>,
    /// Present when the track is comped from fixed lanes.
    pub comp: Option<Comp>,
    pub take_folders: Vec<TakeFolder>,
    /// Volume, pan and mute, in the order the source wrote them.
    pub envelopes: Vec<Envelope>,
    /// Its own FX chain, in order (an item's FX and a frozen chain are not its).
    pub fx: Vec<ImportedFx>,
}

impl Default for Track {
    fn default() -> Self {
        Self {
            name: String::new(),
            gain: 1.0,
            pan: 0.0,
            muted: false,
            soloed: false,
            solo_safe: false,
            phase_invert: false,
            master_send: true,
            parent: -1,
            channels: 2,
            parent_channel: 0,
            parent_count: 0,
            height_px: 0,
            folder_collapse: 0,
            colour: 0,
            sends: Vec::new(),
            hw_sends: Vec::new(),
            clips: Vec::new(),
            midi_clips: Vec::new(),
            comp: None,
            take_folders: Vec::new(),
            envelopes: Vec::new(),
            fx: Vec::new(),
        }
    }
}

/// A timeline marker (`length == 0`) or region, in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marker {
    pub start: f64,
    pub length: f64,
    pub name: String,
    pub colour: u32,
}

/// The click the session asks for, field by field: absent stays absent, so the user's own
/// preference is not overruled by a default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metronome {
    /// Linear gain.
    pub downbeat_level: Option<f32>,
    pub beat_level: Option<f32>,
    pub downbeat_hz: Option<f64>,
    pub beat_hz: Option<f64>,
    pub tone_ms: Option<i32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedSession {
    pub name: String,
    /// The source's nominal rate; 0 when it did not say.
    pub sample_rate: f64,
    pub master_gain: f64,
    pub master_pan: f64,
    pub master_muted: bool,
    pub master_channels: i32,
    /// "" is the default first output pair.
    pub master_output_bus: String,
    pub metronome: Metronome,
    pub tempo_points: Vec<TempoPoint>,
    pub meter_points: Vec<MeterPoint>,
    pub markers: Vec<Marker>,
    /// Every bus the sends name, in first-use order.
    pub output_buses: Vec<OutputBus>,
    pub tracks: Vec<Track>,
    /// The master's FX chain, in order.
    pub master_fx: Vec<ImportedFx>,
    /// What the import approximated or left behind, one summary line each.
    pub report: Vec<String>,
    /// The line of `report` that says the FX chains were not imported, which an import that does
    /// bring them in replaces.
    pub fx_report_line: Option<String>,
}

impl Default for ImportedSession {
    fn default() -> Self {
        Self {
            name: String::new(),
            sample_rate: 0.0,
            master_gain: 1.0,
            master_pan: 0.0,
            master_muted: false,
            master_channels: 2,
            master_output_bus: String::new(),
            metronome: Metronome::default(),
            tempo_points: Vec::new(),
            meter_points: Vec::new(),
            markers: Vec::new(),
            output_buses: Vec::new(),
            tracks: Vec::new(),
            master_fx: Vec::new(),
            report: Vec::new(),
            fx_report_line: None,
        }
    }
}

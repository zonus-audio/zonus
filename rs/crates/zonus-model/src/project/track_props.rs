//! Track and project-wide properties: the graph side of `ProjectTrackProps.cpp`.
//!
//! Every setter is one undoable `set` (or one transaction for a batch), refused where C++ refuses
//! it. Gains, pans and widths are `f32` at this boundary, as the C++ runtime holds them, and stored
//! as the double that float widens to: `0.25f` is stored as `0.25`, `0.3f` as `0.30000001192092896`,
//! exactly as C++'s `(double) gain` does.

use zonus_box::{Uuid, Value};

use super::Project;
use crate::schema::{self, key};
use crate::timeline::{FadeCurve, MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS};

/// `names::accepted`: trimmed, and an empty name refused.
pub(crate) fn accepted_name(typed: &str) -> Option<String> {
    let t = typed.trim_matches(|c: char| c == ' ' || ('\t'..='\r').contains(&c));
    (!t.is_empty()).then(|| t.to_string())
}

/// `names::trimmedAllowingEmpty`: only the trim, for a name whose empty value means something.
pub(crate) fn trimmed(typed: &str) -> String {
    typed
        .trim_matches(|c: char| c == ' ' || ('\t'..='\r').contains(&c))
        .to_string()
}

/// Why a requested track name could not be applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackNameError {
    UnknownTrack,
    FixedName,
    EmptyName,
}

/// The project's metronome, where it overrides the user's. Absent means "the user's own
/// preference stands", which keeps opening a project from re-pitching somebody's click.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MetronomeOverrides {
    pub downbeat_level: Option<f32>,
    pub beat_level: Option<f32>,
    pub downbeat_hz: Option<f64>,
    pub beat_hz: Option<f64>,
    pub tone_ms: Option<i32>,
}

/// What a track feeds its parent with: `count` of its channels from `src_first` (0 = as many as
/// both have), landing from `dst_first`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParentMapping {
    pub src_first: i32,
    pub count: i32,
    pub dst_first: i32,
}

impl Project {
    fn set_on_track(&mut self, track: Uuid, key: &str, value: impl Into<Value>) {
        if self.track_box(track).is_some() {
            self.graph.set(track, key, value);
        }
    }

    fn track_value(&self, track: Uuid, key: &str) -> Value {
        self.track_box(track)
            .map(|b| b.get(key))
            .unwrap_or_default()
    }

    // --- project-wide ----------------------------------------------------------------------

    /// How pan maps to L/R, project-wide; 0 (0 dB balance) for a project from before the key.
    pub fn pan_law(&self) -> i32 {
        self.root_value(key::PAN_LAW).to_int()
    }

    pub fn set_pan_law(&mut self, law: i32) {
        let root = self.root;
        self.graph.set(root, key::PAN_LAW, law);
    }

    pub fn set_comp_xfade_ms(&mut self, ms: f64) {
        let root = self.root;
        self.graph
            .set(root, key::COMP_XFADE_MS, ms.clamp(0.0, 200.0));
    }

    pub fn comp_xfade_curve(&self) -> i32 {
        match self.root_value(key::COMP_XFADE_CURVE) {
            Value::Void => FadeCurve::EqualPower as i32,
            v => v.to_int().clamp(0, FadeCurve::Logarithmic as i32),
        }
    }

    pub fn set_comp_xfade_curve(&mut self, curve: i32) {
        let root = self.root;
        self.graph.set(
            root,
            key::COMP_XFADE_CURVE,
            curve.clamp(0, FadeCurve::Logarithmic as i32),
        );
    }

    pub fn master_output_bus_name(&self) -> String {
        self.root_value(key::MASTER_OUTPUT_BUS).to_text()
    }

    pub fn set_master_output_bus_name(&mut self, bus: &str) {
        let root = self.root;
        self.graph.set(root, key::MASTER_OUTPUT_BUS, bus);
    }

    /// A bus renamed in the settings: followed as view state, since nothing the user did to the
    /// project changed.
    pub fn follow_master_output_bus_rename(&mut self, new_name: &str) {
        self.set_view_property(key::MASTER_OUTPUT_BUS, new_name);
    }

    pub fn set_sample_rate(&mut self, rate: f64) {
        if rate > 0.0 {
            let root = self.root;
            self.graph.set(root, key::SAMPLE_RATE, rate);
        }
    }

    /// 24 for a project from before the key.
    pub fn record_bit_depth(&self) -> i32 {
        match self.root_value(key::RECORD_BIT_DEPTH) {
            Value::Void => 24,
            v => v.to_int(),
        }
    }

    pub fn set_record_bit_depth(&mut self, bits: i32) {
        if bits > 0 {
            let root = self.root;
            self.graph.set(root, key::RECORD_BIT_DEPTH, bits);
        }
    }

    /// `has` rather than a value test: 0 is a legal level (a silent downbeat is a choice), and
    /// absent has to stay absent.
    pub fn metronome_overrides(&self) -> MetronomeOverrides {
        let Some(r) = self.root_box() else {
            return MetronomeOverrides::default();
        };
        let get = |k: &str| r.get_ref(k);
        MetronomeOverrides {
            downbeat_level: get(key::METRONOME_DOWNBEAT_LEVEL).map(|v| v.to_double() as f32),
            beat_level: get(key::METRONOME_BEAT_LEVEL).map(|v| v.to_double() as f32),
            downbeat_hz: get(key::METRONOME_DOWNBEAT_HZ).map(Value::to_double),
            beat_hz: get(key::METRONOME_BEAT_HZ).map(Value::to_double),
            tone_ms: get(key::METRONOME_TONE_MS).map(Value::to_int),
        }
    }

    pub fn set_metronome_overrides(&mut self, o: &MetronomeOverrides) {
        let root = self.root;
        self.graph.transaction(|g| {
            if let Some(v) = o.downbeat_level {
                g.set(
                    root,
                    key::METRONOME_DOWNBEAT_LEVEL,
                    f64::from(v.clamp(0.0, 2.0)),
                );
            }
            if let Some(v) = o.beat_level {
                g.set(
                    root,
                    key::METRONOME_BEAT_LEVEL,
                    f64::from(v.clamp(0.0, 2.0)),
                );
            }
            if let Some(v) = o.downbeat_hz {
                g.set(root, key::METRONOME_DOWNBEAT_HZ, v.clamp(20.0, 12000.0));
            }
            if let Some(v) = o.beat_hz {
                g.set(root, key::METRONOME_BEAT_HZ, v.clamp(20.0, 12000.0));
            }
            if let Some(v) = o.tone_ms {
                g.set(root, key::METRONOME_TONE_MS, v.clamp(1, 500));
            }
        });
    }

    // --- per track -------------------------------------------------------------------------

    /// The master's name is fixed (its lane and its strip both say "Master"); a name is trimmed and
    /// an empty one refused.
    pub fn set_track_name(&mut self, track: Uuid, name: &str) {
        let _ = self.try_set_track_name(track, name);
    }

    /// Applies a track name as one transaction and reports whether it changed the document.
    pub fn try_set_track_name(&mut self, track: Uuid, name: &str) -> Result<bool, TrackNameError> {
        let caps = self.caps(track).ok_or(TrackNameError::UnknownTrack)?;
        if !caps.can_be_renamed() {
            return Err(TrackNameError::FixedName);
        }
        let name = accepted_name(name).ok_or(TrackNameError::EmptyName)?;
        Ok(self.graph.transaction(|g| g.set(track, key::NAME, name)))
    }

    /// The runtime's gain: the box's double narrowed to float, 0 when absent.
    pub fn track_gain(&self, track: Uuid) -> f32 {
        self.track_value(track, key::GAIN).to_double() as f32
    }

    pub fn set_track_gain(&mut self, track: Uuid, gain: f32) {
        self.set_on_track(track, key::GAIN, f64::from(gain));
    }

    pub fn track_pan(&self, track: Uuid) -> f32 {
        self.track_value(track, key::PAN).to_double() as f32
    }

    pub fn set_track_pan(&mut self, track: Uuid, pan: f32) {
        self.set_on_track(track, key::PAN, f64::from(pan));
    }

    /// 1 (normal) when absent: a project saved before the key must not collapse to mono.
    pub fn track_width(&self, track: Uuid) -> f32 {
        match self.track_value(track, key::WIDTH) {
            Value::Void => 1.0,
            v => v.to_double() as f32,
        }
    }

    pub fn set_track_width(&mut self, track: Uuid, width: f32) {
        self.set_on_track(track, key::WIDTH, f64::from(width));
    }

    pub fn set_track_muted(&mut self, track: Uuid, muted: bool) {
        self.set_on_track(track, key::MUTED, muted);
    }

    /// A track is locked when it is frozen AND its freeze render is there (C++ `isFrozen()`): a
    /// frozen flag with nothing to play is not a lock. The render is the runtime's; it reports it
    /// with `note_frozen_audio`.
    pub fn is_track_edit_locked(&self, track: Uuid) -> bool {
        self.frozen_audio.contains(&track)
            && self
                .track_box(track)
                .is_some_and(|b| b.has(key::FROZEN) && b.get(key::FROZEN).to_bool())
    }

    /// The runtime says whether a track's freeze render exists (C++ `setFrozenAudio`).
    pub fn note_frozen_audio(&mut self, track: Uuid, present: bool) {
        if present {
            self.frozen_audio.insert(track);
        } else {
            self.frozen_audio.remove(&track);
        }
    }

    pub fn set_track_frozen(&mut self, track: Uuid, frozen: bool) {
        self.set_on_track(track, key::FROZEN, frozen);
    }

    /// The track's width (C++ `Track::getNumChannels`): its box's, two when absent.
    pub fn track_channels(&self, track: Uuid) -> i32 {
        self.track_box(track)
            .map_or(MIN_TRACK_CHANNELS, schema::track_width_of)
    }

    /// Which of its channels the track feeds its parent with, how many and where they land (C++
    /// `getParentSourceChannel`, `getParentChannelCount`, `getParentFirstChannel`): what
    /// `set_track_parent_mapping` wrote, 0 for a key absent.
    pub fn track_parent_mapping(&self, track: Uuid) -> ParentMapping {
        let get = |k: &str| self.track_value(track, k).to_int().max(0);
        ParentMapping {
            src_first: get(key::PARENT_SRC_CHANNEL),
            count: get(key::PARENT_COUNT),
            dst_first: get(key::PARENT_CHANNEL),
        }
    }

    pub fn set_track_channels(&mut self, track: Uuid, channels: i32) {
        if self.is_track_edit_locked(track) {
            return;
        }
        self.set_on_track(
            track,
            key::CHANNELS,
            channels.clamp(MIN_TRACK_CHANNELS, MAX_TRACK_CHANNELS),
        );
    }

    /// Widen all selected = one undo step.
    pub fn set_tracks_channels(&mut self, tracks: &[Uuid], channels: i32) {
        if tracks.is_empty() {
            return;
        }
        self.graph.begin_transaction();
        for t in tracks {
            self.set_track_channels(*t, channels);
        }
        self.graph.commit_transaction();
    }

    /// Which of its channels a track feeds its parent with, how many, and where they land: one
    /// choice, one step. An untouched key stays absent (absent means 0); `feed` turns the parent
    /// feed back on.
    pub fn set_track_parent_mapping(
        &mut self,
        track: Uuid,
        src_first: i32,
        count: i32,
        dst_first: i32,
        feed: bool,
    ) {
        let Some(b) = self.track_box(track) else {
            return;
        };
        let has = |k: &str| b.has(k);
        let (has_src, has_count, has_dst) = (
            has(key::PARENT_SRC_CHANNEL),
            has(key::PARENT_COUNT),
            has(key::PARENT_CHANNEL),
        );
        let feed_off = b.has(key::MASTER_SEND) && !b.get(key::MASTER_SEND).to_bool(); // absent is on
        self.graph.transaction(|g| {
            for (k, v, present) in [
                (key::PARENT_SRC_CHANNEL, src_first, has_src),
                (key::PARENT_COUNT, count, has_count),
                (key::PARENT_CHANNEL, dst_first, has_dst),
            ] {
                if v != 0 || present {
                    g.set(track, k, v.max(0));
                }
            }
            if feed && feed_off {
                g.set(track, key::MASTER_SEND, true);
            }
        });
    }

    pub fn set_track_phase_invert(&mut self, track: Uuid, invert: bool) {
        self.set_on_track(track, key::PHASE_INVERT, invert);
    }

    /// Soloing the master, the thing every track feeds, would silence them all: refused.
    pub fn set_track_soloed(&mut self, track: Uuid, soloed: bool) {
        if soloed && !self.caps(track).is_some_and(|c| c.allows_solo()) {
            return;
        }
        self.set_on_track(track, key::SOLOED, soloed);
    }

    pub fn set_track_solo_safe(&mut self, track: Uuid, safe: bool) {
        self.set_on_track(track, key::SOLO_SAFE, safe);
    }

    /// Never rendered ahead.
    pub fn set_track_always_live(&mut self, track: Uuid, on: bool) {
        self.set_on_track(track, key::ALWAYS_LIVE, on);
    }

    /// Solos `track` and clears every other, as one undo step; on the only soloed track it clears
    /// it (a toggle).
    pub fn set_track_solo_exclusive(&mut self, track: Uuid) {
        if !self.caps(track).is_some_and(|c| c.allows_solo()) {
            return;
        }
        let soloed = |p: &Self, t: Uuid| p.track_value(t, key::SOLOED).to_bool();
        let tracks = self.tracks();
        let target = soloed(self, track);
        let any_other = tracks.iter().any(|t| *t != track && soloed(self, *t));
        let clear_all = target && !any_other;
        let changes: Vec<(Uuid, bool)> = tracks
            .iter()
            .map(|t| (*t, !clear_all && *t == track))
            .filter(|(t, want)| soloed(self, *t) != *want)
            .collect();
        self.graph.transaction(|g| {
            for (t, want) in changes {
                g.set(t, key::SOLOED, want);
            }
        });
    }

    /// The master and a VCA are not recording targets.
    pub fn set_track_armed(&mut self, track: Uuid, armed: bool) {
        if armed && !self.caps(track).is_some_and(|c| c.allows_arm()) {
            return;
        }
        self.set_on_track(track, key::ARMED, armed);
    }

    pub fn set_track_monitoring(&mut self, track: Uuid, monitoring: bool) {
        self.set_on_track(track, key::MONITORING, monitoring);
    }

    pub fn set_track_colour(&mut self, track: Uuid, argb: u32) {
        self.set_on_track(track, key::COLOUR, argb as i32);
    }

    /// Colour all selected = one undo step.
    pub fn set_tracks_colour(&mut self, tracks: &[Uuid], argb: u32) {
        if tracks.is_empty() {
            return;
        }
        self.graph.begin_transaction();
        for t in tracks {
            self.set_track_colour(*t, argb);
        }
        self.graph.commit_transaction();
    }

    /// The input bus a track records from: "" the default first channels, `(none)` nothing.
    pub fn track_input_bus(&self, track: Uuid) -> String {
        self.track_value(track, key::INPUT_BUS).to_text()
    }

    pub fn set_track_input_bus(&mut self, track: Uuid, bus: &str) {
        self.set_on_track(track, key::INPUT_BUS, bus);
    }

    /// The NAME of the MIDI source, not an index: "" is any input, `(none)` nothing.
    pub fn track_midi_source(&self, track: Uuid) -> String {
        self.track_value(track, key::MIDI_INPUT).to_text()
    }

    pub fn set_track_midi_source(&mut self, track: Uuid, source: &str) {
        self.set_on_track(track, key::MIDI_INPUT, source);
    }

    /// The MIDI output port by name; absent and "" both mean none.
    pub fn track_midi_output(&self, track: Uuid) -> String {
        self.track_value(track, key::MIDI_OUTPUT).to_text()
    }

    /// Which MIDI output ports are open on this machine (the app's, never saved): a track's output
    /// name that is not among them resolves to nothing, as in C++ (`getMidiOutputIndex() < 0`). The
    /// app tells it again whenever ports open or close.
    pub fn set_open_midi_outputs(&mut self, ports: Vec<String>) {
        self.midi_outputs_open = Some(ports.into_iter().collect());
    }

    /// The open ports last reported, sorted; empty before the app reports any.
    pub fn open_midi_outputs(&self) -> Vec<String> {
        (self.midi_outputs_open.iter().flatten()).cloned().collect()
    }

    /// Whether `port` resolved to an open port on this machine. Before the app reports any ports a
    /// named one is taken to have (the model alone knows none).
    pub fn is_midi_output_open(&self, port: &str) -> bool {
        self.midi_outputs_open
            .as_ref()
            .is_none_or(|open| open.contains(port))
    }

    pub fn set_track_midi_output(&mut self, track: Uuid, port: &str) {
        self.set_on_track(track, key::MIDI_OUTPUT, port);
    }

    /// 0 leaves each message on its channel, 1..16 forces one.
    pub fn track_midi_output_channel(&self, track: Uuid) -> i32 {
        self.track_value(track, key::MIDI_OUTPUT_CHANNEL).to_int()
    }

    pub fn set_track_midi_output_channel(&mut self, track: Uuid, channel: i32) {
        self.set_on_track(track, key::MIDI_OUTPUT_CHANNEL, channel.clamp(0, 16));
    }
}

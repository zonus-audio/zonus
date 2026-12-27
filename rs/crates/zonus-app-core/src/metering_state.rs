//! The single reader of the engine's meters on the GUI side (the C++ `app/MeteringState`). Each
//! `LevelMeter` resets on read, so exactly one reader is allowed: once per frame this pumps the
//! input, the output and every track, applies the ballistics, and keeps the smoothed levels every
//! meter view then reads without touching the engine.

use std::collections::HashMap;

use zonus_box::Uuid;
use zonus_engine::level_meter::{LevelMeter, METER_CHANNELS};
use zonus_engine::track_params::TrackParams;

use crate::strip_math::{decay_bar, update_hold};

/// About 200 ms at 30 Hz: a note is one block, and a light read straight through would show for
/// a frame or not at all depending on which side of a poll it fell.
pub const MIDI_HOLD_TICKS: i32 = 6;

/// One channel of a meter, smoothed for display; linear levels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChannelMeter {
    /// The smoothed peak bar.
    pub bar: f32,
    pub rms: f32,
    /// The peak-hold marker (slow fall).
    pub hold: f32,
    /// The running max since the last reset (the numeric read-out).
    pub peak: f32,
    /// Latched until reset.
    pub clip: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelLevels {
    /// As many as a track can have; `num_channels` of them live.
    pub ch: [ChannelMeter; METER_CHANNELS],
    pub num_channels: usize,
    /// MIDI arrived recently, held for `MIDI_HOLD_TICKS`.
    pub midi: bool,
    /// Smoothed gain reduction from the track's dynamics, dB, <= 0.
    pub gr_db: f32,
    /// The track has a device that reports gain reduction.
    pub has_dynamics: bool,
}

impl Default for ChannelLevels {
    fn default() -> Self {
        Self {
            ch: [ChannelMeter::default(); METER_CHANNELS],
            num_channels: 2,
            midi: false,
            gr_db: 0.0,
            has_dynamics: false,
        }
    }
}

impl ChannelLevels {
    /// The loudest held peak of any live channel: the read-out under a meter.
    pub fn max_peak(&self) -> f32 {
        self.ch[..self.num_channels]
            .iter()
            .fold(0.0, |p, m| m.peak.max(p))
    }

    /// The latched clip, the hold and the read-out cleared; the live bars keep flowing.
    fn reset_held(&mut self) {
        for m in &mut self.ch {
            m.hold = 0.0;
            m.peak = 0.0;
            m.clip = false;
        }
    }
}

/// One track as the engine runs it: its box, its live parameters (which own its two meters and
/// its MIDI light), and the deepest gain reduction its dynamics devices report now -- None when it
/// has none (devices arrive with P4; until then every track says None).
#[derive(Clone, Copy)]
pub struct TrackMeterSource<'a> {
    pub id: Uuid,
    pub params: &'a TrackParams,
    pub gain_reduction_db: Option<f32>,
}

#[derive(Debug, Default)]
pub struct MeteringState {
    pre_fader: bool,
    input: ChannelLevels,
    output: ChannelLevels,
    tracks: HashMap<Uuid, ChannelLevels>,
    midi_hold: HashMap<Uuid, i32>,
}

fn pump(meter: &LevelMeter, t: &mut ChannelLevels) {
    // Never fewer than two, so a stereo view of a source gone quiet decays rather than freezing.
    let n = meter.num_channels().clamp(2, METER_CHANNELS);
    for (c, m) in t.ch.iter_mut().enumerate().take(n) {
        let pk = meter.read_peak(c);
        m.bar = decay_bar(m.bar, pk);
        m.rms = decay_bar(m.rms, meter.read_rms(c));
        m.hold = update_hold(m.hold, pk);
        m.peak = m.peak.max(pk);
        if pk >= 1.0 {
            m.clip = true;
        }
    }
    for m in &mut t.ch[n..t.num_channels.max(n)] {
        *m = ChannelMeter::default();
    }
    t.num_channels = n;
}

impl MeteringState {
    /// Read and decay every meter: once per GUI frame. `output` is what reaches the device after
    /// the master; `master` is the master track, whose dynamics the output's strip shows.
    pub fn update(
        &mut self,
        input: &LevelMeter,
        output: &LevelMeter,
        tracks: &[TrackMeterSource],
        master: Option<Uuid>,
    ) {
        pump(input, &mut self.input);
        pump(output, &mut self.output);
        for t in tracks {
            let lv = self.tracks.entry(t.id).or_default();
            let (tap, other) = if self.pre_fader {
                (&t.params.pre_meter, &t.params.meter)
            } else {
                (&t.params.meter, &t.params.pre_meter)
            };
            pump(tap, lv);

            // CONSUMED, not peeked: this is the only reader, so a note cannot light it twice.
            let hold = self.midi_hold.entry(t.id).or_insert(0);
            if t.params.consume_midi_activity() {
                *hold = MIDI_HOLD_TICKS;
            } else if *hold > 0 {
                *hold -= 1;
            }
            lv.midi = *hold > 0;

            // The unused tap drained each tick, so it holds no stale max when switched to.
            for c in 0..other.num_channels().max(2) {
                other.read_peak(c);
                other.read_rms(c);
            }

            // Fast attack towards deeper reduction, slow release back to 0.
            let gr = t.gain_reduction_db.unwrap_or(0.0).min(0.0);
            lv.has_dynamics = t.gain_reduction_db.is_some();
            lv.gr_db = if gr < lv.gr_db {
                gr
            } else {
                lv.gr_db + (gr - lv.gr_db) * 0.2
            };
        }
        // The master strip draws the output's levels; it shows the master track's dynamics.
        if let Some(m) = master.and_then(|id| self.tracks.get(&id)) {
            self.output.has_dynamics = m.has_dynamics;
            self.output.gr_db = m.gr_db;
        }
    }

    pub fn input(&self) -> &ChannelLevels {
        &self.input
    }
    pub fn output(&self) -> &ChannelLevels {
        &self.output
    }
    /// Silence for a track never metered.
    pub fn track(&self, id: Uuid) -> &ChannelLevels {
        static SILENT: std::sync::OnceLock<ChannelLevels> = std::sync::OnceLock::new();
        self.tracks
            .get(&id)
            .unwrap_or_else(|| SILENT.get_or_init(ChannelLevels::default))
    }

    /// The user clicked the meter: the latched clip, the hold and the read-out cleared.
    pub fn reset_track_peak(&mut self, id: Uuid) {
        if let Some(t) = self.tracks.get_mut(&id) {
            t.reset_held();
        }
    }
    pub fn reset_output_peak(&mut self) {
        self.output.reset_held();
    }
    pub fn reset_input_peak(&mut self) {
        self.input.reset_held();
    }

    /// Meter the pre-fader tap instead of the post-fader one (mixer-wide).
    pub fn set_pre_fader(&mut self, pre: bool) {
        self.pre_fader = pre;
    }
}

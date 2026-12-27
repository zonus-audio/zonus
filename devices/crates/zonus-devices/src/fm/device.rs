//! FM Six as a device: up to thirty-two voices, poly / mono / legato with portamento, the pitch
//! envelope, unison, and the player's controllers. Ported from `devices/src/device/FmSixDevice.cpp`
//! and extended; a patch that uses none of the extensions sounds as the C++ device plays it.

use zonus_arp::pattern::{Shape, Style, Transpose};
use zonus_arp::{Arp, Event as ArpEvent, LaneStep, Retrigger, Settings as ArpSettings, StepKind};
use zonus_device_sdk::{Block, DeviceDef, MidiEvent, Processor};
use zonus_dsp::biquad::{BUTTERWORTH_Q, Biquad, Coefficients};
use zonus_dsp::oversample::Decimator;

use super::core::{NUM_ALGORITHMS, NUM_OPERATORS};
use super::envelope::ScalingCurve;
use super::filter::FilterMode;
use super::lfo::{Lfo, LfoSettings, LfoWave};
use super::modulation::{
    GlobalTargets, Matrix, ModEnvSettings, SOURCES, SRC_EXPRESSION, SRC_KEY, SRC_LFO1, SRC_LFO2,
    SRC_MACRO1, SRC_PRESSURE, SRC_VELOCITY, SRC_WHEEL,
};
use super::mts::Mts;
use super::params::{self as p, PARAMS};
use super::rack::{Rack, RackSetup};
use super::voice::{
    Controls, FilterSettings, Mods, OperatorConfig, PitchEnvelopeParams, Voice, VoiceConfig,
    VoiceSnapshot, choose_voice_to_steal, note_in_hertz,
};

/// The most voices there are; the `voices` parameter chooses how many a new note may take.
pub const MAX_VOICES: usize = 32;

pub static DEF: DeviceDef = DeviceDef {
    id: "fmsix",
    name: "FM Six",
    category: "Instrument",
    features: &["instrument", "synthesizer", "stereo"],
    midi_in: true,
    presets: Some(include_str!(
        "../../../../resources/presets/fmsix.rust.json"
    )),
    params: &PARAMS,
    create: || Box::new(FmSix::default()),
    editor: Some(&super::editor::EDITOR),
    ..DeviceDef::DEFAULTS
};

/// A parameter read the way the C++ device reads it: rounded to a whole number (a stored value is
/// not always exactly the integer it stands for).
fn int(values: &[f64], index: usize) -> i32 {
    values[index].round() as i32
}

/// Everything the voices read, gathered from the parameter values.
pub fn build_config(values: &[f64]) -> VoiceConfig {
    let mut cfg = VoiceConfig {
        algorithm: int(values, p::ALGO).clamp(1, NUM_ALGORITHMS as i32),
        feedback: int(values, p::FEEDBACK).clamp(0, 7),
        transpose: int(values, p::TRANSPOSE).clamp(-24, 24),
        ..VoiceConfig::default()
    };
    let mut pitch = PitchEnvelopeParams::default();
    for i in 0..4 {
        pitch.rate[i] = int(values, p::PITCH_EG + 2 * i);
        pitch.level[i] = int(values, p::PITCH_EG + 2 * i + 1);
    }
    cfg.pitch_eg = pitch;
    for n in 0..NUM_OPERATORS {
        let at = |what| int(values, p::op(n, what));
        let mut c = OperatorConfig {
            level: at(p::LEVEL),
            coarse: at(p::COARSE),
            fine: at(p::FINE),
            detune: at(p::DETUNE),
            rate_scaling: at(p::RATE_SCALING),
            velocity_sens: at(p::VELOCITY_SENS),
            break_point: at(p::BREAK_POINT),
            left_depth: at(p::LEFT_DEPTH),
            right_depth: at(p::RIGHT_DEPTH),
            left_curve: ScalingCurve::from_index(at(p::LEFT_CURVE)),
            right_curve: ScalingCurve::from_index(at(p::RIGHT_CURVE)),
            // An extended wave replaces the first round's; "DX" (0) leaves it.
            wave: match int(values, p::OP1_WAVEX + n).clamp(0, 8) {
                0 => int(values, p::OP1_WAVE + n).clamp(0, 3) as u8,
                x => (3 + x) as u8,
            },
            // Snapped: a host rounds the -1..1 range from its bottom, and a zero arrives as 1e-16.
            pan: super::modulation::snap(values[p::OP1_PAN + n]).clamp(-1.0, 1.0) as f32,
            feedback: int(values, p::OP1_FB + n).clamp(0, 7),
            fixed: int(values, p::OP1_FIXED + n) == 1,
            fixed_hz: values[p::OP1_FIXHZ + n],
            ams: int(values, p::OP1_AMS + n).clamp(0, 99),
            muted: int(values, p::OP1_MUTE + n) == 1,
            ..OperatorConfig::default()
        };
        for i in 0..4 {
            c.eg.rate[i] = at(p::EG + 2 * i);
            c.eg.level[i] = at(p::EG + 2 * i + 1);
        }
        c.eg.time[0] = values[p::EG_ATTACK];
        c.eg.time[3] = values[p::EG_RELEASE];
        cfg.op[n] = c;
    }
    if int(values, p::ALGO_MODE) == 1 {
        let mut c = super::voice::CustomAlgorithm::default();
        for to in 0..NUM_OPERATORS {
            for from in 0..NUM_OPERATORS {
                let v = values[p::CUSTOM1 + to * NUM_OPERATORS + from].clamp(0.0, 1.0) as f32;
                if to == from {
                    c.feedback[to] = (v * 7.0).round() as i32;
                } else {
                    c.amount[to][from] = v;
                }
            }
            c.out[to] = values[p::CUSTOM_OUT1 + to].clamp(0.0, 1.0) as f32;
        }
        cfg.custom = Some(c);
    }
    let carriers = cfg.carriers();
    cfg.stereo = (0..NUM_OPERATORS).any(|n| carriers & (1 << n) != 0 && cfg.op[n].pan != 0.0);
    cfg
}

/// The portamento's time in seconds, exponential like every rate dial here; 0 for none.
pub fn glide_seconds(porta: i32) -> f64 {
    let v = porta.clamp(0, 99);
    if v <= 0 {
        return 0.0;
    }
    0.01 * 400.0f64.powf(f64::from(v) / 99.0)
}

/// A velocity (1..=127) through the chosen curve; linear is the velocity itself.
pub fn shape_velocity(velocity: i32, curve: i32) -> i32 {
    let exponent = match curve {
        1 => 0.7, // soft: a light touch already speaks
        2 => 1.5, // hard: it takes a firm one
        _ => return velocity,
    };
    let v = f64::from(velocity.clamp(1, 127)) / 127.0;
    ((v.powf(exponent) * 127.0).round() as i32).clamp(1, 127)
}

/// A voice's place and detune in a unison stack of `count`: spread evenly, centred.
/// Returns (pan, detune in cents).
pub fn unison_slot(index: usize, count: usize, detune_cents: f64, spread: f64) -> (f32, f64) {
    if count <= 1 {
        return (0.0, 0.0);
    }
    let t = index as f64 / (count - 1) as f64 * 2.0 - 1.0; // -1 .. 1
    ((t * spread) as f32, t * detune_cents)
}

/// The vintage character's converter: twelve bits of mantissa under a gain that steps by octaves
/// with the level (four ranges), the way a floating-point DAC of the period kept quiet notes clean
/// and loud ones coarse. An approximation by that description, not a measurement of a DX7.
fn dac(x: f32) -> f32 {
    let a = x.abs();
    let range = if a >= 0.5 {
        0
    } else if a >= 0.25 {
        1
    } else if a >= 0.125 {
        2
    } else {
        3
    };
    let step = 1.0 / 2048.0 / (1 << range) as f32;
    (x / step).round() * step
}

/// Equal-power left and right gains for a pan of -1..=1, 1.0 each at the centre.
fn pan_gains(pan: f32) -> (f32, f32) {
    if pan == 0.0 {
        return (1.0, 1.0);
    }
    let angle = (f64::from(pan) + 1.0) * std::f64::consts::FRAC_PI_4;
    let k = std::f64::consts::SQRT_2;
    ((k * angle.cos()) as f32, (k * angle.sin()) as f32)
}

pub struct FmSix {
    sr: f64,
    voices: Vec<Voice>,
    /// Every voice's state at a note-on, for the stealing policy; reserved so a note allocates nothing.
    snapshot: Vec<VoiceSnapshot>,
    /// The keys physically down, oldest first: mono needs it to fall back to the key still held.
    held_notes: Vec<i32>,
    /// Keys let go while the sustain pedal was down, not yet released.
    deferred_offs: Vec<i32>,
    last_velocity: i32,
    /// Where a portamento glides from.
    last_hz: f64,
    /// The next voice group (one per note-on).
    next_group: u32,
    // The player's controllers.
    sustain: bool,
    bend: f64,
    wheel: f32,
    channel_pressure: f32,
    expression: f32,
    // The free-running LFOs, and the effects after the voices.
    lfo: [Lfo; 2],
    rack: Rack,
    /// What the matrix's global routes make now.
    global: GlobalTargets,
    /// The arpeggiator, what it said this sample, and whether it ran in the last piece.
    arp: Arp,
    arp_events: Vec<ArpEvent>,
    arp_was_on: bool,
    /// The quality: how many voice samples make one output sample (1, 2, 4), and the decimator.
    oversample: usize,
    decimator: Decimator,
    /// The tone's low-pass and its corner; the vintage character's reconstruction filter.
    tone: [Biquad; 2],
    tone_hz: f32,
    vintage: [Biquad; 2],
    /// MPE: the channel the note being started came on. The MTS-ESP client, when a master's library
    /// is installed.
    note_channel: u8,
    mts: Option<Mts>,
}

impl Default for FmSix {
    fn default() -> Self {
        Self {
            sr: 44100.0,
            voices: Vec::new(),
            snapshot: Vec::new(),
            held_notes: Vec::new(),
            deferred_offs: Vec::new(),
            last_velocity: 100,
            last_hz: 0.0,
            next_group: 0,
            sustain: false,
            bend: 0.0,
            wheel: 0.0,
            channel_pressure: 0.0,
            expression: 1.0,
            lfo: [Lfo::default(); 2],
            rack: Rack::default(),
            global: GlobalTargets::default(),
            arp: Arp::new(),
            arp_events: Vec::with_capacity(512),
            arp_was_on: false,
            oversample: 1,
            decimator: Decimator::default(),
            tone: [Biquad::default(); 2],
            tone_hz: -1.0,
            vintage: [Biquad::default(); 2],
            note_channel: 0,
            mts: None,
        }
    }
}

/// What a block's parameters say about how to play, read once per piece.
struct Setup {
    cfg: VoiceConfig,
    mode: i32,
    glide: f64,
    glide_coefficient: f64,
    voice_limit: usize,
    unison: usize,
    unison_detune: f64,
    unison_spread: f64,
    velocity_curve: i32,
    bend_range: f64,
    wheel_depth: i32,
    after_depth: i32,
    mods: Mods,
    macros: [f32; 4],
    fx: RackSetup,
    /// The arpeggiator's settings while it is on.
    arp: Option<ArpSettings>,
    /// MPE, and its member channels' bend range in semitones; whether the tuning is the master's.
    mpe: bool,
    mpe_bend: f64,
    mts: bool,
}

/// The arpeggiator's settings from the parameters; `None` while it is off.
fn arp_settings(values: &[f64]) -> Option<ArpSettings> {
    if int(values, p::ARP_ON) != 1 {
        return None;
    }
    Some(ArpSettings {
        division: int(values, p::ARP_DIV),
        modifier: int(values, p::ARP_DMOD),
        shape: Shape {
            style: Style::from_index(int(values, p::ARP_STYLE)),
            octaves: int(values, p::ARP_OCT),
            offset: int(values, p::ARP_OFFSET),
            transpose: Transpose::from_index(int(values, p::ARP_TRANS_MODE)),
            distance: int(values, p::ARP_TRANS_DIST),
            steps: int(values, p::ARP_TRANS_STEPS),
            root: int(values, p::ARP_ROOT),
        },
        gate: values[p::ARP_GATE] as f32,
        swing: values[p::ARP_SWING] as f32,
        hold: int(values, p::ARP_HOLD) == 1,
        retrigger: Retrigger::from_index(int(values, p::ARP_RETRIG)),
        retrigger_beats: int(values, p::ARP_RETRIG_BEATS),
        repeats: int(values, p::ARP_REPEATS),
        velocity_decay: values[p::ARP_VEL_DECAY] as f32,
        velocity_target: int(values, p::ARP_VEL_TARGET),
        lane_length: int(values, p::ARP_LANE).clamp(0, 16) as usize,
        lane: std::array::from_fn(|n| {
            let at = |k: usize| p::ARP_STEP1 + n * p::ARP_STEP_STRIDE + k;
            LaneStep {
                kind: StepKind::from_index(int(values, at(0))),
                level: values[at(1)] as f32,
                ratchet: int(values, at(2)).clamp(1, 4) as u8,
                octave: int(values, at(3)),
            }
        }),
    })
}

/// `params` with the morph's set drawn at its XY position (plus what the matrix adds to it) between
/// the patch (A, at 0, 0), B (1, 0), C (0, 1) and D (1, 1); `params` itself at A.
fn apply_morph<'a>(
    params: &'a [f64],
    scratch: &'a mut [f64; p::COUNT],
    add: [f32; 2],
) -> &'a [f64] {
    let x = (params[p::MORPH_X] + f64::from(add[0])).clamp(0.0, 1.0);
    let y = (params[p::MORPH_Y] + f64::from(add[1])).clamp(0.0, 1.0);
    if x < 1.0e-6 && y < 1.0e-6 {
        return params;
    }
    scratch.copy_from_slice(&params[..p::COUNT]);
    let n = p::MORPH_SET.len();
    for (k, &i) in p::MORPH_SET.iter().enumerate() {
        let corner = |c: usize| params[p::MORPH_B1 + c * n + k];
        let (a, b, c, d) = (params[i], corner(0), corner(1), corner(2));
        scratch[i] = a * (1.0 - x) * (1.0 - y) + b * x * (1.0 - y) + c * (1.0 - x) * y + d * x * y;
    }
    scratch
}

/// `params` with the synced rates and times replaced by what the tempo makes of their note values;
/// `params` itself when nothing is synced (so a patch that uses none is untouched).
fn apply_tempo_sync<'a>(
    params: &'a [f64],
    scratch: &'a mut [f64; p::COUNT],
    bpm: f64,
) -> &'a [f64] {
    let beats = |i: usize| p::SYNC_BEATS[(params[i].round() as usize).min(p::SYNC_BEATS.len() - 1)];
    let (l1, l2, d) = (
        beats(p::LFO1_SYNC),
        beats(p::LFO2_SYNC),
        beats(p::DELAY_SYNC),
    );
    if l1 == 0.0 && l2 == 0.0 && d == 0.0 {
        return params;
    }
    scratch.copy_from_slice(&params[..p::COUNT]);
    let bpm = bpm.clamp(20.0, 999.0);
    for (b, rate) in [(l1, p::LFO1_RATE), (l2, p::LFO2_RATE)] {
        if b > 0.0 {
            scratch[rate] = bpm / 60.0 / b;
        }
    }
    if d > 0.0 {
        scratch[p::DELAY_TIME] = (d * 60_000.0 / bpm).clamp(1.0, 4000.0);
    }
    scratch
}

fn lfo_settings(values: &[f64], n: usize) -> LfoSettings {
    // LFO 1's parameters, then LFO 2's, the same eight each.
    let at = |first: usize, k: usize| values[first + k * (p::LFO2_WAVE - p::LFO1_WAVE)];
    LfoSettings {
        wave: LfoWave::from_index(at(p::LFO1_WAVE, n).round() as i32),
        rate_hz: at(p::LFO1_RATE, n),
        fade_s: at(p::LFO1_FADE, n),
        key: at(p::LFO1_KEY, n).round() as i32 == 1,
        pitch: at(p::LFO1_PITCH, n),
        amp: at(p::LFO1_AMP, n) as f32,
        cut: at(p::LFO1_CUT, n) as f32,
        bright: at(p::LFO1_BRIGHT, n).round() as i32,
    }
}

impl Setup {
    fn read(values: &[f64], sr: f64, bpm: f64) -> Self {
        let glide = glide_seconds(int(values, p::PORTA));
        let matrix = Matrix::read(values);
        Self {
            cfg: build_config(values),
            mode: int(values, p::MODE).clamp(0, 2),
            glide,
            glide_coefficient: if glide > 0.0 {
                (4.0 / (glide * sr)).clamp(1.0e-7, 1.0)
            } else {
                0.0
            },
            voice_limit: p::VOICE_COUNTS[int(values, p::VOICES).clamp(0, 2) as usize],
            unison: int(values, p::UNISON).clamp(1, 8) as usize,
            unison_detune: values[p::UNISON_DETUNE],
            unison_spread: values[p::UNISON_SPREAD],
            velocity_curve: int(values, p::VEL_CURVE).clamp(0, 2),
            bend_range: f64::from(int(values, p::BEND_RANGE).clamp(0, 24)),
            wheel_depth: int(values, p::WHEEL_BRIGHT).clamp(0, 99),
            after_depth: int(values, p::AFTER_BRIGHT).clamp(0, 99),
            mods: Mods {
                lfo: [lfo_settings(values, 0), lfo_settings(values, 1)],
                wheel_vibrato: values[p::WHEEL_VIBRATO],
                after_vibrato: values[p::AFTER_VIBRATO],
                filter: FilterSettings {
                    mode: FilterMode::from_index(int(values, p::FLT_MODE)),
                    cutoff_hz: values[p::FLT_CUT] as f32,
                    resonance: values[p::FLT_RES] as f32,
                    key_tracking: values[p::FLT_KEY] as f32,
                    env_octaves: values[p::FLT_ENV] as f32,
                    attack: values[p::FLT_ATK] as f32,
                    decay: values[p::FLT_DEC] as f32,
                    sustain: values[p::FLT_SUS] as f32,
                    release: values[p::FLT_REL] as f32,
                    velocity_octaves: values[p::FLT_VEL] as f32,
                    wheel_octaves: values[p::FLT_WHEEL] as f32,
                },
                ams_used: (0..NUM_OPERATORS).any(|n| int(values, p::OP1_AMS + n) > 0),
                matrix,
                menv: [
                    ModEnvSettings::read(values, 0),
                    ModEnvSettings::read(values, 1),
                ],
            },
            macros: std::array::from_fn(|k| values[p::MACRO1 + k] as f32),
            fx: RackSetup::read(values, &matrix, bpm),
            arp: arp_settings(values),
            mpe: int(values, p::MPE) == 1,
            mpe_bend: values[p::MPE_BEND],
            mts: int(values, p::TUNING) == 1,
        }
    }
}

impl FmSix {
    /// How many voices are sounding.
    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().filter(|v| v.is_sounding()).count()
    }

    /// The group of the voice holding `midi_note`, if any: its stack is released together.
    fn find_group_for(&self, midi_note: i32) -> Option<u32> {
        self.voices
            .iter()
            .find(|v| v.is_held() && v.note() == midi_note)
            .map(Voice::group)
    }

    /// Every voice once, at the voices' rate: the stereo sum before the output gain.
    fn render_voices(
        &mut self,
        setup: &Setup,
        bend_factor: f64,
        global_lfo: [f32; 2],
        lfo_rate: [f64; 2],
    ) -> [f32; 2] {
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for v in &mut self.voices {
            // Brightness: the wheel and the pressure (this voice's own, or the channel's, the
            // greater) open the modulators by up to eighteen decibels each at full depth.
            let pressure = v.pressure().max(self.channel_pressure);
            let amount = (self.wheel * setup.wheel_depth as f32
                + pressure * setup.after_depth as f32)
                / 99.0;
            let ctl = Controls {
                bend_factor,
                brightness: if amount > 0.0 {
                    -((amount * 3.0 * 256.0).round() as i32)
                } else {
                    0
                },
                wheel: self.wheel,
                channel_pressure: self.channel_pressure,
                global_lfo,
                macros: setup.macros,
                expression: self.expression,
                lfo_rate,
            };
            let (sl, sr) = v.render(&setup.cfg, setup.glide_coefficient, &ctl, &setup.mods);
            let pan = if setup.mods.matrix.has_voice_routes() {
                (v.pan() + v.pan_mod()).clamp(-1.0, 1.0)
            } else {
                v.pan()
            };
            let (gl, gr) = pan_gains(pan);
            left += sl * gl;
            right += sr * gr;
        }
        [left, right]
    }

    /// The factor the matrix's "Env Time" routes put on a new note's envelopes, from what is known
    /// at the key: its velocity and place, the controllers and the macros.
    fn time_factor(&self, midi_note: i32, velocity: i32, setup: &Setup) -> f64 {
        let m = &setup.mods.matrix;
        if !m.has_time_routes() {
            return 1.0;
        }
        let mut src = [0.0f32; SOURCES];
        src[SRC_VELOCITY] = velocity as f32 / 127.0;
        src[SRC_KEY] = ((midi_note - 60) as f32 / 48.0).clamp(-1.0, 1.0);
        src[SRC_WHEEL] = self.wheel;
        src[SRC_PRESSURE] = self.channel_pressure;
        src[SRC_EXPRESSION] = self.expression;
        src[SRC_MACRO1..SRC_MACRO1 + 4].copy_from_slice(&setup.macros);
        m.time_factor(&src)
    }

    fn note_on(&mut self, midi_note: i32, velocity: i32, setup: &Setup) {
        self.note_on_accented(midi_note, velocity, 0.0, setup);
    }

    /// A note with the arpeggiator's accent for its step (0 for a key played).
    fn note_on_accented(&mut self, midi_note: i32, velocity: i32, accent: f32, setup: &Setup) {
        let velocity = shape_velocity(velocity, setup.velocity_curve);
        let time = self.time_factor(midi_note, velocity, setup);
        let (channel, tuning) = (self.note_channel, self.tuning(midi_note, setup));
        for v in &mut self.voices {
            v.prepare_note(time, accent, channel, tuning);
        }
        self.held_notes.retain(|n| *n != midi_note);
        self.held_notes.push(midi_note);
        self.deferred_offs.retain(|n| *n != midi_note);
        self.last_velocity = velocity;
        let glide_from = if setup.glide > 0.0 { self.last_hz } else { 0.0 };
        let cfg = &setup.cfg;

        if setup.mode != 0 {
            // Voice 0 always, so a mono line cannot leave a second voice ringing behind it.
            if setup.mode == 2 && self.voices[0].is_held() {
                // Legato: a slur, the envelopes keep running.
                self.voices[0].slide_to(midi_note, cfg.transpose, tuning);
            } else {
                self.voices[0].start(midi_note, velocity, cfg, glide_from);
            }
        } else {
            self.next_group += 1;
            let group = self.next_group;
            for k in 0..setup.unison {
                self.snapshot.clear();
                for v in &self.voices[..setup.voice_limit] {
                    self.snapshot.push(VoiceSnapshot {
                        sounding: v.is_sounding(),
                        held: v.is_held(),
                        age: v.age(),
                        quietness: v.quietness(cfg),
                    });
                }
                if let Some(index) = choose_voice_to_steal(&self.snapshot) {
                    let (pan, detune) =
                        unison_slot(k, setup.unison, setup.unison_detune, setup.unison_spread);
                    let voice = &mut self.voices[index];
                    voice.start(midi_note, velocity, cfg, glide_from);
                    voice.set_character(if setup.unison > 1 { group } else { 0 }, pan, detune);
                }
            }
        }
        self.last_hz = note_in_hertz(midi_note + cfg.transpose);
    }

    /// A key up: let go now, or when the pedal comes up.
    fn note_off(&mut self, midi_note: i32, setup: &Setup) {
        if self.sustain {
            self.held_notes.retain(|n| *n != midi_note);
            if !self.deferred_offs.contains(&midi_note) {
                self.deferred_offs.push(midi_note);
            }
            return;
        }
        self.release_note(midi_note, setup);
    }

    fn release_note(&mut self, midi_note: i32, setup: &Setup) {
        self.held_notes.retain(|n| *n != midi_note);
        if setup.mode != 0 {
            if let Some(&back) = self.held_notes.last() {
                // Fall back to the key still under the hand: a slur in legato, a re-strike in mono.
                if setup.mode == 2 {
                    let tuning = self.tuning(back, setup);
                    self.voices[0].slide_to(back, setup.cfg.transpose, tuning);
                } else {
                    let from = if setup.glide > 0.0 { self.last_hz } else { 0.0 };
                    self.voices[0].start(back, self.last_velocity, &setup.cfg, from);
                }
                self.last_hz = note_in_hertz(back + setup.cfg.transpose);
            } else {
                self.voices[0].release();
            }
            return;
        }
        if let Some(group) = self.find_group_for(midi_note) {
            if group == 0 {
                // A single voice: the first one holding the note, as the C++ device does.
                if let Some(v) = self
                    .voices
                    .iter_mut()
                    .find(|v| v.is_held() && v.note() == midi_note)
                {
                    v.release();
                }
            } else {
                for v in self
                    .voices
                    .iter_mut()
                    .filter(|v| v.is_held() && v.group() == group)
                {
                    v.release();
                }
            }
        }
    }

    fn all_notes_off(&mut self) {
        self.arp_events.clear();
        self.arp.all_off(&mut self.arp_events);
        self.held_notes.clear();
        self.deferred_offs.clear();
        for v in &mut self.voices {
            v.release();
        }
    }

    fn pedal(&mut self, down: bool, setup: &Setup) {
        if down == self.sustain {
            return;
        }
        self.sustain = down;
        if !down {
            // What was let go while it was down goes now, in the order it was let go.
            let waiting = std::mem::take(&mut self.deferred_offs);
            for note in &waiting {
                self.release_note(*note, setup);
            }
            self.deferred_offs = waiting;
            self.deferred_offs.clear();
        }
    }

    /// Note `note`'s frequency as the MTS-ESP master tunes it, over equal temperament's; 1 without one.
    fn tuning(&self, note: i32, setup: &Setup) -> f64 {
        match (&self.mts, setup.mts) {
            (Some(m), true) => m.frequency(note).map_or(1.0, |hz| hz / note_in_hertz(note)),
            _ => 1.0,
        }
    }

    /// MPE: a message on a member channel (not the first, the zone's master) is that channel's
    /// note's alone: its bend, its pressure, its timbre. Handled here, else `None` is returned.
    fn mpe(&mut self, m: &MidiEvent, setup: &Setup) -> Option<()> {
        let ch = m.channel();
        if !setup.mpe || ch == 0 {
            return None;
        }
        let voices = self
            .voices
            .iter_mut()
            .filter(move |v| v.is_sounding() && v.channel() == ch);
        if let Some(bend) = m.pitch_bend() {
            let ratio = 2.0f64.powf(bend * setup.mpe_bend / 12.0);
            voices.for_each(|v| v.set_mpe_bend(ratio));
        } else if let Some(pressure) = m.channel_pressure() {
            let p = f32::from(pressure) / 127.0;
            voices.for_each(|v| v.set_pressure(p));
        } else if let Some((74, value)) = m.controller() {
            let t = f32::from(value) / 127.0;
            voices.for_each(|v| v.set_timbre(t));
        } else {
            return None;
        }
        Some(())
    }

    fn midi(&mut self, m: &MidiEvent, setup: &Setup) {
        if self.mpe(m, setup).is_some() {
            return;
        }
        self.note_channel = if setup.mpe { m.channel() } else { 0 };
        if m.is_note_on() {
            self.note_on(i32::from(m.data[1]), i32::from(m.data[2]), setup);
        } else if m.is_note_off() {
            self.note_off(i32::from(m.data[1]), setup);
        } else if m.is_all_notes_off() {
            self.all_notes_off();
        } else if let Some(bend) = m.pitch_bend() {
            self.bend = bend;
        } else if let Some((cc, value)) = m.controller() {
            let v = f32::from(value) / 127.0;
            match cc {
                1 => self.wheel = v,
                11 => self.expression = v,
                64 => self.pedal(value >= 64, setup),
                121 => {
                    // Reset all controllers.
                    self.bend = 0.0;
                    self.wheel = 0.0;
                    self.channel_pressure = 0.0;
                    self.expression = 1.0;
                    self.pedal(false, setup);
                }
                _ => {}
            }
        } else if let Some(pressure) = m.channel_pressure() {
            self.channel_pressure = f32::from(pressure) / 127.0;
        } else if let Some((key, pressure)) = m.key_pressure() {
            let v = f32::from(pressure) / 127.0;
            for voice in self
                .voices
                .iter_mut()
                .filter(|x| x.is_held() && x.note() == i32::from(key))
            {
                voice.set_pressure(v);
            }
        }
    }
}

impl Processor for FmSix {
    fn activate(&mut self, sample_rate: f64, _max_frames: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            44100.0
        };
        self.voices = vec![Voice::default(); MAX_VOICES];
        for v in &mut self.voices {
            v.prepare(self.sr);
        }
        self.held_notes = Vec::with_capacity(128);
        self.deferred_offs = Vec::with_capacity(128);
        self.snapshot = Vec::with_capacity(MAX_VOICES);
        self.last_hz = 0.0;
        self.sustain = false;
        self.bend = 0.0;
        self.wheel = 0.0;
        self.channel_pressure = 0.0;
        self.expression = 1.0;
        self.lfo = [Lfo::default(); 2];
        self.lfo[0].restart(0x1234_5678);
        self.lfo[1].restart(0x8765_4321);
        // Every effect's lines are sized now, at the longest they will be asked for.
        self.rack.prepare(self.sr);
        // The tuning master's library, when installed: opened here, never on the audio thread.
        if self.mts.is_none() {
            self.mts = Mts::connect();
        }
        self.arp.reset();
        self.arp_was_on = false;
        self.oversample = 1;
        self.decimator.reset();
        self.tone = [Biquad::default(); 2];
        self.tone_hz = -1.0;
        let reconstruction = Coefficients::low_pass(self.sr, 12_000.0, BUTTERWORTH_Q);
        self.vintage = [Biquad::default(); 2];
        for f in &mut self.vintage {
            f.c = reconstruction;
        }
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        // A note value in place of a rate or a time follows the host's tempo (120 without one).
        // The morph first: the timbre set drawn between the patch and its three corners.
        let mut morphed = [0.0f64; p::COUNT];
        let params = apply_morph(params, &mut morphed, self.global.morph);
        let mut synced = [0.0f64; p::COUNT];
        let bpm = block.tempo().unwrap_or(120.0);
        let params = apply_tempo_sync(params, &mut synced, bpm);
        // The quality: the voices run at two or four times the rate and are brought down after. A
        // change takes the notes that start from then on.
        let factor = [1, 2, 4][(params[p::QUALITY].round().max(0.0) as usize).min(2)];
        if factor != self.oversample {
            self.oversample = factor;
            self.decimator.reset();
            for v in &mut self.voices {
                v.set_rate(self.sr * factor as f64);
            }
        }
        let tone_hz = params[p::TONE] as f32;
        let toned = tone_hz < 19_999.0;
        if toned && tone_hz != self.tone_hz {
            self.tone_hz = tone_hz;
            let c = Coefficients::low_pass(self.sr, f64::from(tone_hz), BUTTERWORTH_Q);
            for f in &mut self.tone {
                f.c = c;
            }
        }
        let vintage = params[p::CHARACTER].round() as i32 == 1;
        let setup = Setup::read(params, self.sr * factor as f64, bpm);
        // The arpeggiator times its steps from the song's position when the host gives one; turned
        // off, it lets go of what it was playing.
        match &setup.arp {
            Some(a) => {
                self.arp
                    .begin(a, self.sr, bpm, block.position_beats(), block.is_playing());
            }
            None if self.arp_was_on => {
                self.arp_events.clear();
                self.arp.all_off(&mut self.arp_events);
                for k in 0..self.arp_events.len() {
                    if let ArpEvent::Off { note, .. } = self.arp_events[k] {
                        self.release_note(note, &setup);
                    }
                }
            }
            None => {}
        }
        self.arp_was_on = setup.arp.is_some();
        let out_gain = params[p::OUTPUT] as f32;

        let carriers = setup.cfg.carriers().count_ones();
        // Scaled by the carrier count and not by the voice count: an instrument that gets quieter
        // as you add notes is one nobody can play a chord on.
        let carrier_scale = if carriers > 0 {
            1.0 / carriers as f32
        } else {
            1.0
        };

        let n = block.frames();
        for c in 0..block.channels() {
            block.channel_mut(c).fill(0.0);
        }
        // The effects take their settings for this piece; a reverb size that moved resizes its lines
        // (inside what `activate` allocated) and clears its tank.
        self.rack.begin(&setup.fx);
        let midi_len = block.midi().len();
        let mut next = 0;
        for i in 0..n {
            // Sample-accurate: an instrument that answers at block edges plays late by up to a buffer.
            while next < midi_len && block.midi()[next].offset as usize <= i {
                let m = block.midi()[next];
                next += 1;
                // With the arpeggiator on, the keys go to it and it plays the voices.
                match &setup.arp {
                    Some(a) if m.is_note_on() => {
                        self.arp
                            .note_on(i32::from(m.data[1]), i32::from(m.data[2]), a.hold)
                    }
                    Some(a) if m.is_note_off() => self.arp.note_off(i32::from(m.data[1]), a.hold),
                    _ => self.midi(&m, &setup),
                }
            }
            if let Some(a) = &setup.arp {
                self.arp_events.clear();
                self.arp.tick(i, a, &mut self.arp_events);
                for k in 0..self.arp_events.len() {
                    match self.arp_events[k] {
                        ArpEvent::On {
                            note,
                            velocity,
                            accent,
                            ..
                        } => self.note_on_accented(note, velocity, accent, &setup),
                        ArpEvent::Off { note, .. } => self.note_off(note, &setup),
                    }
                }
            }
            let bend_factor = if self.bend == 0.0 {
                1.0
            } else {
                2.0f64.powf(self.bend * setup.bend_range / 12.0)
            };
            // The shared LFOs run on; a voice set to restart its LFO at the note has its own. The
            // matrix's global routes read them as they were, then move their rates and the effects.
            let lfo_rate = self
                .global
                .lfo_rate
                .map(|o| if o == 0.0 { 1.0 } else { 2.0f64.powf(o) });
            let mut global_lfo = [0.0f32; 2];
            for (k, g) in global_lfo.iter_mut().enumerate() {
                let m = &setup.mods.lfo[k];
                *g = self.lfo[k].tick(m.wave, m.rate_hz * lfo_rate[k], self.sr);
            }
            if setup.mods.matrix.has_global_routes() {
                let mut src = [0.0f32; SOURCES];
                src[SRC_LFO1] = global_lfo[0];
                src[SRC_LFO2] = global_lfo[1];
                src[SRC_WHEEL] = self.wheel;
                src[SRC_PRESSURE] = self.channel_pressure;
                src[SRC_EXPRESSION] = self.expression;
                src[SRC_MACRO1..SRC_MACRO1 + 4].copy_from_slice(&setup.macros);
                self.global = setup.mods.matrix.global_targets(&src);
            } else {
                self.global = GlobalTargets::default();
            }
            let mut sub = [[0.0f32; 2]; 4];
            for slot in sub.iter_mut().take(factor) {
                *slot = self.render_voices(&setup, bend_factor, global_lfo, lfo_rate);
            }
            let [mut left, mut right] = if factor == 1 {
                sub[0]
            } else {
                self.decimator.process(&sub[..factor])
            };
            if toned {
                left = self.tone[0].process(left);
                right = self.tone[1].process(right);
            }
            if vintage {
                left = self.vintage[0].process(dac(left));
                right = self.vintage[1].process(dac(right));
            }
            let mut frame = [
                left * carrier_scale * out_gain * self.expression,
                right * carrier_scale * out_gain * self.expression,
            ];
            // The effects, in the order the preset gives (chorus, echoes, room by default); one
            // whose amount is 0 is not run, so a patch that sets none is the dry sound exactly.
            let g = self.global.fx;
            self.rack.process_frame(&mut frame, &setup.fx, &g);
            if block.channels() > 1 {
                block.channel_mut(0)[i] = frame[0];
                block.channel_mut(1)[i] = frame[1];
            } else {
                block.channel_mut(0)[i] = frame[0];
            }
        }
    }
}

//! FM Six's effects (FM Six 2, phase C, decisions 10 and 11): ten fixed modules in an order the
//! preset chooses, each in the chain (Insert) or on a send bus, from the shared blocks in `zonus-fx`.
//!
//! A module runs while its amount is above zero (its mix; the tremolo's depth; for the EQ, a gain) or
//! while the matrix routes to it, so a patch that sets none of them is the dry sound exactly; and a
//! patch from before the rack (chorus, delay and plate reverb in that order, in the chain) runs the
//! same code in the same order. The bus is not run at all while nothing is placed on it.

use zonus_dsp::biquad::{BUTTERWORTH_Q, Biquad, Coefficients};
use zonus_fx::compressor::{self, Compressor};
use zonus_fx::dimension::{self, Dimension};
use zonus_fx::freeverb::{self, Freeverb};
use zonus_fx::modulated_delay::{ModulatedDelay, Settings as ModSettings};
use zonus_fx::phaser::{self, Phaser};
use zonus_fx::plate::{self, PlateReverb};
use zonus_fx::rotary::{self, Rotary};
use zonus_fx::saturation::{self, Character, CrushSettings, Crusher, Saturator};
use zonus_fx::shimmer::{self, Shimmer};
use zonus_fx::stereo_delay::{Settings as DelaySettings, StereoDelay};
use zonus_fx::tremolo::{self, Shape, Tremolo};

use super::modulation::{
    DST_FX1, FX_CHORUS, FX_DELAY, FX_DRIVE, FX_FLANGER, FX_PHASER, FX_REVERB, FX_SEND, FX_TREMOLO,
    Matrix,
};
use super::params::{self as p, FX_MODULES};

// The modules, by their index in `FX_NAMES`.
pub const DRIVE: usize = 0;
pub const EQ: usize = 1;
pub const COMPRESSOR: usize = 2;
pub const CHORUS: usize = 3;
pub const FLANGER: usize = 4;
pub const PHASER: usize = 5;
pub const TREMOLO: usize = 6;
pub const ROTARY: usize = 7;
pub const DELAY: usize = 8;
pub const REVERB: usize = 9;

/// The matrix destination of each module, if it has one.
const DEST_OF: [Option<usize>; FX_MODULES] = [
    Some(FX_DRIVE),
    None,
    None,
    Some(FX_CHORUS),
    Some(FX_FLANGER),
    Some(FX_PHASER),
    Some(FX_TREMOLO),
    None,
    Some(FX_DELAY),
    Some(FX_REVERB),
];

fn db(v: f64) -> f32 {
    10.0f64.powf(v / 20.0) as f32
}

/// The modules in the order the slots give: each module once, the first slot naming it wins, and any
/// no slot names follow in their default order.
pub fn chain_order(values: &[f64]) -> [usize; FX_MODULES] {
    let mut out = [0usize; FX_MODULES];
    let mut used = [false; FX_MODULES];
    let mut n = 0;
    for s in 0..FX_MODULES {
        let m = (values[p::FX_SLOT1 + s].round().max(0.0) as usize).min(FX_MODULES - 1);
        if !used[m] {
            used[m] = true;
            out[n] = m;
            n += 1;
        }
    }
    for (m, u) in used.iter().enumerate() {
        if !u {
            out[n] = m;
            n += 1;
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
enum Reverb {
    Plate,
    Hall,
    Room,
    Shimmer,
}

/// The rack's settings, read once per piece of a block.
#[derive(Clone, Copy, Debug)]
pub struct RackSetup {
    order: [usize; FX_MODULES],
    on: [bool; FX_MODULES],
    send: [bool; FX_MODULES],
    bus_used: bool,
    // Drive.
    lo_fi: bool,
    drive: saturation::Settings,
    drive_db: f64,
    crush: CrushSettings,
    // EQ: its corners and gains (the curves are made at the rack's rate).
    eq: [f64; 7],
    // Compressor.
    comp: compressor::Settings,
    comp_mix: f32,
    // Chorus.
    ensemble: bool,
    pub chorus: ModSettings,
    dimension: dimension::Settings,
    flanger: ModSettings,
    phaser: phaser::Settings,
    tremolo: tremolo::Settings,
    rotary: rotary::Settings,
    pub delay: DelaySettings,
    reverb: Reverb,
    pub plate: plate::Params,
    reverb_mix: f32,
    reverb_width: f32,
    room: freeverb::Params,
    shimmer: shimmer::Settings,
    // The bus.
    send_level: f32,
    send_pre: bool,
    send_return: f32,
    send_low_cut: f32,
    send_duck: f32,
}

impl RackSetup {
    pub fn read(values: &[f64], matrix: &Matrix, bpm: f64) -> Self {
        let v = |i: usize| values[i] as f32;
        let int = |i: usize| values[i].round() as i32;
        let routed = |m: usize| DEST_OF[m].is_some_and(|d| matrix.routes_to(DST_FX1 + d));
        let chorus_mix = v(p::CHORUS_MIX);
        let delay_mix = v(p::DELAY_MIX);
        let drive_mix = v(p::DRV_MIX);
        let eq_gains = [p::EQ_LOW_GAIN, p::EQ_MID_GAIN, p::EQ_HIGH_GAIN].map(|i| values[i]);
        let mut on = [
            drive_mix > 0.0,
            eq_gains.iter().any(|g| g.abs() > 1.0e-6),
            v(p::CMP_MIX) > 0.0,
            chorus_mix > 0.0,
            v(p::FLG_MIX) > 0.0,
            v(p::PHS_MIX) > 0.0,
            v(p::TRM_DEPTH) > 0.0,
            v(p::ROT_MIX) > 0.0,
            delay_mix > 0.0,
            v(p::REVERB_MIX) > 0.0,
        ];
        for (m, o) in on.iter_mut().enumerate() {
            *o |= routed(m);
        }
        let send: [bool; FX_MODULES] = std::array::from_fn(|m| int(p::FX_BUS1 + m) == 1);
        let send_routed = matrix.routes_to(DST_FX1 + FX_SEND);
        let bus_used =
            (v(p::SEND_LEVEL) > 0.0 || send_routed) && (0..FX_MODULES).any(|m| send[m] && on[m]);
        let mode = int(p::DRV_MODE).clamp(0, 5);
        let character = match mode {
            1 => Character::Tube,
            2 => Character::Overdrive,
            3 => Character::Fuzz,
            4 => Character::Fold,
            _ => Character::Tape,
        };
        let eq = [
            values[p::EQ_LOW_FREQ],
            eq_gains[0],
            values[p::EQ_MID_FREQ],
            values[p::EQ_MID_Q].max(0.1),
            eq_gains[1],
            values[p::EQ_HIGH_FREQ],
            eq_gains[2],
        ];
        let tremolo_beats = p::SYNC_BEATS
            [(values[p::TRM_SYNC].round().max(0.0) as usize).min(p::SYNC_BEATS.len() - 1)];
        let reverb = match int(p::REVERB_TYPE) {
            1 => Reverb::Hall,
            2 => Reverb::Room,
            3 => Reverb::Shimmer,
            _ => Reverb::Plate,
        };
        let decay = values[p::REVERB_DECAY].max(0.2);
        // Freeverb's room from the decay in seconds, a log scale over 0.2 to 20 s; a Room is the
        // smaller half of it. Its damping from the damping corner: the lower, the darker.
        let room_size = ((decay / 0.2).ln() / 100.0f64.ln()).clamp(0.0, 1.0) as f32;
        let damping = (1.0 - (values[p::REVERB_DAMP] - 500.0) / 19500.0).clamp(0.0, 1.0) as f32;
        let colour = int(p::DELAY_COLOUR);
        Self {
            order: chain_order(values),
            on,
            send,
            bus_used,
            lo_fi: mode == 5,
            drive: saturation::Settings {
                character,
                drive: db(values[p::DRV_DRIVE]),
                bias: v(p::DRV_BIAS),
                mix: drive_mix,
                dry_coeff: 1.0 - drive_mix,
                output: db(values[p::DRV_OUT]),
                auto_gain: true,
            },
            drive_db: values[p::DRV_DRIVE],
            crush: CrushSettings {
                bits: v(p::DRV_BITS),
                rate_hz: v(p::DRV_RATE),
                mix: drive_mix,
                dry_coeff: 1.0 - drive_mix,
                output: db(values[p::DRV_OUT]),
            },
            eq,
            comp: compressor::Settings {
                threshold_db: v(p::CMP_THR),
                ratio: v(p::CMP_RATIO),
                knee_db: 6.0,
                attack_ms: v(p::CMP_ATK),
                release_ms: v(p::CMP_REL),
                makeup_db: v(p::CMP_MAKEUP),
            },
            comp_mix: v(p::CMP_MIX),
            ensemble: int(p::CHORUS_MODE) == 1,
            chorus: ModSettings {
                base_ms: 22.0,
                sweep_ms: 8.0,
                depth: v(p::CHORUS_DEPTH),
                rate_hz: v(p::CHORUS_RATE),
                feedback: 0.0,
                mix: chorus_mix,
                dry_coeff: 1.0 - chorus_mix,
                spread: v(p::CHORUS_WIDTH),
            },
            dimension: dimension::Settings {
                width: 1.0 + v(p::CHORUS_WIDTH),
                bass_mono_hz: 150.0,
                space: v(p::CHORUS_DEPTH),
                rate_hz: v(p::CHORUS_RATE),
                mix: chorus_mix,
                dry_coeff: 1.0 - chorus_mix,
            },
            flanger: ModSettings {
                base_ms: 4.0,
                sweep_ms: 3.5,
                depth: v(p::FLG_DEPTH),
                rate_hz: v(p::FLG_RATE),
                feedback: v(p::FLG_FB),
                mix: v(p::FLG_MIX),
                dry_coeff: 1.0 - v(p::FLG_MIX),
                spread: v(p::FLG_WIDTH),
            },
            phaser: phaser::Settings {
                rate_hz: v(p::PHS_RATE),
                depth: v(p::PHS_DEPTH),
                centre_hz: v(p::PHS_CENTRE),
                feedback: v(p::PHS_FB),
                mix: v(p::PHS_MIX),
                dry_coeff: 1.0 - v(p::PHS_MIX),
                spread: v(p::PHS_WIDTH),
                stages: phaser::STAGE_CHOICES[int(p::PHS_STAGES).clamp(0, 3) as usize],
            },
            tremolo: tremolo::Settings {
                rate_hz: if tremolo_beats > 0.0 {
                    (bpm.clamp(20.0, 999.0) / 60.0 / tremolo_beats) as f32
                } else {
                    v(p::TRM_RATE)
                },
                depth: v(p::TRM_DEPTH),
                shape: Shape::from_index(int(p::TRM_SHAPE)),
                stereo: v(p::TRM_STEREO),
                output: 1.0,
            },
            rotary: rotary::Settings {
                speed: int(p::ROT_SPEED).clamp(0, 2) as usize,
                horn_ramp: 1.0,
                drum_ramp: 4.0,
                crossover_hz: 800.0,
                doppler: v(p::ROT_DOPPLER),
                balance: v(p::ROT_BALANCE),
                width: v(p::ROT_WIDTH),
                mix: v(p::ROT_MIX),
                dry_coeff: 1.0 - v(p::ROT_MIX),
            },
            delay: DelaySettings {
                time_ms: v(p::DELAY_TIME),
                feedback: v(p::DELAY_FB),
                mix: delay_mix,
                dry_coeff: 1.0 - delay_mix,
                ping_pong: int(p::DELAY_MODE) == 1,
                offset_percent: if colour == 1 { v(p::DELAY_OFFSET) } else { 0.0 },
                low_cut_hz: v(p::DELAY_LC),
                high_cut_hz: v(p::DELAY_HC),
                tape: if colour == 2 { v(p::DELAY_TAPE) } else { 0.0 },
            },
            reverb,
            plate: plate::Params {
                predelay_ms: v(p::REVERB_PRE),
                size: v(p::REVERB_SIZE),
                decay_seconds: v(p::REVERB_DECAY),
                diffusion: 1.0,
                bandwidth_hz: 9000.0,
                damping_hz: v(p::REVERB_DAMP),
                mod_depth: 0.5,
                mod_rate_hz: 1.0,
            },
            reverb_mix: v(p::REVERB_MIX).clamp(0.0, 1.0),
            reverb_width: v(p::REVERB_WIDTH).clamp(0.0, 1.0),
            room: freeverb::Params {
                room_size: if matches!(reverb, Reverb::Room) {
                    room_size * 0.6
                } else {
                    room_size
                },
                damping,
                width: v(p::REVERB_WIDTH),
            },
            shimmer: shimmer::Settings {
                shift_semitones: v(p::REVERB_SHIFT),
                feedback: v(p::REVERB_FB),
                size: (v(p::REVERB_SIZE) / 2.5).clamp(0.0, 1.0),
                damping,
                low_cut_hz: 200.0,
                high_cut_hz: v(p::REVERB_DAMP),
                width: v(p::REVERB_WIDTH),
                mix: 1.0,
                dry_coeff: 0.0,
            },
            send_level: v(p::SEND_LEVEL),
            send_pre: int(p::SEND_TAP) == 1,
            send_return: db(values[p::SEND_RETURN]),
            send_low_cut: v(p::SEND_LOWCUT),
            send_duck: v(p::SEND_DUCK),
        }
    }

    pub fn is_on(&self, module: usize) -> bool {
        self.on[module]
    }

    pub fn order(&self) -> &[usize; FX_MODULES] {
        &self.order
    }
}

/// The modules' state and the bus's.
pub struct Rack {
    sr: f64,
    saturator: Saturator,
    crusher: Crusher,
    eq: [[Biquad; 3]; 2],
    /// What the EQ's curves were made from.
    eq_made: Option<[f64; 7]>,
    compressor: Compressor,
    chorus: ModulatedDelay,
    dimension: Dimension,
    flanger: ModulatedDelay,
    phaser: Phaser,
    tremolo: Tremolo,
    rotary: Rotary,
    delay: StereoDelay,
    plate: PlateReverb,
    plate_size: f32,
    room: Freeverb,
    shimmer: Shimmer,
    send_cut: [Biquad; 2],
    send_cut_hz: f32,
    duck_env: f32,
}

impl Default for Rack {
    fn default() -> Self {
        Self {
            sr: 44100.0,
            saturator: Saturator::default(),
            crusher: Crusher::default(),
            eq: [[Biquad::default(); 3]; 2],
            eq_made: None,
            compressor: Compressor::default(),
            chorus: ModulatedDelay::default(),
            dimension: Dimension::default(),
            flanger: ModulatedDelay::default(),
            phaser: Phaser::default(),
            tremolo: Tremolo::default(),
            rotary: Rotary::default(),
            delay: StereoDelay::default(),
            plate: PlateReverb::default(),
            plate_size: 1.0,
            room: Freeverb::default(),
            shimmer: Shimmer::default(),
            send_cut: [Biquad::default(); 2],
            send_cut_hz: -1.0,
            duck_env: 0.0,
        }
    }
}

impl Rack {
    /// Every line sized now, at the longest it will be asked for; the only call that allocates.
    pub fn prepare(&mut self, sr: f64) {
        self.sr = sr;
        self.saturator.prepare(sr);
        self.crusher.prepare(sr);
        self.eq = [[Biquad::default(); 3]; 2];
        self.eq_made = None;
        self.compressor.prepare(sr);
        self.chorus.prepare(sr, 30.0);
        self.dimension.prepare(sr);
        self.flanger.prepare(sr, 4.0 + 3.5);
        self.phaser.prepare(sr);
        self.tremolo.prepare(sr);
        self.rotary.prepare(sr, 1);
        self.delay.prepare(sr);
        self.plate.prepare(sr, 1.0, plate::MAX_SIZE.min(2.5));
        self.plate_size = 1.0;
        self.room.prepare(sr);
        self.shimmer.prepare(sr);
        self.send_cut = [Biquad::default(); 2];
        self.send_cut_hz = -1.0;
        self.duck_env = 0.0;
    }

    /// What has to be set once per piece: the delay's time and filters, the plate's size, the EQ's
    /// curves when they moved, the bus's low cut.
    pub fn begin(&mut self, s: &RackSetup) {
        if s.on[DELAY] {
            self.delay.update(&s.delay);
        }
        if s.on[REVERB] && matches!(s.reverb, Reverb::Plate) {
            if (s.plate.size - self.plate_size).abs() > 1.0e-4 {
                self.plate.set_size(s.plate.size);
                self.plate_size = s.plate.size;
            }
            self.plate.set_params(&s.plate);
        }
        if s.on[EQ] && self.eq_made != Some(s.eq) {
            self.eq_made = Some(s.eq);
            let (sr, e) = (self.sr, s.eq);
            let c = [
                Coefficients::low_shelf(sr, e[0], BUTTERWORTH_Q, e[1]),
                Coefficients::peak(sr, e[2], e[3], e[4]),
                Coefficients::high_shelf(sr, e[5], BUTTERWORTH_Q, e[6]),
            ];
            for bands in &mut self.eq {
                for (b, cc) in bands.iter_mut().zip(c) {
                    b.c = cc;
                }
            }
        }
        if s.bus_used && s.send_low_cut != self.send_cut_hz {
            self.send_cut_hz = s.send_low_cut;
            let c = Coefficients::high_pass(self.sr, f64::from(s.send_low_cut), BUTTERWORTH_Q);
            for f in &mut self.send_cut {
                f.c = c;
            }
        }
    }

    /// One module on `io`. `g` is what the matrix adds to the effects now; on the bus a module runs
    /// fully wet.
    fn run(&mut self, m: usize, io: &mut [f32; 2], s: &RackSetup, g: &[f32; 8], bus: bool) {
        let wet = |mix: f32, add: f32| {
            if bus {
                (1.0, 0.0)
            } else {
                let m = (mix + add).clamp(0.0, 1.0);
                (m, 1.0 - m)
            }
        };
        match m {
            DRIVE => {
                if s.lo_fi {
                    let mut c = s.crush;
                    (c.mix, c.dry_coeff) = wet(c.mix, 0.0);
                    self.crusher.process_frame(io, &c);
                } else {
                    let mut d = s.drive;
                    (d.mix, d.dry_coeff) = wet(d.mix, 0.0);
                    let comp = if g[FX_DRIVE] != 0.0 {
                        d.drive = db(s.drive_db + f64::from(g[FX_DRIVE]) * 24.0);
                        saturation::compensation(d.character, d.drive, d.bias)
                    } else {
                        saturation::compensation(d.character, d.drive, d.bias)
                    };
                    self.saturator.process_frame(io, &d, comp);
                }
            }
            EQ => {
                for ch in 0..2 {
                    let mut x = io[ch];
                    for b in &mut self.eq[ch] {
                        x = b.process(x);
                    }
                    io[ch] = x;
                }
            }
            COMPRESSOR => {
                let dry = *io;
                self.compressor.process_frame(io, &s.comp);
                let (w, d) = wet(s.comp_mix, 0.0);
                for ch in 0..2 {
                    io[ch] = dry[ch] * d + io[ch] * w;
                }
            }
            CHORUS => {
                if s.ensemble {
                    let mut c = s.dimension;
                    (c.mix, c.dry_coeff) = wet(c.mix, g[FX_CHORUS]);
                    self.dimension.process_frame(io, &c);
                } else {
                    let mut c = s.chorus;
                    if bus || g[FX_CHORUS] != 0.0 {
                        (c.mix, c.dry_coeff) = wet(c.mix, g[FX_CHORUS]);
                    }
                    self.chorus.process_frame(io, &c);
                }
            }
            FLANGER => {
                let mut c = s.flanger;
                (c.mix, c.dry_coeff) = wet(c.mix, g[FX_FLANGER]);
                self.flanger.process_frame(io, &c);
            }
            PHASER => {
                let mut c = s.phaser;
                (c.mix, c.dry_coeff) = wet(c.mix, g[FX_PHASER]);
                self.phaser.process_frame(io, &c);
            }
            TREMOLO => {
                let mut c = s.tremolo;
                c.depth = (c.depth + g[FX_TREMOLO]).clamp(0.0, 1.0);
                self.tremolo.process_frame(io, &c);
            }
            ROTARY => {
                let mut c = s.rotary;
                (c.mix, c.dry_coeff) = wet(c.mix, 0.0);
                self.rotary.process_frame(io, &c);
            }
            DELAY => {
                let mut d = s.delay;
                if bus || g[FX_DELAY] != 0.0 {
                    (d.mix, d.dry_coeff) = wet(d.mix, g[FX_DELAY]);
                }
                self.delay.process_frame(io, &d);
            }
            _ => {
                let mix = if bus {
                    1.0
                } else {
                    (s.reverb_mix + g[FX_REVERB]).clamp(0.0, 1.0)
                };
                let (in_l, in_r) = (io[0], io[1]);
                let (wet_l, wet_r) = match s.reverb {
                    Reverb::Plate => {
                        let (l, r) = self.plate.process_sample(0.5 * (in_l + in_r));
                        // Width as mid/side on the wet only: the dry is never narrowed.
                        let mid = 0.5 * (l + r);
                        let side = 0.5 * (l - r) * s.reverb_width;
                        (mid + side, mid - side)
                    }
                    Reverb::Hall | Reverb::Room => self.room.process(in_l, in_r, &s.room),
                    Reverb::Shimmer => {
                        let mut f = [in_l, in_r];
                        self.shimmer.process_frame(&mut f, &s.shimmer);
                        (f[0], f[1])
                    }
                };
                let dry = if bus { 0.0 } else { 1.0 - mix };
                io[0] = in_l * dry + wet_l * mix;
                io[1] = in_r * dry + wet_r * mix;
            }
        }
    }

    /// One frame through the chain and the bus, in place.
    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &RackSetup, g: &[f32; 8]) {
        let input = *io;
        let mut bus = [0.0f32; 2];
        let level = (s.send_level + g[FX_SEND]).clamp(0.0, 1.0);
        if s.bus_used && s.send_pre {
            bus = [input[0] * level, input[1] * level];
        }
        for &m in &s.order {
            if s.on[m] && !s.send[m] {
                self.run(m, io, s, g, false);
            }
        }
        if !s.bus_used {
            return;
        }
        if !s.send_pre {
            bus = [io[0] * level, io[1] * level];
        }
        for ch in 0..2 {
            bus[ch] = self.send_cut[ch].process(bus[ch]);
        }
        for &m in &s.order {
            if s.on[m] && s.send[m] {
                self.run(m, &mut bus, s, g, true);
            }
        }
        // Ducking: the return is held down while the dry plays, by a follower of what came in.
        let mut ret = s.send_return;
        if s.send_duck > 0.0 {
            let x = 0.5 * (input[0].abs() + input[1].abs());
            let c = if x > self.duck_env {
                (-1.0 / (0.005 * self.sr)).exp() as f32
            } else {
                (-1.0 / (0.25 * self.sr)).exp() as f32
            };
            self.duck_env = x + c * (self.duck_env - x);
            ret *= 1.0 - s.send_duck * (self.duck_env * 4.0).min(1.0);
        }
        io[0] += bus[0] * ret;
        io[1] += bus[1] * ret;
    }
}

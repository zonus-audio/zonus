//! The parametric EQ (C++ `ParametricEQ`) and the band arithmetic the graphic EQ and the tone
//! match share with it: up to sixteen bands, each a low shelf, a peak or a high shelf (at most one
//! of each shelf, which the editor keeps), each with its own bypass and solo, and each optionally
//! dynamic: a detector listening through the band's own region (or to one of four sidechain feeds)
//! pulls the band's gain by the compressor's gain computer.
//!
//! Bands are slots, not a list: a host binds automation to a fixed parameter list, so all sixteen
//! slots' parameters exist from the start and "adding a band" switches a slot on. Slots 1-4 are the
//! fixed four-band EQ this grew out of (low shelf, peak, peak, high shelf, all on).
//!
//! Class B: the coefficients are the cookbook's
//! (`zonus-dsp::biquad`, worked out in `f64`), the dynamic bands' follower the textbook one; the rest is the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::biquad::Coefficients;
use zonus_dsp::contract::mul_add as fma;

use crate::compressor::{gain_to_db, transfer_db};
use crate::dynamics::envelope::Envelope;

pub mod editor;
pub mod mini;

pub const MAX_BANDS: usize = 16;
/// The sidechain feeds the dynamic bands pick from.
pub const SIDECHAIN_INPUTS: usize = 4;
pub const MIN_HZ: f32 = 10.0;
pub const MAX_HZ: f32 = 30_000.0;
/// The bands of the fixed four-band EQ this grew out of.
const CLASSIC_BANDS: usize = 4;

pub const SHAPES: [&str; 3] = ["Low Shelf", "Peak", "High Shelf"];
pub const SOURCES: [&str; 5] = ["Int", "SC 1", "SC 2", "SC 3", "SC 4"];

/// A band's parameters, in each band's block of `PER_BAND`.
pub const ON: usize = 0;
pub const BYPASS: usize = 1;
pub const SOLO: usize = 2;
pub const TYPE: usize = 3;
pub const FREQ: usize = 4;
pub const GAIN: usize = 5;
pub const Q: usize = 6;
pub const DYN: usize = 7;
pub const DYN_THR: usize = 8;
pub const DYN_RATIO: usize = 9;
pub const DYN_ATTACK: usize = 10;
pub const DYN_RELEASE: usize = 11;
pub const DYN_SOURCE: usize = 12;
pub const PER_BAND: usize = 13;

/// Band `slot`'s parameter `what`.
pub const fn param(slot: usize, what: usize) -> usize {
    slot * PER_BAND + what
}

/// The metering slots: how far each band's dynamics pull its gain now, dB (0 when static).
pub const DYN_SLOT: usize = 0;

/// Where a slot lands when switched on, spread so additions do not pile up.
pub const DEFAULT_FREQ: [f32; MAX_BANDS] = [
    100.0, 500.0, 3000.0, 8000.0, 60.0, 1500.0, 5000.0, 12_000.0, 40.0, 200.0, 800.0, 2000.0,
    4000.0, 6500.0, 10_000.0, 16_000.0,
];
pub const DEFAULT_Q: [f32; MAX_BANDS] = [
    0.7, 1.0, 1.0, 0.7, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
];

/// The filter shape a band has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    LowShelf = 0,
    Peak = 1,
    HighShelf = 2,
}

pub fn shape_of(v: f64) -> Shape {
    match (v as f32 as i32).clamp(0, 2) {
        0 => Shape::LowShelf,
        2 => Shape::HighShelf,
        _ => Shape::Peak,
    }
}

/// What a slot looks like out of the box.
pub const fn default_shape(slot: usize) -> Shape {
    if slot == 0 {
        Shape::LowShelf
    } else if slot == CLASSIC_BANDS - 1 {
        Shape::HighShelf
    } else {
        Shape::Peak
    }
}

/// One band's shape, as the coefficients are built from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandSettings {
    pub shape: Shape,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

/// The band's coefficients, with the clamping the DSP applies (the frequency into what the rate
/// can represent, Q away from zero): the single source of the shape, for the audio and the
/// pictures alike (C++ `eqBandCoefficientArray`). The cookbook's shelves and peak (R.
/// Bristow-Johnson), designed in `f32` as the C++ designs them: worked out in `f64` the low shelves'
/// last bits differ, and a null test hears it.
pub fn coefficients(s: &BandSettings, sample_rate: f64) -> Coefficients {
    let sr = if sample_rate > 0.0 {
        sample_rate
    } else {
        48_000.0
    };
    let f = s.freq_hz.clamp(MIN_HZ, (sr * 0.49) as f32);
    let q = s.q.max(0.1);
    let a = crate::db::db_to_gain(s.gain_db).max(0.0).sqrt();
    let w = (std::f32::consts::TAU * f.max(2.0)) / sr as f32;
    let (cos, sin) = (w.cos(), w.sin());
    match s.shape {
        Shape::Peak => {
            let alpha = sin / (q * 2.0);
            Coefficients::from_f32(
                [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
            )
        }
        Shape::LowShelf | Shape::HighShelf => {
            let (am, ap) = (a - 1.0, a + 1.0);
            let beta = sin * a.sqrt() / q;
            let amc = am * cos;
            if s.shape == Shape::LowShelf {
                Coefficients::from_f32(
                    [
                        a * (ap - amc + beta),
                        a * 2.0 * fma(-ap, cos, am),
                        a * (ap - amc - beta),
                    ],
                    [ap + amc + beta, -2.0 * fma(ap, cos, am), ap + amc - beta],
                )
            } else {
                Coefficients::from_f32(
                    [
                        a * (ap + amc + beta),
                        a * -2.0 * fma(ap, cos, am),
                        a * (ap + amc - beta),
                    ],
                    [ap - amc + beta, 2.0 * fma(-ap, cos, am), ap - amc - beta],
                )
            }
        }
    }
}

/// The filter that isolates a band's region for its detector: a band pass (0 dB at its peak) for
/// a peak, a low or a high pass for a shelf.
pub fn detector_coefficients(s: &BandSettings, sample_rate: f64) -> Coefficients {
    let sr = if sample_rate > 0.0 {
        sample_rate
    } else {
        48_000.0
    };
    let f = s.freq_hz.clamp(MIN_HZ, (sr * 0.49) as f32);
    let q = s.q.max(0.1);
    match s.shape {
        Shape::LowShelf => pass(Pass::Low, sr, f, q),
        Shape::HighShelf => pass(Pass::High, sr, f, q),
        Shape::Peak => pass(Pass::Band, sr, f, q),
    }
}

/// Which second-order filter [`pass`] designs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    Low,
    High,
    /// 0 dB at its peak.
    Band,
}

/// A second-order low, high or band pass (the cookbook's, designed in `f64`).
pub fn pass(kind: Pass, sr: f64, hz: f32, q: f32) -> Coefficients {
    let (hz, q) = (f64::from(hz), f64::from(q));
    match kind {
        Pass::Low => Coefficients::low_pass(sr, hz, q),
        Pass::High => Coefficients::high_pass(sr, hz, q),
        Pass::Band => Coefficients::band_pass(sr, hz, q),
    }
}

/// A band's magnitude at `hz`, dB (floored at -100).
pub fn magnitude_db(s: &BandSettings, hz: f32, sample_rate: f64) -> f32 {
    let sr = if sample_rate > 0.0 {
        sample_rate
    } else {
        48_000.0
    };
    gain_to_db(
        coefficients(s, sr).magnitude(sr, f64::from(hz)) as f32,
        -100.0,
    )
}

/// The width of a peaking band in octaves for a Q, and back: BW = 2/ln2 asinh(1/2Q).
pub fn q_to_bandwidth_octaves(q: f32) -> f32 {
    let q = q.max(0.01);
    (2.0 / std::f32::consts::LN_2) * (1.0 / (2.0 * q)).asinh()
}

pub fn bandwidth_octaves_to_q(octaves: f32) -> f32 {
    let bw = octaves.max(0.01);
    1.0 / (2.0 * (std::f32::consts::LN_2 * 0.5 * bw).sinh())
}

macro_rules! band {
    ($n:literal, $on:expr, $shape:expr, $freq:expr, $q:expr) => {
        [
            ParamSpec::bool(concat!("b", $n, "on"), concat!("Band ", $n, " On"), $on),
            ParamSpec::bool(
                concat!("b", $n, "byp"),
                concat!("Band ", $n, " Bypass"),
                false,
            ),
            ParamSpec::bool(
                concat!("b", $n, "solo"),
                concat!("Band ", $n, " Solo"),
                false,
            ),
            ParamSpec::choice(
                concat!("b", $n, "type"),
                concat!("Band ", $n, " Type"),
                &SHAPES,
                $shape as i32,
            ),
            ParamSpec::float(
                concat!("b", $n, "freq"),
                concat!("Band ", $n, " Freq"),
                MIN_HZ as f64,
                MAX_HZ as f64,
                $freq,
            )
            // The geometric centre, sqrt(10 * 30000) in f32, as the C++ range takes it.
            .with_skew_centre(547.722_534_179_687_5)
            .with_unit("Hz"),
            ParamSpec::float(
                concat!("b", $n, "gain"),
                concat!("Band ", $n, " Gain"),
                -24.0,
                24.0,
                0.0,
            )
            .with_step(0.1)
            .with_unit("dB"),
            ParamSpec::float(
                concat!("b", $n, "q"),
                concat!("Band ", $n, " Q"),
                0.1,
                10.0,
                $q,
            )
            .with_skew(0.4),
            ParamSpec::bool(
                concat!("b", $n, "dyn"),
                concat!("Band ", $n, " Dynamic"),
                false,
            ),
            ParamSpec::float(
                concat!("b", $n, "dthr"),
                concat!("Band ", $n, " Dyn Threshold"),
                -60.0,
                0.0,
                -24.0,
            )
            .with_step(0.1)
            .with_unit("dB"),
            ParamSpec::float(
                concat!("b", $n, "drat"),
                concat!("Band ", $n, " Dyn Ratio"),
                1.0,
                20.0,
                4.0,
            )
            .with_step(0.01)
            .with_skew(0.4),
            ParamSpec::float(
                concat!("b", $n, "datt"),
                concat!("Band ", $n, " Dyn Attack"),
                0.1,
                200.0,
                5.0,
            )
            .with_step(0.01)
            .with_skew(0.4)
            .with_unit("ms"),
            ParamSpec::float(
                concat!("b", $n, "drel"),
                concat!("Band ", $n, " Dyn Release"),
                5.0,
                1000.0,
                100.0,
            )
            .with_step(0.1)
            .with_skew(0.4)
            .with_unit("ms"),
            ParamSpec::choice(
                concat!("b", $n, "dsc"),
                concat!("Band ", $n, " Dyn Source"),
                &SOURCES,
                0,
            ),
        ]
    };
}

const fn all() -> [ParamSpec; MAX_BANDS * PER_BAND] {
    let bands = [
        band!("1", true, Shape::LowShelf, 100.0, 0.7),
        band!("2", true, Shape::Peak, 500.0, 1.0),
        band!("3", true, Shape::Peak, 3000.0, 1.0),
        band!("4", true, Shape::HighShelf, 8000.0, 0.7),
        band!("5", false, Shape::Peak, 60.0, 1.0),
        band!("6", false, Shape::Peak, 1500.0, 1.0),
        band!("7", false, Shape::Peak, 5000.0, 1.0),
        band!("8", false, Shape::Peak, 12_000.0, 1.0),
        band!("9", false, Shape::Peak, 40.0, 1.0),
        band!("10", false, Shape::Peak, 200.0, 1.0),
        band!("11", false, Shape::Peak, 800.0, 1.0),
        band!("12", false, Shape::Peak, 2000.0, 1.0),
        band!("13", false, Shape::Peak, 4000.0, 1.0),
        band!("14", false, Shape::Peak, 6500.0, 1.0),
        band!("15", false, Shape::Peak, 10_000.0, 1.0),
        band!("16", false, Shape::Peak, 16_000.0, 1.0),
    ];
    let mut out = [bands[0][0]; MAX_BANDS * PER_BAND];
    let mut b = 0;
    while b < MAX_BANDS {
        let mut k = 0;
        while k < PER_BAND {
            out[b * PER_BAND + k] = bands[b][k];
            k += 1;
        }
        b += 1;
    }
    out
}

static PARAMS: [ParamSpec; MAX_BANDS * PER_BAND] = all();

pub static DEF: DeviceDef = DeviceDef {
    id: "eq",
    name: "Parametric EQ",
    category: "EQ",
    features: &["audio-effect", "equalizer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/eq.json")),
    create: || Box::new(Eq::default()),
    editor: Some(&editor::EDITOR),
    sidechains: &["Sidechain 1", "Sidechain 2", "Sidechain 3", "Sidechain 4"],
    sidechain_in_use: Some(sidechain_in_use),
    meter_slots: MAX_BANDS,
    mini_view: Some(mini::make),
    ..DeviceDef::DEFAULTS
};

/// Feed `input` is in use while a dynamic band in circuit listens to it.
fn sidechain_in_use(p: &[f64], input: usize) -> bool {
    (0..MAX_BANDS)
        .any(|b| source_of(p, b) == Some(input) && p[param(b, DYN)] as f32 > 0.5 && is_active(p, b))
}

pub fn is_on(p: &[f64], b: usize) -> bool {
    p[param(b, ON)] as f32 > 0.5
}

/// Whether any switched-on band is soloed.
pub fn any_soloed(p: &[f64]) -> bool {
    (0..MAX_BANDS).any(|b| is_on(p, b) && p[param(b, SOLO)] as f32 > 0.5)
}

/// Whether band `b`'s filter is applied now: it exists, it is not bypassed, and nothing is soloed
/// or it is (C++ `isBandActive`), the one rule the audio and the curve both follow.
pub fn is_active(p: &[f64], b: usize) -> bool {
    if !is_on(p, b) || p[param(b, BYPASS)] as f32 > 0.5 {
        return false;
    }
    !any_soloed(p) || p[param(b, SOLO)] as f32 > 0.5
}

/// The sidechain feed band `b`'s detector listens to; `None` for its own input.
pub fn source_of(p: &[f64], b: usize) -> Option<usize> {
    let v = (p[param(b, DYN_SOURCE)] as f32 as i32).clamp(0, SIDECHAIN_INPUTS as i32);
    (v > 0).then(|| (v - 1) as usize)
}

/// Band `b`'s shape as set.
pub fn band(p: &[f64], b: usize) -> BandSettings {
    BandSettings {
        shape: shape_of(p[param(b, TYPE)]),
        freq_hz: p[param(b, FREQ)] as f32,
        gain_db: p[param(b, GAIN)] as f32,
        q: p[param(b, Q)] as f32,
    }
}

/// The whole EQ's magnitude at `hz`, dB: the bands in circuit when `active_only`, else every band
/// switched on; `pull` adds each band's dynamic gain (the editor's live curve).
pub fn response_db(
    p: &[f64],
    hz: f32,
    sample_rate: f64,
    active_only: bool,
    pull: Option<&[f32; MAX_BANDS]>,
) -> f32 {
    (0..MAX_BANDS)
        .filter(|b| is_on(p, *b) && (!active_only || is_active(p, *b)))
        .map(|b| {
            let mut s = band(p, b);
            if let Some(d) = pull
                && p[param(b, DYN)] as f32 > 0.5
            {
                s.gain_db += d[b];
            }
            magnitude_db(&s, hz, sample_rate)
        })
        .sum()
}

/// How far a dynamic band pulls its gain for an envelope level, dB (-24..0): the compressor's
/// gain computer.
pub fn dynamic_pull_db(env: f32, threshold_db: f32, ratio: f32) -> f32 {
    let env_db = gain_to_db(env, -100.0);
    (transfer_db(env_db, threshold_db, ratio, 0.0, 0.0) - env_db).clamp(-24.0, 0.0)
}

/// A biquad in transposed direct form II, its multiply-adds fused where clang fuses the C++
/// filter's (`zonus-dsp`'s `Biquad` rounds each product alone): at a low corner the poles sit near
/// the unit circle, and a last-bit difference in the recursion comes out 20 dB larger.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tdf2 {
    pub c: Coefficients,
    s1: f32,
    s2: f32,
}

impl Tdf2 {
    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let [b0, b1, b2, a1, a2] = self.c.as_array();
        let y = fma(b0, x, self.s1);
        self.s1 = fma(b1, x, -(a1 * y)) + self.s2;
        self.s2 = fma(b2, x, -(a2 * y));
        y
    }
}

/// The chunk a dynamic band's coefficients follow the detector by: sub-millisecond at 48 kHz.
const CHUNK: usize = 32;

#[derive(Default)]
pub struct Eq {
    sr: f64,
    filters: [[Tdf2; 2]; MAX_BANDS],
    detect: [[Tdf2; 2]; MAX_BANDS],
    envelope: [Envelope; MAX_BANDS],
    was_enabled: [bool; MAX_BANDS],
    was_dynamic: [bool; MAX_BANDS],
    pull: [f32; MAX_BANDS],
    /// The piece as it arrived, for the detectors to read.
    scratch: [Vec<f32>; 2],
}

impl Eq {
    /// Shared start-of-block housekeeping: whether band `b` runs at all, and its filter's state
    /// cleared when it comes back (a click otherwise), its detector's when its dynamics do.
    fn prepare_band(&mut self, p: &[f64], b: usize) -> bool {
        if !is_active(p, b) {
            self.was_enabled[b] = false;
            return false;
        }
        if !self.was_enabled[b] {
            self.filters[b].iter_mut().for_each(Tdf2::reset);
            self.was_enabled[b] = true;
        }
        let dynamic = p[param(b, DYN)] as f32 > 0.5;
        if dynamic && !self.was_dynamic[b] {
            self.detect[b].iter_mut().for_each(Tdf2::reset);
            self.envelope[b].reset();
        }
        self.was_dynamic[b] = dynamic;
        true
    }
}

impl Processor for Eq {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        self.sr = sample_rate;
        self.filters = [[Tdf2::default(); 2]; MAX_BANDS];
        self.detect = [[Tdf2::default(); 2]; MAX_BANDS];
        for (b, e) in self.envelope.iter_mut().enumerate() {
            // One follower a band, linked across the channels.
            e.prepare(sample_rate, 1);
            self.was_enabled[b] = b < CLASSIC_BANDS;
            self.was_dynamic[b] = false;
        }
        self.pull = [0.0; MAX_BANDS];
        self.scratch = [
            vec![0.0; max_frames as usize],
            vec![0.0; max_frames as usize],
        ];
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let sr = self.sr;
        if sr <= 0.0 {
            return;
        }
        let chans = block.channels().min(2);
        let n = block.frames();
        let any_dynamic = (0..MAX_BANDS).any(|b| is_active(p, b) && p[param(b, DYN)] as f32 > 0.5);
        if !any_dynamic {
            // Coefficients once a block, one pass a band.
            for b in 0..MAX_BANDS {
                if !self.prepare_band(p, b) {
                    continue;
                }
                let c = coefficients(&band(p, b), sr);
                for ch in 0..chans {
                    let f = &mut self.filters[b][ch];
                    f.c = c;
                    for s in block.channel_mut(ch) {
                        *s = f.process(*s);
                    }
                }
                self.pull[b] = 0.0;
            }
            for b in 0..MAX_BANDS {
                block.set_meter(DYN_SLOT + b, self.pull[b]);
            }
            return;
        }
        // The detectors read the signal as it arrives, not each other's output.
        let n = n.min(self.scratch[0].len());
        for ch in 0..chans {
            self.scratch[ch][..n].copy_from_slice(&block.channel_mut(ch)[..n]);
        }
        let mut built = [false; MAX_BANDS];
        for b in 0..MAX_BANDS {
            if !self.prepare_band(p, b) || p[param(b, DYN)] as f32 <= 0.5 {
                continue;
            }
            let c = detector_coefficients(&band(p, b), sr);
            for f in &mut self.detect[b] {
                f.c = c;
            }
            built[b] = true;
        }
        let mut start = 0;
        while start < n {
            let len = CHUNK.min(n - start);
            for b in 0..MAX_BANDS {
                if !is_active(p, b) {
                    continue;
                }
                let mut s = band(p, b);
                if p[param(b, DYN)] as f32 > 0.5 && built[b] {
                    let e = &mut self.envelope[b];
                    e.set_attack_ms(p[param(b, DYN_ATTACK)] as f32);
                    e.set_release_ms(p[param(b, DYN_RELEASE)] as f32);
                    let source = source_of(p, b);
                    let mut env = 0.0f32;
                    for i in start..start + len {
                        let mut peak = 0.0f32;
                        for ch in 0..chans {
                            let x = match source {
                                Some(feed) => block
                                    .sidechain(
                                        feed,
                                        ch.min(zonus_device_sdk::SIDECHAIN_CHANNELS - 1),
                                    )
                                    .map_or(0.0, |sc| sc[i]),
                                None => self.scratch[ch][i],
                            };
                            peak = peak.max(self.detect[b][ch].process(x).abs());
                        }
                        env = self.envelope[b].process(0, peak);
                    }
                    let delta = dynamic_pull_db(
                        env,
                        p[param(b, DYN_THR)] as f32,
                        p[param(b, DYN_RATIO)] as f32,
                    );
                    self.pull[b] = delta;
                    s.gain_db += delta;
                } else {
                    self.pull[b] = 0.0;
                }
                let c = coefficients(&s, sr);
                for ch in 0..chans {
                    let f = &mut self.filters[b][ch];
                    f.c = c;
                    for v in &mut block.channel_mut(ch)[start..start + len] {
                        *v = f.process(*v);
                    }
                }
            }
            start += len;
        }
        for b in 0..MAX_BANDS {
            block.set_meter(DYN_SLOT + b, self.pull[b]);
        }
    }
}

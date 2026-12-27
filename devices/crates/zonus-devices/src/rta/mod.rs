//! The realtime analyser (C++ `RtaDevice`): a banded spectrum to put anywhere in a chain, and nothing
//! else. It does not touch the audio. It reduces what passes to the chosen source (the sum, the left
//! or the right channel) and keeps the newest of it for the editor, which takes the FFT and sums each
//! band: 32, 64 or 128 of them, log-spaced from 20 Hz to 20 kHz, tilted for display.
//!
//! The C++ keeps the reduced audio in a `SpectrumTap`; here it is a ring of metering slots
//! ([`TAP_SLOTS`] samples and a write position), the SDK's way of handing an editor what the device
//! computed (`DeviceDef::meter_slots`). One difference: the C++ fills its tap only while an editor
//! watches; a Rust device cannot tell, so it writes the ring always (a store per sample).
//!
//! Class A in what it plays: nothing. What the editor draws
//! is `zonus-device-ui::spectrum`.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::window::Window;

pub mod editor;

pub const BANDS: usize = 0;
pub const SRC: usize = 1;
pub const WINDOW: usize = 2;
pub const DECAY: usize = 3;
pub const TILT: usize = 4;
pub const HOLD: usize = 5;
pub const RANGE: usize = 6;

pub const BAND_LABELS: [&str; 3] = ["32 bands", "64 bands", "128 bands"];
pub const BAND_COUNTS: [usize; 3] = [32, 64, 128];
pub const SOURCE_LABELS: [&str; 3] = ["Sum", "Left", "Right"];
pub const WINDOW_LABELS: [&str; 4] = ["Hann", "Hamming", "Blackman-Harris", "Rectangular"];
pub const MAX_BANDS: usize = 128;
pub const LO_HZ: f32 = 20.0;
pub const HI_HZ: f32 = 20_000.0;

/// The tap: slot 0 the write position, the next [`TAP_SLOTS`] the newest reduced samples, a ring.
pub const TAP_POS_SLOT: usize = 0;
pub const TAP_SLOTS: usize = zonus_device_ui::spectrum::FFT_SIZE;

static PARAMS: [ParamSpec; 7] = [
    ParamSpec::choice("bands", "Bands", &BAND_LABELS, 1),
    ParamSpec::choice("src", "Input", &SOURCE_LABELS, 0),
    ParamSpec::choice("window", "Window", &WINDOW_LABELS, 0),
    ParamSpec::float("decay", "Decay", 3.0, 200.0, 35.0)
        .with_step(0.1)
        .with_skew(0.5)
        .with_unit("dB/s"),
    ParamSpec::float("tilt", "Tilt", 0.0, 6.0, 4.5)
        .with_step(0.1)
        .with_unit("dB/oct"),
    ParamSpec::bool("hold", "Peak Hold", false),
    ParamSpec::float("range", "Range", -120.0, -30.0, -90.0)
        .with_step(1.0)
        .with_unit("dB"),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "rta",
    name: "Realtime Analyser",
    category: "Metering",
    features: &["analyzer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/rta.json")),
    create: || Box::new(Rta::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 1 + TAP_SLOTS,
    ..DeviceDef::DEFAULTS
};

/// Which channel is analysed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Sum,
    Left,
    Right,
}

impl Source {
    pub fn of(p: &[f64]) -> Source {
        match (p[SRC] as f32 as i32).clamp(0, 2) {
            1 => Source::Left,
            2 => Source::Right,
            _ => Source::Sum,
        }
    }

    /// One frame reduced to this source (the right channel is the left on a mono bus).
    pub fn reduce(self, left: f32, right: f32) -> f32 {
        match self {
            Source::Left => left,
            Source::Right => right,
            Source::Sum => 0.5 * (left + right),
        }
    }
}

pub fn num_bands(p: &[f64]) -> usize {
    BAND_COUNTS[(p[BANDS] as f32 as i32).clamp(0, 2) as usize]
}

/// The window the FFT is taken through.
pub fn window_of(p: &[f64]) -> Window {
    match (p[WINDOW] as f32 as i32).clamp(0, 3) {
        1 => Window::Hamming,
        2 => Window::BlackmanHarris,
        3 => Window::Rectangular,
        _ => Window::Hann,
    }
}

pub fn decay_db_per_second(p: &[f64]) -> f32 {
    (p[DECAY] as f32).max(0.1)
}

pub fn tilt_db_per_octave(p: &[f64]) -> f32 {
    (p[TILT] as f32).clamp(0.0, 6.0)
}

pub fn peak_hold(p: &[f64]) -> bool {
    p[HOLD] as f32 > 0.5
}

pub fn floor_db(p: &[f64]) -> f32 {
    (p[RANGE] as f32).clamp(-120.0, -30.0)
}

/// Where band `index` of `n` starts and ends: log-spaced, every band the same musical width.
pub fn band_edges(n: usize, index: usize) -> (f32, f32) {
    let n = n.max(1);
    let i = index.min(n - 1);
    let ratio = (HI_HZ / LO_HZ).powf(1.0 / n as f32);
    let lo = LO_HZ * ratio.powi(i as i32);
    (lo, lo * ratio)
}

/// The writing end of the tap: each sample into the next slot of the ring, then the position.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tap {
    at: usize,
}

impl Tap {
    pub fn reset(&mut self) {
        self.at = 0;
    }

    /// One sample into the next slot of the ring, through `set` (a metering slot and its value).
    pub fn push_one(&mut self, x: f32, set: impl FnOnce(usize, f32)) {
        set(1 + self.at, x);
        self.at = (self.at + 1) % TAP_SLOTS;
    }

    /// The write position, after a block's samples.
    pub fn publish(&self, set: impl FnOnce(usize, f32)) {
        set(TAP_POS_SLOT, self.at as f32);
    }
}

#[derive(Default)]
pub struct Rta {
    tap: Tap,
}

impl Processor for Rta {
    fn activate(&mut self, _sample_rate: f64, _max_frames: u32) {
        self.tap.reset();
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        // Nothing is written to the audio: an analyser that is part of what it measures is worse
        // than none.
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let source = Source::of(p);
        let right = chans - 1;
        for i in 0..n {
            let l = block.channel_mut(0)[i];
            let r = block.channel_mut(right)[i];
            self.tap
                .push_one(source.reduce(l, r), |slot, v| block.set_meter(slot, v));
        }
        self.tap.publish(|slot, v| block.set_meter(slot, v));
    }
}

/// The tap's newest samples, oldest first, from the metering slots `meter` reads.
pub fn read_tap(meter: impl Fn(usize) -> f32, out: &mut [f32]) {
    let at = (meter(TAP_POS_SLOT).max(0.0) as usize) % TAP_SLOTS;
    let count = out.len().min(TAP_SLOTS);
    let skip = out.len() - count;
    out[..skip].fill(0.0);
    for (k, o) in out[skip..].iter_mut().enumerate() {
        *o = meter(1 + (at + TAP_SLOTS - count + k) % TAP_SLOTS);
    }
}

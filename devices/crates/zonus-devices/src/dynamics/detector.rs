//! What a level-driven device listens to (C++ `SidechainDetector`): its own input or the sidechain
//! feed, optionally high-passed so bass stops triggering it, and whether the output is replaced by
//! what the detector hears (LISTEN). Its three parameters are the same on every device that has one.
//!
//! The high pass is the cookbook's second-order Butterworth (`zonus-dsp::biquad`;
//! class B). At its minimum the filter is bypassed outright, as in C++.

use zonus_device_sdk::{Block, ParamSpec};
use zonus_dsp::biquad::{BUTTERWORTH_Q, Biquad, Coefficients};

pub const MIN_HZ: f32 = 20.0;
pub const MAX_HZ: f32 = 2000.0;
/// At or below this the filter is off.
pub const OFF_HZ: f32 = 20.5;

/// `scfreq`, `sclisten`, `scext`, appended where a C++ device calls `addParameters`.
pub const fn params() -> [ParamSpec; 3] {
    [
        // The C++ centres the travel on the geometric mean, 200 Hz.
        ParamSpec::float(
            "scfreq",
            "Sidechain HP",
            MIN_HZ as f64,
            MAX_HZ as f64,
            MIN_HZ as f64,
        )
        .with_skew_centre(200.0)
        .with_unit("Hz"),
        ParamSpec::bool("sclisten", "Sidechain Listen", false),
        ParamSpec::bool("scext", "External Sidechain", false),
    ]
}

/// "off" at the minimum, else the frequency.
pub fn hz_label(v: f64) -> String {
    if v <= f64::from(OFF_HZ) {
        "off".into()
    } else if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Detector {
    sr: f64,
    high_pass: Vec<Biquad>,
    last_hz: f32,
    pub external: bool,
    pub listening: bool,
    filtering: bool,
}

impl Detector {
    pub fn prepare(&mut self, sample_rate: f64, channels: usize) {
        self.sr = sample_rate;
        self.high_pass = vec![Biquad::default(); channels.max(1)];
        self.last_hz = -1.0;
    }

    /// Latches the switches and the filter for a block: `freq`, `listen` and `external` are the
    /// three parameters' values.
    pub fn begin_block(&mut self, freq: f32, listen: f32, external: f32) {
        self.external = external > 0.5;
        self.listening = listen > 0.5;
        self.filtering = freq > OFF_HZ && self.sr > 0.0;
        if self.filtering && freq != self.last_hz {
            let hz = f64::from(freq.clamp(MIN_HZ, (self.sr * 0.45) as f32));
            let c = Coefficients::high_pass(self.sr, hz, BUTTERWORTH_Q);
            for f in &mut self.high_pass {
                f.c = c;
            }
            self.last_hz = freq;
        }
    }

    /// What the detector hears for a sample of `channel`: the main sample, or the sidechain's
    /// (silence when nothing is wired), high-passed when the filter is on.
    pub fn feed(&mut self, channel: usize, main: f32, side: Option<f32>) -> f32 {
        let src = if self.external {
            side.unwrap_or(0.0)
        } else {
            main
        };
        match self.high_pass.get_mut(channel) {
            Some(f) if self.filtering => f.process(src),
            _ => src,
        }
    }

    /// Sample `i` of sidechain input 0's channel for main channel `channel` (its last channel past
    /// that, as in C++); `None` without a sidechain input.
    pub fn side(block: &Block, channel: usize, i: usize) -> Option<f32> {
        block
            .sidechain(0, channel.min(zonus_device_sdk::SIDECHAIN_CHANNELS - 1))
            .map(|s| s[i])
    }
}

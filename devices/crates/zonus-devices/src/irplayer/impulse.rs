//! The impulse response as the device's state keeps it, and what START and LENGTH cut out of it.
//!
//! The samples are in the state itself, so a project, an FX-chain preset and the clipboard all carry
//! them: `extra.impulse` with `name`, `sampleRate` and `channels`, one base64 text of little-endian
//! `f32` samples per channel.
//!
//! The cut ([`Cut`]) is the C++ `rebuildConvolution`: START and LENGTH in samples at the device's
//! rate, a linear fade over the last `min (take / 4, 5 ms)` (when that is more than one sample), and
//! one gain for every channel, `0.125 / sqrt (E)` with `E` the energy of the faded cut in its
//! loudest channel.

use zonus_device_sdk::State;
use zonus_device_sdk::json::{Value, json};
use zonus_dsp::contract::mul_add as fma;

use super::base64;

/// The impulse's name in the state's `extra`.
pub const KEY: &str = "impulse";

/// The longest response a file loads as, seconds (C++ `IrDevice::maxSeconds`).
pub const MAX_SECONDS: f64 = 4.0;

/// The rates a stored `sampleRate` is believed between, Hz; outside them it is taken as missing.
pub const MIN_RATE: f64 = 1000.0;
pub const MAX_RATE: f64 = 1_000_000.0;

/// The channels the device plays: a third or later is kept in the state, never heard.
pub const MAX_CHANNELS: usize = 2;

/// An impulse response: its channels (at most [`MAX_CHANNELS`] read), the rate it was stored at
/// and the name of the file it came from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Impulse {
    pub channels: Vec<Vec<f32>>,
    pub rate: f64,
    pub name: String,
}

impl Impulse {
    /// Reads the form the state keeps; `None` when it is not one: no channels, no samples, channels
    /// of different lengths, a text that is not base64 of `f32`s, or a sample that is not finite
    /// (the device then has nothing loaded). A missing `sampleRate`, or one outside [`MIN_RATE`] to
    /// [`MAX_RATE`], reads as `0`: no rate stored, which the device takes as its own.
    pub fn from_value(value: &Value) -> Option<Impulse> {
        let channels = value.get("channels")?.as_array()?;
        let channels: Vec<Vec<f32>> = channels
            .iter()
            .take(MAX_CHANNELS)
            .map(|text| samples(text.as_str()?))
            .collect::<Option<_>>()?;
        let frames = channels.first()?.len();
        if frames == 0 || channels.iter().any(|c| c.len() != frames) {
            return None;
        }
        let rate = value
            .get("sampleRate")
            .and_then(Value::as_f64)
            .filter(|r| (MIN_RATE..=MAX_RATE).contains(r))
            .unwrap_or(0.0);
        let name = value.get("name").and_then(Value::as_str).unwrap_or("");
        Some(Impulse {
            channels,
            rate,
            name: name.to_owned(),
        })
    }

    /// The impulse a state carries, when it carries one.
    pub fn from_state(state: &State) -> Option<Impulse> {
        Self::from_value(state.extra.get(KEY)?)
    }

    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    /// The form the state keeps.
    pub fn to_value(&self) -> Value {
        let channels: Vec<String> = self
            .channels
            .iter()
            .map(|c| {
                let bytes: Vec<u8> = c.iter().flat_map(|x| x.to_le_bytes()).collect();
                base64::encode(&bytes)
            })
            .collect();
        json!({ "name": self.name, "sampleRate": self.rate, "channels": channels })
    }
}

fn samples(text: &str) -> Option<Vec<f32>> {
    let bytes = base64::decode(text)?;
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    bytes
        .chunks_exact(4)
        .map(|b| Some(f32::from_le_bytes(b.try_into().ok()?)).filter(|x| x.is_finite()))
        .collect()
}

/// What START and LENGTH take of a response `frames` long at `sr` (C++ `rebuildConvolution`): the
/// first sample, how many, and the fade over the last of them (0 for none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub from: usize,
    pub take: usize,
    pub fade: usize,
}

impl Window {
    pub fn new(frames: usize, sr: f64, start_ms: f32, length_ms: f32) -> Option<Window> {
        if frames == 0 {
            return None;
        }
        let from = ((f64::from(start_ms) * 0.001 * sr) as i64).clamp(0, frames as i64 - 1) as usize;
        let length = ((f64::from(length_ms) * 0.001 * sr) as i64).max(0) as usize;
        let take = (frames - from).min(length).max(1);
        let fade = (take / 4).min((0.005 * sr) as usize);
        Some(Window {
            from,
            take,
            fade: if fade > 1 { fade } else { 0 },
        })
    }

    /// The fade's gain at sample `i` of the cut: 1, then down to (but not reaching) 0 over the
    /// last `fade` samples, as `applyGainRamp (take - fade, fade, 1, 0)`.
    pub fn gain(&self, i: usize) -> f32 {
        let begin = self.take - self.fade;
        if self.fade == 0 || i < begin {
            1.0
        } else {
            1.0 - (i - begin) as f32 / self.fade as f32
        }
    }
}

/// A window and the gain that normalises it: what the convolver plays of a stored response.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub window: Window,
    pub scale: f32,
}

impl Cut {
    /// The window's gain over `channels`: `0.125 / sqrt (E)`, `E` the faded window's energy in its
    /// loudest channel (1 for a silent one). `E` is summed in `f32`, in order, as the C++ sums it:
    /// over a long decaying response the late squares fall under the sum's last bit and are lost,
    /// which makes the C++'s gain 4e-4 larger than the exact one at four seconds (measured
    /// black-box, 2026-11-27: this sum predicts it to 1e-7 at 20 000, 50 000, 100 000 and 192 000
    /// samples).
    pub fn new(channels: &[Vec<f32>], window: Window) -> Cut {
        let e = channels
            .iter()
            .map(|c| energy(c, &window, 0..window.take, 0.0))
            .fold(0.0f32, f32::max);
        Cut::from_energy(window, e)
    }

    /// The cut of `window` whose loudest channel's faded energy is `energy`.
    pub fn from_energy(window: Window, energy: f32) -> Cut {
        let scale = if energy > 0.0 {
            0.125 / energy.sqrt()
        } else {
            1.0
        };
        Cut { window, scale }
    }

    /// Sample `i` of the cut of `channel`: faded and normalised; 0 past it.
    pub fn tap(&self, channel: &[f32], i: usize) -> f32 {
        let w = &self.window;
        if i >= w.take {
            0.0
        } else {
            channel[w.from + i] * w.gain(i) * self.scale
        }
    }
}

/// The faded window's energy of `channel` over the window's samples `range`, carried on from `acc`:
/// summed in order, so a window summed a piece at a time gives what it gives at once.
pub fn energy(channel: &[f32], window: &Window, range: std::ops::Range<usize>, acc: f32) -> f32 {
    range.fold(acc, |e, i| {
        let v = channel[window.from + i] * window.gain(i);
        fma(v, v, e)
    })
}

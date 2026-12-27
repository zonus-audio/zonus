//! The impulse response player (C++ `IrDevice`): load a file, hear the space it was measured in.
//! The samples travel inside the device's state ([`impulse`]), so a project
//! carries them and a session opens on another machine. With nothing loaded the audio passes
//! through untouched. Zero latency: the first sample out is the first sample in ([`convolver`]).
//!
//! What runs: the stored response at the device's rate, cut by START and LENGTH, its tail faded
//! and the whole normalised ([`impulse::Cut`]), convolved; then LOW CUT and HIGH CUT (a high and a
//! low pass, Q 0.7, always in the path), the MIX against the dry input and OUTPUT. The
//! convolution is our own partitioned convolver, so the device is class B by the rule, held to -90 dBFS or the
//! C++'s own one-ulp spread plus 3 dB, never looser than -70 (`tests/irplayer.rs`).
//!
//! Off the audio thread ([`DeviceDef::prepare`], [`prepare`]): the node decoded, the response moved
//! to the device's rate when it was stored at another, the convolver allocated and written. On it:
//! [`Processor::receive`] takes the new one and hands the old one back to be freed elsewhere. A
//! START or LENGTH move rewrites the response on the audio thread, a bounded amount per block,
//! allocating nothing (the C++ rebuilds it on the message thread, through an async update its
//! parameter listeners trigger).
//!
//! Where it differs from the C++, by the person's decisions of 2026-11-27:
//! a response stored at another rate is resampled (the C++ plays it unconverted); the response
//! plays from the first block after `activate` (the C++ passes a filtered copy of its input until
//! its convolver is built on a background thread, then crossfades); a state load always replaces
//! the response (the C++ rebuilds only when the load changes START or LENGTH, so a load that changes
//! only the node keeps the old response until the next trim or `prepareToPlay`); and a new response
//! or cut is switched to without a crossfade (the C++ crossfades).

use std::any::Any;

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor, State};

use crate::db::db_to_gain;
use crate::eq::{Pass, Tdf2, pass};
use crate::shifters::dry_coeff;

pub mod audio_file;
mod base64;
pub mod convolver;
pub mod editor;
pub mod impulse;
pub mod resample;

use convolver::Engine;
use impulse::{Impulse, MAX_SECONDS, Window};

pub const START: usize = 0;
pub const LENGTH: usize = 1;
pub const LOWCUT: usize = 2;
pub const HIGHCUT: usize = 3;
pub const MIX: usize = 4;
pub const OUTPUT: usize = 5;
pub const DRY_MUTE: usize = 6;

pub static PARAMS: [ParamSpec; 7] = [
    ParamSpec::float("start", "Start", 0.0, 500.0, 0.0)
        .with_step(0.1)
        .with_skew(0.4),
    ParamSpec::float("length", "Length", 5.0, 4000.0, 4000.0)
        .with_step(1.0)
        .with_skew(0.35),
    ParamSpec::float("lowcut", "Low Cut", 20.0, 800.0, 20.0)
        .with_step(1.0)
        .with_skew(0.4),
    ParamSpec::float("highcut", "High Cut", 1000.0, 20000.0, 20000.0)
        .with_step(10.0)
        .with_skew(0.4),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 24.0, 0.0).with_step(0.1),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "irplayer",
    name: "IR Player",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/irplayer.json")),
    create: || Box::new(IrPlayer::default()),
    editor: Some(&editor::EDITOR),
    prepare: Some(prepare),
    ..DeviceDef::DEFAULTS
};

/// A response ready to play: the stored samples at the device's rate (what START and LENGTH cut
/// from) and the convolver over the cut the state's trims give.
pub struct Loaded {
    pub response: Vec<Vec<f32>>,
    pub sr: f64,
    pub engine: Engine,
}

impl Loaded {
    /// The response of `impulse` at `sr` (resampled when stored at another rate), cut by the trims
    /// `start_ms` and `length_ms`; `None` for one with no samples.
    pub fn new(impulse: &Impulse, sr: f64, start_ms: f32, length_ms: f32) -> Option<Loaded> {
        let stored = impulse.rate;
        let response = if stored > 0.0 && (stored - sr).abs() > 1e-9 * sr {
            // START reaches 0.5 s and LENGTH 4 s: nothing past them is ever played.
            let limit = ((MAX_SECONDS + 0.5) * sr).ceil() as usize + 2;
            resample::resample_channels(&impulse.channels, stored, sr, limit)
        } else {
            impulse.channels.clone()
        };
        let frames = response.first().map_or(0, Vec::len);
        let window = Window::new(frames, sr, start_ms, length_ms)?;
        // LENGTH reaches at most four seconds: the convolver needs no room beyond them.
        let capacity = frames.min((MAX_SECONDS * sr).ceil() as usize + 1);
        let engine = Engine::new(&response, capacity, 2, clamp(window, capacity));
        Some(Loaded {
            response,
            sr,
            engine,
        })
    }

    /// The window the trims ask for now, asked of the convolver (which writes it after what it is
    /// writing), and `frames` samples' worth of the rewrite.
    fn follow(&mut self, start_ms: f32, length_ms: f32, frames: usize) {
        let all = self.response[0].len();
        if let Some(w) = Window::new(all, self.sr, start_ms, length_ms) {
            self.engine.request(clamp(w, self.engine.capacity()));
        }
        self.engine.advance(&self.response, frames);
    }
}

fn clamp(w: Window, capacity: usize) -> Window {
    let take = w.take.min(capacity);
    Window {
        take,
        fade: w.fade.min(take / 4),
        ..w
    }
}

/// What [`prepare`] hands the processor: a response, or none (the device a wire).
pub struct Prepared(pub Option<Loaded>);

/// The state's impulse made ready at `sr`, off the audio thread: always an object, so a state
/// without one empties the device rather than leaving the last.
pub fn prepare(state: &State, sr: f64, _: u32) -> Option<Box<dyn Any + Send>> {
    let value = |i: usize| state.value(PARAMS[i].key).unwrap_or(PARAMS[i].default) as f32;
    let loaded = Impulse::from_state(state)
        .and_then(|imp| Loaded::new(&imp, sr, value(START), value(LENGTH)));
    Some(Box::new(Prepared(loaded)))
}

/// A file read and moved to `sr` as the C++ `loadFile` and `loadImpulse` do: at most four
/// seconds of it, its first two channels, resampled to `sr`, named after the file.
pub fn load_file(path: &std::path::Path, sr: f64) -> Result<Impulse, String> {
    let shown = path
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let decoded = audio_file::read(path, MAX_SECONDS)
        .map_err(|e| format!("Zonus cannot read {shown}: {e}"))?;
    if decoded.channels.first().is_none_or(Vec::is_empty) {
        return Err(format!("{shown} has no audio in it"));
    }
    let limit = (MAX_SECONDS * sr) as usize;
    let channels = resample::resample_channels(&decoded.channels, decoded.rate, sr, limit);
    Ok(Impulse {
        channels,
        rate: sr,
        name: path
            .file_stem()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
    })
}

pub struct IrPlayer {
    sr: f64,
    channels: usize,
    loaded: Option<Box<Prepared>>,
    low_cut: [Tdf2; 2],
    high_cut: [Tdf2; 2],
}

impl Default for IrPlayer {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            channels: 2,
            loaded: None,
            low_cut: Default::default(),
            high_cut: Default::default(),
        }
    }
}

impl IrPlayer {
    /// The response this instance plays, when it has one: for the tests.
    pub fn loaded(&self) -> Option<&Loaded> {
        self.loaded.as_ref()?.0.as_ref()
    }
}

impl Processor for IrPlayer {
    fn configure(&mut self, main_channels: usize) {
        self.channels = main_channels.clamp(1, 2);
    }

    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        for f in self.low_cut.iter_mut().chain(&mut self.high_cut) {
            f.reset();
        }
        // Made at the last activation's rate: dropped here, on the main thread; this activation's
        // prepare hands over the new one right after.
        self.loaded = None;
    }

    fn receive(&mut self, prepared: Box<dyn Any + Send>) -> Option<Box<dyn Any + Send>> {
        match prepared.downcast::<Prepared>() {
            Ok(new) => self
                .loaded
                .replace(new)
                .map(|old| old as Box<dyn Any + Send>),
            Err(other) => Some(other),
        }
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let Some(loaded) = self.loaded.as_mut().and_then(|l| l.0.as_mut()) else {
            // Nothing loaded: a wire, not a silence (C++ `hasIr`).
            return;
        };
        loaded.follow(p[START] as f32, p[LENGTH] as f32, block.frames());
        let sr = self.sr;
        let lo = f64::from(p[LOWCUT] as f32).clamp(10.0, sr * 0.45) as f32;
        let hi = f64::from(p[HIGHCUT] as f32).clamp(100.0, sr * 0.45) as f32;
        let (lc, hc) = (pass(Pass::High, sr, lo, 0.7), pass(Pass::Low, sr, hi, 0.7));
        let wet = p[MIX] as f32;
        let dry = dry_coeff(wet, p[DRY_MUTE]);
        let out_gain = db_to_gain(p[OUTPUT] as f32);
        let channels = block.channels().min(self.channels);
        let (low_cut, high_cut) = (&mut self.low_cut, &mut self.high_cut);
        let mut ch = 0;
        block.each_channel(|io| {
            if ch < channels {
                // The dry is the input before the convolver writes over it: kept a chunk at a time.
                for piece in io.chunks_mut(256) {
                    let mut dry_in = [0.0f32; 256];
                    dry_in[..piece.len()].copy_from_slice(piece);
                    loaded.engine.process(ch, ch, piece);
                    let (l, h) = (&mut low_cut[ch], &mut high_cut[ch]);
                    l.c = lc;
                    h.c = hc;
                    for (y, s) in piece.iter_mut().zip(&dry_in) {
                        let v = h.process(l.process(*y));
                        *y = (v * wet + s * dry) * out_gain;
                    }
                }
            }
            ch += 1;
        });
    }
}

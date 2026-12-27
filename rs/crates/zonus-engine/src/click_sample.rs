//! An accent's click as a recording instead of a tone (the C++ `engine/ClickSample`): mono (a
//! stereo file is averaged), kept at the file's rate and played through an interpolator, cut to two
//! seconds, and a loader that decodes a file once and keeps it until the name or the file changes.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use zonus_model::click_notes::NUM_SOUNDING_ACCENTS;

/// A click as audio. Immutable once loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub audio: Vec<f32>,
    pub sample_rate: f64,
}

/// A file longer than this is cut to it: a song picked by mistake costs two seconds of memory.
pub const MAX_SECONDS: f64 = 2.0;

impl Sample {
    /// Decode `path` (message thread). The error names the file.
    pub fn load(path: &Path) -> Result<Arc<Sample>, String> {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        if !path.is_file() {
            return Err(format!("\"{name}\" is missing"));
        }
        let d = zonus_media::import::decode_file(path)
            .map_err(|_| format!("\"{name}\" is not an audio file this build can read"))?;
        let rate = if d.sample_rate > 0 {
            f64::from(d.sample_rate)
        } else {
            44100.0
        };
        let len = d.channels.iter().map(Vec::len).max().unwrap_or(0);
        let frames = len.min((rate * MAX_SECONDS).ceil() as usize);
        if frames == 0 {
            return Err(format!("\"{name}\" holds no audio"));
        }
        let n = d.channels.len().max(1) as f32;
        let mut audio = vec![0.0f32; frames];
        for c in &d.channels {
            for (o, v) in audio.iter_mut().zip(c) {
                *o += *v * (1.0 / n);
            }
        }
        Ok(Arc::new(Sample {
            audio,
            sample_rate: rate,
        }))
    }
}

/// A sample per sounding accent; none plays the tone.
pub type SampleSet = [Option<Arc<Sample>>; NUM_SOUNDING_ACCENTS];

/// Plays one sample of a set, monophonically, at a rate not its own. It keeps the slot, not the
/// sample, and is handed the current set each sample, so a set swapped mid-click cannot leave it
/// reading freed memory.
#[derive(Clone, Debug, Default)]
pub struct SampleVoice {
    slot: usize,
    pos: f64,
    inc: f64,
    level: f32,
    fade: f32,
    fade_inc: f32,
    active: bool,
}

impl SampleVoice {
    pub fn start(&mut self, slot: usize, gain: f32, step: f64) {
        *self = Self {
            slot,
            pos: 0.0,
            inc: step,
            level: gain,
            fade: 1.0,
            fade_inc: 0.0,
            active: true,
        };
    }

    /// Stop over `samples` rather than at once, so a cut is not a click of its own.
    pub fn fade_out(&mut self, samples: i32) {
        if self.active {
            self.fade_inc = if samples > 0 {
                1.0 / samples as f32
            } else {
                1.0
            };
        }
    }

    pub fn stop(&mut self) {
        self.active = false;
    }
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn next(&mut self, set: Option<&SampleSet>) -> f32 {
        if !self.active {
            return 0.0;
        }
        let Some(s) = set
            .and_then(|s| s[self.slot].as_deref())
            .filter(|s| self.pos < s.audio.len() as f64)
        else {
            self.active = false;
            return 0.0;
        };
        let out = interpolate(s, self.pos) * self.level * self.fade;
        self.pos += self.inc;
        if self.fade_inc > 0.0 {
            self.fade -= self.fade_inc;
            if self.fade <= 0.0 {
                self.active = false;
            }
        }
        out
    }
}

/// Catmull-Rom between the samples either side of `at`, zero outside the buffer.
fn interpolate(s: &Sample, at: f64) -> f32 {
    let i = at as i64;
    let t = (at - i as f64) as f32;
    let get = |k: i64| {
        usize::try_from(k)
            .ok()
            .and_then(|k| s.audio.get(k))
            .copied()
            .unwrap_or(0.0)
    };
    let (y0, y1, y2, y3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
    let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
    let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c = -0.5 * y0 + 0.5 * y2;
    ((a * t + b) * t + c) * t + y1
}

#[derive(Clone, Debug, Default)]
struct Cached {
    file: Option<PathBuf>,
    modified: Option<SystemTime>,
    sample: Option<Arc<Sample>>,
    error: String,
}

/// The message thread's cache: a file is decoded again only when its name or its modification time
/// changes, so re-applying the whole click on every slider move decodes nothing.
#[derive(Debug, Default)]
pub struct SampleLoader {
    cache: [Cached; NUM_SOUNDING_ACCENTS],
}

impl SampleLoader {
    /// The set `files` name (none = the tone), and one message per accent that could not be read.
    pub fn load(
        &mut self,
        files: &[Option<PathBuf>; NUM_SOUNDING_ACCENTS],
    ) -> (SampleSet, [String; NUM_SOUNDING_ACCENTS]) {
        let mut set: SampleSet = Default::default();
        let mut errors: [String; NUM_SOUNDING_ACCENTS] = Default::default();
        for (i, f) in files.iter().enumerate() {
            let c = &mut self.cache[i];
            match f {
                None => *c = Cached::default(),
                Some(path) => {
                    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                    if c.file.as_ref() != Some(path) || c.modified != modified {
                        c.file = Some(path.clone());
                        c.modified = modified;
                        (c.sample, c.error) = match Sample::load(path) {
                            Ok(s) => (Some(s), String::new()),
                            Err(e) => (None, e),
                        };
                    }
                }
            }
            set[i] = c.sample.clone();
            errors[i] = c.error.clone();
        }
        (set, errors)
    }
}

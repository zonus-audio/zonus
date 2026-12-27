//! Every voice of a pitch device at every quality, and the dry delay that goes with whichever is
//! selected: the C++ `dsp::ShifterBank` (`devices/src/dsp/ShifterBank.{h,cpp}`) and its
//! `dsp::DryDelay` (`DryDelay.h`).
//!
//! Each quality is a differently sized vocoder and building one allocates, so all three are built in
//! `prepare` and a change of quality on the audio thread is a switch: the selected voices are reset
//! (they may hold the tail of the last time they played) and the dry delay moves to the new latency,
//! cleared — wet and dry both restart and come back aligned. Each voice is mono.

use crate::shifter::{Quality, SpectralShifter};

/// A whole-sample delay for a pitch device's dry path (`dsp::DryDelay`): integer, because the
/// shifter's latency is.
#[derive(Default)]
pub struct DryDelay {
    buffer: Vec<Vec<f32>>,
    write: usize,
    delay: usize,
}

impl DryDelay {
    /// Allocates room for any delay up to `max_samples`. The delay itself starts at zero.
    pub fn prepare(&mut self, max_samples: usize, channels: usize) {
        self.buffer = vec![vec![0.0; max_samples.max(1) + 1]; channels];
        self.write = 0;
        self.set_delay(0);
    }

    /// Clamped to what `prepare` made room for.
    pub fn set_delay(&mut self, samples: usize) {
        let longest = self.buffer.first().map_or(0, |b| b.len() - 1);
        self.delay = samples.min(longest);
    }

    pub fn delay_samples(&self) -> usize {
        self.delay
    }

    /// Silences the line without reallocating it.
    pub fn reset(&mut self) {
        for ch in &mut self.buffer {
            ch.fill(0.0);
        }
        self.write = 0;
    }

    /// In place, one block. A delay of 0 is a copy rather than a special case.
    pub fn process(&mut self, channels: &mut [&mut [f32]], num_samples: usize) {
        let Some(first) = self.buffer.first() else {
            return;
        };
        let len = first.len();
        let chs = channels.len().min(self.buffer.len());
        for i in 0..num_samples {
            let w = (self.write + i) % len;
            let r = (w + len - self.delay) % len;
            for (line, channel) in self.buffer.iter_mut().zip(channels.iter_mut()).take(chs) {
                line[w] = channel[i];
                channel[i] = line[r];
            }
        }
        self.write = (self.write + num_samples) % len;
    }
}

#[derive(Default)]
pub struct ShifterBank {
    sets: [Vec<SpectralShifter>; 3],
    latency: [usize; 3],
    dry: DryDelay,
    voices: usize,
    /// Into `sets`; `None` until `prepare`.
    selected: Option<usize>,
}

impl ShifterBank {
    /// The devices' QUALITY choice, 0 (Low, 30 ms) to 2 (High, 120 ms), as a `Quality`: the choice
    /// runs short to long and the enum long to short.
    pub fn quality_for_choice(choice: i32) -> Quality {
        if choice <= 0 {
            Quality::Low
        } else if choice == 1 {
            Quality::Medium
        } else {
            Quality::Standard
        }
    }

    /// Allocates: `voice_count` mono shifters at every quality, and a dry delay of `dry_channels`
    /// long enough for the longest of them. Leaves `quality` selected.
    pub fn prepare(
        &mut self,
        sample_rate: f64,
        voice_count: usize,
        dry_channels: usize,
        quality: Quality,
        max_block: usize,
    ) {
        self.voices = voice_count.max(1);

        let mut longest = 0;
        for q in Quality::ALL {
            let set = &mut self.sets[q as usize];
            set.resize_with(self.voices, SpectralShifter::default);
            for sh in set.iter_mut() {
                sh.prepare(sample_rate, 1, q, max_block);
            }
            self.latency[q as usize] = set[0].latency_samples();
            longest = longest.max(self.latency[q as usize]);
        }

        // Room for the longest delay any quality asks for, once, so a switch moves the delay within
        // the line instead of reallocating it.
        self.dry.prepare(longest, dry_channels);

        self.selected = None;
        self.select(quality);
    }

    /// Switches to `quality` and says whether that was a change; the caller then re-applies its
    /// intervals and tells the host `latency_samples()`. Allocates nothing.
    pub fn select(&mut self, quality: Quality) -> bool {
        let q = quality as usize;
        if self.selected == Some(q) || self.sets[q].is_empty() {
            return false;
        }
        self.selected = Some(q);

        // A restart: the voices may hold an old tail and the dry line audio delayed by the old
        // latency. Clearing both brings them back together exactly the new latency later.
        for sh in &mut self.sets[q] {
            sh.reset();
        }
        self.dry.set_delay(self.latency[q]);
        self.dry.reset();
        true
    }

    pub fn num_voices(&self) -> usize {
        self.voices
    }

    pub fn selected(&self) -> Option<Quality> {
        self.selected.and_then(Quality::from_index)
    }

    /// Voice `v` at the selected quality. Valid after `prepare`.
    pub fn voice(&mut self, v: usize) -> &mut SpectralShifter {
        let q = self.selected.expect("ShifterBank::voice before prepare");
        &mut self.sets[q][v]
    }

    /// What the selected quality costs, in samples. Zero before `prepare`.
    pub fn latency_samples(&self) -> usize {
        self.selected.map_or(0, |q| self.latency[q])
    }

    /// The dry, in place, delayed by `latency_samples()`.
    pub fn delay_dry(&mut self, channels: &mut [&mut [f32]], num_samples: usize) {
        self.dry.process(channels, num_samples);
    }
}

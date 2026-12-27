//! Removes the click a discontinuity in the output makes (the C++ `engine/OutputDeclicker`).
//!
//! The playhead does not always move by exactly one block: a locate while playing, a loop wrapping,
//! starting and stopping all hand the next block a signal unrelated to the last sample of the
//! previous one, and that step is a click (repeated by any delay or reverb downstream).
//!
//! A fade-in alone does not fix it: ramping from zero replaces the step `old_last -> new_first` with
//! `old_last -> 0`, the same click. So the ramp starts from where the output actually left off:
//! `out[i] = new[i] * w(i) + last_out * (1 - w(i))`, `w` 0 -> 1, linear (one side is a constant,
//! and the sum must pass through both endpoints exactly). Stopping is the same event with silence as
//! the new material.

use crate::buffer::AudioBuffer;
use crate::types::SampleCount;

const MAX_CHANNELS: usize = 32;

#[derive(Debug)]
pub struct OutputDeclicker {
    /// Where the output actually left off, refreshed every block.
    last_out: [f32; MAX_CHANNELS],
    /// What the ramp in flight started from, latched at the seam.
    ramp_from: [f32; MAX_CHANNELS],
    fade_len: usize,
    ramp_pos: usize,
    channels: usize,
    expected_next: SampleCount,
    was_running: bool,
}

impl Default for OutputDeclicker {
    fn default() -> Self {
        Self {
            last_out: [0.0; MAX_CHANNELS],
            ramp_from: [0.0; MAX_CHANNELS],
            fade_len: 1,
            ramp_pos: 1,
            channels: 2,
            expected_next: -1,
            was_running: false,
        }
    }
}

impl OutputDeclicker {
    /// Milliseconds: long enough to remove a full-scale step, short enough that a locate still feels
    /// immediate and a loop wrap does not audibly duck.
    pub const FADE_MS: f64 = 4.0;

    pub fn prepare(&mut self, sample_rate: f64, num_channels: usize) {
        self.fade_len = ((Self::FADE_MS * 0.001 * sample_rate.max(1.0)).round() as usize).max(1);
        self.channels = num_channels.clamp(1, MAX_CHANNELS);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.last_out = [0.0; MAX_CHANNELS];
        self.ramp_from = [0.0; MAX_CHANNELS];
        self.ramp_pos = self.fade_len; // nothing in flight
        self.expected_next = -1;
        self.was_running = false;
    }

    /// Once per block, before the output leaves. `timeline_start` is where this block was rendered
    /// and `running` whether the transport moves; together they decide whether it follows on.
    pub fn process(
        &mut self,
        buffer: &mut AudioBuffer,
        timeline_start: SampleCount,
        running: bool,
        n: usize,
    ) {
        let chans = self.channels.min(buffer.num_channels());
        if chans == 0 || n == 0 {
            return;
        }
        // Continuous: it starts where the last block ended and the run state is unchanged. Checked
        // while stopped too: a reverb rings on, and a playhead dragged then still changes its feed.
        let contiguous = running == self.was_running && timeline_start == self.expected_next;
        if !contiguous {
            self.ramp_pos = 0;
            // Latched here, not re-read per block: a ramp longer than a block would otherwise take
            // its held value from the middle of its own ramp and jump.
            self.ramp_from = self.last_out;
        }
        if self.ramp_pos < self.fade_len {
            let k = n.min(self.fade_len - self.ramp_pos);
            for ch in 0..chans {
                let held = self.ramp_from[ch];
                let d = &mut buffer.channel_mut(ch)[..k];
                for (i, s) in d.iter_mut().enumerate() {
                    let w = (self.ramp_pos + i + 1) as f32 / self.fade_len as f32;
                    *s = *s * w + held * (1.0 - w);
                }
            }
            self.ramp_pos += k;
        }
        for ch in 0..chans {
            self.last_out[ch] = buffer.channel(ch)[n - 1];
        }
        self.expected_next = if running {
            timeline_start + n as SampleCount
        } else {
            timeline_start
        };
        self.was_running = running;
    }

    /// Where the next block must start to count as continuous; -1 before the first block.
    pub fn expected_next(&self) -> SampleCount {
        self.expected_next
    }

    pub fn is_fading(&self) -> bool {
        self.ramp_pos < self.fade_len
    }
}

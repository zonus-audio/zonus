//! The engine's audio buffer: planar `f32`, sized on the message thread and never grown while
//! rendering .
//!
//! Everything a render calls takes `&mut self` or `&self` and allocates nothing; only `new` and
//! `set_size` allocate, and they are for the message thread.

/// The most channels a render hands to a stretcher or a source as one slice-of-slices, built on the
/// stack. A track is at most 64 wide.
pub const MAX_VIEW_CHANNELS: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioBuffer {
    channels: Vec<Vec<f32>>,
    len: usize,
}

impl AudioBuffer {
    /// `channels` x `len` of silence.
    pub fn new(channels: usize, len: usize) -> Self {
        Self {
            channels: vec![vec![0.0; len]; channels],
            len,
        }
    }

    /// Planar data as given; every channel is cut or padded to the longest.
    pub fn from_channels(mut channels: Vec<Vec<f32>>) -> Self {
        let len = channels.iter().map(Vec::len).max().unwrap_or(0);
        for c in &mut channels {
            c.resize(len, 0.0);
        }
        Self { channels, len }
    }

    /// Resize to `channels` x `len` of silence. Allocates: message thread only.
    pub fn set_size(&mut self, channels: usize, len: usize) {
        *self = Self::new(channels, len);
    }

    pub fn num_channels(&self) -> usize {
        self.channels.len()
    }

    pub fn num_samples(&self) -> usize {
        self.len
    }

    pub fn channel(&self, ch: usize) -> &[f32] {
        &self.channels[ch]
    }

    pub fn channel_mut(&mut self, ch: usize) -> &mut [f32] {
        &mut self.channels[ch]
    }

    pub fn into_channels(self) -> Vec<Vec<f32>> {
        self.channels
    }

    pub fn sample(&self, ch: usize, i: usize) -> f32 {
        self.channels[ch][i]
    }

    pub fn set_sample(&mut self, ch: usize, i: usize, v: f32) {
        self.channels[ch][i] = v;
    }

    pub fn add_sample(&mut self, ch: usize, i: usize, v: f32) {
        self.channels[ch][i] += v;
    }

    pub fn clear(&mut self) {
        for c in &mut self.channels {
            c.fill(0.0);
        }
    }

    /// Silence `start .. start + n` on every channel.
    pub fn clear_range(&mut self, start: usize, n: usize) {
        for c in &mut self.channels {
            c[start..start + n].fill(0.0);
        }
    }

    /// Scale `start .. start + n` on every channel.
    pub fn scale(&mut self, start: usize, n: usize, gain: f32) {
        if gain == 1.0 {
            return;
        }
        for c in &mut self.channels {
            for v in &mut c[start..start + n] {
                *v *= gain;
            }
        }
    }

    /// Scale `start .. start + n` of one channel from `g0` towards `g1`: the step is `(g1 - g0) / n`, added after each sample, so the last sample
    /// gets one step short of `g1`. Always ramps, even when the two ends are equal.
    pub fn scale_ramped(&mut self, ch: usize, start: usize, n: usize, g0: f32, g1: f32) {
        let step = (g1 - g0) / n as f32;
        let mut g = g0;
        for v in &mut self.channels[ch][start..start + n] {
            *v *= g;
            g += step;
        }
    }

    /// `scale_ramped` on every channel.
    pub fn scale_all_ramped(&mut self, start: usize, n: usize, g0: f32, g1: f32) {
        for ch in 0..self.channels.len() {
            self.scale_ramped(ch, start, n, g0, g1);
        }
    }

    /// `dest[ch][at..] += src * g`, `g` ramping from `g0` by `(g1 - g0) / n` per sample. No
    /// shortcut when the ends are equal.
    pub fn mix_in_ramped(&mut self, ch: usize, at: usize, src: &[f32], g0: f32, g1: f32) {
        let n = src.len();
        if n == 0 {
            return;
        }
        let step = (g1 - g0) / n as f32;
        let mut g = g0;
        for (d, s) in self.channels[ch][at..at + n].iter_mut().zip(src) {
            *d += g * *s;
            g += step;
        }
    }

    /// Every channel, mutable (the length is fixed: a render never grows a buffer).
    pub fn channels_mut(&mut self) -> &mut [Vec<f32>] {
        &mut self.channels
    }

    /// Every channel, planar: what a meter reads.
    pub fn channels(&self) -> &[Vec<f32>] {
        &self.channels
    }

    /// `dest[ch][at..] += src * gain`: a plain add at unity, else the product
    /// ([`add_scaled`]).
    pub fn mix_in(&mut self, ch: usize, at: usize, src: &[f32], gain: f32) {
        let d = &mut self.channels[ch][at..at + src.len()];
        if gain == 1.0 {
            for (d, s) in d.iter_mut().zip(src) {
                *d += *s;
            }
        } else {
            for (d, s) in d.iter_mut().zip(src) {
                *d = add_scaled(*d, *s, gain);
            }
        }
    }

    /// The first `channels` channels' `start .. start + n`, as the slice-of-slices a stretcher or a
    /// source reads into, built on the stack (no allocation). At most `MAX_VIEW_CHANNELS`.
    pub fn with_slices_mut<R>(
        &mut self,
        channels: usize,
        start: usize,
        n: usize,
        f: impl FnOnce(&mut [&mut [f32]]) -> R,
    ) -> R {
        let mut views: [&mut [f32]; MAX_VIEW_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
        let count = channels.min(self.channels.len()).min(MAX_VIEW_CHANNELS);
        for (v, c) in views.iter_mut().zip(self.channels.iter_mut()).take(count) {
            *v = &mut c[start..start + n];
        }
        f(&mut views[..count])
    }
}

/// `acc + x * k`: fused (one rounding) on Apple, where the processor has it, and a plain multiply and
/// add elsewhere. The recorded renders hold the first; the difference is one ulp, and a delay's
/// feedback grows one ulp into -100 dB.
#[inline]
pub(crate) fn add_scaled(acc: f32, x: f32, k: f32) -> f32 {
    if cfg!(target_vendor = "apple") {
        x.mul_add(k, acc)
    } else {
        acc + x * k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_scales_and_views() {
        let mut b = AudioBuffer::new(2, 4);
        b.mix_in(1, 1, &[1.0, 2.0], 0.5);
        b.add_sample(0, 3, 0.25);
        b.scale(0, 4, 2.0);
        assert_eq!(b.channel(0), [0.0, 0.0, 0.0, 0.5]);
        assert_eq!(b.channel(1), [0.0, 1.0, 2.0, 0.0]);
        let total = b.with_slices_mut(2, 1, 2, |v| {
            v[0][0] = 9.0;
            v.len() + v[1].len()
        });
        assert_eq!(total, 4);
        assert_eq!(b.sample(0, 1), 9.0);
        b.clear_range(1, 2);
        assert_eq!(b.channel(1), [0.0; 4]);
    }
}

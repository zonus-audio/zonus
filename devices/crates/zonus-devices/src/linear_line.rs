//! A delay line read before it is written, linearly interpolated (the
//! multitap's, the doubler's, the resonator's). A read
//! of `d` samples (at least 1) is the sample `floor(d)` back, the input of this sample not yet in
//! the line, moved `frac(d)` of the way to the one before it. The interpolation is one
//! fused multiply-add where the target has it.

use zonus_dsp::contract::mul_add as fma;

#[derive(Clone, Debug, Default)]
pub struct LinearLine {
    buffers: Vec<Vec<f32>>,
    write: Vec<usize>,
}

impl LinearLine {
    /// `channels` lines holding `max_delay` samples; allocates.
    pub fn prepare(&mut self, channels: usize, max_delay: usize) {
        let size = (max_delay + 2).max(4);
        self.buffers = vec![vec![0.0; size]; channels.max(1)];
        self.write = vec![0; channels.max(1)];
    }

    pub fn reset(&mut self) {
        for b in &mut self.buffers {
            b.fill(0.0);
        }
        self.write.fill(0);
    }

    /// `delay` samples back on `channel` (clamped to what the line holds).
    pub fn read(&self, channel: usize, delay: f32) -> f32 {
        let buf = &self.buffers[channel];
        let size = buf.len();
        let d = delay.clamp(0.0, (size - 2) as f32);
        let whole = d.floor();
        let frac = d - whole;
        let back = whole as usize;
        // The newest sample sits one behind the write head.
        let at = |k: usize| buf[(self.write[channel] + size - k % size) % size];
        let (v1, v2) = (at(back), at(back + 1));
        fma(frac, v2 - v1, v1)
    }

    pub fn push(&mut self, channel: usize, x: f32) {
        let size = self.buffers[channel].len();
        self.buffers[channel][self.write[channel]] = x;
        self.write[channel] = (self.write[channel] + 1) % size;
    }
}

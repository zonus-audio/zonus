//! A delay whose length an LFO moves: the machine a chorus and a flanger are each a setting of.
//! A chorus sweeps a longish delay with no feedback; a flanger a short one with. Stereo comes from
//! running the two channels' LFOs out of phase. Ported from `devices/src/device/ModulatedDelay.cpp`.

// Every multiply-add fused where clang fuses the C++ path's (`zonus_dsp::contract`).
use zonus_dsp::contract::mul_add as fma;
use zonus_dsp::delay_line::FractionalDelayLine;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// The middle of the sweep, ms.
    pub base_ms: f32,
    /// How far either side of it the LFO reaches, ms.
    pub sweep_ms: f32,
    /// 0..1, scales the sweep.
    pub depth: f32,
    pub rate_hz: f32,
    /// -0.95..0.95; a chorus passes 0.
    pub feedback: f32,
    pub mix: f32,
    /// What multiplies the dry: normally `1 - mix`, and 0 when the dry is muted.
    pub dry_coeff: f32,
    /// 0..1 -> 0..half a cycle of left/right LFO offset.
    pub spread: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_ms: 22.0,
            sweep_ms: 8.0,
            depth: 0.5,
            rate_hz: 0.6,
            feedback: 0.0,
            mix: 0.5,
            dry_coeff: 0.5,
            spread: 0.5,
        }
    }
}

#[derive(Clone)]
pub struct ModulatedDelay {
    line: FractionalDelayLine,
    lfo_phase: [f64; 2],
    feedback_state: [f32; 2],
    delay_now_ms: [f32; 2],
    sr: f64,
}

impl Default for ModulatedDelay {
    fn default() -> Self {
        Self {
            line: FractionalDelayLine::default(),
            lfo_phase: [0.0; 2],
            feedback_state: [0.0; 2],
            delay_now_ms: [0.0; 2],
            sr: 48000.0,
        }
    }
}

impl ModulatedDelay {
    /// `max_delay_ms` must cover the deepest `base_ms + sweep_ms` the caller will ask for.
    pub fn prepare(&mut self, sample_rate: f64, max_delay_ms: f32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48000.0
        };
        self.line.prepare(
            2,
            (f64::from(max_delay_ms) * 0.001 * self.sr).ceil() as usize + 4,
        );
        self.reset();
    }

    pub fn reset(&mut self) {
        self.lfo_phase = [0.0; 2];
        self.feedback_state = [0.0; 2];
    }

    /// Where each channel's delay sits now, ms: what an editor draws sweeping.
    pub fn current_delay_ms(&self, channel: usize) -> f32 {
        self.delay_now_ms.get(channel).copied().unwrap_or(0.0)
    }

    /// One sample of a stereo pair, in place.
    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        let lfo_inc = s.rate_hz / self.sr as f32;
        let phase_offset = 0.5 * f64::from(s.spread.clamp(0.0, 1.0));
        for ch in 0..2 {
            let input = io[ch];
            let phase = self.lfo_phase[ch] + if ch == 1 { phase_offset } else { 0.0 };
            let sweep = s.depth * (phase * std::f64::consts::TAU).sin() as f32;
            // Kept strictly positive, so the comb never reads ahead of the write head. Fused as the
            // C++ compiler fuses it: unfused, a flanger's short delay drifts to -90 dBFS from it.
            let delay_ms = fma(s.sweep_ms, sweep, s.base_ms).max(0.2);
            self.line
                .write(ch, fma(s.feedback, self.feedback_state[ch], input));
            let delayed = self.line.read(ch, delay_ms * 0.001 * self.sr as f32);
            self.feedback_state[ch] = delayed;
            io[ch] = fma(input, s.dry_coeff, delayed * s.mix);
            self.delay_now_ms[ch] = delay_ms;
        }
        for p in &mut self.lfo_phase {
            *p += f64::from(lfo_inc);
            if *p >= 1.0 {
                *p -= 1.0;
            }
        }
    }
}

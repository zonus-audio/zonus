//! A room: Jezar's Freeverb (public domain, 2000), eight damped combs in parallel then four allpasses
//! in series per channel, the right channel's lines 23 samples longer, every length scaled from
//! 44.1 kHz and cut to a whole sample. Written from the published
//! algorithm; the hall and the room of FM Six, and the reverb inside the shimmer.

const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
const SPREAD: usize = 23;
const FIXED_GAIN: f32 = 0.015;
const SCALE_ROOM: f32 = 0.28;
const OFFSET_ROOM: f32 = 0.7;
const SCALE_DAMP: f32 = 0.4;
const SCALE_WET: f32 = 3.0;

#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// 0..1.
    pub room_size: f32,
    /// 0..1.
    pub damping: f32,
    /// 0..1.
    pub width: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            room_size: 0.5,
            damping: 0.5,
            width: 1.0,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Comb {
    buf: Vec<f32>,
    at: usize,
    store: f32,
}

impl Comb {
    fn process(&mut self, x: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let out = self.buf[self.at];
        self.store = out * damp2 + self.store * damp1;
        self.buf[self.at] = x + self.store * feedback;
        self.at = (self.at + 1) % self.buf.len();
        out
    }
}

#[derive(Clone, Debug, Default)]
struct Allpass {
    buf: Vec<f32>,
    at: usize,
}

impl Allpass {
    fn process(&mut self, x: f32) -> f32 {
        let held = self.buf[self.at];
        let out = held - x;
        self.buf[self.at] = x + held * 0.5;
        self.at = (self.at + 1) % self.buf.len();
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct Freeverb {
    combs: [[Comb; 8]; 2],
    allpasses: [[Allpass; 4]; 2],
}

impl Freeverb {
    pub fn prepare(&mut self, sample_rate: f64) {
        let scale = sample_rate / 44100.0;
        for ch in 0..2 {
            let extra = if ch == 1 { SPREAD } else { 0 };
            for (c, len) in self.combs[ch].iter_mut().zip(COMBS) {
                *c = Comb {
                    buf: vec![0.0; (((len + extra) as f64) * scale).max(1.0) as usize],
                    ..Comb::default()
                };
            }
            for (a, len) in self.allpasses[ch].iter_mut().zip(ALLPASSES) {
                *a = Allpass {
                    buf: vec![0.0; (((len + extra) as f64) * scale).max(1.0) as usize],
                    at: 0,
                };
            }
        }
    }

    pub fn reset(&mut self) {
        for c in self.combs.iter_mut().flatten() {
            c.buf.fill(0.0);
            c.store = 0.0;
        }
        for a in self.allpasses.iter_mut().flatten() {
            a.buf.fill(0.0);
        }
    }

    /// One stereo frame in, the reverb alone (fully wet) out.
    pub fn process(&mut self, l: f32, r: f32, p: &Params) -> (f32, f32) {
        let feedback = p.room_size.clamp(0.0, 1.0) * SCALE_ROOM + OFFSET_ROOM;
        let damp1 = p.damping.clamp(0.0, 1.0) * SCALE_DAMP;
        let damp2 = 1.0 - damp1;
        let input = (l + r) * FIXED_GAIN;
        let mut out = [0.0f32; 2];
        for ch in 0..2 {
            let mut acc = 0.0;
            for c in &mut self.combs[ch] {
                acc += c.process(input, feedback, damp1, damp2);
            }
            for a in &mut self.allpasses[ch] {
                acc = a.process(acc);
            }
            out[ch] = acc;
        }
        let w = p.width.clamp(0.0, 1.0);
        let wet1 = SCALE_WET * (w / 2.0 + 0.5);
        let wet2 = SCALE_WET * ((1.0 - w) / 2.0);
        (out[0] * wet1 + out[1] * wet2, out[1] * wet1 + out[0] * wet2)
    }
}

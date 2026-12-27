//! A compressor: per channel, a peak follower with separate attack and release, and a gain from the
//! transfer curve (hard knee as a power, a soft knee as the quadratic join). Ported from
//! `devices/src/device/Compressor.cpp`; its follower is
//! the standard one-pole peak detector written from its formula, `y = x + c * (y - x)` with
//! `c = exp(-2 pi * 1000 / (sr * ms))`.

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
}

/// The static curve: what an input level becomes, decibels.
pub fn transfer_db(
    input_db: f32,
    threshold_db: f32,
    ratio: f32,
    makeup_db: f32,
    knee_db: f32,
) -> f32 {
    let r = ratio.max(1.0);
    let w = knee_db.max(0.0);
    let over = input_db - threshold_db;
    let out = if w <= 0.0 {
        if over <= 0.0 {
            input_db
        } else {
            threshold_db + over / r
        }
    } else if over <= -w * 0.5 {
        input_db
    } else if over >= w * 0.5 {
        threshold_db + over / r
    } else {
        let t = over + w * 0.5;
        input_db + (1.0 / r - 1.0) * t * t / (2.0 * w)
    };
    out + makeup_db
}

fn db_to_gain(db: f32) -> f32 {
    if db > -200.0 {
        10.0f32.powf(db * 0.05)
    } else {
        0.0
    }
}

fn gain_to_db(g: f32) -> f32 {
    if g > 0.0 {
        (20.0 * g.log10()).max(-200.0)
    } else {
        -200.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Compressor {
    sr: f64,
    env: [f32; 2],
}

impl Compressor {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate;
        self.env = [0.0; 2];
    }

    fn coefficient(&self, ms: f32) -> f32 {
        if ms < 1.0e-3 {
            0.0
        } else {
            (-std::f64::consts::TAU * 1000.0 / (self.sr * f64::from(ms))).exp() as f32
        }
    }

    pub fn process_frame(&mut self, io: &mut [f32; 2], s: &Settings) {
        let (att, rel) = (
            self.coefficient(s.attack_ms),
            self.coefficient(s.release_ms),
        );
        let r = s.ratio.max(1.0);
        let thr = db_to_gain(s.threshold_db);
        let makeup = db_to_gain(s.makeup_db);
        for ch in 0..2 {
            let x = io[ch].abs();
            let c = if x > self.env[ch] { att } else { rel };
            self.env[ch] = x + c * (self.env[ch] - x);
            let env = self.env[ch];
            let gain = if s.knee_db <= 0.0 {
                if env < thr {
                    1.0
                } else {
                    (env / thr).powf(1.0 / r - 1.0)
                }
            } else {
                let e = gain_to_db(env);
                db_to_gain(transfer_db(e, s.threshold_db, r, 0.0, s.knee_db) - e)
            };
            io[ch] *= gain * makeup;
        }
    }
}

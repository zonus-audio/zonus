//! A PI controller that compensates the clock drift between two devices (the C++
//! `engine/DriftController`): it nudges a resampling ratio so the ring between them stays near a
//! target fill.
//!
//! Two devices on independent crystals run at slightly different real rates (tens of ppm). Left
//! alone, the ring between them fills (an overrun) or drains (an underrun). Once per consumed block,
//! `update` with the ring's fill gives the ratio to multiply the nominal read by: above the target it
//! rises (read faster, drain), below it falls. In steady state it settles at the true ratio of the
//! two rates and the fill holds at the target. The error is normalised by the target, so the gains
//! do not depend on the ring's size.

#[derive(Clone, Debug)]
pub struct DriftController {
    target: usize,
    kp: f64,
    ki: f64,
    max_dev: f64,
    integral: f64,
    ratio: f64,
}

impl Default for DriftController {
    fn default() -> Self {
        Self {
            target: 1,
            kp: 0.05,
            ki: 0.0005,
            max_dev: 0.02,
            integral: 0.0,
            ratio: 1.0,
        }
    }
}

impl DriftController {
    /// Hold the ring at `target_fill` frames, with C++'s gains and a 2% limit.
    pub fn new(target_fill: usize) -> Self {
        Self::with_gains(target_fill, 0.05, 0.0005, 0.02)
    }

    pub fn with_gains(target_fill: usize, kp: f64, ki: f64, max_deviation: f64) -> Self {
        Self {
            target: target_fill.max(1),
            kp,
            ki,
            max_dev: max_deviation,
            integral: 0.0,
            ratio: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.integral = 0.0;
        self.ratio = 1.0;
    }

    /// Once per consumed block with the ring's fill: the ratio to apply to the nominal read (~1.0).
    pub fn update(&mut self, fill: usize) -> f64 {
        let error = (fill as f64 - self.target as f64) / self.target as f64;
        self.integral += error;
        let mut correction = self.kp * error + self.ki * self.integral;
        // Anti-windup: a clamped correction holds the integral, so it cannot run away.
        if correction > self.max_dev {
            correction = self.max_dev;
            self.integral -= error;
        } else if correction < -self.max_dev {
            correction = -self.max_dev;
            self.integral -= error;
        }
        self.ratio = 1.0 + correction;
        self.ratio
    }

    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    pub fn target(&self) -> usize {
        self.target
    }
}

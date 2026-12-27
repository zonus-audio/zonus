//! The per-band and per-block state of `SignalsmithStretch` (`signalsmith-stretch.h`, commit
//! 57b93f4): `Band`, `Prediction`, `Peak`, `PitchMapPoint` and `blockProcess`. A value-initialised
//! C++ `Band()` is all zeros, which is `Default` here.

use crate::stretch::C;

#[derive(Clone, Copy, Default)]
pub(crate) struct Band {
    pub input: C,
    pub prev_input: C,
    pub output: C,
    pub input_energy: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Prediction {
    pub energy: f32,
    pub input: C,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Peak {
    pub input: f32,
    pub output: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PitchMapPoint {
    pub input_bin: f32,
    pub freq_grad: f32,
}

/// `blockProcess`: where the current block is in its steps. `{}` in the C++ is `Default` here.
#[derive(Clone, Copy)]
pub(crate) struct BlockProcess {
    pub samples_since_last: usize,
    pub steps: usize,
    pub step: usize,
    pub new_spectrum: bool,
    pub reanalyse_prev: bool,
    pub mapped_frequencies: bool,
    pub process_formants: bool,
    pub time_factor: f32,
}

impl Default for BlockProcess {
    fn default() -> Self {
        Self {
            samples_since_last: usize::MAX,
            steps: 0,
            step: 0,
            new_spectrum: false,
            reanalyse_prev: false,
            mapped_frequencies: false,
            process_formants: false,
            time_factor: 0.0,
        }
    }
}

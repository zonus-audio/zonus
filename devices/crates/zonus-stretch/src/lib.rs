//! The pitch engine of the melodic shifters — the detune, the harmoniser and the whammy.
//!
//! A Rust translation of signalsmith-stretch 1.3.2 (commit 57b93f4e9206a089a45387eaa39bdc9f310d3308)
//! and the parts of signalsmith-linear it uses (commit 5668673560146a9cfe38c25315071e3fd68c8317):
//! the half-bin real FFT (`fft`), the Kaiser and confined-Gaussian windows (`window`), the
//! self-normalising STFT (`stft`) and the phase vocoder (`stretch`, `spectrum`), with libc++'s
//! random engine (`random`). Both libraries are MIT-licensed, copyright Geraint Luff / Signalsmith
//! Audio Ltd.; their notices are in `LICENSE-signalsmith.txt` beside this crate's manifest.
//!
//! On top, the C++ devices' wrappers: `SpectralShifter` (`shifter`), one shift at a time ratio of 1
//! at one of three qualities, and `ShifterBank` (`bank`), every voice at every quality with the dry
//! delay, switched without allocating.
//!
//! Class B against the frozen C++: the order of operations and the
//! fused multiply-adds are the C++'s, but the complex FFT inside the real one is `rustfft` rather
//! than the C++'s own mixed radix around vDSP, so the output agrees in what is heard (latency, pitch,
//! level) and not to the bit.

pub mod bank;
pub mod fft;
pub mod random;
pub mod shifter;
mod spectrum;
mod state;
pub mod stft;
pub mod stretch;
pub mod window;

pub use bank::{DryDelay, ShifterBank};
pub use shifter::{Quality, SpectralShifter};
pub use stretch::Stretch;

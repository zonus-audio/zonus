//! The effect blocks the Zonus devices share, written once so an instrument can carry its own
//! effects and the effect devices themselves are the same code.
//!
//! Each block is ported from the C++ device it came from (`devices/src/device/*Delay*`,
//! `devices/src/dsp/PlateReverb.h`) and null-tested against it through the C++ bundle
//! (`crates/zonus-devices/tests/fx.rs`). Written from the published algorithms: nothing here is
//! translated from a library. The polyphase IIR oversampler (`polyphase_iir`, `iir_oversampler`)
//! is the published allpass half-band design, its parameters fitted to the C++ devices' output.
//! The generic parts (biquads, the crossover, the delay line, the FIR oversampler) are
//! `zonus-dsp`'s, in the SDK, shared with the devices still to be ported.

#![allow(clippy::needless_range_loop)]

pub mod compressor;
pub mod dimension;
pub mod freeverb;
pub mod iir_oversampler;
pub mod modulated_delay;
pub mod phaser;
pub mod plate;
pub mod polyphase_iir;
pub mod rotary;
pub mod saturation;
pub mod shimmer;
pub mod stereo_delay;
pub mod tremolo;

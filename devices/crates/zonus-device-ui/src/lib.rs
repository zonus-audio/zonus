//! What the Zonus devices' editors and mini views share on `zonus-ui`, beyond the toolkit's own
//! widgets (the toolkit rule: anything any app could use goes to `zonus-ui`).
//!
//! - [`editor`]: what every editor is built from (opening it, a knob for a parameter, its gesture).
//! - [`gain_reduction`]: the meter of the dynamics devices (C++ `GainReductionMeter`).
//! - [`mini`]: a picture painted with `zonus-ui` as a device's `mini-view/1`.
//! - [`theme`]: what an editor wears (the host's theme in Zonus, the person's own choice elsewhere).
//! - [`parts`]: the colours and text an editor's own pictures draw with, from that theme.
//! - [`spectrum`]: an analyser over the device's input or output ring (C++ `SpectrumAnalyser`).

pub mod editor;
pub mod gain_reduction;
pub mod mini;
pub mod parts;
pub mod spectrum;
pub mod theme;

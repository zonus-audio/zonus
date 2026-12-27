//! Shunt: carries its input through unchanged, with no parameters and no editor (C++
//! `ShuntDevice`). A clean parallel branch (parallel compression: a compressor in one branch, a
//! shunt in the other), a placeholder, a spacer in a chain.

use zonus_device_sdk::DeviceDef;

/// The SDK's default processor passes the input through, which is all a shunt does.
pub static DEF: DeviceDef = DeviceDef {
    id: "shunt",
    name: "Shunt",
    category: "Utility",
    features: &["audio-effect", "utility", "stereo"],
    ..DeviceDef::DEFAULTS
};

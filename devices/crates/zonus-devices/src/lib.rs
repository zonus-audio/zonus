//! The 50 native Rust devices and their CLAP factory.

// Indexed loops over operators and voices mirror the C++ they are ported from.
#![allow(clippy::needless_range_loop, clippy::identity_op)]

use std::ffi::{CStr, c_char, c_void};

use zonus_device_sdk::DeviceDef;
use zonus_device_sdk::clap::{CLAP_VERSION, clap_plugin_entry_t};

pub mod amp;
pub mod arp;
pub mod bandpass;
pub mod bitcrusher;
pub mod cab;
pub mod chord;
pub mod chorus;
pub mod compressor;
pub mod crossover;
pub mod db;
pub mod delay;
pub mod detune;
pub mod device_files;
pub mod dimension;
pub mod doubler;
pub mod dynamics;
pub mod dyndist;
pub mod editor_kit;
pub mod enhancer;
pub mod eq;
pub mod filter;
pub mod fm;
pub mod formant;
pub mod gain;
pub mod gate;
pub mod graphiceq;
pub mod harmoniser;
pub mod irplayer;
pub mod knob_panel;
pub mod limiter;
pub mod linear_line;
pub mod loudness;
pub mod metronome;
pub mod multiband;
pub mod multitap;
pub mod octaver;
pub mod phaser;
pub mod pitch_tracker;
pub mod plate;
pub mod plexdelay;
pub mod resonator;
pub mod reverb;
pub mod ringmod;
pub mod rotary;
pub mod rta;
pub mod saturation;
pub mod shifters;
pub mod shimmer;
pub mod shunt;
pub mod speaker_load;
pub mod surroundpan;
pub mod tone;
pub mod tonematch;
pub mod tremolo;
pub mod tuner;
pub mod vocoder;
pub mod whammy;

/// Every device, in the order the factory lists them.
pub static DEVICES: [&DeviceDef; 50] = [
    &gain::DEF,
    &fm::device::DEF,
    &shunt::DEF,
    &ringmod::DEF,
    &tremolo::DEF,
    &phaser::DEF,
    &chorus::FLANGER_DEF,
    &chorus::CHORUS_DEF,
    &bitcrusher::DEF,
    &enhancer::DEF,
    &dimension::DEF,
    &compressor::DEF,
    &gate::GATE_DEF,
    &gate::DUCKER_DEF,
    &gate::EXPANDER_DEF,
    &limiter::DEF,
    &dyndist::DEF,
    &multiband::DEF,
    &crossover::DEF,
    &filter::DEF,
    &eq::DEF,
    &vocoder::DEF,
    &formant::DEF,
    &graphiceq::DEF,
    &tonematch::DEF,
    &delay::DEF,
    &multitap::DEF,
    &reverb::DEF,
    &plate::DEF,
    &shimmer::DEF,
    &doubler::DEF,
    &plexdelay::DEF,
    &resonator::DEF,
    &octaver::DEF,
    &detune::DEF,
    &harmoniser::DEF,
    &whammy::DEF,
    &tone::DEF,
    &loudness::DEF,
    &rta::DEF,
    &tuner::DEF,
    &chord::DEF,
    &surroundpan::DEF,
    &metronome::DEF,
    &arp::DEF,
    &saturation::DEF,
    &rotary::DEF,
    &amp::DEF,
    &cab::DEF,
    &irplayer::DEF,
];

fn init() {
    zonus_device_sdk::init_with_tags(
        &DEVICES,
        include_str!("../../../resources/presets/tags.json"),
    );
}

unsafe extern "C" fn entry_init(_path: *const c_char) -> bool {
    init();
    true
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn entry_factory(id: *const c_char) -> *const c_void {
    init();
    // SAFETY: the host passes a NUL-terminated ID or null.
    if !id.is_null() && unsafe { CStr::from_ptr(id) } == device_files::FACTORY_ID {
        return std::ptr::from_ref(&device_files::FACTORY).cast();
    }
    // SAFETY: as above.
    unsafe { zonus_device_sdk::clap_factory(id) }
}

/// What `zonus_device_sdk::export_devices!` exports, and this bundle's own factory beside it
/// ([`device_files`]).
#[unsafe(no_mangle)]
#[used]
pub static clap_entry: clap_plugin_entry_t = clap_plugin_entry_t {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_factory),
};

// A library built for the tests counts what a `process` allocates (the null tests' allocation
// guard, read by the testkit); the shipped one does not.
#[cfg(feature = "rt-guard")]
#[global_allocator]
static GUARD: zonus_device_sdk::rt_guard::RtGuardAlloc = zonus_device_sdk::rt_guard::RtGuardAlloc;
#[cfg(feature = "rt-guard")]
zonus_device_sdk::export_rt_guard!();

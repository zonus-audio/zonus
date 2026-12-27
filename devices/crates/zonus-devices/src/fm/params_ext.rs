//! FM Six's second-round parameters (FM Six 2), appended after the first
//! round's, and `PARAMS`, the two lists as one. `devices/tests/DeviceContractRust.inc` pins them.
//!
//! The repeated groups (a matrix slot, a modulation envelope) are written by a macro: `concat!` makes
//! their keys at compile time, which a loop in a `static` cannot.

use zonus_device_sdk::ParamSpec;

use super::params::{
    ALGO_MODES, ARP_DIVISIONS, ARP_MODIFIERS, ARP_RETRIGGERS, ARP_ROOTS, ARP_STEP_KINDS,
    ARP_TRANSPOSES, BASE, BASE_COUNT, CHARACTERS, CHORUS_MODES, COUNT, DELAY_COLOURS, DRIVE_MODES,
    FX_NAMES, FX_PLACES, MENV_LOOPS, OFF_ON, OP_WAVES_X, PHASER_STAGES, QUALITIES, REVERB_TYPES,
    ROTARY_SPEEDS, SEND_TAPS, SYNC_MODES, TREMOLO_SHAPES, TUNINGS,
};

/// Where a modulation comes from. Per-voice sources (the envelopes, velocity, key, random, the
/// arpeggiator's accent) reach only per-voice destinations; a global destination (an LFO's rate, an
/// effect, the morph) hears the global ones.
pub const MOD_SOURCES: [&str; 16] = [
    "None",
    "LFO 1",
    "LFO 2",
    "Mod Env 1",
    "Mod Env 2",
    "Velocity",
    "Key",
    "Mod Wheel",
    "Pressure",
    "Expression",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
    "Random",
    "Arp Accent",
];

/// What a modulation moves. At full amount and a full source: pitch and an operator's ratio a
/// twelve-semitone swing, a level twenty-four decibels, brightness eighteen, the cutoff six octaves,
/// feedback all seven steps, an LFO's rate and the envelopes' time three octaves, the rest their
/// whole range.
pub const MOD_DESTS: [&str; 33] = [
    "None",
    "Pitch",
    "OP1 Level",
    "OP2 Level",
    "OP3 Level",
    "OP4 Level",
    "OP5 Level",
    "OP6 Level",
    "OP1 Ratio",
    "OP2 Ratio",
    "OP3 Ratio",
    "OP4 Ratio",
    "OP5 Ratio",
    "OP6 Ratio",
    "Feedback",
    "Brightness",
    "Cutoff",
    "Resonance",
    "Pan",
    "Amp",
    "LFO 1 Rate",
    "LFO 2 Rate",
    "Env Time",
    "Drive",
    "Chorus Mix",
    "Flanger Mix",
    "Phaser Mix",
    "Tremolo Depth",
    "Delay Mix",
    "Reverb Mix",
    "Send Level",
    "Morph X",
    "Morph Y",
];

macro_rules! menv {
    ($n:literal) => {
        [
            ParamSpec::float(
                concat!("menv", $n, "atk"),
                concat!("Mod Env ", $n, " Attack"),
                0.0,
                10.0,
                0.01,
            )
            .with_step(0.001)
            .with_skew_centre(0.5)
            .with_unit("s"),
            ParamSpec::float(
                concat!("menv", $n, "dec"),
                concat!("Mod Env ", $n, " Decay"),
                0.0,
                10.0,
                0.3,
            )
            .with_step(0.001)
            .with_skew_centre(0.5)
            .with_unit("s"),
            ParamSpec::float(
                concat!("menv", $n, "sus"),
                concat!("Mod Env ", $n, " Sustain"),
                0.0,
                1.0,
                0.0,
            )
            .with_step(0.001),
            ParamSpec::float(
                concat!("menv", $n, "rel"),
                concat!("Mod Env ", $n, " Release"),
                0.0,
                10.0,
                0.3,
            )
            .with_step(0.001)
            .with_skew_centre(0.5)
            .with_unit("s"),
            ParamSpec::float(
                concat!("menv", $n, "curve"),
                concat!("Mod Env ", $n, " Curve"),
                -1.0,
                1.0,
                0.0,
            )
            .with_step(0.01),
            ParamSpec::choice(
                concat!("menv", $n, "loop"),
                concat!("Mod Env ", $n, " Loop"),
                &MENV_LOOPS,
                0,
            ),
        ]
    };
}

macro_rules! slot {
    ($n:literal) => {
        [
            ParamSpec::choice(
                concat!("mm", $n, "src"),
                concat!("Mod ", $n, " Source"),
                &MOD_SOURCES,
                0,
            ),
            ParamSpec::choice(
                concat!("mm", $n, "via"),
                concat!("Mod ", $n, " Via"),
                &MOD_SOURCES,
                0,
            ),
            ParamSpec::choice(
                concat!("mm", $n, "dst"),
                concat!("Mod ", $n, " Destination"),
                &MOD_DESTS,
                0,
            ),
            ParamSpec::float(
                concat!("mm", $n, "amt"),
                concat!("Mod ", $n, " Amount"),
                -1.0,
                1.0,
                0.0,
            )
            .with_step(0.001),
        ]
    };
}

macro_rules! macro_param {
    ($n:literal) => {
        ParamSpec::float(concat!("macro", $n), concat!("Macro ", $n), 0.0, 1.0, 0.0)
            .with_step(0.001)
    };
}

/// Phase C's module parameters, in the order `params.rs` numbers them.
const EFFECTS: [ParamSpec; 49] = [
    ParamSpec::choice("drvmode", "Drive Mode", &DRIVE_MODES, 0),
    ParamSpec::float("drvdrive", "Drive", 0.0, 36.0, 12.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("drvbias", "Drive Bias", -0.9, 0.9, 0.0).with_step(0.001),
    ParamSpec::float("drvbits", "Drive Lo-fi Bits", 1.0, 16.0, 8.0).with_step(0.01),
    ParamSpec::float("drvrate", "Drive Lo-fi Rate", 200.0, 48000.0, 8000.0)
        .with_step(1.0)
        .with_skew_centre(4000.0)
        .with_unit("Hz"),
    ParamSpec::float("drvmix", "Drive Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("drvout", "Drive Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("eqlowgain", "EQ Low Gain", -18.0, 18.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("eqlowfreq", "EQ Low Frequency", 20.0, 1000.0, 200.0)
        .with_step(1.0)
        .with_skew_centre(150.0)
        .with_unit("Hz"),
    ParamSpec::float("eqmidgain", "EQ Mid Gain", -18.0, 18.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("eqmidfreq", "EQ Mid Frequency", 100.0, 10000.0, 1000.0)
        .with_step(1.0)
        .with_skew_centre(1000.0)
        .with_unit("Hz"),
    ParamSpec::float("eqmidq", "EQ Mid Q", 0.3, 8.0, 1.0)
        .with_step(0.01)
        .with_skew_centre(1.0),
    ParamSpec::float("eqhighgain", "EQ High Gain", -18.0, 18.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("eqhighfreq", "EQ High Frequency", 1000.0, 20000.0, 6000.0)
        .with_step(1.0)
        .with_skew_centre(5000.0)
        .with_unit("Hz"),
    ParamSpec::float("compthr", "Compressor Threshold", -60.0, 0.0, -18.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("compratio", "Compressor Ratio", 1.0, 20.0, 4.0)
        .with_step(0.01)
        .with_skew_centre(4.0),
    ParamSpec::float("compatk", "Compressor Attack", 0.1, 200.0, 10.0)
        .with_step(0.01)
        .with_skew_centre(10.0)
        .with_unit("ms"),
    ParamSpec::float("comprel", "Compressor Release", 5.0, 1000.0, 100.0)
        .with_step(0.1)
        .with_skew_centre(100.0)
        .with_unit("ms"),
    ParamSpec::float("compmakeup", "Compressor Makeup", -12.0, 24.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("compmix", "Compressor Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::choice("chorusmode", "Chorus Mode", &CHORUS_MODES, 0),
    ParamSpec::float("flgmix", "Flanger Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("flgrate", "Flanger Rate", 0.02, 8.0, 0.4)
        .with_step(0.001)
        .with_skew_centre(0.5)
        .with_unit("Hz"),
    ParamSpec::float("flgdepth", "Flanger Depth", 0.0, 1.0, 0.7).with_step(0.001),
    ParamSpec::float("flgfb", "Flanger Feedback", -0.95, 0.95, 0.5).with_step(0.001),
    ParamSpec::float("flgwidth", "Flanger Width", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("phsmix", "Phaser Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("phsrate", "Phaser Rate", 0.02, 8.0, 0.35)
        .with_step(0.001)
        .with_skew_centre(0.5)
        .with_unit("Hz"),
    ParamSpec::float("phsdepth", "Phaser Depth", 0.0, 1.0, 0.8).with_step(0.001),
    ParamSpec::float("phscentre", "Phaser Centre", 200.0, 6000.0, 800.0)
        .with_step(1.0)
        .with_skew_centre(1000.0)
        .with_unit("Hz"),
    ParamSpec::float("phsfb", "Phaser Feedback", -0.9, 0.9, 0.4).with_step(0.001),
    ParamSpec::choice("phsstages", "Phaser Stages", &PHASER_STAGES, 0),
    ParamSpec::float("phswidth", "Phaser Width", 0.0, 1.0, 0.4).with_step(0.001),
    ParamSpec::float("trmdepth", "Tremolo Depth", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("trmrate", "Tremolo Rate", 0.05, 20.0, 5.0)
        .with_step(0.01)
        .with_skew_centre(4.0)
        .with_unit("Hz"),
    ParamSpec::choice("trmshape", "Tremolo Shape", &TREMOLO_SHAPES, 0),
    ParamSpec::float("trmstereo", "Tremolo Stereo Phase", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::choice("trmsync", "Tremolo Sync", &SYNC_MODES, 0),
    ParamSpec::float("rotmix", "Rotary Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::choice("rotspeed", "Rotary Speed", &ROTARY_SPEEDS, 1),
    ParamSpec::float("rotdoppler", "Rotary Doppler", 0.0, 1.0, 0.8).with_step(0.001),
    ParamSpec::float("rotbalance", "Rotary Balance", -1.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("rotwidth", "Rotary Mic Width", 0.0, 1.0, 0.7).with_step(0.001),
    ParamSpec::choice("delaycolour", "Delay Colour", &DELAY_COLOURS, 0),
    ParamSpec::float("delayoffset", "Delay Right Offset", -50.0, 50.0, 0.0)
        .with_step(0.1)
        .with_unit("%"),
    ParamSpec::float("delaytape", "Delay Tape Amount", 0.0, 1.0, 0.6).with_step(0.001),
    ParamSpec::choice("reverbtype", "Reverb Type", &REVERB_TYPES, 0),
    ParamSpec::float("reverbshift", "Reverb Shimmer Shift", -24.0, 24.0, 12.0)
        .with_step(1.0)
        .with_unit("st"),
    ParamSpec::float("reverbfb", "Reverb Shimmer Feedback", 0.0, 0.92, 0.55).with_step(0.001),
];

macro_rules! fx_slot {
    ($n:literal) => {
        ParamSpec::choice(
            concat!("fxslot", $n),
            concat!("Effect Slot ", $n),
            &FX_NAMES,
            $n - 1,
        )
    };
}

macro_rules! fx_bus {
    ($n:literal, $name:literal) => {
        ParamSpec::choice(
            concat!("fxbus", $n),
            concat!($name, " Place"),
            &FX_PLACES,
            0,
        )
    };
}

const ORDER: [ParamSpec; 25] = [
    fx_slot!(1),
    fx_slot!(2),
    fx_slot!(3),
    fx_slot!(4),
    fx_slot!(5),
    fx_slot!(6),
    fx_slot!(7),
    fx_slot!(8),
    fx_slot!(9),
    fx_slot!(10),
    fx_bus!(1, "Drive"),
    fx_bus!(2, "EQ"),
    fx_bus!(3, "Compressor"),
    fx_bus!(4, "Chorus"),
    fx_bus!(5, "Flanger"),
    fx_bus!(6, "Phaser"),
    fx_bus!(7, "Tremolo"),
    fx_bus!(8, "Rotary"),
    fx_bus!(9, "Delay"),
    fx_bus!(10, "Reverb"),
    ParamSpec::float("sendlevel", "Send Level", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::choice("sendtap", "Send Tap", &SEND_TAPS, 0),
    ParamSpec::float("sendreturn", "Send Return", -24.0, 6.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("sendlowcut", "Send Low Cut", 20.0, 1000.0, 20.0)
        .with_step(1.0)
        .with_skew_centre(150.0)
        .with_unit("Hz"),
    ParamSpec::float("sendduck", "Send Duck", 0.0, 1.0, 0.0).with_step(0.001),
];

/// Phase D: the arpeggiator, part of the preset and off by default.
const ARP: [ParamSpec; 19] = [
    ParamSpec::choice("arpon", "Arpeggiator", &OFF_ON, 0),
    ParamSpec::choice("arpdiv", "Arp Rate", &ARP_DIVISIONS, 3),
    ParamSpec::choice("arpdmod", "Arp Rate Mod", &ARP_MODIFIERS, 0),
    ParamSpec::choice("arpstyle", "Arp Style", &zonus_arp::pattern::STYLES, 0),
    ParamSpec::int("arpoct", "Arp Octaves", 1, 4, 1),
    ParamSpec::int("arpoffset", "Arp Offset", 0, 16, 0),
    ParamSpec::float("arpgate", "Arp Gate", 0.05, 0.98, 0.5).with_step(0.001),
    ParamSpec::float("arpswing", "Arp Swing", 0.25, 0.75, 0.5).with_step(0.001),
    ParamSpec::choice("arphold", "Arp Hold", &OFF_ON, 0),
    ParamSpec::choice("arpretrig", "Arp Retrigger", &ARP_RETRIGGERS, 1),
    ParamSpec::int("arpretrigbeats", "Arp Retrigger Beats", 1, 16, 4),
    ParamSpec::int("arprepeats", "Arp Repeats", 0, 16, 0),
    ParamSpec::choice("arptransmode", "Arp Transpose", &ARP_TRANSPOSES, 0),
    ParamSpec::int("arptransdist", "Arp Transpose Distance", -12, 12, 0),
    ParamSpec::int("arptranssteps", "Arp Transpose Steps", 1, 8, 1),
    ParamSpec::choice("arproot", "Arp Root", &ARP_ROOTS, 0),
    ParamSpec::float("arpveldecay", "Arp Velocity Decay", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::int("arpveltarget", "Arp Velocity Target", 1, 127, 40),
    ParamSpec::int("arplane", "Arp Lane Steps", 0, 16, 0),
];

macro_rules! lane_step {
    ($n:literal) => {
        [
            ParamSpec::choice(
                concat!("arpst", $n, "kind"),
                concat!("Arp Step ", $n),
                &ARP_STEP_KINDS,
                0,
            ),
            ParamSpec::float(
                concat!("arpst", $n, "level"),
                concat!("Arp Step ", $n, " Level"),
                0.0,
                1.0,
                0.8,
            )
            .with_step(0.001),
            ParamSpec::int(
                concat!("arpst", $n, "ratchet"),
                concat!("Arp Step ", $n, " Ratchet"),
                1,
                4,
                1,
            ),
            ParamSpec::int(
                concat!("arpst", $n, "oct"),
                concat!("Arp Step ", $n, " Octave"),
                -2,
                2,
                0,
            ),
        ]
    };
}

macro_rules! op_engine {
    ($kind:ident) => {
        [
            op_engine!(@ $kind, 1),
            op_engine!(@ $kind, 2),
            op_engine!(@ $kind, 3),
            op_engine!(@ $kind, 4),
            op_engine!(@ $kind, 5),
            op_engine!(@ $kind, 6),
        ]
    };
    (@ wave, $n:literal) => {
        ParamSpec::choice(
            concat!("op", $n, "wavex"),
            concat!("OP", $n, " Wave, Extended"),
            &OP_WAVES_X,
            0,
        )
    };
    (@ pan, $n:literal) => {
        ParamSpec::float(concat!("op", $n, "pan"), concat!("OP", $n, " Pan"), -1.0, 1.0, 0.0)
            .with_step(0.001)
    };
    (@ fb, $n:literal) => {
        ParamSpec::int(concat!("op", $n, "fb"), concat!("OP", $n, " Feedback"), 0, 7, 0)
    };
}

/// Phase E: the operators' extended waves, pans and own feedback, then quality, tone, character.
const ENGINE_GLOBAL: [ParamSpec; 3] = [
    ParamSpec::choice("quality", "Quality", &QUALITIES, 0),
    ParamSpec::float("tone", "Tone", 1000.0, 20000.0, 20000.0)
        .with_step(1.0)
        .with_skew_centre(5000.0)
        .with_unit("Hz"),
    ParamSpec::choice("character", "Character", &CHARACTERS, 0),
];

/// Phase F: the custom algorithm, the morph, MPE and the tuning. The morph's corners take each
/// parameter's own range and default (generated from the first round's list, then kept as code).
const DEPTH: [ParamSpec; 120] = [
    ParamSpec::choice("algomode", "Algorithm Mode", &ALGO_MODES, 0),
    ParamSpec::float("cm11", "Custom OP1 Feedback", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm12", "Custom OP2 to OP1", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm13", "Custom OP3 to OP1", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm14", "Custom OP4 to OP1", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm15", "Custom OP5 to OP1", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm16", "Custom OP6 to OP1", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm21", "Custom OP1 to OP2", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm22", "Custom OP2 Feedback", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm23", "Custom OP3 to OP2", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm24", "Custom OP4 to OP2", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm25", "Custom OP5 to OP2", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm26", "Custom OP6 to OP2", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm31", "Custom OP1 to OP3", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm32", "Custom OP2 to OP3", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm33", "Custom OP3 Feedback", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm34", "Custom OP4 to OP3", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm35", "Custom OP5 to OP3", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm36", "Custom OP6 to OP3", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm41", "Custom OP1 to OP4", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm42", "Custom OP2 to OP4", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm43", "Custom OP3 to OP4", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm44", "Custom OP4 Feedback", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm45", "Custom OP5 to OP4", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm46", "Custom OP6 to OP4", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm51", "Custom OP1 to OP5", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm52", "Custom OP2 to OP5", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm53", "Custom OP3 to OP5", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm54", "Custom OP4 to OP5", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm55", "Custom OP5 Feedback", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm56", "Custom OP6 to OP5", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm61", "Custom OP1 to OP6", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm62", "Custom OP2 to OP6", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm63", "Custom OP3 to OP6", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm64", "Custom OP4 to OP6", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm65", "Custom OP5 to OP6", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("cm66", "Custom OP6 Feedback", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("co1", "Custom OP1 Output", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("co2", "Custom OP2 Output", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("co3", "Custom OP3 Output", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("co4", "Custom OP4 Output", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("co5", "Custom OP5 Output", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("co6", "Custom OP6 Output", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphx", "Morph X", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphy", "Morph Y", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::int("morphbop1level", "Morph B OP1 Level", 0, 99, 99),
    ParamSpec::int("morphbop2level", "Morph B OP2 Level", 0, 99, 0),
    ParamSpec::int("morphbop3level", "Morph B OP3 Level", 0, 99, 0),
    ParamSpec::int("morphbop4level", "Morph B OP4 Level", 0, 99, 0),
    ParamSpec::int("morphbop5level", "Morph B OP5 Level", 0, 99, 0),
    ParamSpec::int("morphbop6level", "Morph B OP6 Level", 0, 99, 0),
    ParamSpec::int("morphbop1coarse", "Morph B OP1 Coarse", 0, 31, 1),
    ParamSpec::int("morphbop2coarse", "Morph B OP2 Coarse", 0, 31, 1),
    ParamSpec::int("morphbop3coarse", "Morph B OP3 Coarse", 0, 31, 1),
    ParamSpec::int("morphbop4coarse", "Morph B OP4 Coarse", 0, 31, 1),
    ParamSpec::int("morphbop5coarse", "Morph B OP5 Coarse", 0, 31, 1),
    ParamSpec::int("morphbop6coarse", "Morph B OP6 Coarse", 0, 31, 1),
    ParamSpec::int("morphbop1fine", "Morph B OP1 Fine", 0, 99, 0),
    ParamSpec::int("morphbop2fine", "Morph B OP2 Fine", 0, 99, 0),
    ParamSpec::int("morphbop3fine", "Morph B OP3 Fine", 0, 99, 0),
    ParamSpec::int("morphbop4fine", "Morph B OP4 Fine", 0, 99, 0),
    ParamSpec::int("morphbop5fine", "Morph B OP5 Fine", 0, 99, 0),
    ParamSpec::int("morphbop6fine", "Morph B OP6 Fine", 0, 99, 0),
    ParamSpec::int("morphbfeedback", "Morph B Feedback", 0, 7, 0),
    ParamSpec::float(
        "morphbfltcut",
        "Morph B Filter Cutoff",
        20.0,
        20000.0,
        8000.0,
    ),
    ParamSpec::float("morphbfltres", "Morph B Filter Resonance", 0.0, 1.0, 0.1).with_step(0.01),
    ParamSpec::float("morphbchorusmix", "Morph B Chorus Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphbdelaymix", "Morph B Delay Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphbreverbmix", "Morph B Reverb Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::int("morphcop1level", "Morph C OP1 Level", 0, 99, 99),
    ParamSpec::int("morphcop2level", "Morph C OP2 Level", 0, 99, 0),
    ParamSpec::int("morphcop3level", "Morph C OP3 Level", 0, 99, 0),
    ParamSpec::int("morphcop4level", "Morph C OP4 Level", 0, 99, 0),
    ParamSpec::int("morphcop5level", "Morph C OP5 Level", 0, 99, 0),
    ParamSpec::int("morphcop6level", "Morph C OP6 Level", 0, 99, 0),
    ParamSpec::int("morphcop1coarse", "Morph C OP1 Coarse", 0, 31, 1),
    ParamSpec::int("morphcop2coarse", "Morph C OP2 Coarse", 0, 31, 1),
    ParamSpec::int("morphcop3coarse", "Morph C OP3 Coarse", 0, 31, 1),
    ParamSpec::int("morphcop4coarse", "Morph C OP4 Coarse", 0, 31, 1),
    ParamSpec::int("morphcop5coarse", "Morph C OP5 Coarse", 0, 31, 1),
    ParamSpec::int("morphcop6coarse", "Morph C OP6 Coarse", 0, 31, 1),
    ParamSpec::int("morphcop1fine", "Morph C OP1 Fine", 0, 99, 0),
    ParamSpec::int("morphcop2fine", "Morph C OP2 Fine", 0, 99, 0),
    ParamSpec::int("morphcop3fine", "Morph C OP3 Fine", 0, 99, 0),
    ParamSpec::int("morphcop4fine", "Morph C OP4 Fine", 0, 99, 0),
    ParamSpec::int("morphcop5fine", "Morph C OP5 Fine", 0, 99, 0),
    ParamSpec::int("morphcop6fine", "Morph C OP6 Fine", 0, 99, 0),
    ParamSpec::int("morphcfeedback", "Morph C Feedback", 0, 7, 0),
    ParamSpec::float(
        "morphcfltcut",
        "Morph C Filter Cutoff",
        20.0,
        20000.0,
        8000.0,
    ),
    ParamSpec::float("morphcfltres", "Morph C Filter Resonance", 0.0, 1.0, 0.1).with_step(0.01),
    ParamSpec::float("morphcchorusmix", "Morph C Chorus Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphcdelaymix", "Morph C Delay Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphcreverbmix", "Morph C Reverb Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::int("morphdop1level", "Morph D OP1 Level", 0, 99, 99),
    ParamSpec::int("morphdop2level", "Morph D OP2 Level", 0, 99, 0),
    ParamSpec::int("morphdop3level", "Morph D OP3 Level", 0, 99, 0),
    ParamSpec::int("morphdop4level", "Morph D OP4 Level", 0, 99, 0),
    ParamSpec::int("morphdop5level", "Morph D OP5 Level", 0, 99, 0),
    ParamSpec::int("morphdop6level", "Morph D OP6 Level", 0, 99, 0),
    ParamSpec::int("morphdop1coarse", "Morph D OP1 Coarse", 0, 31, 1),
    ParamSpec::int("morphdop2coarse", "Morph D OP2 Coarse", 0, 31, 1),
    ParamSpec::int("morphdop3coarse", "Morph D OP3 Coarse", 0, 31, 1),
    ParamSpec::int("morphdop4coarse", "Morph D OP4 Coarse", 0, 31, 1),
    ParamSpec::int("morphdop5coarse", "Morph D OP5 Coarse", 0, 31, 1),
    ParamSpec::int("morphdop6coarse", "Morph D OP6 Coarse", 0, 31, 1),
    ParamSpec::int("morphdop1fine", "Morph D OP1 Fine", 0, 99, 0),
    ParamSpec::int("morphdop2fine", "Morph D OP2 Fine", 0, 99, 0),
    ParamSpec::int("morphdop3fine", "Morph D OP3 Fine", 0, 99, 0),
    ParamSpec::int("morphdop4fine", "Morph D OP4 Fine", 0, 99, 0),
    ParamSpec::int("morphdop5fine", "Morph D OP5 Fine", 0, 99, 0),
    ParamSpec::int("morphdop6fine", "Morph D OP6 Fine", 0, 99, 0),
    ParamSpec::int("morphdfeedback", "Morph D Feedback", 0, 7, 0),
    ParamSpec::float(
        "morphdfltcut",
        "Morph D Filter Cutoff",
        20.0,
        20000.0,
        8000.0,
    ),
    ParamSpec::float("morphdfltres", "Morph D Filter Resonance", 0.0, 1.0, 0.1).with_step(0.01),
    ParamSpec::float("morphdchorusmix", "Morph D Chorus Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphddelaymix", "Morph D Delay Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("morphdreverbmix", "Morph D Reverb Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::choice("mpe", "MPE", &OFF_ON, 0),
    ParamSpec::int("mpebend", "MPE Bend Range", 1, 96, 48),
    ParamSpec::choice("tuning", "Tuning", &TUNINGS, 0),
];

/// Copies `from` into `into` at `at`, in a constant: how the groups become one list.
const fn put<const N: usize, const M: usize>(
    mut into: [ParamSpec; N],
    at: usize,
    from: [ParamSpec; M],
) -> [ParamSpec; N] {
    let mut i = 0;
    while i < M {
        into[at + i] = from[i];
        i += 1;
    }
    into
}

const fn all() -> [ParamSpec; COUNT] {
    let mut out = [BASE[0]; COUNT];
    out = put(out, 0, BASE);
    let mut at = BASE_COUNT;
    out = put(
        out,
        at,
        [
            macro_param!(1),
            macro_param!(2),
            macro_param!(3),
            macro_param!(4),
        ],
    );
    at += 4;
    out = put(out, at, menv!(1));
    at += 6;
    out = put(out, at, menv!(2));
    at += 6;
    let slots = [
        slot!(1),
        slot!(2),
        slot!(3),
        slot!(4),
        slot!(5),
        slot!(6),
        slot!(7),
        slot!(8),
        slot!(9),
        slot!(10),
        slot!(11),
        slot!(12),
    ];
    let mut s = 0;
    while s < slots.len() {
        out = put(out, at, slots[s]);
        at += 4;
        s += 1;
    }
    out = put(out, at, EFFECTS);
    at += EFFECTS.len();
    out = put(out, at, ORDER);
    at += ORDER.len();
    out = put(out, at, ARP);
    at += ARP.len();
    let lane = [
        lane_step!(1),
        lane_step!(2),
        lane_step!(3),
        lane_step!(4),
        lane_step!(5),
        lane_step!(6),
        lane_step!(7),
        lane_step!(8),
        lane_step!(9),
        lane_step!(10),
        lane_step!(11),
        lane_step!(12),
        lane_step!(13),
        lane_step!(14),
        lane_step!(15),
        lane_step!(16),
    ];
    let mut k = 0;
    while k < lane.len() {
        out = put(out, at, lane[k]);
        at += 4;
        k += 1;
    }
    out = put(out, at, op_engine!(wave));
    at += 6;
    out = put(out, at, op_engine!(pan));
    at += 6;
    out = put(out, at, op_engine!(fb));
    at += 6;
    out = put(out, at, ENGINE_GLOBAL);
    at += 3;
    out = put(out, at, DEPTH);
    at += DEPTH.len();
    assert!(at == COUNT, "every parameter placed");
    out
}

pub static PARAMS: [ParamSpec; COUNT] = all();

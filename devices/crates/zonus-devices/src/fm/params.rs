//! FM Six's parameters in the order `devices/tests/DeviceContract.inc` pins, and where each sits.
//!
//! Written out rather than built by a loop: a `static` cannot concatenate a key at compile time, and
//! the contract test (the null test's parameter check) holds every id, name, range and default
//! against the C++ device, so a transposed entry cannot hide.

use zonus_device_sdk::ParamSpec;

use super::core::NUM_OPERATORS;

pub use super::params_ext::{MOD_DESTS, MOD_SOURCES, PARAMS};

pub const CURVES: [&str; 4] = ["-Lin", "-Exp", "+Exp", "+Lin"];

pub const MODES: [&str; 3] = ["Poly", "Mono", "Legato"];

// The globals, then each operator's block of `OP_STRIDE`.
pub const ALGO: usize = 0;
pub const FEEDBACK: usize = 1;
pub const OUTPUT: usize = 2;
pub const MODE: usize = 3;
pub const PORTA: usize = 4;
/// Pitch rate `n` (0..4) is `PITCH_EG + 2 * n`, its level the next.
pub const PITCH_EG: usize = 5;
pub const OP_FIRST: usize = 13;
pub const OP_STRIDE: usize = 19;
// Within an operator.
pub const LEVEL: usize = 0;
pub const COARSE: usize = 1;
pub const FINE: usize = 2;
pub const DETUNE: usize = 3;
/// Envelope rate `n` (0..4) is `EG + 2 * n`, its level the next.
pub const EG: usize = 4;
pub const RATE_SCALING: usize = 12;
pub const VELOCITY_SENS: usize = 13;
pub const BREAK_POINT: usize = 14;
pub const LEFT_DEPTH: usize = 15;
pub const RIGHT_DEPTH: usize = 16;
pub const LEFT_CURVE: usize = 17;
pub const RIGHT_CURVE: usize = 18;

/// The index of operator `op`'s (0..6) parameter `what`.
pub const fn op(op: usize, what: usize) -> usize {
    OP_FIRST + op * OP_STRIDE + what
}

/// The parameters the C++ device has: `DeviceContract.inc` pins them, and the null tests hold them.
pub const LEGACY_COUNT: usize = OP_FIRST + NUM_OPERATORS * OP_STRIDE;

// The Rust-only parameters, appended after the legacy ones (`devices/tests/DeviceContractRust.inc`
// pins them). Every one is off, or neutral, by default, so a legacy patch sounds as it always did.
// Phase 1, playability.
pub const BEND_RANGE: usize = LEGACY_COUNT;
pub const VEL_CURVE: usize = LEGACY_COUNT + 1;
pub const VOICES: usize = LEGACY_COUNT + 2;
pub const UNISON: usize = LEGACY_COUNT + 3;
pub const UNISON_DETUNE: usize = LEGACY_COUNT + 4;
pub const UNISON_SPREAD: usize = LEGACY_COUNT + 5;
pub const WHEEL_BRIGHT: usize = LEGACY_COUNT + 6;
pub const AFTER_BRIGHT: usize = LEGACY_COUNT + 7;

/// Where phase 1's parameters end and phase 2's begin.
const PHASE1_END: usize = LEGACY_COUNT + 8;

// Phase 2: modulation, filter, effects.
pub const LFO1_WAVE: usize = PHASE1_END + 0;
pub const LFO1_RATE: usize = PHASE1_END + 1;
pub const LFO1_FADE: usize = PHASE1_END + 2;
pub const LFO1_KEY: usize = PHASE1_END + 3;
pub const LFO1_PITCH: usize = PHASE1_END + 4;
pub const LFO1_AMP: usize = PHASE1_END + 5;
pub const LFO1_CUT: usize = PHASE1_END + 6;
pub const LFO1_BRIGHT: usize = PHASE1_END + 7;
pub const LFO2_WAVE: usize = PHASE1_END + 8;
pub const LFO2_RATE: usize = PHASE1_END + 9;
pub const LFO2_FADE: usize = PHASE1_END + 10;
pub const LFO2_KEY: usize = PHASE1_END + 11;
pub const LFO2_PITCH: usize = PHASE1_END + 12;
pub const LFO2_AMP: usize = PHASE1_END + 13;
pub const LFO2_CUT: usize = PHASE1_END + 14;
pub const LFO2_BRIGHT: usize = PHASE1_END + 15;
pub const WHEEL_VIBRATO: usize = PHASE1_END + 16;
pub const AFTER_VIBRATO: usize = PHASE1_END + 17;
pub const TRANSPOSE: usize = PHASE1_END + 18;
pub const OP1_AMS: usize = PHASE1_END + 19;
pub const OP2_AMS: usize = PHASE1_END + 20;
pub const OP3_AMS: usize = PHASE1_END + 21;
pub const OP4_AMS: usize = PHASE1_END + 22;
pub const OP5_AMS: usize = PHASE1_END + 23;
pub const OP6_AMS: usize = PHASE1_END + 24;
pub const OP1_WAVE: usize = PHASE1_END + 25;
pub const OP2_WAVE: usize = PHASE1_END + 26;
pub const OP3_WAVE: usize = PHASE1_END + 27;
pub const OP4_WAVE: usize = PHASE1_END + 28;
pub const OP5_WAVE: usize = PHASE1_END + 29;
pub const OP6_WAVE: usize = PHASE1_END + 30;
pub const OP1_FIXED: usize = PHASE1_END + 31;
pub const OP2_FIXED: usize = PHASE1_END + 32;
pub const OP3_FIXED: usize = PHASE1_END + 33;
pub const OP4_FIXED: usize = PHASE1_END + 34;
pub const OP5_FIXED: usize = PHASE1_END + 35;
pub const OP6_FIXED: usize = PHASE1_END + 36;
pub const OP1_FIXHZ: usize = PHASE1_END + 37;
pub const OP2_FIXHZ: usize = PHASE1_END + 38;
pub const OP3_FIXHZ: usize = PHASE1_END + 39;
pub const OP4_FIXHZ: usize = PHASE1_END + 40;
pub const OP5_FIXHZ: usize = PHASE1_END + 41;
pub const OP6_FIXHZ: usize = PHASE1_END + 42;
pub const FLT_MODE: usize = PHASE1_END + 43;
pub const FLT_CUT: usize = PHASE1_END + 44;
pub const FLT_RES: usize = PHASE1_END + 45;
pub const FLT_KEY: usize = PHASE1_END + 46;
pub const FLT_ENV: usize = PHASE1_END + 47;
pub const FLT_ATK: usize = PHASE1_END + 48;
pub const FLT_DEC: usize = PHASE1_END + 49;
pub const FLT_SUS: usize = PHASE1_END + 50;
pub const FLT_REL: usize = PHASE1_END + 51;
pub const FLT_VEL: usize = PHASE1_END + 52;
pub const FLT_WHEEL: usize = PHASE1_END + 53;
pub const CHORUS_MIX: usize = PHASE1_END + 54;
pub const CHORUS_RATE: usize = PHASE1_END + 55;
pub const CHORUS_DEPTH: usize = PHASE1_END + 56;
pub const CHORUS_WIDTH: usize = PHASE1_END + 57;
pub const DELAY_MIX: usize = PHASE1_END + 58;
pub const DELAY_TIME: usize = PHASE1_END + 59;
pub const DELAY_FB: usize = PHASE1_END + 60;
pub const DELAY_MODE: usize = PHASE1_END + 61;
pub const DELAY_LC: usize = PHASE1_END + 62;
pub const DELAY_HC: usize = PHASE1_END + 63;
pub const REVERB_MIX: usize = PHASE1_END + 64;
pub const REVERB_SIZE: usize = PHASE1_END + 65;
pub const REVERB_DECAY: usize = PHASE1_END + 66;
pub const REVERB_DAMP: usize = PHASE1_END + 67;
pub const REVERB_PRE: usize = PHASE1_END + 68;
pub const REVERB_WIDTH: usize = PHASE1_END + 69;

// Phase 3: operator mute (the editor's M and S).
pub const OP1_MUTE: usize = PHASE1_END + 70;

// Tempo sync: a note value in place of the LFO's rate or the delay's time, from the host's tempo.
pub const LFO1_SYNC: usize = PHASE1_END + 76;
pub const LFO2_SYNC: usize = PHASE1_END + 77;
pub const DELAY_SYNC: usize = PHASE1_END + 78;

// Every operator's attack and release at once: a multiplier on the time of envelope stage 1 and of
// stage 4 of all six (1 is the time the rates say).
pub const EG_ATTACK: usize = PHASE1_END + 79;
pub const EG_RELEASE: usize = PHASE1_END + 80;

/// The parameters of the first round, written out below; the second round's follow in
/// `params_ext.rs`, and `PARAMS` is the two together.
pub const BASE_COUNT: usize = PHASE1_END + 81;

// The second round (FM Six 2), phase B: four macros, two modulation envelopes, a modulation matrix.
pub const MACRO1: usize = BASE_COUNT;
pub const MACROS: usize = 4;
/// Modulation envelope `n` (0, 1): its attack, decay, sustain, release, curve and loop, in that order.
pub const MENV1: usize = MACRO1 + MACROS;
pub const MENV_STRIDE: usize = 6;
pub const MENV_ATK: usize = 0;
pub const MENV_DEC: usize = 1;
pub const MENV_SUS: usize = 2;
pub const MENV_REL: usize = 3;
pub const MENV_CURVE: usize = 4;
pub const MENV_LOOP: usize = 5;
/// Matrix slot `n` (0..12): its source, via, destination and amount, in that order.
pub const MM1: usize = MENV1 + 2 * MENV_STRIDE;
pub const MM_SLOTS: usize = 12;
pub const MM_STRIDE: usize = 4;
pub const MM_SRC: usize = 0;
pub const MM_VIA: usize = 1;
pub const MM_DST: usize = 2;
pub const MM_AMT: usize = 3;
pub const PHASE_B_END: usize = MM1 + MM_SLOTS * MM_STRIDE;

// Phase C, the effects: each module's own parameters (a module is on while its amount is above
// zero), then the order (ten slots, each naming a module), each module's place (Insert or Send) and
// the send bus.
pub const DRV_MODE: usize = PHASE_B_END + 0;
pub const DRV_DRIVE: usize = PHASE_B_END + 1;
pub const DRV_BIAS: usize = PHASE_B_END + 2;
pub const DRV_BITS: usize = PHASE_B_END + 3;
pub const DRV_RATE: usize = PHASE_B_END + 4;
pub const DRV_MIX: usize = PHASE_B_END + 5;
pub const DRV_OUT: usize = PHASE_B_END + 6;
pub const EQ_LOW_GAIN: usize = PHASE_B_END + 7;
pub const EQ_LOW_FREQ: usize = PHASE_B_END + 8;
pub const EQ_MID_GAIN: usize = PHASE_B_END + 9;
pub const EQ_MID_FREQ: usize = PHASE_B_END + 10;
pub const EQ_MID_Q: usize = PHASE_B_END + 11;
pub const EQ_HIGH_GAIN: usize = PHASE_B_END + 12;
pub const EQ_HIGH_FREQ: usize = PHASE_B_END + 13;
pub const CMP_THR: usize = PHASE_B_END + 14;
pub const CMP_RATIO: usize = PHASE_B_END + 15;
pub const CMP_ATK: usize = PHASE_B_END + 16;
pub const CMP_REL: usize = PHASE_B_END + 17;
pub const CMP_MAKEUP: usize = PHASE_B_END + 18;
pub const CMP_MIX: usize = PHASE_B_END + 19;
pub const CHORUS_MODE: usize = PHASE_B_END + 20;
pub const FLG_MIX: usize = PHASE_B_END + 21;
pub const FLG_RATE: usize = PHASE_B_END + 22;
pub const FLG_DEPTH: usize = PHASE_B_END + 23;
pub const FLG_FB: usize = PHASE_B_END + 24;
pub const FLG_WIDTH: usize = PHASE_B_END + 25;
pub const PHS_MIX: usize = PHASE_B_END + 26;
pub const PHS_RATE: usize = PHASE_B_END + 27;
pub const PHS_DEPTH: usize = PHASE_B_END + 28;
pub const PHS_CENTRE: usize = PHASE_B_END + 29;
pub const PHS_FB: usize = PHASE_B_END + 30;
pub const PHS_STAGES: usize = PHASE_B_END + 31;
pub const PHS_WIDTH: usize = PHASE_B_END + 32;
pub const TRM_DEPTH: usize = PHASE_B_END + 33;
pub const TRM_RATE: usize = PHASE_B_END + 34;
pub const TRM_SHAPE: usize = PHASE_B_END + 35;
pub const TRM_STEREO: usize = PHASE_B_END + 36;
pub const TRM_SYNC: usize = PHASE_B_END + 37;
pub const ROT_MIX: usize = PHASE_B_END + 38;
pub const ROT_SPEED: usize = PHASE_B_END + 39;
pub const ROT_DOPPLER: usize = PHASE_B_END + 40;
pub const ROT_BALANCE: usize = PHASE_B_END + 41;
pub const ROT_WIDTH: usize = PHASE_B_END + 42;
pub const DELAY_COLOUR: usize = PHASE_B_END + 43;
pub const DELAY_OFFSET: usize = PHASE_B_END + 44;
pub const DELAY_TAPE: usize = PHASE_B_END + 45;
pub const REVERB_TYPE: usize = PHASE_B_END + 46;
pub const REVERB_SHIFT: usize = PHASE_B_END + 47;
pub const REVERB_FB: usize = PHASE_B_END + 48;
/// Slot `n` of the chain names the module that runs `n`th.
pub const FX_SLOT1: usize = PHASE_B_END + 49;
/// Module `m`'s place: Insert (in the chain) or Send (on the bus).
pub const FX_BUS1: usize = FX_SLOT1 + FX_MODULES;
pub const SEND_LEVEL: usize = FX_BUS1 + FX_MODULES;
pub const SEND_TAP: usize = SEND_LEVEL + 1;
pub const SEND_RETURN: usize = SEND_LEVEL + 2;
pub const SEND_LOWCUT: usize = SEND_LEVEL + 3;
pub const SEND_DUCK: usize = SEND_LEVEL + 4;
pub const PHASE_C_END: usize = SEND_LEVEL + 5;

pub const FX_MODULES: usize = 10;
/// The modules, in their default order: how a sound is dressed, the chorus, delay and reverb in the
/// order they always ran.
pub const FX_NAMES: [&str; FX_MODULES] = [
    "Drive",
    "EQ",
    "Compressor",
    "Chorus",
    "Flanger",
    "Phaser",
    "Tremolo",
    "Rotary",
    "Delay",
    "Reverb",
];
pub const DRIVE_MODES: [&str; 6] = ["Soft", "Tube", "Overdrive", "Fuzz", "Fold", "Lo-fi"];
pub const CHORUS_MODES: [&str; 2] = ["Chorus", "Ensemble"];
pub const PHASER_STAGES: [&str; 4] = ["4", "6", "8", "12"];
pub const TREMOLO_SHAPES: [&str; 5] = ["Sine", "Triangle", "Square", "Saw Down", "Saw Up"];
pub const ROTARY_SPEEDS: [&str; 3] = ["Stop", "Slow", "Fast"];
pub const DELAY_COLOURS: [&str; 3] = ["Clean", "Dual", "Tape"];
pub const REVERB_TYPES: [&str; 4] = ["Plate", "Hall", "Room", "Shimmer"];
pub const FX_PLACES: [&str; 2] = ["Insert", "Send"];
pub const SEND_TAPS: [&str; 2] = ["Post", "Pre"];

// Phase D, the arpeggiator: its settings, then the step lane's sixteen steps of four.
pub const ARP_ON: usize = PHASE_C_END + 0;
pub const ARP_DIV: usize = PHASE_C_END + 1;
pub const ARP_DMOD: usize = PHASE_C_END + 2;
pub const ARP_STYLE: usize = PHASE_C_END + 3;
pub const ARP_OCT: usize = PHASE_C_END + 4;
pub const ARP_OFFSET: usize = PHASE_C_END + 5;
pub const ARP_GATE: usize = PHASE_C_END + 6;
pub const ARP_SWING: usize = PHASE_C_END + 7;
pub const ARP_HOLD: usize = PHASE_C_END + 8;
pub const ARP_RETRIG: usize = PHASE_C_END + 9;
pub const ARP_RETRIG_BEATS: usize = PHASE_C_END + 10;
pub const ARP_REPEATS: usize = PHASE_C_END + 11;
pub const ARP_TRANS_MODE: usize = PHASE_C_END + 12;
pub const ARP_TRANS_DIST: usize = PHASE_C_END + 13;
pub const ARP_TRANS_STEPS: usize = PHASE_C_END + 14;
pub const ARP_ROOT: usize = PHASE_C_END + 15;
pub const ARP_VEL_DECAY: usize = PHASE_C_END + 16;
pub const ARP_VEL_TARGET: usize = PHASE_C_END + 17;
pub const ARP_LANE: usize = PHASE_C_END + 18;
/// Lane step `n` (0..16): its kind, level, ratchet and octave, in that order.
pub const ARP_STEP1: usize = PHASE_C_END + 19;
pub const ARP_STEP_STRIDE: usize = 4;
pub const PHASE_D_END: usize = ARP_STEP1 + 16 * ARP_STEP_STRIDE;

pub const ARP_DIVISIONS: [&str; 6] = ["1/1", "1/2", "1/4", "1/8", "1/16", "1/32"];
pub const ARP_MODIFIERS: [&str; 3] = ["Straight", "Dotted", "Triplet"];
pub const ARP_RETRIGGERS: [&str; 3] = ["Off", "Note", "Beat"];
pub const ARP_TRANSPOSES: [&str; 4] = ["Off", "Shift", "Major", "Minor"];
pub const ARP_ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
pub const ARP_STEP_KINDS: [&str; 3] = ["On", "Rest", "Tie"];
pub const OFF_ON: [&str; 2] = ["Off", "On"];

// Phase E, the engine: each operator's extended wave, pan and own feedback; then the quality
// (oversampling), the tone and the character.
pub const OP1_WAVEX: usize = PHASE_D_END;
pub const OP1_PAN: usize = OP1_WAVEX + 6;
pub const OP1_FB: usize = OP1_PAN + 6;
pub const QUALITY: usize = OP1_FB + 6;
pub const TONE: usize = QUALITY + 1;
pub const CHARACTER: usize = QUALITY + 2;
pub const PHASE_E_END: usize = QUALITY + 3;

/// "DX" leaves the operator's first-round wave in charge; the rest replace it.
pub const OP_WAVES_X: [&str; 9] = [
    "DX",
    "Half Double",
    "Abs Double",
    "Quarter",
    "Quarter Double",
    "Saw",
    "Square",
    "Triangle",
    "Noise",
];
pub const QUALITIES: [&str; 3] = ["Eco", "High 2x", "Ultra 4x"];
pub const CHARACTERS: [&str; 2] = ["Clean", "Vintage"];

// Phase F, depth: a custom algorithm (who modulates whom and how much, each operator's own feedback
// on the diagonal, and each one's level at the output), the morph (an XY position and the corners
// B, C and D of the timbre set; A is the patch itself), MPE and the tuning.
pub const ALGO_MODE: usize = PHASE_E_END;
/// The amount operator `from` (0..6) modulates operator `to` by: `CUSTOM1 + to * 6 + from`.
pub const CUSTOM1: usize = ALGO_MODE + 1;
/// Operator `n`'s level at the output in the custom algorithm.
pub const CUSTOM_OUT1: usize = CUSTOM1 + 36;
pub const MORPH_X: usize = CUSTOM_OUT1 + 6;
pub const MORPH_Y: usize = MORPH_X + 1;
/// Corner `c` (0 B, 1 C, 2 D) of morph parameter `k`: `MORPH_B1 + c * MORPH_SET.len() + k`.
pub const MORPH_B1: usize = MORPH_Y + 1;
pub const MPE: usize = MORPH_B1 + 3 * MORPH_SET.len();
pub const MPE_BEND: usize = MPE + 1;
pub const TUNING: usize = MPE + 2;
pub const PHASE_F_END: usize = TUNING + 1;

/// What the morph moves: the timbre and the space, not the playing.
pub const MORPH_SET: [usize; 24] = [
    OP_FIRST + LEVEL,
    OP_FIRST + OP_STRIDE + LEVEL,
    OP_FIRST + 2 * OP_STRIDE + LEVEL,
    OP_FIRST + 3 * OP_STRIDE + LEVEL,
    OP_FIRST + 4 * OP_STRIDE + LEVEL,
    OP_FIRST + 5 * OP_STRIDE + LEVEL,
    OP_FIRST + COARSE,
    OP_FIRST + OP_STRIDE + COARSE,
    OP_FIRST + 2 * OP_STRIDE + COARSE,
    OP_FIRST + 3 * OP_STRIDE + COARSE,
    OP_FIRST + 4 * OP_STRIDE + COARSE,
    OP_FIRST + 5 * OP_STRIDE + COARSE,
    OP_FIRST + FINE,
    OP_FIRST + OP_STRIDE + FINE,
    OP_FIRST + 2 * OP_STRIDE + FINE,
    OP_FIRST + 3 * OP_STRIDE + FINE,
    OP_FIRST + 4 * OP_STRIDE + FINE,
    OP_FIRST + 5 * OP_STRIDE + FINE,
    FEEDBACK,
    FLT_CUT,
    FLT_RES,
    CHORUS_MIX,
    DELAY_MIX,
    REVERB_MIX,
];
pub const ALGO_MODES: [&str; 2] = ["Preset", "Custom"];
pub const TUNINGS: [&str; 2] = ["Equal", "MTS-ESP"];

pub const COUNT: usize = PHASE_F_END;

pub const MENV_LOOPS: [&str; 2] = ["Off", "Loop"];
/// `Free` (the rate or time knob rules), then the note values; `SYNC_BEATS` is each one's length in
/// quarter notes.
pub const SYNC_MODES: [&str; 15] = [
    "Free", "2/1", "1/1", "1/2", "1/4", "1/8", "1/16", "1/32", "1/2.", "1/4.", "1/8.", "1/4T",
    "1/8T", "1/16T", "1/32T",
];
pub const SYNC_BEATS: [f64; 15] = [
    0.0,
    8.0,
    4.0,
    2.0,
    1.0,
    0.5,
    0.25,
    0.125,
    3.0,
    1.5,
    0.75,
    2.0 / 3.0,
    1.0 / 3.0,
    1.0 / 6.0,
    1.0 / 12.0,
];
pub const OP_MUTE_MODES: [&str; 2] = ["On", "Muted"];

pub const LFO_WAVES: [&str; 5] = ["Sine", "Triangle", "Saw", "Square", "S&H"];
pub const LFO_RETRIGGER: [&str; 2] = ["Free", "Key"];
pub const OP_WAVES: [&str; 4] = ["Sine", "Half", "Abs", "Double"];
pub const OP_FREQ_MODES: [&str; 2] = ["Ratio", "Fixed"];
pub const FILTER_MODES: [&str; 5] = ["Off", "LP12", "LP24", "HP", "BP"];
pub const DELAY_MODES: [&str; 2] = ["Stereo", "Ping-Pong"];

pub const VEL_CURVES: [&str; 3] = ["Linear", "Soft", "Hard"];
/// The voice counts the `VOICES` choice offers, by index.
pub const VOICE_COUNTS: [usize; 3] = [8, 16, 32];

// A constant, not a static: the const fn that builds `PARAMS` reads it, and only that.
#[allow(clippy::large_const_arrays)]
pub(super) const BASE: [ParamSpec; BASE_COUNT] = [
    ParamSpec::int("algo", "Algorithm", 1, 32, 1),
    ParamSpec::int("feedback", "Feedback", 0, 7, 0),
    ParamSpec::float("output", "Output", 0.0, 2.0, 0.7).with_step(0.0001),
    ParamSpec::choice("mode", "Mode", &["Poly", "Mono", "Legato"], 0),
    ParamSpec::int("porta", "Portamento", 0, 99, 0),
    ParamSpec::int("pr1", "Pitch Rate 1", 0, 99, 99),
    ParamSpec::int("pl1", "Pitch Level 1", 0, 99, 50),
    ParamSpec::int("pr2", "Pitch Rate 2", 0, 99, 99),
    ParamSpec::int("pl2", "Pitch Level 2", 0, 99, 50),
    ParamSpec::int("pr3", "Pitch Rate 3", 0, 99, 99),
    ParamSpec::int("pl3", "Pitch Level 3", 0, 99, 50),
    ParamSpec::int("pr4", "Pitch Rate 4", 0, 99, 99),
    ParamSpec::int("pl4", "Pitch Level 4", 0, 99, 50),
    ParamSpec::int("op1level", "OP1 Level", 0, 99, 99),
    ParamSpec::int("op1coarse", "OP1 Coarse", 0, 31, 1),
    ParamSpec::int("op1fine", "OP1 Fine", 0, 99, 0),
    ParamSpec::int("op1detune", "OP1 Detune", 0, 14, 7),
    ParamSpec::int("op1r1", "OP1 Rate 1", 0, 99, 99),
    ParamSpec::int("op1l1", "OP1 Level 1", 0, 99, 99),
    ParamSpec::int("op1r2", "OP1 Rate 2", 0, 99, 99),
    ParamSpec::int("op1l2", "OP1 Level 2", 0, 99, 99),
    ParamSpec::int("op1r3", "OP1 Rate 3", 0, 99, 99),
    ParamSpec::int("op1l3", "OP1 Level 3", 0, 99, 99),
    ParamSpec::int("op1r4", "OP1 Rate 4", 0, 99, 99),
    ParamSpec::int("op1l4", "OP1 Level 4", 0, 99, 0),
    ParamSpec::int("op1rs", "OP1 Rate Scaling", 0, 7, 0),
    ParamSpec::int("op1vs", "OP1 Velocity Sens", 0, 7, 0),
    ParamSpec::int("op1bp", "OP1 Break Point", 21, 108, 60),
    ParamSpec::int("op1ld", "OP1 Left Depth", 0, 99, 0),
    ParamSpec::int("op1rd", "OP1 Right Depth", 0, 99, 0),
    ParamSpec::choice("op1lc", "OP1 Left Curve", &CURVES, 0),
    ParamSpec::choice("op1rc", "OP1 Right Curve", &CURVES, 0),
    ParamSpec::int("op2level", "OP2 Level", 0, 99, 0),
    ParamSpec::int("op2coarse", "OP2 Coarse", 0, 31, 1),
    ParamSpec::int("op2fine", "OP2 Fine", 0, 99, 0),
    ParamSpec::int("op2detune", "OP2 Detune", 0, 14, 7),
    ParamSpec::int("op2r1", "OP2 Rate 1", 0, 99, 99),
    ParamSpec::int("op2l1", "OP2 Level 1", 0, 99, 99),
    ParamSpec::int("op2r2", "OP2 Rate 2", 0, 99, 99),
    ParamSpec::int("op2l2", "OP2 Level 2", 0, 99, 99),
    ParamSpec::int("op2r3", "OP2 Rate 3", 0, 99, 99),
    ParamSpec::int("op2l3", "OP2 Level 3", 0, 99, 99),
    ParamSpec::int("op2r4", "OP2 Rate 4", 0, 99, 99),
    ParamSpec::int("op2l4", "OP2 Level 4", 0, 99, 0),
    ParamSpec::int("op2rs", "OP2 Rate Scaling", 0, 7, 0),
    ParamSpec::int("op2vs", "OP2 Velocity Sens", 0, 7, 0),
    ParamSpec::int("op2bp", "OP2 Break Point", 21, 108, 60),
    ParamSpec::int("op2ld", "OP2 Left Depth", 0, 99, 0),
    ParamSpec::int("op2rd", "OP2 Right Depth", 0, 99, 0),
    ParamSpec::choice("op2lc", "OP2 Left Curve", &CURVES, 0),
    ParamSpec::choice("op2rc", "OP2 Right Curve", &CURVES, 0),
    ParamSpec::int("op3level", "OP3 Level", 0, 99, 0),
    ParamSpec::int("op3coarse", "OP3 Coarse", 0, 31, 1),
    ParamSpec::int("op3fine", "OP3 Fine", 0, 99, 0),
    ParamSpec::int("op3detune", "OP3 Detune", 0, 14, 7),
    ParamSpec::int("op3r1", "OP3 Rate 1", 0, 99, 99),
    ParamSpec::int("op3l1", "OP3 Level 1", 0, 99, 99),
    ParamSpec::int("op3r2", "OP3 Rate 2", 0, 99, 99),
    ParamSpec::int("op3l2", "OP3 Level 2", 0, 99, 99),
    ParamSpec::int("op3r3", "OP3 Rate 3", 0, 99, 99),
    ParamSpec::int("op3l3", "OP3 Level 3", 0, 99, 99),
    ParamSpec::int("op3r4", "OP3 Rate 4", 0, 99, 99),
    ParamSpec::int("op3l4", "OP3 Level 4", 0, 99, 0),
    ParamSpec::int("op3rs", "OP3 Rate Scaling", 0, 7, 0),
    ParamSpec::int("op3vs", "OP3 Velocity Sens", 0, 7, 0),
    ParamSpec::int("op3bp", "OP3 Break Point", 21, 108, 60),
    ParamSpec::int("op3ld", "OP3 Left Depth", 0, 99, 0),
    ParamSpec::int("op3rd", "OP3 Right Depth", 0, 99, 0),
    ParamSpec::choice("op3lc", "OP3 Left Curve", &CURVES, 0),
    ParamSpec::choice("op3rc", "OP3 Right Curve", &CURVES, 0),
    ParamSpec::int("op4level", "OP4 Level", 0, 99, 0),
    ParamSpec::int("op4coarse", "OP4 Coarse", 0, 31, 1),
    ParamSpec::int("op4fine", "OP4 Fine", 0, 99, 0),
    ParamSpec::int("op4detune", "OP4 Detune", 0, 14, 7),
    ParamSpec::int("op4r1", "OP4 Rate 1", 0, 99, 99),
    ParamSpec::int("op4l1", "OP4 Level 1", 0, 99, 99),
    ParamSpec::int("op4r2", "OP4 Rate 2", 0, 99, 99),
    ParamSpec::int("op4l2", "OP4 Level 2", 0, 99, 99),
    ParamSpec::int("op4r3", "OP4 Rate 3", 0, 99, 99),
    ParamSpec::int("op4l3", "OP4 Level 3", 0, 99, 99),
    ParamSpec::int("op4r4", "OP4 Rate 4", 0, 99, 99),
    ParamSpec::int("op4l4", "OP4 Level 4", 0, 99, 0),
    ParamSpec::int("op4rs", "OP4 Rate Scaling", 0, 7, 0),
    ParamSpec::int("op4vs", "OP4 Velocity Sens", 0, 7, 0),
    ParamSpec::int("op4bp", "OP4 Break Point", 21, 108, 60),
    ParamSpec::int("op4ld", "OP4 Left Depth", 0, 99, 0),
    ParamSpec::int("op4rd", "OP4 Right Depth", 0, 99, 0),
    ParamSpec::choice("op4lc", "OP4 Left Curve", &CURVES, 0),
    ParamSpec::choice("op4rc", "OP4 Right Curve", &CURVES, 0),
    ParamSpec::int("op5level", "OP5 Level", 0, 99, 0),
    ParamSpec::int("op5coarse", "OP5 Coarse", 0, 31, 1),
    ParamSpec::int("op5fine", "OP5 Fine", 0, 99, 0),
    ParamSpec::int("op5detune", "OP5 Detune", 0, 14, 7),
    ParamSpec::int("op5r1", "OP5 Rate 1", 0, 99, 99),
    ParamSpec::int("op5l1", "OP5 Level 1", 0, 99, 99),
    ParamSpec::int("op5r2", "OP5 Rate 2", 0, 99, 99),
    ParamSpec::int("op5l2", "OP5 Level 2", 0, 99, 99),
    ParamSpec::int("op5r3", "OP5 Rate 3", 0, 99, 99),
    ParamSpec::int("op5l3", "OP5 Level 3", 0, 99, 99),
    ParamSpec::int("op5r4", "OP5 Rate 4", 0, 99, 99),
    ParamSpec::int("op5l4", "OP5 Level 4", 0, 99, 0),
    ParamSpec::int("op5rs", "OP5 Rate Scaling", 0, 7, 0),
    ParamSpec::int("op5vs", "OP5 Velocity Sens", 0, 7, 0),
    ParamSpec::int("op5bp", "OP5 Break Point", 21, 108, 60),
    ParamSpec::int("op5ld", "OP5 Left Depth", 0, 99, 0),
    ParamSpec::int("op5rd", "OP5 Right Depth", 0, 99, 0),
    ParamSpec::choice("op5lc", "OP5 Left Curve", &CURVES, 0),
    ParamSpec::choice("op5rc", "OP5 Right Curve", &CURVES, 0),
    ParamSpec::int("op6level", "OP6 Level", 0, 99, 0),
    ParamSpec::int("op6coarse", "OP6 Coarse", 0, 31, 1),
    ParamSpec::int("op6fine", "OP6 Fine", 0, 99, 0),
    ParamSpec::int("op6detune", "OP6 Detune", 0, 14, 7),
    ParamSpec::int("op6r1", "OP6 Rate 1", 0, 99, 99),
    ParamSpec::int("op6l1", "OP6 Level 1", 0, 99, 99),
    ParamSpec::int("op6r2", "OP6 Rate 2", 0, 99, 99),
    ParamSpec::int("op6l2", "OP6 Level 2", 0, 99, 99),
    ParamSpec::int("op6r3", "OP6 Rate 3", 0, 99, 99),
    ParamSpec::int("op6l3", "OP6 Level 3", 0, 99, 99),
    ParamSpec::int("op6r4", "OP6 Rate 4", 0, 99, 99),
    ParamSpec::int("op6l4", "OP6 Level 4", 0, 99, 0),
    ParamSpec::int("op6rs", "OP6 Rate Scaling", 0, 7, 0),
    ParamSpec::int("op6vs", "OP6 Velocity Sens", 0, 7, 0),
    ParamSpec::int("op6bp", "OP6 Break Point", 21, 108, 60),
    ParamSpec::int("op6ld", "OP6 Left Depth", 0, 99, 0),
    ParamSpec::int("op6rd", "OP6 Right Depth", 0, 99, 0),
    ParamSpec::choice("op6lc", "OP6 Left Curve", &CURVES, 0),
    ParamSpec::choice("op6rc", "OP6 Right Curve", &CURVES, 0),
    ParamSpec::int("bendrange", "Bend Range", 0, 24, 2),
    ParamSpec::choice("velcurve", "Velocity Curve", &VEL_CURVES, 0),
    ParamSpec::choice("voices", "Voices", &["8", "16", "32"], 1),
    ParamSpec::int("unison", "Unison", 1, 8, 1),
    ParamSpec::float("unidetune", "Unison Detune", 0.0, 100.0, 12.0)
        .with_step(0.1)
        .with_unit("ct"),
    ParamSpec::float("unispread", "Unison Spread", 0.0, 1.0, 0.7).with_step(0.01),
    ParamSpec::int("mwbright", "Mod Wheel Brightness", 0, 99, 0),
    ParamSpec::int("atbright", "Aftertouch Brightness", 0, 99, 0),
    ParamSpec::choice("lfo1wave", "LFO 1 Wave", &LFO_WAVES, 0),
    ParamSpec::float("lfo1rate", "LFO 1 Rate", 0.05, 30.0, 5.0)
        .with_step(0.01)
        .with_skew_centre(3.0)
        .with_unit("Hz"),
    ParamSpec::float("lfo1fade", "LFO 1 Fade In", 0.0, 10.0, 0.0)
        .with_step(0.01)
        .with_skew_centre(1.0)
        .with_unit("s"),
    ParamSpec::choice("lfo1key", "LFO 1 Retrigger", &LFO_RETRIGGER, 0),
    ParamSpec::float("lfo1pitch", "LFO 1 Pitch", 0.0, 12.0, 0.0)
        .with_step(0.01)
        .with_unit("st"),
    ParamSpec::float("lfo1amp", "LFO 1 Amplitude", 0.0, 1.0, 0.0).with_step(0.01),
    ParamSpec::float("lfo1cut", "LFO 1 Cutoff", 0.0, 4.0, 0.0)
        .with_step(0.01)
        .with_unit("oct"),
    ParamSpec::int("lfo1bright", "LFO 1 Brightness", 0, 99, 0),
    ParamSpec::choice("lfo2wave", "LFO 2 Wave", &LFO_WAVES, 0),
    ParamSpec::float("lfo2rate", "LFO 2 Rate", 0.05, 30.0, 0.5)
        .with_step(0.01)
        .with_skew_centre(3.0)
        .with_unit("Hz"),
    ParamSpec::float("lfo2fade", "LFO 2 Fade In", 0.0, 10.0, 0.0)
        .with_step(0.01)
        .with_skew_centre(1.0)
        .with_unit("s"),
    ParamSpec::choice("lfo2key", "LFO 2 Retrigger", &LFO_RETRIGGER, 0),
    ParamSpec::float("lfo2pitch", "LFO 2 Pitch", 0.0, 12.0, 0.0)
        .with_step(0.01)
        .with_unit("st"),
    ParamSpec::float("lfo2amp", "LFO 2 Amplitude", 0.0, 1.0, 0.0).with_step(0.01),
    ParamSpec::float("lfo2cut", "LFO 2 Cutoff", 0.0, 4.0, 0.0)
        .with_step(0.01)
        .with_unit("oct"),
    ParamSpec::int("lfo2bright", "LFO 2 Brightness", 0, 99, 0),
    ParamSpec::float("mwvibrato", "Mod Wheel Vibrato", 0.0, 12.0, 0.0)
        .with_step(0.01)
        .with_unit("st"),
    ParamSpec::float("atvibrato", "Aftertouch Vibrato", 0.0, 12.0, 0.0)
        .with_step(0.01)
        .with_unit("st"),
    ParamSpec::int("transpose", "Transpose", -24, 24, 0),
    ParamSpec::int("op1ams", "OP1 LFO Amplitude", 0, 99, 0),
    ParamSpec::int("op2ams", "OP2 LFO Amplitude", 0, 99, 0),
    ParamSpec::int("op3ams", "OP3 LFO Amplitude", 0, 99, 0),
    ParamSpec::int("op4ams", "OP4 LFO Amplitude", 0, 99, 0),
    ParamSpec::int("op5ams", "OP5 LFO Amplitude", 0, 99, 0),
    ParamSpec::int("op6ams", "OP6 LFO Amplitude", 0, 99, 0),
    ParamSpec::choice("op1wave", "OP1 Wave", &OP_WAVES, 0),
    ParamSpec::choice("op2wave", "OP2 Wave", &OP_WAVES, 0),
    ParamSpec::choice("op3wave", "OP3 Wave", &OP_WAVES, 0),
    ParamSpec::choice("op4wave", "OP4 Wave", &OP_WAVES, 0),
    ParamSpec::choice("op5wave", "OP5 Wave", &OP_WAVES, 0),
    ParamSpec::choice("op6wave", "OP6 Wave", &OP_WAVES, 0),
    ParamSpec::choice("op1fixed", "OP1 Frequency Mode", &OP_FREQ_MODES, 0),
    ParamSpec::choice("op2fixed", "OP2 Frequency Mode", &OP_FREQ_MODES, 0),
    ParamSpec::choice("op3fixed", "OP3 Frequency Mode", &OP_FREQ_MODES, 0),
    ParamSpec::choice("op4fixed", "OP4 Frequency Mode", &OP_FREQ_MODES, 0),
    ParamSpec::choice("op5fixed", "OP5 Frequency Mode", &OP_FREQ_MODES, 0),
    ParamSpec::choice("op6fixed", "OP6 Frequency Mode", &OP_FREQ_MODES, 0),
    ParamSpec::float("op1fixhz", "OP1 Fixed Frequency", 1.0, 8000.0, 440.0)
        .with_step(0.1)
        .with_skew_centre(440.0)
        .with_unit("Hz"),
    ParamSpec::float("op2fixhz", "OP2 Fixed Frequency", 1.0, 8000.0, 440.0)
        .with_step(0.1)
        .with_skew_centre(440.0)
        .with_unit("Hz"),
    ParamSpec::float("op3fixhz", "OP3 Fixed Frequency", 1.0, 8000.0, 440.0)
        .with_step(0.1)
        .with_skew_centre(440.0)
        .with_unit("Hz"),
    ParamSpec::float("op4fixhz", "OP4 Fixed Frequency", 1.0, 8000.0, 440.0)
        .with_step(0.1)
        .with_skew_centre(440.0)
        .with_unit("Hz"),
    ParamSpec::float("op5fixhz", "OP5 Fixed Frequency", 1.0, 8000.0, 440.0)
        .with_step(0.1)
        .with_skew_centre(440.0)
        .with_unit("Hz"),
    ParamSpec::float("op6fixhz", "OP6 Fixed Frequency", 1.0, 8000.0, 440.0)
        .with_step(0.1)
        .with_skew_centre(440.0)
        .with_unit("Hz"),
    ParamSpec::choice("fltmode", "Filter Mode", &FILTER_MODES, 0),
    ParamSpec::float("fltcut", "Filter Cutoff", 20.0, 20000.0, 8000.0)
        .with_step(1.0)
        .with_skew_centre(1000.0)
        .with_unit("Hz"),
    ParamSpec::float("fltres", "Filter Resonance", 0.0, 1.0, 0.1).with_step(0.01),
    ParamSpec::float("fltkey", "Filter Key Tracking", 0.0, 1.0, 0.0).with_step(0.01),
    ParamSpec::float("fltenv", "Filter Envelope", -8.0, 8.0, 0.0)
        .with_step(0.01)
        .with_unit("oct"),
    ParamSpec::float("fltatk", "Filter Attack", 0.001, 5.0, 0.01)
        .with_step(0.001)
        .with_skew_centre(0.3)
        .with_unit("s"),
    ParamSpec::float("fltdec", "Filter Decay", 0.001, 5.0, 0.3)
        .with_step(0.001)
        .with_skew_centre(0.5)
        .with_unit("s"),
    ParamSpec::float("fltsus", "Filter Sustain", 0.0, 1.0, 1.0).with_step(0.01),
    ParamSpec::float("fltrel", "Filter Release", 0.001, 5.0, 0.2)
        .with_step(0.001)
        .with_skew_centre(0.5)
        .with_unit("s"),
    ParamSpec::float("fltvel", "Filter Velocity", 0.0, 4.0, 0.0)
        .with_step(0.01)
        .with_unit("oct"),
    ParamSpec::float("fltwheel", "Filter Mod Wheel", 0.0, 4.0, 0.0)
        .with_step(0.01)
        .with_unit("oct"),
    ParamSpec::float("chorusmix", "Chorus Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("chorusrate", "Chorus Rate", 0.02, 8.0, 0.6).with_skew_centre(0.35),
    ParamSpec::float("chorusdepth", "Chorus Depth", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("choruswidth", "Chorus Width", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("delaymix", "Delay Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("delaytime", "Delay Time", 1.0, 4000.0, 300.0)
        .with_step(0.1)
        .with_skew_centre(707.9300044912509)
        .with_unit("ms"),
    ParamSpec::float("delayfb", "Delay Feedback", 0.0, 0.95, 0.35).with_step(0.001),
    ParamSpec::choice("delaymode", "Delay Mode", &DELAY_MODES, 0),
    ParamSpec::float("delaylc", "Delay Low Cut", 20.0, 2000.0, 20.0)
        .with_step(1.0)
        .with_skew_centre(293.26215463426854)
        .with_unit("Hz"),
    ParamSpec::float("delayhc", "Delay High Cut", 200.0, 20000.0, 20000.0)
        .with_step(1.0)
        .with_skew_centre(2932.621546342685)
        .with_unit("Hz"),
    ParamSpec::float("reverbmix", "Reverb Mix", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("reverbsize", "Reverb Size", 0.25, 2.5, 1.0).with_step(0.01),
    ParamSpec::float("reverbdecay", "Reverb Decay", 0.2, 20.0, 2.0)
        .with_step(0.01)
        .with_skew_centre(2.9326215463426855)
        .with_unit("s"),
    ParamSpec::float("reverbdamp", "Reverb Damping", 500.0, 20000.0, 6000.0)
        .with_step(1.0)
        .with_skew_centre(3191.218189579917)
        .with_unit("Hz"),
    ParamSpec::float("reverbpre", "Reverb Pre-delay", 0.0, 250.0, 0.0)
        .with_step(0.1)
        .with_unit("ms"),
    ParamSpec::float("reverbwidth", "Reverb Width", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::choice("op1mute", "OP1 Mute", &OP_MUTE_MODES, 0),
    ParamSpec::choice("op2mute", "OP2 Mute", &OP_MUTE_MODES, 0),
    ParamSpec::choice("op3mute", "OP3 Mute", &OP_MUTE_MODES, 0),
    ParamSpec::choice("op4mute", "OP4 Mute", &OP_MUTE_MODES, 0),
    ParamSpec::choice("op5mute", "OP5 Mute", &OP_MUTE_MODES, 0),
    ParamSpec::choice("op6mute", "OP6 Mute", &OP_MUTE_MODES, 0),
    ParamSpec::choice("lfo1sync", "LFO 1 Sync", &SYNC_MODES, 0),
    ParamSpec::choice("lfo2sync", "LFO 2 Sync", &SYNC_MODES, 0),
    ParamSpec::choice("delaysync", "Delay Sync", &SYNC_MODES, 0),
    ParamSpec::float("egattack", "Attack Time, All Operators", 0.1, 10.0, 1.0)
        .with_step(0.01)
        .with_skew_centre(1.0)
        .with_unit("x"),
    ParamSpec::float("egrelease", "Release Time, All Operators", 0.1, 10.0, 1.0)
        .with_step(0.01)
        .with_skew_centre(1.0)
        .with_unit("x"),
];

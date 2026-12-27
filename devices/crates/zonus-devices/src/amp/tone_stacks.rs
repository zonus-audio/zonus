//! The tone stacks themselves (C++ `tonestacks`, in `ToneStack.cpp`): netlists, not code. The FMV
//! network every Fender- and Marshall-derived amplifier wires, its rheostat-mid variant, two-knob
//! and one-knob stacks, the Baxandall/James family, a Hiwatt-style and a boutique stack, a parallel
//! one, a tilt and a bridged one. Each one the C++ checks against an independent implementation
//! of its circuit says so; "Classic" is the one with no published reference.

use super::tone_stack::{Capacitor, Knob, Resistor, Taper, ToneStackDesign};

const IN: i8 = ToneStackDesign::IN;
const GND: i8 = ToneStackDesign::GND;

const fn r(a: i8, b: i8, value: f64) -> Resistor {
    Resistor {
        a,
        b,
        value,
        knob: Knob::None,
        inverted: false,
    }
}

/// A pot section: below the wiper, or above it when `inverted` (`(1 - position) x value`).
const fn pot(a: i8, b: i8, value: f64, knob: Knob, inverted: bool) -> Resistor {
    Resistor {
        a,
        b,
        value,
        knob,
        inverted,
    }
}

const fn c(a: i8, b: i8, value: f64) -> Capacitor {
    Capacitor { a, b, value }
}

use Knob::{Bass, Mid, Treble};
use Taper::{Linear, LogA, LogB};

/// Marshall JCM800 2203/2204: the 33 k slope resistor and the 470 pF treble cap.
pub static MODERN: ToneStackDesign = ToneStackDesign {
    name: "Modern",
    num_nodes: 7,
    out_node: 2,
    has_mid: true,
    treble_taper: Linear,
    mid_taper: Linear,
    bass_taper: LogB,
    resistors: &[
        r(IN, 0, 1300.0),
        r(0, 3, 33.0e3),
        pot(1, 2, 220.0e3, Treble, true),
        pot(2, 4, 220.0e3, Treble, false),
        pot(4, 5, 1.0e6, Bass, false),
        pot(5, 6, 25.0e3, Mid, true),
        pot(6, GND, 25.0e3, Mid, false),
        r(2, GND, 517.0e3),
    ],
    caps: &[c(0, 1, 470.0e-12), c(3, 4, 22.0e-9), c(3, 6, 22.0e-9)],
};

/// The earlier Marshall values (56 k, 270 pF): a voicing, not a verified model.
pub static CLASSIC: ToneStackDesign = ToneStackDesign {
    name: "Classic",
    num_nodes: 7,
    out_node: 2,
    has_mid: true,
    treble_taper: Linear,
    mid_taper: Linear,
    bass_taper: LogB,
    resistors: &[
        r(IN, 0, 1300.0),
        r(0, 3, 56.0e3),
        pot(1, 2, 220.0e3, Treble, true),
        pot(2, 4, 220.0e3, Treble, false),
        pot(4, 5, 1.0e6, Bass, false),
        pot(5, 6, 25.0e3, Mid, true),
        pot(6, GND, 25.0e3, Mid, false),
        r(2, GND, 517.0e3),
    ],
    caps: &[c(0, 1, 270.0e-12), c(3, 4, 22.0e-9), c(3, 6, 22.0e-9)],
};

/// The Fender '59 Bassman 5F6-A: 56 k, 250 pF, 20 nF, a log A bass.
pub static AMERICAN: ToneStackDesign = ToneStackDesign {
    name: "American",
    num_nodes: 7,
    out_node: 2,
    has_mid: true,
    treble_taper: Linear,
    mid_taper: Linear,
    bass_taper: LogA,
    resistors: &[
        r(IN, 0, 1300.0),
        r(0, 3, 56.0e3),
        pot(1, 2, 250.0e3, Treble, true),
        pot(2, 4, 250.0e3, Treble, false),
        pot(4, 5, 1.0e6, Bass, false),
        pot(5, 6, 25.0e3, Mid, true),
        pot(6, GND, 25.0e3, Mid, false),
        r(2, GND, 1.0e6),
    ],
    caps: &[c(0, 1, 250.0e-12), c(3, 4, 20.0e-9), c(3, 6, 20.0e-9)],
};

/// The later Fender wiring: the mid pot a rheostat, so the middle at zero grounds the network.
pub static AMERICAN_CUT: ToneStackDesign = ToneStackDesign {
    name: "American Cut",
    num_nodes: 6,
    out_node: 2,
    has_mid: true,
    treble_taper: LogA,
    mid_taper: Linear,
    bass_taper: LogA,
    resistors: &[
        r(IN, 0, 38.0e3),
        r(0, 3, 100.0e3),
        pot(1, 2, 250.0e3, Treble, true),
        pot(2, 4, 250.0e3, Treble, false),
        pot(4, 5, 250.0e3, Bass, false),
        pot(5, GND, 10.0e3, Mid, false),
        r(2, GND, 1.0e6),
    ],
    caps: &[c(0, 1, 250.0e-12), c(3, 4, 100.0e-9), c(3, 5, 47.0e-9)],
};

/// A two-knob stack after the Vox arrangement: no middle, the bass pot loaded by a fixed resistor.
pub static TWO_KNOB: ToneStackDesign = ToneStackDesign {
    name: "Two Knob",
    num_nodes: 6,
    out_node: 2,
    has_mid: false,
    treble_taper: LogA,
    mid_taper: Linear,
    bass_taper: LogA,
    resistors: &[
        r(IN, 0, 717.0),
        r(0, 3, 100.0e3),
        pot(1, 2, 1.0e6, Treble, true),
        pot(2, 4, 1.0e6, Treble, false),
        pot(4, 5, 1.0e6, Bass, false),
        pot(5, GND, 1.0e6, Bass, true),
        r(5, GND, 10.0e3),
        r(2, GND, 600.0e3),
    ],
    caps: &[c(0, 1, 47.0e-12), c(3, 4, 22.0e-9), c(3, 5, 22.0e-9)],
};

/// A Baxandall/James passive stack (Orange, Matamp, Sound City): a capacitor across each half of
/// the bass pot, the treble pot between two capacitors.
pub static BAXANDALL: ToneStackDesign = ToneStackDesign {
    name: "Baxandall",
    num_nodes: 7,
    out_node: 4,
    has_mid: false,
    treble_taper: LogB,
    mid_taper: Linear,
    bass_taper: LogB,
    resistors: &[
        r(IN, 0, 38.0e3),
        r(0, 1, 100.0e3),
        pot(1, 2, 1.0e6, Bass, true),
        pot(2, 3, 1.0e6, Bass, false),
        r(3, GND, 10.0e3),
        r(2, 4, 180.0e3),
        pot(5, 4, 470.0e3, Treble, true),
        pot(4, 6, 470.0e3, Treble, false),
        r(4, GND, 1.0e6),
    ],
    caps: &[
        c(1, 2, 470.0e-12),
        c(2, 3, 4700.0e-12),
        c(0, 5, 330.0e-12),
        c(6, GND, 3300.0e-12),
    ],
};

/// A Hiwatt-style stack: five capacitors, the bass and middle rheostats.
pub static STUDIO: ToneStackDesign = ToneStackDesign {
    name: "Studio",
    num_nodes: 9,
    out_node: 8,
    has_mid: true,
    treble_taper: Linear,
    mid_taper: Linear,
    bass_taper: LogB,
    resistors: &[
        r(IN, 0, 48.4e3),
        r(0, 1, 100.0e3),
        pot(2, 3, 100.0e3, Mid, false),
        pot(2, GND, 470.0e3, Bass, false),
        r(4, 3, 22.0e3),
        r(5, 4, 220.0e3),
        pot(6, 7, 220.0e3, Treble, true),
        pot(7, 4, 220.0e3, Treble, false),
        r(7, 8, 22.0e3),
        r(8, GND, 220.0e3),
    ],
    caps: &[
        c(1, GND, 47.0e-9),
        c(1, 2, 47.0e-9),
        c(2, 3, 1.0e-9),
        c(0, 5, 1.0e-9),
        c(5, 6, 220.0e-12),
    ],
};

/// A boutique three-knob stack of the Dumble kind: the three branches barely share components.
pub static BOUTIQUE: ToneStackDesign = ToneStackDesign {
    name: "Boutique",
    num_nodes: 9,
    out_node: 6,
    has_mid: true,
    treble_taper: Linear,
    mid_taper: LogA,
    bass_taper: LogA,
    resistors: &[
        r(IN, 0, 40.0e3),
        r(0, 1, 100.0e3),
        pot(5, GND, 100.0e3, Mid, false),
        pot(2, 3, 250.0e3, Bass, true),
        pot(3, 4, 250.0e3, Bass, false),
        r(4, GND, 1800.0),
        r(3, 6, 100.0e3),
        pot(7, 6, 250.0e3, Treble, true),
        pot(6, 8, 250.0e3, Treble, false),
        r(6, GND, 1.0e6),
    ],
    caps: &[
        c(1, 2, 100.0e-9),
        c(1, 5, 50.0e-9),
        c(0, 7, 330.0e-12),
        c(8, GND, 5.0e-9),
    ],
};

/// The hi-fi Baxandall: 10 k pots, a 600 ohm source and a 100 k load.
pub static BAXANDALL_HIFI: ToneStackDesign = ToneStackDesign {
    name: "Baxandall Hi-Fi",
    num_nodes: 7,
    out_node: 4,
    has_mid: false,
    treble_taper: Linear,
    mid_taper: Linear,
    bass_taper: Linear,
    resistors: &[
        r(IN, 0, 600.0),
        r(0, 1, 2200.0),
        pot(1, 2, 10.0e3, Bass, true),
        pot(2, 3, 10.0e3, Bass, false),
        r(3, GND, 2200.0),
        r(2, 4, 2200.0),
        pot(5, 4, 10.0e3, Treble, true),
        pot(4, 6, 10.0e3, Treble, false),
        r(4, GND, 100.0e3),
    ],
    caps: &[c(1, 3, 220.0e-9), c(0, 5, 10.0e-9), c(6, GND, 10.0e-9)],
};

/// One knob, two capacitors and a pot balancing between them (on the MIDDLE knob).
pub static ONE_KNOB: ToneStackDesign = ToneStackDesign {
    name: "One Knob",
    num_nodes: 4,
    out_node: 3,
    has_mid: true,
    treble_taper: Linear,
    mid_taper: Linear,
    bass_taper: Linear,
    resistors: &[
        r(IN, 0, 1000.0),
        r(1, GND, 100.0e3),
        pot(0, 3, 1.0e6, Mid, true),
        pot(3, 2, 1.0e6, Mid, false),
        r(3, GND, 1.0e6),
    ],
    caps: &[c(0, 1, 1.0e-9), c(1, 2, 1.0e-9)],
};

/// Three independent branches summed at the output: the controls hardly interact.
pub static PARALLEL: ToneStackDesign = ToneStackDesign {
    name: "Parallel",
    num_nodes: 7,
    out_node: 6,
    has_mid: true,
    treble_taper: LogB,
    mid_taper: LogB,
    bass_taper: LogB,
    resistors: &[
        r(IN, 0, 1000.0),
        pot(1, 2, 100.0e3, Treble, true),
        pot(2, GND, 100.0e3, Treble, false),
        r(2, 6, 220.0e3),
        r(0, 3, 33.0e3),
        pot(3, 4, 100.0e3, Bass, true),
        pot(4, GND, 100.0e3, Bass, false),
        r(4, 6, 100.0e3),
        pot(0, 5, 100.0e3, Mid, true),
        pot(5, GND, 100.0e3, Mid, false),
        r(5, 6, 1.0e6),
        r(6, GND, 1.0e6),
    ],
    caps: &[c(0, 1, 1.0e-9), c(2, 6, 1.0e-9), c(3, GND, 220.0e-9)],
};

/// A tilt control (on the TREBLE knob) with a middle beside it; no bass.
pub static TILT: ToneStackDesign = ToneStackDesign {
    name: "Tilt",
    num_nodes: 6,
    out_node: 4,
    has_mid: true,
    treble_taper: Linear,
    mid_taper: LogB,
    bass_taper: Linear,
    resistors: &[
        r(IN, 0, 38.0e3),
        r(1, GND, 470.0e3),
        r(0, 2, 470.0e3),
        pot(1, 4, 1.0e6, Treble, true),
        pot(4, 2, 1.0e6, Treble, false),
        pot(5, 2, 1.0e6, Mid, true),
        pot(2, 3, 1.0e6, Mid, false),
        r(4, GND, 1.0e6),
    ],
    caps: &[
        c(0, 1, 220.0e-12),
        c(2, 3, 1.0e-9),
        c(3, GND, 4.7e-9),
        c(5, 4, 4.7e-9),
    ],
};

/// A bridged two-knob stack: the bass pot's wiper taps the path; no load resistor.
pub static BRIDGED: ToneStackDesign = ToneStackDesign {
    name: "Bridged",
    num_nodes: 7,
    out_node: 3,
    has_mid: false,
    treble_taper: LogA,
    mid_taper: Linear,
    bass_taper: LogA,
    resistors: &[
        r(IN, 0, 1300.0),
        r(1, GND, 220.0e3),
        r(1, 2, 100.0e3),
        pot(GND, 2, 1.0e6, Bass, false),
        pot(2, 5, 1.0e6, Bass, true),
        r(2, 3, 220.0e3),
        pot(4, 3, 1.0e6, Treble, true),
        pot(3, 6, 1.0e6, Treble, false),
    ],
    caps: &[
        c(0, 4, 250.0e-12),
        c(0, 1, 100.0e-9),
        c(5, GND, 5.0e-9),
        c(6, GND, 10.0e-9),
    ],
};

/// One knob that moves the corner (on the TREBLE knob); no middle, no bass.
pub static SINGLE_TONE: ToneStackDesign = ToneStackDesign {
    name: "Single Tone",
    num_nodes: 4,
    out_node: 3,
    has_mid: false,
    treble_taper: LogA,
    mid_taper: Linear,
    bass_taper: Linear,
    resistors: &[
        r(IN, 0, 38.0e3),
        r(1, 2, 330.0e3),
        r(2, 3, 330.0e3),
        pot(3, 2, 1.0e6, Treble, true),
        pot(2, GND, 1.0e6, Treble, false),
        r(3, GND, 1.0e6),
    ],
    caps: &[c(0, 1, 10.0e-9), c(1, 3, 120.0e-12), c(2, GND, 4700.0e-12)],
};

/// Every stack, in the STACK parameter's order.
pub static ALL: [&ToneStackDesign; 14] = [
    &MODERN,
    &CLASSIC,
    &AMERICAN,
    &AMERICAN_CUT,
    &TWO_KNOB,
    &BAXANDALL,
    &STUDIO,
    &BOUTIQUE,
    &BAXANDALL_HIFI,
    &ONE_KNOB,
    &PARALLEL,
    &TILT,
    &BRIDGED,
    &SINGLE_TONE,
];

/// The stacks' names, the STACK parameter's labels.
pub const NAMES: [&str; 14] = [
    "Modern",
    "Classic",
    "American",
    "American Cut",
    "Two Knob",
    "Baxandall",
    "Studio",
    "Boutique",
    "Baxandall Hi-Fi",
    "One Knob",
    "Parallel",
    "Tilt",
    "Bridged",
    "Single Tone",
];

pub fn count() -> usize {
    ALL.len()
}

/// Stack `i`, clamped into the list (C++ `byIndex`).
pub fn by_index(i: i32) -> &'static ToneStackDesign {
    ALL[i.clamp(0, ALL.len() as i32 - 1) as usize]
}

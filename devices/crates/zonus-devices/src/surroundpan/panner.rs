//! The Surround Pan's arithmetic (C++ `dsp/SurroundPanner.h`):
//! where the loudspeakers of each layout are, and how much of a source each one gets. Free of the
//! device, so it is tested as numbers.
//!
//! In `f32`, as the C++ is, with the multiply-adds clang fuses under `-ffp-contract=on` written as
//! `mul_add` (a product added to, or taken from, a value in one expression).

use zonus_dsp::contract::mul_add as fma;

use std::f32::consts::{FRAC_PI_2, PI};

/// The layouts, in the order the `layout` parameter lists them: append only, a session stores the
/// index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Quad,
    S50,
    S51,
    S512,
    S514,
    S70,
    S71,
    S714,
}

pub const NUM_LAYOUTS: usize = 8;
/// 7.1.4's.
pub const MAX_SPEAKERS: usize = 12;

impl Layout {
    pub const ALL: [Layout; NUM_LAYOUTS] = [
        Layout::Quad,
        Layout::S50,
        Layout::S51,
        Layout::S512,
        Layout::S514,
        Layout::S70,
        Layout::S71,
        Layout::S714,
    ];

    /// The layout at a parameter's index, held into the list (C++ `jlimit`).
    pub fn at(index: i32) -> Layout {
        Layout::ALL[index.clamp(0, NUM_LAYOUTS as i32 - 1) as usize]
    }

    pub fn info(self) -> &'static LayoutInfo {
        &LAYOUTS[self as usize]
    }
}

/// What a loudspeaker is, beside where: the centre matters to the panning law (`center`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Centre,
    Lfe,
    Other,
}

/// One loudspeaker. `azimuth` in degrees, positive to the LEFT, as ITU-R BS.2051 gives it.
#[derive(Clone, Copy, Debug)]
pub struct Speaker {
    pub name: &'static str,
    pub azimuth: f32,
    /// 0 the ear layer, 1 the top, -1 the LFE (no position).
    pub layer: i32,
    pub kind: Kind,
}

pub struct LayoutInfo {
    pub name: &'static str,
    /// In channel order: BS.2051's table order.
    pub speakers: &'static [Speaker],
}

impl LayoutInfo {
    pub fn num_speakers(&self) -> usize {
        self.speakers.len()
    }

    pub fn has_top(&self) -> bool {
        self.speakers.iter().any(|s| s.layer == 1)
    }

    /// The LFE's channel, if the layout has one.
    pub fn lfe(&self) -> Option<usize> {
        self.speakers.iter().position(|s| s.layer < 0)
    }
}

const fn ear(name: &'static str, azimuth: f32) -> Speaker {
    Speaker {
        name,
        azimuth,
        layer: 0,
        kind: Kind::Other,
    }
}

const fn top(name: &'static str, azimuth: f32) -> Speaker {
    Speaker {
        name,
        azimuth,
        layer: 1,
        kind: Kind::Other,
    }
}

const L: Speaker = ear("L", 30.0);
const R: Speaker = ear("R", -30.0);
const C: Speaker = Speaker {
    name: "C",
    azimuth: 0.0,
    layer: 0,
    kind: Kind::Centre,
};
const LFE: Speaker = Speaker {
    name: "LFE",
    azimuth: 0.0,
    layer: -1,
    kind: Kind::Lfe,
};
const LS: Speaker = ear("Ls", 110.0);
const RS: Speaker = ear("Rs", -110.0);
const LSS: Speaker = ear("Lss", 90.0);
const RSS: Speaker = ear("Rss", -90.0);
const LRS: Speaker = ear("Lrs", 135.0);
const RRS: Speaker = ear("Rrs", -135.0);
const Q_L: Speaker = ear("L", 45.0);
const Q_R: Speaker = ear("R", -45.0);
const Q_LS: Speaker = ear("Ls", 135.0);
const Q_RS: Speaker = ear("Rs", -135.0);
// The top layer: 5.1.x puts its tops over L/R and Ls/Rs (U+030, U+110), 7.1.4 wider (U+045, U+135).
const LTF30: Speaker = top("Ltf", 30.0);
const RTF30: Speaker = top("Rtf", -30.0);
const LTR110: Speaker = top("Ltr", 110.0);
const RTR110: Speaker = top("Rtr", -110.0);
const LTF45: Speaker = top("Ltf", 45.0);
const RTF45: Speaker = top("Rtf", -45.0);
const LTB135: Speaker = top("Ltb", 135.0);
const RTB135: Speaker = top("Rtb", -135.0);

/// Positions from ITU-R BS.2051-2 (07/2018), Tables 4-6, 11 and 12 (nominal azimuths); quad is a
/// convention, not in BS.2051. Channel order is the tables' order.
static LAYOUTS: [LayoutInfo; NUM_LAYOUTS] = [
    LayoutInfo {
        name: "Quad",
        speakers: &[Q_L, Q_R, Q_LS, Q_RS],
    },
    LayoutInfo {
        name: "5.0",
        speakers: &[L, R, C, LS, RS],
    },
    LayoutInfo {
        name: "5.1",
        speakers: &[L, R, C, LFE, LS, RS],
    },
    LayoutInfo {
        name: "5.1.2",
        speakers: &[L, R, C, LFE, LS, RS, LTF30, RTF30],
    },
    LayoutInfo {
        name: "5.1.4",
        speakers: &[L, R, C, LFE, LS, RS, LTF30, RTF30, LTR110, RTR110],
    },
    LayoutInfo {
        name: "7.0",
        speakers: &[L, R, C, LSS, RSS, LRS, RRS],
    },
    LayoutInfo {
        name: "7.1",
        speakers: &[L, R, C, LFE, LSS, RSS, LRS, RRS],
    },
    LayoutInfo {
        name: "7.1.4",
        speakers: &[
            L, R, C, LFE, LSS, RSS, LRS, RRS, LTF45, RTF45, LTB135, RTB135,
        ],
    },
];

/// The layouts' names, the `layout` parameter's labels.
pub const LAYOUT_NAMES: [&str; NUM_LAYOUTS] = [
    "Quad", "5.0", "5.1", "5.1.2", "5.1.4", "7.0", "7.1", "7.1.4",
];

/// Where a puck is: x to the right, y to the front, both -1..1; height 0 (ear) .. 1 (top).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Source {
    pub x: f32,
    pub y: f32,
    pub height: f32,
}

/// How a puck's distance from the wall turns into how much of it is everywhere (the `distance`
/// parameter, append only). The weight w is the share that stays a point; 1 - w is spread over
/// every loudspeaker of the layer alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DistanceLaw {
    /// w = r: the room fills in step with the distance; at r 0.87, 13 % is everywhere.
    #[default]
    Even,
    /// w = 1 - (1 - r)^2: near the wall a point (1.7 % at 0.87), the room fills in towards the
    /// centre.
    Focused,
}

/// The share of a puck at `radius` (0 centre .. 1 wall) that stays a point.
pub fn point_weight(radius: f32, law: DistanceLaw) -> f32 {
    let r = radius.clamp(0.0, 1.0);
    match law {
        DistanceLaw::Focused => fma(-(1.0 - r), 1.0 - r, 1.0),
        DistanceLaw::Even => r,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// 0..180.
    pub spread_degrees: f32,
    /// 0 (a phantom centre) .. 1 (C takes it).
    pub center: f32,
    pub distance: DistanceLaw,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            spread_degrees: 0.0,
            center: 1.0,
            distance: DistanceLaw::Even,
        }
    }
}

pub type Gains = [f32; MAX_SPEAKERS];

fn wrap360(a: f32) -> f32 {
    let a = a % 360.0;
    if a < 0.0 { a + 360.0 } else { a }
}

fn rad(d: f32) -> f32 {
    d * PI / 180.0
}

/// VBAP (Pulkki 1997) over the speakers of one layer, `using[i]` saying which take part: the two
/// either side of `azimuth` get the gains that point their vector sum at it, normalised to unit
/// power. A direction outside every pair (behind a layer of two) goes to the nearer end. Added
/// into `g`, amplitude.
fn vbap(info: &LayoutInfo, using: &[bool; MAX_SPEAKERS], azimuth: f32, g: &mut Gains) {
    let mut order = [0usize; MAX_SPEAKERS];
    let mut n = 0;
    for i in 0..info.num_speakers() {
        if using[i] {
            order[n] = i;
            n += 1;
        }
    }
    if n == 0 {
        return;
    }
    if n == 1 {
        g[order[0]] += 1.0;
        return;
    }
    let az = |i: usize| wrap360(info.speakers[i].azimuth);
    order[..n].sort_by(|&a, &b| az(a).total_cmp(&az(b)));

    let t = wrap360(azimuth);
    let mut nearest = order[0];
    let mut nearest_gap = 1.0e9f32;
    for k in 0..n {
        let (a, b) = (order[k], order[(k + 1) % n]);
        let (a_az, b_az) = (az(a), az(b));
        let span = wrap360(b_az - a_az);
        let off = wrap360(t - a_az);
        let gap_a = off.min(360.0 - off);
        if gap_a < nearest_gap {
            nearest_gap = gap_a;
            nearest = a;
        }
        if span >= 180.0 || off > span + 1.0e-4 {
            continue; // not this pair, or a pair that cannot hold a direction between them
        }

        // Solve p = ga·a + gb·b for the unit vectors (x = sin, y = cos of the azimuth).
        let (ax, ay) = (rad(a_az).sin(), rad(a_az).cos());
        let (bx, by) = (rad(b_az).sin(), rad(b_az).cos());
        let (px, py) = (rad(t).sin(), rad(t).cos());
        let det = fma(ax, by, -(ay * bx));
        let ga = (fma(px, by, -(py * bx)) / det).max(0.0);
        let gb = (fma(ax, py, -(ay * px)) / det).max(0.0);
        let norm = fma(ga, ga, gb * gb).sqrt();
        if norm > 0.0 {
            g[a] += ga / norm;
            g[b] += gb / norm;
        }
        return;
    }
    g[nearest] += 1.0;
}

/// One layer's unit-power gains: VBAP with spread (MDAP, nine directions across it), then the
/// distance: a power blend towards every speaker of the layer alike, `point` (`point_weight`)
/// the share that stays where the puck points.
fn layer(
    info: &LayoutInfo,
    using: &[bool; MAX_SPEAKERS],
    azimuth: f32,
    point: f32,
    spread: f32,
) -> Gains {
    let mut g = [0.0f32; MAX_SPEAKERS];
    let steps = if spread > 0.01 { 9 } else { 1 };
    for s in 0..steps {
        let direction = if steps == 1 {
            azimuth
        } else {
            fma(-spread, 0.5, azimuth) + spread * s as f32 / (steps - 1) as f32
        };
        vbap(info, using, direction, &mut g);
    }

    let mut power = 0.0f32;
    let mut members = 0;
    for i in 0..info.num_speakers() {
        if using[i] {
            power = fma(g[i], g[i], power);
            members += 1;
        }
    }
    let w = point.clamp(0.0, 1.0);
    for i in 0..info.num_speakers() {
        let p = if power > 0.0 {
            g[i] * g[i] / power
        } else {
            0.0
        };
        g[i] = if using[i] && members > 0 {
            fma(w, p, (1.0 - w) / members as f32).sqrt()
        } else {
            0.0
        };
    }
    g
}

/// The gain of one source into each channel of `l` (the LFE's is 0: it is a send, §4.3), with the
/// total power one.
pub fn gains_for(l: Layout, src: Source, set: Settings) -> Gains {
    let info = l.info();
    let azimuth = -src.x.atan2(src.y) * 180.0 / PI; // positive LEFT
    // On the wall within float error counts as on the wall: the distance blend takes the square
    // root of (1 - r), which turns a radius of 0.99999994 (a puck at 45 degrees) into 1e-4 leaking
    // to every other loudspeaker.
    let mut radius = fma(src.x, src.x, src.y * src.y).sqrt();
    if radius > 1.0 - 1.0e-5 {
        radius = 1.0;
    }
    let spread = set.spread_degrees.clamp(0.0, 180.0);
    let point = point_weight(radius, set.distance);

    let mut ear = [false; MAX_SPEAKERS];
    let mut ear_no_c = [false; MAX_SPEAKERS];
    let mut top = [false; MAX_SPEAKERS];
    for (i, s) in info.speakers.iter().enumerate() {
        ear[i] = s.layer == 0;
        ear_no_c[i] = s.layer == 0 && s.kind != Kind::Centre;
        top[i] = s.layer == 1;
    }
    let has_top = top.iter().any(|&t| t);
    let has_c = info.speakers.iter().any(|s| s.kind == Kind::Centre);

    // The ear layer, with C taking its share and without it, blended in power by `center`.
    let with_c = layer(info, &ear, azimuth, point, spread);
    let c = if has_c {
        set.center.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let mut ear_g = [0.0f32; MAX_SPEAKERS];
    if c < 1.0 {
        let no_c = layer(info, &ear_no_c, azimuth, point, spread);
        for i in 0..info.num_speakers() {
            ear_g[i] = fma(c * with_c[i], with_c[i], (1.0 - c) * no_c[i] * no_c[i]).sqrt();
        }
    } else {
        ear_g = with_c;
    }

    // Height: the two layers crossfaded in power; a layout with no top layer has only the ear.
    let h = if has_top {
        src.height.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (w_ear, w_top) = ((h * FRAC_PI_2).cos(), (h * FRAC_PI_2).sin());
    let top_g = if has_top {
        layer(info, &top, azimuth, point, spread)
    } else {
        [0.0; MAX_SPEAKERS]
    };
    let mut out = [0.0f32; MAX_SPEAKERS];
    for i in 0..info.num_speakers() {
        out[i] = fma(w_ear, ear_g[i], w_top * top_g[i]);
    }
    out
}

/// Which channel each speaker of `l` feeds on a main bus `width` wide: by number, in BS.2051's
/// order, as the DAW hands a track (channels are numbers there, and a 5.1 panner on an
/// eight-channel track writes 1-6). `None`: no such channel. The C++ maps by channel type only
/// when a host names exactly the layout's speakers, which neither the CLAP bundle (discrete
/// channels past stereo) nor the DAW ever does.
pub fn channel_map(l: Layout, width: usize) -> [Option<usize>; MAX_SPEAKERS] {
    let mut map = [None; MAX_SPEAKERS];
    for (i, m) in map.iter_mut().enumerate().take(l.info().num_speakers()) {
        *m = (i < width).then_some(i);
    }
    map
}

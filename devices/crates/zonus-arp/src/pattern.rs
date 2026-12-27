//! The figure an arpeggiator plays, as a function of the notes held and the settings: pure, so the
//! sound and a picture of it are the same function. Ported from `devices/src/device/ArpDevice.cpp`
//! (`buildPatternInto`, `buildFullPatternInto`, `velocityAt`, `stepStartInBeats`).

use zonus_dsp::contract::mul_add_f64;

/// Live's eighteen, in Live's order; append-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Up,
    Down,
    UpDown,
    DownUp,
    UpAndDown,
    DownAndUp,
    Converge,
    Diverge,
    ConAndDiverge,
    PinkyUp,
    PinkyUpDown,
    ThumbUp,
    ThumbUpDown,
    PlayOrder,
    ChordTrigger,
    Random,
    RandomOther,
    RandomOnce,
}

pub const STYLES: [&str; 18] = [
    "Up",
    "Down",
    "Up-Down",
    "Down-Up",
    "Up & Down",
    "Down & Up",
    "Converge",
    "Diverge",
    "Con & Diverge",
    "Pinky Up",
    "Pinky Up-Down",
    "Thumb Up",
    "Thumb Up-Down",
    "Play Order",
    "Chord Trigger",
    "Random",
    "Random Other",
    "Random Once",
];

impl Style {
    pub fn from_index(i: i32) -> Self {
        use Style::*;
        [
            Up,
            Down,
            UpDown,
            DownUp,
            UpAndDown,
            DownAndUp,
            Converge,
            Diverge,
            ConAndDiverge,
            PinkyUp,
            PinkyUpDown,
            ThumbUp,
            ThumbUpDown,
            PlayOrder,
            ChordTrigger,
            Random,
            RandomOther,
            RandomOnce,
        ][i.clamp(0, 17) as usize]
    }
}

/// What the transposition follows: off, semitones, or degrees of a major or a natural minor scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transpose {
    Off,
    Shift,
    Major,
    Minor,
}

impl Transpose {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Transpose::Shift,
            2 => Transpose::Major,
            3 => Transpose::Minor,
            _ => Transpose::Off,
        }
    }
}

pub const MAX_OCTAVES: i32 = 4;
const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
/// The longest a pattern gets per held note (Pinky Up-Down), stacked over the octaves and the
/// transposition's repeats: what the buffers are reserved for.
const STEPS_PER_NOTE: usize = 4;
pub const MAX_TRANSPOSE_REPS: i32 = 8;

/// A pattern as flat lists: every step's notes one after the other, and where each step ends. A step
/// is several notes for Chord Trigger.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pattern {
    pub notes: Vec<i32>,
    pub ends: Vec<usize>,
}

impl Pattern {
    /// Room for `held` notes at the longest a pattern of them gets, so building one never allocates.
    pub fn with_room(held: usize) -> Self {
        let most =
            held.max(1) * STEPS_PER_NOTE * MAX_OCTAVES as usize * MAX_TRANSPOSE_REPS as usize;
        Self {
            notes: Vec::with_capacity(most),
            ends: Vec::with_capacity(most),
        }
    }

    pub fn clear(&mut self) {
        self.notes.clear();
        self.ends.clear();
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn step(&self, i: usize) -> &[i32] {
        let from = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.notes[from..self.ends[i]]
    }

    fn add(&mut self, n: i32) {
        self.notes.push(n);
    }

    fn end_step(&mut self) {
        self.ends.push(self.notes.len());
    }

    fn add_step(&mut self, n: i32) {
        self.add(n);
        self.end_step();
    }

    fn repeat_step(&mut self, i: usize) {
        let from = if i == 0 { 0 } else { self.ends[i - 1] };
        for j in from..self.ends[i] {
            let n = self.notes[j];
            self.add(n);
        }
        self.end_step();
    }

    /// Every note, step after step: what a test compares.
    pub fn flat(&self) -> Vec<i32> {
        self.notes.clone()
    }
}

/// Reused buffers, so building on the audio thread allocates nothing.
#[derive(Clone, Debug, Default)]
pub struct Scratch {
    sorted: Vec<i32>,
    order: Vec<i32>,
    base: Pattern,
    stacked: Pattern,
    transposed: Pattern,
}

impl Scratch {
    pub fn with_room(held: usize) -> Self {
        Self {
            sorted: Vec::with_capacity(held.max(1)),
            order: Vec::with_capacity(held.max(1)),
            base: Pattern::with_room(held),
            stacked: Pattern::with_room(held),
            transposed: Pattern::with_room(held),
        }
    }
}

fn interleave(notes: &[i32], fixed: i32, out: &mut Pattern) {
    let before = out.len();
    for &n in notes {
        if n == fixed {
            continue;
        }
        out.add_step(n);
        out.add_step(fixed);
    }
    if out.len() == before {
        out.add_step(fixed);
    }
}

fn converge(sorted: &[i32], out: &mut Vec<i32>) {
    out.clear();
    let (mut lo, mut hi) = (0usize, sorted.len() - 1);
    while lo < hi {
        out.push(sorted[lo]);
        out.push(sorted[hi]);
        lo += 1;
        hi -= 1;
    }
    if lo == hi {
        out.push(sorted[lo]);
    }
}

/// The bare figure of `held` (in the order played) under `style`: one octave, no modifiers.
pub fn build_pattern(held: &[i32], style: Style, out: &mut Pattern, sc: &mut Scratch) {
    out.clear();
    if held.is_empty() {
        return;
    }
    let sorted = &mut sc.sorted;
    sorted.clear();
    sorted.extend_from_slice(held);
    sorted.sort_unstable();
    sorted.dedup();
    let steps = |notes: &[i32], out: &mut Pattern| notes.iter().for_each(|n| out.add_step(*n));
    // Up, then back down; without the ends is Live's Up-Down, with them its Up & Down.
    let bounce = |forward: &[i32], ends: bool, out: &mut Pattern| {
        steps(forward, out);
        if forward.len() < 2 {
            return;
        }
        if ends {
            forward.iter().rev().for_each(|n| out.add_step(*n));
        } else {
            forward[1..forward.len() - 1]
                .iter()
                .rev()
                .for_each(|n| out.add_step(*n));
        }
    };
    let and_back = |out: &mut Pattern| {
        if out.len() >= 4 {
            for i in (1..out.len() - 1).rev() {
                out.repeat_step(i);
            }
        }
    };
    use Style::*;
    match style {
        Up => steps(sorted, out),
        Down => {
            sorted.reverse();
            steps(sorted, out);
        }
        UpDown => bounce(sorted, false, out),
        UpAndDown => bounce(sorted, true, out),
        DownUp => {
            sorted.reverse();
            bounce(sorted, false, out);
        }
        DownAndUp => {
            sorted.reverse();
            bounce(sorted, true, out);
        }
        Converge => {
            converge(sorted, &mut sc.order);
            steps(&sc.order, out);
        }
        Diverge => {
            converge(sorted, &mut sc.order);
            sc.order.reverse();
            steps(&sc.order, out);
        }
        ConAndDiverge => {
            converge(sorted, &mut sc.order);
            steps(&sc.order, out);
            if sc.order.len() >= 2 {
                for i in (1..sc.order.len() - 1).rev() {
                    out.add_step(sc.order[i]);
                }
            }
        }
        PinkyUp => interleave(sorted, *sorted.last().unwrap(), out),
        ThumbUp => interleave(sorted, sorted[0], out),
        PinkyUpDown => {
            interleave(sorted, *sorted.last().unwrap(), out);
            and_back(out);
        }
        ThumbUpDown => {
            interleave(sorted, sorted[0], out);
            and_back(out);
        }
        PlayOrder => held.iter().for_each(|n| out.add_step(*n)),
        ChordTrigger => {
            sorted.iter().for_each(|n| out.add(*n));
            out.end_step();
        }
        Random | RandomOther | RandomOnce => steps(sorted, out),
    }
}

fn degree_to_semitones(scale: &[i32; 7], degrees: i32) -> i32 {
    let octave = degrees.div_euclid(7);
    let within = degrees - octave * 7;
    octave * 12 + scale[within.clamp(0, 6) as usize]
}

/// One note moved by `degrees` steps of the scale on `root`; an accidental keeps its distance above
/// the degree below it.
fn note_by_degrees(note: i32, root: i32, scale: &[i32; 7], degrees: i32) -> i32 {
    let from_root = note - root;
    let octave = from_root.div_euclid(12);
    let pc = from_root - octave * 12;
    let d = (0..7).rev().find(|i| scale[*i] <= pc).unwrap_or(0);
    let chromatic = pc - scale[d];
    root + octave * 12 + degree_to_semitones(scale, d as i32 + degrees) + chromatic
}

/// What the figure's modifiers make of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub style: Style,
    pub octaves: i32,
    pub offset: i32,
    pub transpose: Transpose,
    pub distance: i32,
    pub steps: i32,
    /// The scale's tonic as a pitch class, 0 = C.
    pub root: i32,
}

/// The whole figure: the pattern stacked over the octaves, transposed `steps` times by `distance`,
/// rotated by the offset.
pub fn build_full_pattern(held: &[i32], s: &Shape, out: &mut Pattern, sc: &mut Scratch) {
    out.clear();
    let mut base = std::mem::take(&mut sc.base);
    build_pattern(held, s.style, &mut base, sc);
    sc.base = base;
    if sc.base.is_empty() {
        return;
    }
    let octs = s.octaves.clamp(1, MAX_OCTAVES);
    sc.stacked.clear();
    for o in 0..octs {
        for i in 0..sc.base.len() {
            let from = if i == 0 { 0 } else { sc.base.ends[i - 1] };
            for j in from..sc.base.ends[i] {
                let n = sc.base.notes[j] + 12 * o;
                sc.stacked.add(n);
            }
            sc.stacked.end_step();
        }
    }
    let use_transposed = s.transpose != Transpose::Off && s.steps > 1;
    if use_transposed {
        let reps = s.steps.clamp(1, MAX_TRANSPOSE_REPS);
        let scale = if s.transpose == Transpose::Major {
            &MAJOR
        } else {
            &MINOR
        };
        let root = s.root.clamp(0, 11) + 60;
        sc.transposed.clear();
        for r in 0..reps {
            let degrees = s.distance * r;
            for i in 0..sc.stacked.len() {
                let from = if i == 0 { 0 } else { sc.stacked.ends[i - 1] };
                for j in from..sc.stacked.ends[i] {
                    let n = sc.stacked.notes[j];
                    let moved = if s.transpose == Transpose::Shift {
                        n + degrees
                    } else {
                        note_by_degrees(n, root, scale, degrees)
                    };
                    sc.transposed.add(moved.clamp(0, 127));
                }
                sc.transposed.end_step();
            }
        }
    }
    let src = if use_transposed {
        &sc.transposed
    } else {
        &sc.stacked
    };
    let length = src.len();
    let rot = (s.offset.max(0) as usize) % length;
    for k in 0..length {
        for &n in src.step((k + rot) % length) {
            out.add(n);
        }
        out.end_step();
    }
}

/// A step's velocity when the decay fades it from `played` to `target` over the cycle.
pub fn velocity_at(played: i32, target: i32, decay: f32, index: usize, length: usize) -> i32 {
    if decay <= 0.0 || length <= 1 {
        return played.clamp(1, 127);
    }
    let over = (f64::from(decay) * (length - 1) as f64).max(1.0);
    let t = (index as f64 / over).clamp(0.0, 1.0);
    // Fused, as clang compiles the C++ (one `fmadd` in `velocityAt`).
    (mul_add_f64(t, f64::from(target - played), f64::from(played)).round() as i32).clamp(1, 127)
}

/// Where step `k` starts, quarter notes, swing moving every second step later in its pair.
pub fn step_start_in_beats(k: i64, step_beats: f64, swing: f32) -> f64 {
    let pair = k.div_euclid(2);
    let within = k - pair * 2;
    let span = step_beats * 2.0;
    pair as f64 * span
        + if within != 0 {
            f64::from(swing) * span
        } else {
            0.0
        }
}

/// Which step a position in beats falls in, swing included: monotonic, so watching it change is the
/// whole scheduler.
pub fn step_at_beats(beats: f64, step_beats: f64, swing: f32) -> i64 {
    let span = step_beats * 2.0;
    let pair = (beats / span).floor();
    // Fused, as clang compiles the C++ (`fmsub` in `processBlock`): at a pair's edge the one
    // rounding decides which step a sample falls in.
    let within = mul_add_f64(-pair, span, beats);
    pair as i64 * 2 + i64::from(within >= f64::from(swing) * span)
}

/// The length of a division in quarter notes: a whole down to a thirty-second, straight, dotted or
/// triplet (`DelayDevice::divisionInBeats`).
pub fn division_in_beats(division: i32, modifier: i32) -> f64 {
    const BEATS: [f64; 6] = [4.0, 2.0, 1.0, 0.5, 0.25, 0.125];
    let base = BEATS[division.clamp(0, 5) as usize];
    match modifier {
        1 => base * 1.5,
        2 => base * 2.0 / 3.0,
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    //! The C++ device's assertions (`devices/tests/Tests_Arp.cpp`), each a whole list.
    use super::*;

    fn shape(held: &[i32], style: Style) -> Vec<i32> {
        let (mut out, mut sc) = (
            Pattern::with_room(held.len()),
            Scratch::with_room(held.len()),
        );
        build_pattern(held, style, &mut out, &mut sc);
        out.flat()
    }

    // The C++ test's argument list, one for one.
    #[allow(clippy::too_many_arguments)]
    fn full(
        held: &[i32],
        style: Style,
        octaves: i32,
        offset: i32,
        t: Transpose,
        d: i32,
        n: i32,
        root: i32,
    ) -> Vec<i32> {
        let (mut out, mut sc) = (
            Pattern::with_room(held.len()),
            Scratch::with_room(held.len()),
        );
        let s = Shape {
            style,
            octaves,
            offset,
            transpose: t,
            distance: d,
            steps: n,
            root,
        };
        build_full_pattern(held, &s, &mut out, &mut sc);
        out.flat()
    }

    const C: [i32; 3] = [60, 64, 67];
    const FOUR: [i32; 4] = [60, 64, 67, 72];

    #[test]
    fn the_up_and_down_family() {
        assert_eq!(shape(&C, Style::Up), [60, 64, 67]);
        assert_eq!(shape(&C, Style::Down), [67, 64, 60]);
        assert_eq!(shape(&C, Style::UpDown), [60, 64, 67, 64]);
        assert_eq!(shape(&C, Style::UpAndDown), [60, 64, 67, 67, 64, 60]);
        assert_eq!(shape(&C, Style::DownUp), [67, 64, 60, 64]);
        assert_eq!(shape(&C, Style::DownAndUp), [67, 64, 60, 60, 64, 67]);
    }

    #[test]
    fn outside_in_and_inside_out() {
        assert_eq!(shape(&FOUR, Style::Converge), [60, 72, 64, 67]);
        assert_eq!(shape(&FOUR, Style::Diverge), [67, 64, 72, 60]);
        assert_eq!(shape(&C, Style::Converge), [60, 67, 64]);
    }

    #[test]
    fn the_hand() {
        assert_eq!(shape(&C, Style::PinkyUp), [60, 67, 64, 67]);
        assert_eq!(shape(&C, Style::ThumbUp), [64, 60, 67, 60]);
        assert_eq!(shape(&[60], Style::PinkyUp), [60]);
    }

    #[test]
    fn play_order_and_chord_trigger() {
        assert_eq!(shape(&[67, 60, 64], Style::PlayOrder), [67, 60, 64]);
        let (mut out, mut sc) = (Pattern::with_room(3), Scratch::with_room(3));
        build_pattern(&C, Style::ChordTrigger, &mut out, &mut sc);
        assert_eq!((out.len(), out.step(0).len()), (1, 3));
    }

    #[test]
    fn the_modifiers() {
        use Transpose::*;
        assert_eq!(
            full(&C, Style::Up, 2, 0, Off, 0, 1, 0),
            [60, 64, 67, 72, 76, 79]
        );
        assert_eq!(
            full(&C, Style::Converge, 2, 0, Off, 0, 1, 0),
            [60, 67, 64, 72, 79, 76]
        );
        assert_eq!(full(&C, Style::Up, 1, 1, Off, 0, 1, 0), [64, 67, 60]);
        assert_eq!(
            full(&C, Style::Up, 1, 0, Shift, 2, 2, 0),
            [60, 64, 67, 62, 66, 69]
        );
        assert_eq!(
            full(&C, Style::Up, 1, 0, Major, 2, 2, 0),
            [60, 64, 67, 64, 67, 71]
        );
        assert_eq!(
            full(&[57, 60, 64], Style::Up, 1, 0, Minor, 2, 2, 9),
            [57, 60, 64, 60, 64, 67]
        );
    }

    #[test]
    fn velocity_fades_over_the_cycle() {
        assert_eq!(
            (
                velocity_at(100, 40, 0.0, 0, 8),
                velocity_at(100, 40, 0.0, 7, 8)
            ),
            (100, 100)
        );
        assert_eq!(velocity_at(100, 40, 1.0, 0, 8), 100);
        assert_eq!(velocity_at(100, 40, 1.0, 7, 8), 40);
    }

    #[test]
    fn swing_moves_every_second_step() {
        assert_eq!(step_start_in_beats(1, 0.5, 0.5), 0.5);
        assert!((step_start_in_beats(1, 0.5, 0.66) - 0.66).abs() < 1e-6);
        assert_eq!(step_at_beats(0.65, 0.5, 0.66), 0);
        assert_eq!(step_at_beats(0.67, 0.5, 0.66), 1);
    }
}

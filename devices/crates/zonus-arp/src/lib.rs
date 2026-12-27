//! The arpeggiator the Zonus devices share: it takes the keys held and plays a figure of them on a
//! grid of the song's beats, closing each note at its gate. Ported from
//! `devices/src/device/ArpDevice.cpp`; the step lane (rests, ties, levels, ratchets, octaves over the
//! style's pitches) is FM Six 2's.
//!
//! **The step is a function of musical time.** While the transport runs, the step due is the one the
//! song's position falls in (`pattern::step_at_beats`), so the figure lands on the grid and two
//! arpeggiators agree; stopped, it runs free from the first note. Nothing here allocates once built:
//! the buffers are reserved for every key at the longest a figure gets.

#![allow(clippy::needless_range_loop)]

pub mod pattern;

use pattern::{Pattern, Scratch, Shape, Style, build_full_pattern, step_at_beats, velocity_at};
use zonus_dsp::Lcg48;
use zonus_dsp::contract::mul_add_f64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retrigger {
    Off,
    Note,
    Beat,
}

impl Retrigger {
    pub fn from_index(i: i32) -> Self {
        match i {
            0 => Retrigger::Off,
            2 => Retrigger::Beat,
            _ => Retrigger::Note,
        }
    }
}

/// What a lane step does to the step of the figure it falls on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// Plays.
    On,
    /// Plays nothing.
    Rest,
    /// Plays nothing new: the note before holds through it.
    Tie,
}

impl StepKind {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => StepKind::Rest,
            2 => StepKind::Tie,
            _ => StepKind::On,
        }
    }
}

pub const LANE_STEPS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneStep {
    pub kind: StepKind,
    /// The step's velocity, 0..1 of the range; also the accent a device can modulate with.
    pub level: f32,
    /// How many times the step's notes strike within it, 1..4.
    pub ratchet: u8,
    /// Octaves added to the step's notes.
    pub octave: i32,
}

impl Default for LaneStep {
    fn default() -> Self {
        Self {
            kind: StepKind::On,
            level: 0.8,
            ratchet: 1,
            octave: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub division: i32,
    pub modifier: i32,
    pub shape: Shape,
    /// 0.05..0.98 of the step.
    pub gate: f32,
    /// 0.25..0.75: where the second step of a pair falls, 0.5 straight.
    pub swing: f32,
    pub hold: bool,
    pub retrigger: Retrigger,
    pub retrigger_beats: i32,
    /// How many times the figure plays before it stops, 0 for ever.
    pub repeats: i32,
    pub velocity_decay: f32,
    pub velocity_target: i32,
    /// The step lane: how many of its steps run, 0 for no lane.
    pub lane_length: usize,
    pub lane: [LaneStep; LANE_STEPS],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            division: 3,
            modifier: 0,
            shape: Shape {
                style: Style::Up,
                octaves: 1,
                offset: 0,
                transpose: pattern::Transpose::Off,
                distance: 0,
                steps: 1,
                root: 0,
            },
            gate: 0.5,
            swing: 0.5,
            hold: false,
            retrigger: Retrigger::Note,
            retrigger_beats: 4,
            repeats: 0,
            velocity_decay: 0.0,
            velocity_target: 40,
            lane_length: 0,
            lane: [LaneStep::default(); LANE_STEPS],
        }
    }
}

/// A note the arpeggiator starts or ends, on MIDI channel `channel` (0..=15): a step plays on the
/// channel of the first key held, and ends on the channel it played on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    On {
        note: i32,
        velocity: i32,
        accent: f32,
        channel: u8,
    },
    Off {
        note: i32,
        channel: u8,
    },
}

/// The block's timing, worked out once at its start.
#[derive(Clone, Copy, Debug, Default)]
struct Clock {
    rolling: bool,
    position: f64,
    beats_per_sample: f64,
    step_beats: f64,
    step_samples: f64,
    gate_samples: i32,
}

/// The most keys held and notes sounding at once.
const MAX_NOTES: usize = 128;

pub struct Arp {
    /// The keys held, in the order played: (note, velocity, channel).
    held: Vec<(i32, i32, u8)>,
    physically_down: usize,
    sounding: Vec<i32>,
    /// The channel the notes sounding play on.
    sounding_channel: u8,
    samples_left: i32,
    free_run: f64,
    last_step: Option<i64>,
    origin: i64,
    saw_new_note: bool,
    last_random: Option<usize>,
    random_once: Vec<usize>,
    rng: Lcg48,
    played: Vec<i32>,
    pattern: Pattern,
    scratch: Scratch,
    clock: Clock,
    /// A ratchet's further strikes in the step: how many are left, the samples between them, and
    /// the samples to the next.
    ratchet_left: u8,
    ratchet_period: f64,
    ratchet_timer: f64,
    /// The notes and velocity of the step being ratcheted.
    ratchet_notes: Vec<i32>,
    ratchet_velocity: i32,
    ratchet_accent: f32,
}

impl Default for Arp {
    fn default() -> Self {
        Self::new()
    }
}

impl Arp {
    /// Its random orders drawn from a generator seeded by the clock.
    pub fn new() -> Self {
        Self::with_rng(Lcg48::seeded_by_clock())
    }

    /// Its random orders drawn from a generator seeded with `seed`: the same orders every time.
    pub fn with_seed(seed: i64) -> Self {
        Self::with_rng(Lcg48::new(seed))
    }

    fn with_rng(rng: Lcg48) -> Self {
        Self {
            held: Vec::with_capacity(MAX_NOTES),
            physically_down: 0,
            sounding: Vec::with_capacity(MAX_NOTES),
            sounding_channel: 0,
            samples_left: 0,
            free_run: 0.0,
            last_step: None,
            origin: 0,
            saw_new_note: false,
            last_random: None,
            random_once: Vec::with_capacity(MAX_NOTES * 128),
            rng,
            played: Vec::with_capacity(MAX_NOTES),
            pattern: Pattern::with_room(MAX_NOTES),
            scratch: Scratch::with_room(MAX_NOTES),
            clock: Clock::default(),
            ratchet_left: 0,
            ratchet_period: 0.0,
            ratchet_timer: 0.0,
            ratchet_notes: Vec::with_capacity(MAX_NOTES),
            ratchet_velocity: 100,
            ratchet_accent: 0.0,
        }
    }

    /// Forgets every key and every note, as at `activate`.
    pub fn reset(&mut self) {
        self.held.clear();
        self.physically_down = 0;
        self.sounding.clear();
        self.samples_left = 0;
        self.free_run = 0.0;
        self.last_step = None;
        self.origin = 0;
        self.last_random = None;
        self.random_once.clear();
        self.ratchet_left = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The keys held, in the order played: what a picture of the figure is drawn from.
    pub fn held_notes(&self) -> impl ExactSizeIterator<Item = i32> + '_ {
        self.held.iter().map(|h| h.0)
    }

    /// A key down on channel 0. With HOLD, the first key after all were let go starts a new chord.
    pub fn note_on(&mut self, note: i32, velocity: i32, hold: bool) {
        self.note_on_channel(0, note, velocity, hold);
    }

    /// A key down on MIDI channel `channel` (0..=15). A key struck again keeps its place in the
    /// chord and its channel, and takes the new velocity.
    pub fn note_on_channel(&mut self, channel: u8, note: i32, velocity: i32, hold: bool) {
        if self.physically_down == 0 && hold {
            self.held.clear();
        }
        self.physically_down += 1;
        self.saw_new_note = true;
        if let Some(h) = self.held.iter_mut().find(|h| h.0 == note) {
            h.1 = velocity;
            return;
        }
        if self.held.len() < MAX_NOTES {
            self.held.push((note, velocity, channel));
        }
        self.random_once.clear();
    }

    /// A key up; with HOLD the note stays in the chord.
    pub fn note_off(&mut self, note: i32, hold: bool) {
        self.physically_down = self.physically_down.saturating_sub(1);
        if hold {
            return;
        }
        self.held.retain(|h| h.0 != note);
        self.random_once.clear();
    }

    /// Every key forgotten and every sounding note ended (the C++ `releaseEverything`, on an
    /// all-notes-off): the figure starts again from its next key, its free-running clock and its
    /// origin left as they were.
    pub fn all_off(&mut self, out: &mut Vec<Event>) {
        self.close(out);
        self.held.clear();
        self.physically_down = 0;
        self.last_step = None;
        self.last_random = None;
        self.random_once.clear();
        self.ratchet_left = 0;
    }

    fn close(&mut self, out: &mut Vec<Event>) {
        for &n in &self.sounding {
            out.push(Event::Off {
                note: n,
                channel: self.sounding_channel,
            });
        }
        self.sounding.clear();
        self.samples_left = 0;
    }

    /// 0 <= x < `below`.
    fn random(&mut self, below: usize) -> usize {
        self.rng.next_int_below(below.max(1) as i32) as usize
    }

    /// The timing of the block or piece about to run: the song's position at its start when the
    /// transport runs (else the free-running clock), at `bpm` (120 without one).
    pub fn begin(
        &mut self,
        s: &Settings,
        sample_rate: f64,
        bpm: f64,
        position: Option<f64>,
        playing: bool,
    ) {
        let bpm = if bpm > 1.0 { bpm } else { 120.0 };
        let samples_per_beat = (60.0 / bpm * sample_rate).max(1.0);
        let step_beats = pattern::division_in_beats(s.division, s.modifier).max(1.0e-4);
        let step_samples = (step_beats * samples_per_beat).max(1.0);
        self.clock = Clock {
            rolling: playing && position.is_some(),
            position: position.unwrap_or(0.0),
            beats_per_sample: 1.0 / samples_per_beat,
            step_beats,
            step_samples,
            gate_samples: ((step_samples * f64::from(s.gate)).floor() as i32).max(1),
        };
    }

    /// Sample `i` of the piece `begin` set up: what starts or ends there goes to `out`.
    pub fn tick(&mut self, i: usize, s: &Settings, out: &mut Vec<Event>) {
        if self.samples_left > 0 {
            self.samples_left -= 1;
            if self.samples_left == 0 {
                self.close(out);
            }
        }
        if self.ratchet_left > 0 {
            self.ratchet_timer -= 1.0;
            if self.ratchet_timer <= 0.0 {
                self.ratchet_left -= 1;
                self.ratchet_timer += self.ratchet_period;
                self.close(out);
                for k in 0..self.ratchet_notes.len() {
                    let note = self.ratchet_notes[k];
                    out.push(Event::On {
                        note,
                        velocity: self.ratchet_velocity,
                        accent: self.ratchet_accent,
                        channel: self.sounding_channel,
                    });
                    self.sounding.push(note);
                }
                self.samples_left = self.ratchet_gate();
            }
        }
        if self.held.is_empty() {
            self.last_step = None;
            self.last_random = None;
            self.free_run = 0.0;
            self.saw_new_note = false;
            return;
        }
        let c = self.clock;
        let beats = if c.rolling {
            // Fused, as clang compiles the C++ (`fmadd` in `processBlock`).
            mul_add_f64(i as f64, c.beats_per_sample, c.position)
        } else {
            let b = self.free_run * c.beats_per_sample;
            self.free_run += 1.0;
            b
        };
        let step = step_at_beats(beats, c.step_beats, s.swing);
        if self.last_step == Some(step) {
            return;
        }
        match s.retrigger {
            Retrigger::Note => {
                if self.saw_new_note && self.last_step.is_none() {
                    self.origin = step;
                }
            }
            Retrigger::Beat => {
                let every = f64::from(s.retrigger_beats.max(1));
                self.origin = step_at_beats((beats / every).floor() * every, c.step_beats, s.swing);
            }
            Retrigger::Off => self.origin = 0,
        }
        self.saw_new_note = false;
        self.last_step = Some(step);
        self.emit(step, s, out);
    }

    fn ratchet_gate(&self) -> i32 {
        let per = self.ratchet_period.max(2.0);
        (self.clock.gate_samples.min((per - 1.0) as i32)).max(1)
    }

    fn emit(&mut self, step: i64, s: &Settings, out: &mut Vec<Event>) {
        self.played.clear();
        self.played.extend(self.held.iter().map(|h| h.0));
        build_full_pattern(&self.played, &s.shape, &mut self.pattern, &mut self.scratch);
        if self.pattern.is_empty() {
            return;
        }
        let length = self.pattern.len();
        let since = step - self.origin;
        if s.repeats > 0 && since >= i64::from(s.repeats) * length as i64 {
            // Played out: nothing starts, and what still sounds (a swung step's gate can outlast
            // the step) is held to a gate from here, as the C++ device holds it.
            self.samples_left = self.plain_gate();
            return;
        }
        let cycle = since.rem_euclid(length as i64) as usize;
        let index = match s.shape.style {
            Style::Random => self.random(length),
            Style::RandomOther => {
                let mut i = self.random(length);
                if length > 1 && Some(i) == self.last_random {
                    i = (i + 1 + self.random(length - 1)) % length;
                }
                i
            }
            Style::RandomOnce => {
                if self.random_once.len() != length {
                    self.random_once.clear();
                    self.random_once.extend(0..length);
                    for i in (1..length).rev() {
                        let j = self.random(i + 1);
                        self.random_once.swap(i, j);
                    }
                }
                self.random_once[cycle]
            }
            _ => cycle,
        };
        self.last_random = Some(index);
        let lane = (s.lane_length > 0)
            .then(|| s.lane[(since.rem_euclid(s.lane_length.min(LANE_STEPS) as i64)) as usize]);
        if let Some(l) = lane {
            match l.kind {
                StepKind::Rest => {
                    self.close(out);
                    self.ratchet_left = 0;
                    return;
                }
                // The step before already holds through this one (it looked ahead when it began).
                StepKind::Tie => return,
                StepKind::On => {}
            }
        }
        self.close(out);
        self.ratchet_notes.clear();
        let channel = self.held.first().map_or(0, |h| h.2);
        self.sounding_channel = channel;
        let octave = lane.map_or(0, |l| l.octave * 12);
        let (accent, level) = lane.map_or((0.0, None), |l| (l.level, Some(l.level)));
        let mut velocity = 100;
        for k in 0..self.pattern.step(index).len() {
            // The key a note came from gives its velocity; a note stacked an octave or more up
            // (past 127 too, before it is clamped) asks the key it was lifted from.
            let from = self.pattern.step(index)[k];
            let note = (from + octave).clamp(0, 127);
            let played = self
                .held
                .iter()
                .find(|h| h.0 == from || (from - h.0) % 12 == 0)
                .or(self.held.first())
                .map_or(100, |h| h.1);
            velocity = match level {
                Some(l) => (1.0 + 126.0 * l.clamp(0.0, 1.0)).round() as i32,
                None => velocity_at(played, s.velocity_target, s.velocity_decay, cycle, length),
            };
            out.push(Event::On {
                note,
                velocity,
                accent,
                channel,
            });
            self.sounding.push(note);
            self.ratchet_notes.push(note);
        }
        let ratchet = lane.map_or(1, |l| l.ratchet.clamp(1, 4));
        if ratchet > 1 {
            self.ratchet_left = ratchet - 1;
            self.ratchet_period = self.clock.step_samples / f64::from(ratchet);
            self.ratchet_timer = self.ratchet_period;
            self.ratchet_velocity = velocity;
            self.ratchet_accent = accent;
            self.samples_left = self.ratchet_gate();
        } else {
            self.ratchet_left = 0;
            // Tied steps after this one: it holds through them and ends at the last one's gate.
            let ties = match lane {
                Some(_) => {
                    let len = s.lane_length.min(LANE_STEPS) as i64;
                    (1..len)
                        .take_while(|k| {
                            s.lane[((since + k).rem_euclid(len)) as usize].kind == StepKind::Tie
                        })
                        .count()
                }
                None => 0,
            };
            self.samples_left = self.plain_gate() + (ties as f64 * self.clock.step_samples) as i32;
        }
    }

    /// A step's gate in samples, short of the step by at least one.
    fn plain_gate(&self) -> i32 {
        self.clock
            .gate_samples
            .min((self.clock.step_samples as i32 - 1).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `frames` samples with `held` keys from the start and the transport as given; returns
    /// (frame, event) pairs.
    fn run(
        s: &Settings,
        held: &[i32],
        frames: usize,
        position: Option<f64>,
    ) -> Vec<(usize, Event)> {
        let mut a = Arp::with_seed(1);
        for &n in held {
            a.note_on(n, 100, s.hold);
        }
        a.begin(s, 48000.0, 120.0, position, position.is_some());
        let mut out = Vec::new();
        let mut all = Vec::new();
        for i in 0..frames {
            out.clear();
            a.tick(i, s, &mut out);
            all.extend(out.iter().map(|e| (i, *e)));
        }
        all
    }

    fn ons(events: &[(usize, Event)]) -> Vec<(usize, i32)> {
        events
            .iter()
            .filter_map(|(i, e)| match e {
                Event::On { note, .. } => Some((*i, *note)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn eighths_at_120_are_a_quarter_second_apart_and_close_at_the_gate() {
        let s = Settings::default();
        let e = run(&s, &[60, 64, 67], 48000, None);
        let on = ons(&e);
        assert_eq!(
            on[..4],
            [(0, 60), (12000, 64), (24000, 67), (36000, 60)],
            "{on:?}"
        );
        let first_off = e
            .iter()
            .find(|(_, e)| matches!(e, Event::Off { note: 60, .. }))
            .unwrap()
            .0;
        assert_eq!(first_off, 6000, "a gate of a half closes half way");
    }

    #[test]
    fn a_running_transport_puts_the_steps_on_the_songs_grid() {
        // Beat 10.25 at 120 BPM: the next eighth is beat 10.5, a quarter beat (6000 frames) on.
        let s = Settings::default();
        let on = ons(&run(&s, &[60], 30000, Some(10.25)));
        assert_eq!(on[0].0, 0, "the step in progress plays at once");
        assert_eq!(on[1].0, 6000, "the next on the grid: {on:?}");
        assert_eq!(on[2].0, 18000);
    }

    #[test]
    fn the_lane_rests_ties_ratchets_and_raises_an_octave() {
        let mut s = Settings {
            lane_length: 4,
            ..Settings::default()
        };
        s.lane[1].kind = StepKind::Rest;
        s.lane[2].ratchet = 2;
        s.lane[3].octave = 1;
        s.lane[3].level = 1.0;
        let e = run(&s, &[60], 48000, None);
        let on = ons(&e);
        println!("{on:?}");
        // Step 0 at 0; step 1 rests; step 2 at 24000 strikes twice (and 30000); step 3 an octave up.
        assert_eq!(on[..4], [(0, 60), (24000, 60), (30000, 60), (36000, 72)]);
        let velocity = e
            .iter()
            .find_map(|(i, e)| match e {
                Event::On {
                    velocity, accent, ..
                } if *i == 36000 => Some((*velocity, *accent)),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            velocity,
            (127, 1.0),
            "a full step is the loudest, and its accent"
        );
    }

    #[test]
    fn a_tie_holds_the_note_before() {
        let mut s = Settings {
            lane_length: 2,
            ..Settings::default()
        };
        s.lane[1].kind = StepKind::Tie;
        let e = run(&s, &[60], 24000, None);
        let off = e
            .iter()
            .find(|(_, e)| matches!(e, Event::Off { .. }))
            .unwrap()
            .0;
        assert_eq!(
            off, 18000,
            "the gate of the first step plus the whole tied step"
        );
    }

    #[test]
    fn hold_keeps_the_chord_and_a_new_key_starts_another() {
        let mut a = Arp::with_seed(1);
        a.note_on(60, 100, true);
        a.note_on(64, 100, true);
        a.note_off(60, true);
        a.note_off(64, true);
        assert!(!a.is_empty(), "latched");
        a.note_on(67, 100, true);
        assert_eq!(a.held.iter().map(|h| h.0).collect::<Vec<_>>(), [67]);
    }
}

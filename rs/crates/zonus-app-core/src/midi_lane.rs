//! The lane under the piano roll (the C++ `model/MidiLaneModel`): velocity, or one controller,
//! drawn as a value per tick and edited by dragging across it. It shares the roll's x-axis, so it
//! lives inside the piano roll and uses its `PianoRollView`; this is the arithmetic under it.

use zonus_model::midi_clip::{ClipEvent, EventType};

pub use crate::midi_event_list::Lists;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneKind {
    Velocity,
    Controller,
    PitchBend,
    ChannelPressure,
}

/// What the lane shows. A controller needs its number AND channel: CC 7 on channel 1 and on
/// channel 2 are two curves, and a lane that merged them would edit both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub kind: LaneKind,
    pub cc: i32,
    pub channel: i32,
}

impl Default for Spec {
    fn default() -> Self {
        Self::new(LaneKind::Velocity, 1)
    }
}

impl Spec {
    pub fn new(kind: LaneKind, cc: i32) -> Self {
        Self {
            kind,
            cc,
            channel: 1,
        }
    }

    /// Fourteen bits for a bend, seven for everything else.
    pub fn max_value(&self) -> i32 {
        if self.kind == LaneKind::PitchBend {
            16383
        } else {
            127
        }
    }

    /// Velocity is a property OF A NOTE; the rest are events in their own right.
    pub fn is_note_property(&self) -> bool {
        self.kind == LaneKind::Velocity
    }

    pub fn event_type(&self) -> EventType {
        match self.kind {
            LaneKind::PitchBend => EventType::PitchBend,
            LaneKind::ChannelPressure => EventType::ChannelPressure,
            LaneKind::Controller | LaneKind::Velocity => EventType::Controller,
        }
    }

    pub fn matches(&self, e: &ClipEvent) -> bool {
        if self.kind == LaneKind::Velocity
            || e.kind != self.event_type()
            || e.channel != self.channel
        {
            return false;
        }
        self.kind != LaneKind::Controller || e.a == self.cc
    }
}

/// A controller point in the lane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub tick: i64,
    pub value: i32,
}

/// Sorted by tick.
pub fn points(events: &[ClipEvent], spec: &Spec) -> Vec<Point> {
    events
        .iter()
        .filter(|e| spec.matches(e))
        .map(|e| Point {
            tick: e.tick,
            value: e.b,
        })
        .collect()
}

/// A controller value written at `tick`: the NEAREST matching event within reach is the one dragged
/// (or a slow drag leaves a trail one tick apart), and one is MADE only when nothing is there.
/// False when nothing changed, so a drag that
/// changed nothing writes no undo step.
pub fn set_value_at(
    l: &mut Lists,
    spec: &Spec,
    tick: i64,
    value: i32,
    tolerance_ticks: i64,
) -> bool {
    debug_assert!(!spec.is_note_property());
    if spec.is_note_property() {
        return false;
    }
    let v = value.clamp(0, spec.max_value());
    let mut nearest = None;
    let mut best = tolerance_ticks + 1;
    for (i, e) in l.events.iter().enumerate() {
        if spec.matches(e) {
            let d = (e.tick - tick).abs();
            if d <= best {
                best = d;
                nearest = Some(i);
            }
        }
    }
    if let Some(i) = nearest {
        if l.events[i].b == v {
            return false;
        }
        l.events[i].b = v;
        return true;
    }
    l.events.push(ClipEvent {
        tick,
        kind: spec.event_type(),
        channel: spec.channel,
        a: if spec.kind == LaneKind::Controller {
            spec.cc
        } else {
            0
        },
        b: v,
    });
    l.events.sort_by_key(|e| e.tick);
    true
}

/// The controller event the lane shows at `tick` removed -- never a note: a velocity has no "none".
pub fn remove_at(l: &mut Lists, spec: &Spec, tick: i64, tolerance_ticks: i64) -> bool {
    if spec.is_note_property() {
        return false;
    }
    match l
        .events
        .iter()
        .position(|e| spec.matches(e) && (e.tick - tick).abs() <= tolerance_ticks)
    {
        Some(i) => {
            l.events.remove(i);
            true
        }
        None => false,
    }
}

/// A controller's name for a menu: the number first (what a synth's manual gives), the standard
/// meaning after it. Every number 0..127 is offerable; out of range clamps.
pub fn controller_name(cc: i32) -> String {
    let n = cc.clamp(0, 127);
    match crate::controllers::name(n as u8) {
        None => format!("CC {n}"),
        Some(standard) => format!("CC {n}  {standard}"),
    }
}

/// The full name of ANY lane, for the picker: one function, so two lists never name a lane twice.
pub fn lane_name(s: &Spec) -> String {
    match s.kind {
        LaneKind::Velocity => "Velocity".into(),
        LaneKind::Controller => controller_name(s.cc),
        LaneKind::PitchBend => "Pitch Bend".into(),
        LaneKind::ChannelPressure => "Ch Pressure".into(),
    }
}

/// The shortlist at the top of the picker; every controller is reachable below it.
pub fn default_lanes() -> Vec<Spec> {
    use LaneKind::*;
    let cc = |n| Spec::new(Controller, n);
    // mod wheel, volume, pan, expression, sustain, cutoff
    vec![
        Spec::new(Velocity, 1),
        cc(1),
        cc(7),
        cc(10),
        cc(11),
        cc(64),
        cc(74),
        Spec::new(PitchBend, 1),
        Spec::new(ChannelPressure, 1),
    ]
}

/// The lane named for the 55 pixels of the key gutter: the NUMBER survives, not an ellipsis.
pub fn short_lane_name(s: &Spec) -> String {
    match s.kind {
        LaneKind::Velocity => "Vel".into(),
        LaneKind::Controller => format!("CC {}", s.cc),
        LaneKind::PitchBend => "Bend".into(),
        LaneKind::ChannelPressure => "Press".into(),
    }
}

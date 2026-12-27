//! What a MIDI clip plays, compiled once (the render half of the C++ `engine/MidiClip`:
//! `renderBlock` and `chaseBlock`).
//!
//! C++ rebuilt and sorted the whole schedule of every clip in every block, on the audio thread.
//! Here it is built when the clip is set, on the message thread, from the model's one answer to
//! "what does this clip play" (`MidiClip::for_each_scheduled`: the window, the loop, the reverse,
//! velocities through the gain and the fades), so a block is a binary search and a copy.

use zonus_model::midi_clip::MidiClip;
use zonus_model::midi_play::{EVENT_STREAMS, stream_of};
use zonus_model::smf;
use zonus_model::tempo_map::{TempoMap, beats_to_ticks};
use zonus_plugin_api::{Event, EventKind, EventList};

use crate::midi_schedule::{
    ScheduledEvent, note_off, note_on, schedule_block, scheduled_before, short_message,
};

/// One clip's schedule, and what a chase needs from it.
#[derive(Clone, Debug, Default)]
pub struct ClipPlan {
    pub(crate) muted: bool,
    /// Every on, off and other event in timeline ticks, in `scheduled_before` order.
    pub(crate) events: Vec<ScheduledEvent>,
    /// Every note as it sounds: start, end, its note-on.
    notes: Vec<(i64, i64, EventKind)>,
    /// The state events (all but poly pressure) in the order the schedule yields them, with their
    /// stream.
    states: Vec<(i64, usize, EventKind)>,
}

/// The chase's scratch, sized once: the latest state event per stream, and which streams it
/// touched, so a block resets only those.
#[derive(Clone, Debug)]
pub struct ChaseScratch {
    slot: Vec<i32>,
    latest: Vec<(i64, usize)>,
}

impl Default for ChaseScratch {
    fn default() -> Self {
        Self {
            slot: vec![-1; EVENT_STREAMS],
            latest: Vec::with_capacity(EVENT_STREAMS),
        }
    }
}

impl ClipPlan {
    /// Compile `clip`. Allocates: message thread.
    pub fn build(clip: &MidiClip) -> Self {
        // The model yields every note, then every other event: the order C++ pushed them in, which
        // the stable sort keeps among equals.
        let mut events = Vec::new();
        let mut others = Vec::new();
        let mut notes = Vec::new();
        let mut states = Vec::new();
        clip.for_each_scheduled(
            |s, e, n, velocity| {
                let on = note_on(n.channel, n.note_number, velocity);
                events.push(ScheduledEvent { tick: s, kind: on });
                events.push(ScheduledEvent {
                    tick: e,
                    kind: note_off(n.channel, n.note_number),
                });
                notes.push((s, e, on));
            },
            |tick, ev| {
                let kind = short_message(&smf::event_bytes(ev));
                others.push(ScheduledEvent { tick, kind });
                // Poly pressure is a gesture on one sounding note, not a state to chase.
                if ev.kind != zonus_model::midi_clip::EventType::PolyPressure {
                    states.push((tick, stream_of(ev), kind));
                }
            },
        );
        events.extend(others);
        events.sort_by(scheduled_before); // stable
        Self {
            muted: clip.muted,
            events,
            notes,
            states,
        }
    }

    /// The events landing in `start .. start + n`. A muted clip plays nothing and owes nothing.
    pub fn render_block(
        &self,
        map: &TempoMap,
        sample_rate: f64,
        start: i64,
        n: usize,
        dest: &mut EventList,
    ) {
        if !self.muted {
            schedule_block(&self.events, map, sample_rate, start, n, dest);
        }
    }

    /// Re-trigger what is ALREADY SOUNDING at `at`, at offset 0: the last value of each state stream
    /// before it first (state before sound), then every note started strictly before it and still
    /// sounding (one starting exactly there is the render's own). Its off arrives where it belongs,
    /// since the render places every event by tick. Mute is not applied: a chase only releases.
    pub fn chase_block(
        &self,
        map: &TempoMap,
        sample_rate: f64,
        at: i64,
        dest: &mut EventList,
        scratch: &mut ChaseScratch,
    ) {
        if sample_rate <= 0.0 {
            return;
        }
        let pos = beats_to_ticks(map.time_to_beat(at as f64 / sample_rate));
        scratch.latest.clear();
        for (i, (tick, stream, _)) in self.states.iter().enumerate() {
            if *tick >= pos {
                continue;
            }
            match scratch.slot[*stream] {
                -1 => {
                    scratch.slot[*stream] = scratch.latest.len() as i32;
                    scratch.latest.push((*tick, i));
                }
                k => {
                    let same = &mut scratch.latest[k as usize];
                    if *tick >= same.0 {
                        *same = (*tick, i);
                    }
                }
            }
        }
        for (_, i) in &scratch.latest {
            let (_, stream, kind) = self.states[*i];
            dest.push(Event { time: 0, kind });
            scratch.slot[stream] = -1;
        }
        for (s, e, on) in &self.notes {
            if *s < pos && *e > pos {
                dest.push(Event { time: 0, kind: *on });
            }
        }
    }
}

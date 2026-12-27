//! A MIDI clip to and from its box (`model/MidiClipIo.h`). Notes are one array of objects, not
//! parallel arrays; events are named by type, not numbered. A malformed note or an event of a
//! type from a later version is skipped, never defaulted into being.

use zonus_box::{BoxData, BoxGraph, Object, Uuid, Value};

use crate::midi_clip::{ClipEvent, EventType, LAST_FADE_CURVE, MidiClip, Note};
use crate::schema::key;
use crate::tempo_map::PPQN;

fn prop<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.as_object().and_then(|o| o.get(k))
}

pub fn notes_to_value(notes: &[Note]) -> Value {
    notes
        .iter()
        .map(|n| {
            Object::new()
                .with("t", n.start_tick)
                .with("len", n.length_ticks)
                .with("n", n.note_number)
                .with("v", n.velocity)
                .with("ch", n.channel)
                .into()
        })
        .collect()
}

/// What `notes_to_value` wrote; a note with no start or number, or no length left, is skipped.
pub fn notes_from_value(v: &Value) -> Vec<Note> {
    v.as_array()
        .unwrap_or(&[])
        .iter()
        .filter(|e| prop(e, "t").is_some() && prop(e, "n").is_some())
        .filter_map(|e| {
            let n = Note {
                start_tick: e.get("t").to_int64(),
                length_ticks: prop(e, "len").map_or(i64::from(PPQN / 4), Value::to_int64),
                note_number: e.get("n").to_int().clamp(0, 127),
                velocity: prop(e, "v").map_or(100, |x| x.to_int().clamp(1, 127)),
                channel: prop(e, "ch").map_or(1, |x| x.to_int().clamp(1, 16)),
            };
            (n.length_ticks > 0).then_some(n)
        })
        .collect()
}

pub fn events_to_value(events: &[ClipEvent]) -> Value {
    events
        .iter()
        .map(|e| {
            Object::new()
                .with("t", e.tick)
                .with("type", e.kind.name())
                .with("ch", e.channel)
                .with("a", e.a)
                .with("b", e.b)
                .into()
        })
        .collect()
}

pub fn events_from_value(v: &Value) -> Vec<ClipEvent> {
    v.as_array()
        .unwrap_or(&[])
        .iter()
        .filter(|e| prop(e, "t").is_some() && prop(e, "type").is_some())
        .filter_map(|e| {
            let kind = EventType::from_name(&e.get("type").to_text())?;
            let raw_b = prop(e, "b").map_or(0, Value::to_int);
            Some(ClipEvent {
                tick: e.get("t").to_int64(),
                kind,
                channel: prop(e, "ch").map_or(1, |x| x.to_int().clamp(1, 16)),
                a: prop(e, "a").map_or(0, |x| x.to_int().clamp(0, 127)),
                b: if kind == EventType::PitchBend {
                    raw_b.clamp(0, 16383)
                } else {
                    raw_b.clamp(0, 127)
                },
            })
        })
        .collect()
}

/// Writes the clip's properties onto its box; the caller owns the transaction.
pub fn write(g: &mut BoxGraph, b: Uuid, clip: &MidiClip) {
    g.set(b, key::TIMELINE_TICK, clip.timeline_start_tick);
    g.set(b, key::WINDOW_OFFSET_TICK, clip.window_offset_tick);
    g.set(b, key::WINDOW_LENGTH_TICK, clip.window_length_ticks);
    if !clip.name.is_empty() {
        g.set(b, key::NAME, clip.name.as_str());
    }
    if clip.colour != 0 {
        g.set(b, key::COLOUR, clip.colour as i32);
    }
    g.set(b, key::GAIN, f64::from(clip.gain));
    g.set(b, key::MUTED, clip.muted);
    g.set(b, key::REVERSED, clip.reversed);
    g.set(b, key::LOOP_ENABLED, clip.loop_length_ticks > 0);
    g.set(b, key::LOOP_LENGTH_TICKS, clip.loop_length_ticks);
    g.set(b, key::FADE_IN_TICKS, clip.fade_in_ticks);
    g.set(b, key::FADE_OUT_TICKS, clip.fade_out_ticks);
    g.set(b, key::FADE_IN_CURVE, clip.fade_in_curve);
    g.set(b, key::FADE_OUT_CURVE, clip.fade_out_curve);
    g.set(b, key::NOTES, notes_to_value(clip.notes()));
    g.set(b, key::EVENTS, events_to_value(clip.events()));
}

/// A clip from its box; an absent property takes the clip's own default.
pub fn read(b: &BoxData) -> MidiClip {
    let mut c = MidiClip::default();
    let has = |k: &str| b.has(k);
    if has(key::TIMELINE_TICK) {
        c.timeline_start_tick = b.get(key::TIMELINE_TICK).to_int64();
    }
    if has(key::WINDOW_OFFSET_TICK) {
        c.window_offset_tick = b.get(key::WINDOW_OFFSET_TICK).to_int64();
    }
    if has(key::WINDOW_LENGTH_TICK) {
        c.window_length_ticks = b.get(key::WINDOW_LENGTH_TICK).to_int64();
    }
    if has(key::NAME) {
        c.name = b.get(key::NAME).to_text();
    }
    if has(key::COLOUR) {
        c.colour = crate::schema::colour_argb(&b.get(key::COLOUR));
    }
    if has(key::GAIN) {
        c.gain = (b.get(key::GAIN).to_double() as f32).clamp(0.0, 4.0);
    }
    if has(key::MUTED) {
        c.muted = b.get(key::MUTED).to_bool();
    }
    if has(key::REVERSED) {
        c.reversed = b.get(key::REVERSED).to_bool();
    }
    if has(key::LOOP_LENGTH_TICKS) {
        c.loop_length_ticks = b.get(key::LOOP_LENGTH_TICKS).to_int64().max(0);
    }
    if has(key::FADE_IN_TICKS) {
        c.fade_in_ticks = b.get(key::FADE_IN_TICKS).to_int64().max(0);
    }
    if has(key::FADE_OUT_TICKS) {
        c.fade_out_ticks = b.get(key::FADE_OUT_TICKS).to_int64().max(0);
    }
    if has(key::FADE_IN_CURVE) {
        c.fade_in_curve = b.get(key::FADE_IN_CURVE).to_int().clamp(0, LAST_FADE_CURVE);
    }
    if has(key::FADE_OUT_CURVE) {
        c.fade_out_curve = b
            .get(key::FADE_OUT_CURVE)
            .to_int()
            .clamp(0, LAST_FADE_CURVE);
    }
    for n in notes_from_value(&b.get(key::NOTES)) {
        c.add_note(n);
    }
    for e in events_from_value(&b.get(key::EVENTS)) {
        c.add_event(e);
    }
    c
}

//! REAPER MIDI items and click sources into our MIDI clips (`ReaperImportMidi.cpp`).

use std::collections::BTreeMap;

use super::super::rpp::Node;
use super::super::session::{ImportedSession, MidiClip, MidiEvent, MidiEventKind, MidiNote};
use super::report::Tally;
use crate::click_notes::{self, Rate, Voice};
use crate::meter_map::MeterMap;
use crate::tempo_map::TempoMap;

/// `String::getHexValue32`: the hex digits of the text, anything else skipped, wrapping.
fn hex_value(s: &str) -> i32 {
    s.chars()
        .filter_map(|c| c.to_digit(16))
        .fold(0u32, |v, d| (v << 4) | d) as i32
}

/// REAPER's CLICK SOURCE becomes the notes it would have played: on the session's own beats, by
/// the rule Fill with Click uses, on the metronome's notes, its two VOL sliders as velocities.
pub(super) fn click_item_to_midi(
    item: &Node,
    source: &Node,
    session: &ImportedSession,
) -> MidiClip {
    let mut clip = MidiClip {
        name: item.text_of("NAME", 0, "Click"),
        ..MidiClip::default()
    };
    let tempo = TempoMap::new(session.tempo_points.clone());
    let meter = MeterMap::new(session.meter_points.clone());
    let position = item.number_of("POSITION", 0, 0.0);
    let start_beat = tempo.time_to_beat(position);
    let end_beat = tempo.time_to_beat(position + item.number_of("LENGTH", 0, 0.0).max(0.0));
    clip.start_beat = start_beat;
    clip.length_beats = (end_beat - start_beat).max(0.0);

    let vol = source.child("VOL");
    let down_level = vol.map_or(1.0, |v| v.number(0, 0.5) * 2.0);
    let beat_level = vol.map_or(0.7, |v| v.number(1, 0.25) * 2.0);
    let velocity = |level: f64| ((level.clamp(0.0, 1.0) * 127.0).round() as i32).clamp(1, 127);

    let voice = Voice::default();
    for b in click_notes::beats_in_span(
        &meter,
        start_beat,
        end_beat,
        Rate::default(),
        None,
        click_notes::MAX_BEATS,
    ) {
        clip.notes.push(MidiNote {
            start_beat: b.beat,
            length_beats: voice.length_beats,
            note: click_notes::note_for(&voice, b.accent),
            velocity: velocity(if b.accent == click_notes::Accent::Downbeat {
                down_level
            } else {
                beat_level
            }),
            channel: voice.channel,
        });
    }
    clip
}

/// REAPER's MIDI source into notes and events. `HASDATA <flag> <ppq> QN` gives the ticks per
/// quarter; each `E` (or selected `e`) line is a delta in those ticks and three hex bytes, walked in
/// file order. A note-on at velocity 0 is a note-off; a note still open at the end is cut there.
pub(super) fn midi_item_to_clip(
    item: &Node,
    source: &Node,
    session: &ImportedSession,
    tally: &mut Tally,
) -> MidiClip {
    let mut clip = MidiClip {
        name: item.text_of("NAME", 0, ""),
        ..MidiClip::default()
    };
    let ppq = source.number_of("HASDATA", 1, 960.0).max(1.0);
    let tempo = TempoMap::new(session.tempo_points.clone());
    let position = item.number_of("POSITION", 0, 0.0);
    let length = item.number_of("LENGTH", 0, 0.0).max(0.0);
    clip.start_beat = tempo.time_to_beat(position);
    clip.length_beats = (tempo.time_to_beat(position + length) - clip.start_beat).max(0.0);
    // SOFFS is seconds into a source that has none: a duration from zero through the tempo map.
    let soffs = item.number_of("SOFFS", 0, 0.0).max(0.0);
    clip.window_offset_beats = if soffs > 0.0 {
        tempo.time_to_beat(soffs)
    } else {
        0.0
    };

    let mut open: BTreeMap<i32, (f64, i32)> = BTreeMap::new(); // (channel << 8 | note) -> start, velocity
    let (mut ticks, mut last_tick) = (0.0, 0.0);
    let mut unrepresentable = 0;
    for line in &source.children {
        if line.is_chunk || (line.name != "E" && line.name != "e") {
            continue;
        }
        ticks += line.number(0, 0.0);
        last_tick = ticks;
        let status = hex_value(&line.text_or(1, ""));
        let d1 = hex_value(&line.text_or(2, ""));
        let d2 = hex_value(&line.text_or(3, ""));
        let kind = status & 0xF0;
        let chan = (status & 0x0F) + 1;

        if kind != 0x90 && kind != 0x80 {
            // CC 123 (all notes off) ends every REAPER MIDI source: housekeeping, skipped silently.
            if kind == 0xB0 && d1 == 0x7B {
                continue;
            }
            let (k, a, b) = match kind {
                0xA0 => (MidiEventKind::PolyPressure, d1 & 0x7F, d2 & 0x7F),
                0xB0 => (MidiEventKind::Controller, d1 & 0x7F, d2 & 0x7F),
                0xC0 => (MidiEventKind::ProgramChange, d1 & 0x7F, 0),
                0xD0 => (MidiEventKind::ChannelPressure, 0, d1 & 0x7F),
                0xE0 => (
                    MidiEventKind::PitchBend,
                    0,
                    (d1 & 0x7F) | ((d2 & 0x7F) << 7),
                ),
                _ => {
                    unrepresentable += 1; // system messages
                    continue;
                }
            };
            clip.events.push(MidiEvent {
                start_beat: ticks / ppq,
                kind: k,
                channel: chan.clamp(1, 16),
                a,
                b,
            });
            continue;
        }

        let key = (chan << 8) | (d1 & 0x7F);
        if kind == 0x90 && d2 > 0 {
            open.insert(key, (ticks / ppq, d2)); // a second on replaces the first
            continue;
        }
        let Some((start, vel)) = open.remove(&key) else {
            continue; // an off with no on
        };
        clip.notes.push(MidiNote {
            start_beat: start,
            length_beats: (1.0 / ppq).max(ticks / ppq - start),
            note: d1 & 0x7F,
            velocity: vel.clamp(1, 127),
            channel: chan.clamp(1, 16),
        });
    }
    for (key, (start, vel)) in open {
        clip.notes.push(MidiNote {
            start_beat: start,
            length_beats: (1.0 / ppq).max(last_tick / ppq - start),
            note: key & 0x7F,
            velocity: vel.clamp(1, 127),
            channel: (key >> 8).clamp(1, 16),
        });
    }
    // C++ sorted with `std::sort`, which may order notes of one start differently; this is
    // stable. The oracle decides whether that shows.
    clip.notes.sort_by(|a, b| {
        a.start_beat
            .partial_cmp(&b.start_beat)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // A looped MIDI clip repeats its content, only when the item asks for it.
    if item.flag_of("LOOP", 0, false) && last_tick > 0.0 {
        clip.loop_length_beats = last_tick / ppq;
    }
    tally.midi_non_note_events += unrepresentable;
    clip
}

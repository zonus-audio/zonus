//! The `midi` ops of the script runner: MIDI clips.

use zonus_box::{Uuid, Value};
use zonus_model::midi_clip::MidiClip;
use zonus_model::midi_clip_io;
use zonus_model::project::MidiClipPlacement;

use super::*;

/// A MIDI clip from a script op.
fn midi_clip_of(op: &Value) -> MidiClip {
    let mut c = MidiClip::default();
    c.timeline_start_tick = i64_(op, "start");
    c.window_offset_tick = i64_(op, "offset");
    if op.has_property("length") {
        c.window_length_ticks = i64_(op, "length");
    }
    c.name = text(op, "name");
    c.colour = i64_(op, "argb") as u32;
    if op.has_property("gain") {
        c.gain = num(op, "gain") as f32;
    }
    for n in midi_clip_io::notes_from_value(op.get("notes")) {
        c.add_note(n);
    }
    for e in midi_clip_io::events_from_value(op.get("events")) {
        c.add_event(e);
    }
    c
}

impl Runner {
    /// `[{clip, start, offset, length, target}, ...]` under `k`.
    pub(super) fn placements(&self, op: &Value, k: &str) -> Result<Vec<MidiClipPlacement>, String> {
        let mut list = Vec::new();
        for v in op.get(k).as_array().unwrap_or(&[]) {
            list.push(MidiClipPlacement {
                clip: self.box_arg(v, "clip")?,
                timeline_start_tick: i64_(v, "start"),
                window_offset_tick: i64_(v, "offset"),
                window_length_ticks: i64_(v, "length"),
                target_track: self.box_arg(v, "target")?,
            });
        }
        Ok(list)
    }

    pub(super) fn bind_first(&mut self, op: &Value, made: &[Uuid]) {
        if let Some(first) = made.first() {
            self.bind(op, *first);
        }
    }

    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_midi(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            "addMidiClip" => {
                let t = self.box_arg(op, "track")?;
                let id = self.p.add_midi_clip_box(t, &midi_clip_of(op));
                self.bind(op, id);
            }
            "removeMidiClips" => {
                let clips = self.box_list(op, "clips")?;
                self.p.remove_midi_clips(&clips, int(op, "ripple"));
            }
            "duplicateMidiClips" => {
                let clips = self.box_list(op, "clips")?;
                let made = self.p.duplicate_midi_clips(&clips);
                self.bind_first(op, &made);
            }
            "splitMidiClips" => {
                let clips = self.box_list(op, "clips")?;
                let made = self.p.split_midi_clips(&clips, i64_(op, "tick"));
                self.bind_first(op, &made);
            }
            "setMidiClipPlacements" => {
                let list = self.placements(op, "placements")?;
                self.p.set_midi_clip_placements(&list);
            }
            _ => {
                if !op.has_property("clip") {
                    return Ok(false);
                }
                let c = self.box_arg(op, "clip")?;
                let p = &mut self.p;
                match name {
                    "setMidiClipContent" => p.set_midi_clip_content(c, &midi_clip_of(op)),
                    "setMidiClipReversed" => p.set_midi_clip_reversed(c, flag(op, "value")),
                    "setMidiClipMuted" => p.set_midi_clip_muted(c, flag(op, "value")),
                    "setMidiClipLoop" => p.set_midi_clip_loop(c, i64_(op, "unit")),
                    "setMidiClipGain" => p.set_midi_clip_gain(c, num(op, "value") as f32),
                    "setMidiClipFades" => p.set_midi_clip_fades(c, i64_(op, "in"), i64_(op, "out")),
                    _ => return Ok(false),
                }
            }
        }
        Ok(true)
    }
}

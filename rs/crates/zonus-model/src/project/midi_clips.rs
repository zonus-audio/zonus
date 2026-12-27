//! MIDI clips, graph side (`ProjectMidiClips.cpp`): a clip box per clip, positioned in ticks. The
//! verbs are bulk and the single-clip ones call them, so one gesture over a selection is one undo
//! step.

use zonus_box::Uuid;

use super::{Project, TrackCaps};
use crate::midi_clip::MidiClip;
use crate::midi_clip_io;
use crate::schema::{self, key, types};
use crate::tempo_map::PPQN;

/// Where a MIDI clip goes: its start, its window, and (nil: its own) the track it lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiClipPlacement {
    pub clip: Uuid,
    pub timeline_start_tick: i64,
    pub window_offset_tick: i64,
    pub window_length_ticks: i64,
    pub target_track: Uuid,
}

impl Project {
    /// A MIDI clip box on a track that takes clips (not the master, not a VCA), one undo step.
    pub fn add_midi_clip_box(&mut self, track: Uuid, clip: &MidiClip) -> Uuid {
        if !self.graph.contains(track) || !self.caps(track).is_some_and(|c| c.allows_clips()) {
            return Uuid::nil();
        }
        self.graph.begin_transaction();
        let id = self.materialize_midi_clip(track, clip);
        self.graph.commit_transaction();
        id
    }

    pub(super) fn materialize_midi_clip(&mut self, track: Uuid, clip: &MidiClip) -> Uuid {
        let id = self.graph.create_box(types::MIDI_CLIP);
        midi_clip_io::write(&mut self.graph, id, clip);
        schema::append_child(&mut self.graph, track, key::MIDI_CLIPS, id);
        id
    }

    /// The clip as its box holds it.
    pub fn midi_clip(&self, clip: Uuid) -> Option<MidiClip> {
        self.graph
            .get_box(clip)
            .filter(|b| b.box_type() == types::MIDI_CLIP)
            .map(midi_clip_io::read)
    }

    /// The track whose `midiClips` lists the clip; nil when none does.
    pub fn track_of_midi_clip(&self, clip: Uuid) -> Uuid {
        self.tracks()
            .into_iter()
            .find(|t| {
                self.graph
                    .get_box(*t)
                    .is_some_and(|b| schema::child_ids(b, key::MIDI_CLIPS).contains(&clip))
            })
            .unwrap_or(Uuid::nil())
    }

    pub fn midi_clip_ids(&self, track: Uuid) -> Vec<Uuid> {
        self.track_box(track)
            .map(|b| schema::child_ids(b, key::MIDI_CLIPS))
            .unwrap_or_default()
    }

    /// Removes clips, one step. `ripple`: 1 closes each gap on the clip's own track, 2 on every
    /// track -- clips starting at or after the gap's end move left by its length.
    pub fn remove_midi_clips(&mut self, clips: &[Uuid], ripple: i32) {
        if clips.is_empty() {
            return;
        }
        let gaps: Vec<(Uuid, i64, i64)> = if ripple != 0 {
            clips
                .iter()
                .filter_map(|c| {
                    self.midi_clip(*c).map(|m| {
                        (
                            self.track_of_midi_clip(*c),
                            m.timeline_start_tick,
                            m.window_length_ticks,
                        )
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        self.graph.begin_transaction();
        for &c in clips {
            let track = self.track_of_midi_clip(c);
            if track.is_nil() {
                continue;
            }
            schema::remove_child(&mut self.graph, track, key::MIDI_CLIPS, c);
            self.graph.delete_box(c);
        }
        for (gap_track, from, length) in gaps {
            for t in self.tracks() {
                if ripple == 1 && t != gap_track {
                    continue;
                }
                for id in self.midi_clip_ids(t) {
                    let Some(b) = self.graph.get_box(id) else {
                        continue;
                    };
                    let start = b.get(key::TIMELINE_TICK).to_int64();
                    if start >= from + length {
                        self.graph.set(id, key::TIMELINE_TICK, start - length);
                    }
                }
            }
        }
        self.graph.commit_transaction();
    }

    pub fn remove_midi_clip(&mut self, clip: Uuid, ripple: i32) {
        self.remove_midi_clips(&[clip], ripple);
    }

    /// Each clip copied back to back after itself, by its own length; one step. The copies.
    pub fn duplicate_midi_clips(&mut self, clips: &[Uuid]) -> Vec<Uuid> {
        let mut made = Vec::new();
        if clips.is_empty() {
            return made;
        }
        self.graph.begin_transaction();
        for &c in clips {
            let track = self.track_of_midi_clip(c);
            let Some(mut copy) = self.midi_clip(c).filter(|_| !track.is_nil()) else {
                continue;
            };
            copy.timeline_start_tick += copy.window_length_ticks;
            made.push(self.materialize_midi_clip(track, &copy));
        }
        self.graph.commit_transaction();
        made
    }

    pub fn duplicate_midi_clip(&mut self, clip: Uuid) -> Uuid {
        self.duplicate_midi_clips(&[clip])
            .first()
            .copied()
            .unwrap_or(Uuid::nil())
    }

    /// Each clip the tick falls inside cut in two; one step. The right halves.
    pub fn split_midi_clips(&mut self, clips: &[Uuid], timeline_tick: i64) -> Vec<Uuid> {
        let mut made = Vec::new();
        if clips.is_empty() {
            return made;
        }
        self.graph.begin_transaction();
        for &c in clips {
            let track = self.track_of_midi_clip(c);
            let Some(clip) = self.midi_clip(c).filter(|_| !track.is_nil()) else {
                continue;
            };
            let Some((left, right)) = clip.split_at_timeline_tick(timeline_tick) else {
                continue;
            };
            midi_clip_io::write(&mut self.graph, c, &left);
            made.push(self.materialize_midi_clip(track, &right));
        }
        self.graph.commit_transaction();
        made
    }

    pub fn split_midi_clip(&mut self, clip: Uuid, timeline_tick: i64) -> Uuid {
        self.split_midi_clips(&[clip], timeline_tick)
            .first()
            .copied()
            .unwrap_or(Uuid::nil())
    }

    /// The MIDI clips among `clips` on `track` consolidated into one as they play
    /// (`MidiClip::glued`), one undo step: the listed clips on the track are deleted and the
    /// crossfades redone. The glued clip; nil for fewer than two of them on the track, or a
    /// frozen track.
    pub fn glue_midi_clips(&mut self, track: Uuid, clips: &[Uuid]) -> Uuid {
        if self.is_track_edit_locked(track) {
            return Uuid::nil();
        }
        let on_track: Vec<Uuid> = self
            .midi_clip_ids(track)
            .into_iter()
            .filter(|c| clips.contains(c))
            .collect();
        let held: Vec<MidiClip> = on_track.iter().filter_map(|c| self.midi_clip(*c)).collect();
        let Some(glued) = MidiClip::glued(&held) else {
            return Uuid::nil();
        };
        self.graph.begin_transaction();
        for &c in &on_track {
            schema::remove_child(&mut self.graph, track, key::MIDI_CLIPS, c);
            self.graph.delete_box(c);
        }
        let id = self.materialize_midi_clip(track, &glued);
        self.crossfade_overlaps(track);
        self.graph.commit_transaction();
        id
    }

    /// The clip a recording over `[from, to)` lands on: the earliest whose window overlaps it.
    pub fn midi_clip_to_overdub(&self, track: Uuid, from_tick: i64, to_tick: i64) -> Uuid {
        let Some(tb) = self.graph.get_box(track) else {
            return Uuid::nil();
        };
        let mut best: Option<(Uuid, i64)> = None;
        for id in schema::child_ids(tb, key::MIDI_CLIPS) {
            let Some(c) = self.midi_clip(id) else {
                continue;
            };
            let (start, end) = (
                c.timeline_start_tick,
                c.timeline_start_tick + c.window_length_ticks,
            );
            if end <= from_tick || start >= to_tick {
                continue;
            }
            if best.is_none_or(|(_, s)| start < s) {
                best = Some((id, start));
            }
        }
        best.map_or(Uuid::nil(), |(id, _)| id)
    }

    /// Notes, events and the window together, one step.
    pub fn set_midi_clip_content(&mut self, clip: Uuid, content: &MidiClip) {
        if !self.graph.contains(clip) {
            return;
        }
        self.graph.begin_transaction();
        self.graph.set(
            clip,
            key::NOTES,
            midi_clip_io::notes_to_value(content.notes()),
        );
        self.graph.set(
            clip,
            key::EVENTS,
            midi_clip_io::events_to_value(content.events()),
        );
        self.graph
            .set(clip, key::WINDOW_OFFSET_TICK, content.window_offset_tick);
        self.graph
            .set(clip, key::WINDOW_LENGTH_TICK, content.window_length_ticks);
        self.graph.commit_transaction();
    }

    fn set_on_midi_clip(&mut self, clip: Uuid, values: Vec<(&str, zonus_box::Value)>) {
        if !self.graph.contains(clip) {
            return;
        }
        self.graph.begin_transaction();
        for (k, v) in values {
            self.graph.set(clip, k, v);
        }
        self.graph.commit_transaction();
    }

    pub fn set_midi_clip_reversed(&mut self, clip: Uuid, reversed: bool) {
        self.set_on_midi_clip(clip, vec![(key::REVERSED, reversed.into())]);
    }

    pub fn set_midi_clip_muted(&mut self, clip: Uuid, muted: bool) {
        self.set_on_midi_clip(clip, vec![(key::MUTED, muted.into())]);
    }

    /// The loop unit (0: not looped) and its flag, one step.
    pub fn set_midi_clip_loop(&mut self, clip: Uuid, unit_ticks: i64) {
        let unit = unit_ticks.max(0);
        self.set_on_midi_clip(
            clip,
            vec![
                (key::LOOP_LENGTH_TICKS, unit.into()),
                (key::LOOP_ENABLED, (unit > 0).into()),
            ],
        );
    }

    /// A velocity multiplier, 0..=4.
    pub fn set_midi_clip_gain(&mut self, clip: Uuid, gain: f32) {
        self.set_on_midi_clip(
            clip,
            vec![(key::GAIN, f64::from(gain.clamp(0.0, 4.0)).into())],
        );
    }

    /// Both fades in ticks, one step, clamped so they cannot overlap: the in keeps what it asked for.
    pub fn set_midi_clip_fades(&mut self, clip: Uuid, fade_in_ticks: i64, fade_out_ticks: i64) {
        let Some(b) = self.graph.get_box(clip) else {
            return;
        };
        let len = b.get(key::WINDOW_LENGTH_TICK).to_int64().max(1);
        let fin = fade_in_ticks.clamp(0, len);
        let fout = fade_out_ticks.clamp(0, len - fin);
        self.set_on_midi_clip(
            clip,
            vec![
                (key::FADE_IN_TICKS, fin.into()),
                (key::FADE_OUT_TICKS, fout.into()),
            ],
        );
    }

    /// Moves, trims and lane changes as ONE undo step, the lanes' crossfades re-made with them.
    pub fn set_midi_clip_placements(&mut self, placements: &[MidiClipPlacement]) {
        if placements.is_empty() {
            return;
        }
        self.graph.begin_transaction();
        self.place_midi_clips_in_transaction(placements);
        self.graph.commit_transaction();
    }

    pub fn set_midi_clip_placement(&mut self, p: MidiClipPlacement) {
        self.set_midi_clip_placements(&[p]);
    }

    pub(crate) fn place_midi_clips_in_transaction(&mut self, placements: &[MidiClipPlacement]) {
        let mut touched: Vec<Uuid> = Vec::new();
        let touch = |t: Uuid, touched: &mut Vec<Uuid>| {
            if !touched.contains(&t) {
                touched.push(t);
            }
        };
        for p in placements {
            if !self.graph.contains(p.clip) {
                continue;
            }
            let from = self.track_of_midi_clip(p.clip);
            // A frozen track's clips are locked.
            if !from.is_nil() && self.is_track_edit_locked(from) {
                continue;
            }
            touch(from, &mut touched);
            let target_takes = self
                .track_box(p.target_track)
                .is_some_and(|b| TrackCaps::of(b).allows_clips());
            if !p.target_track.is_nil() && target_takes && !from.is_nil() && from != p.target_track
            {
                schema::remove_child(&mut self.graph, from, key::MIDI_CLIPS, p.clip);
                schema::append_child(&mut self.graph, p.target_track, key::MIDI_CLIPS, p.clip);
            }
            self.graph
                .set(p.clip, key::TIMELINE_TICK, p.timeline_start_tick.max(0));
            self.graph
                .set(p.clip, key::WINDOW_OFFSET_TICK, p.window_offset_tick);
            self.graph.set(
                p.clip,
                key::WINDOW_LENGTH_TICK,
                p.window_length_ticks.max(i64::from(PPQN / 8)),
            );
            let now = self.track_of_midi_clip(p.clip);
            touch(now, &mut touched);
        }
        for t in touched {
            if !t.is_nil() {
                self.crossfade_overlaps(t);
            }
        }
    }
}

//! Audio clips duplicated, and the one clipboard audio and MIDI clips share: copy and paste (the
//! audio half of `ProjectMidiClips.cpp`). A copy plays the SAME audio, by its media name. C++ read
//! that off the runtime clip, which exists only when the media resolves -- here, when the runtime
//! has reported its length (`note_media_length`); a clip whose audio is missing is not copied.
//! (Glue renders the clips into new audio: the runtime's, P2.)

use zonus_box::Uuid;

use super::Project;
use crate::boxtime;
use crate::midi_clip::MidiClip;
use crate::midi_clip_io;
use crate::schema::{self, ClipPlayback, ClipSpec, key, types};
use crate::tempo_map::{beats_to_ticks, ticks_to_beats};

/// An audio clip as the clipboard holds it, with no box left to read.
#[derive(Clone, Debug)]
pub struct AudioClipping {
    pub media: String,
    pub source_file: String,
    pub offset: i64,
    pub length: i64,
    pub gain: f64,
    pub fade_in: i64,
    pub fade_in_curve: i32,
    pub fade_out: i64,
    pub fade_out_curve: i32,
    pub playback: ClipPlayback,
    pub source_sample_rate: f64,
}

/// One copied clip: where it sits relative to the copied set's top-left, and what it is.
#[derive(Clone, Debug)]
pub struct Clipping {
    pub name: String,
    /// Samples from the set's earliest start.
    pub rel_start: i64,
    /// Rows below the set's top row.
    pub rel_track: i64,
    pub audio: Option<AudioClipping>,
    pub midi: Option<MidiClip>,
}

impl Clipping {
    /// The audio's length; 0 for a MIDI clip (C++'s spec left it so, and the ripple measures it).
    fn length(&self) -> i64 {
        self.audio.as_ref().map_or(0, |a| a.length)
    }
}

impl Project {
    /// Whether the runtime has this clip's audio (C++ `runtimeClipForBox (id) != nullptr`).
    fn has_audio(&self, clip: Uuid) -> bool {
        self.graph.get_box(clip).is_some_and(|b| {
            self.media_lengths
                .contains_key(&b.get(key::MEDIA).to_text())
        })
    }

    /// A new audio clip box on the track at `index`: window, gain, fades, the same audio.
    fn materialize_audio_clip(
        &mut self,
        index: usize,
        name: &str,
        start: i64,
        a: &AudioClipping,
    ) -> Uuid {
        let Some(track) = self.tracks().get(index).copied() else {
            return Uuid::nil();
        };
        let tc = self.time_conv();
        let id = self.graph.create_box(types::AUDIO_CLIP);
        let spec = ClipSpec {
            name: name.to_string(),
            start,
            offset: a.offset,
            length: a.length,
            gain: a.gain,
            source_file: a.source_file.clone(),
            media: a.media.clone(),
        };
        schema::init_clip_box(&mut self.graph, id, &tc, &spec);
        boxtime::set_fade_in(&mut self.graph, id, a.fade_in.max(0), &tc);
        self.graph.set(id, key::FADE_IN_CURVE, a.fade_in_curve);
        boxtime::set_fade_out(&mut self.graph, id, a.fade_out.max(0), &tc);
        self.graph.set(id, key::FADE_OUT_CURVE, a.fade_out_curve);
        schema::append_child(&mut self.graph, track, key::CLIPS, id);
        id
    }

    fn audio_clipping(&self, clip: Uuid) -> Option<(String, i64, AudioClipping)> {
        let b = self.graph.get_box(clip)?;
        let tc = self.time_conv();
        Some((
            b.get(key::NAME).to_text(),
            boxtime::start(b, &tc),
            AudioClipping {
                media: b.get(key::MEDIA).to_text(),
                source_file: b.get(key::SOURCE_FILE).to_text(),
                offset: boxtime::offset(b, &tc),
                length: boxtime::length(b, &tc),
                gain: b.get(key::GAIN).to_double(),
                fade_in: boxtime::fade_in(b, &tc),
                fade_in_curve: b.get(key::FADE_IN_CURVE).to_int(),
                fade_out: boxtime::fade_out(b, &tc),
                fade_out_curve: b.get(key::FADE_OUT_CURVE).to_int(),
                playback: schema::capture_clip_playback(b),
                source_sample_rate: b.get(key::SOURCE_SAMPLE_RATE).to_double(),
            },
        ))
    }

    /// Each clip copied back to back after itself, playing as it plays; one undo step.
    pub fn duplicate_clips(&mut self, clips: &[Uuid]) -> Vec<Uuid> {
        if clips.is_empty() {
            return Vec::new();
        }
        self.graph.begin_transaction();
        let made = self.duplicate_clips_in_transaction(clips);
        self.graph.commit_transaction();
        made
    }

    pub(crate) fn duplicate_clips_in_transaction(&mut self, clips: &[Uuid]) -> Vec<Uuid> {
        let mut created = Vec::new();
        let mut affected: Vec<Uuid> = Vec::new();
        for &id in clips {
            let Some(index) = self.track_index_of_clip(id) else {
                continue;
            };
            if !self.has_audio(id) {
                continue;
            }
            let Some((name, start, a)) = self.audio_clipping(id) else {
                continue;
            };
            let new_id = self.materialize_audio_clip(index, &name, start + a.length, &a);
            if new_id.is_nil() {
                continue;
            }
            schema::copy_clip_playback(&mut self.graph, id, new_id);
            self.forget_warp_marker_beats(new_id); // back to back after the original: on other beats
            if a.source_sample_rate > 0.0 {
                self.graph
                    .set(new_id, key::SOURCE_SAMPLE_RATE, a.source_sample_rate);
            }
            created.push(new_id);
            let t = self.tracks()[index];
            if !affected.contains(&t) {
                affected.push(t);
            }
        }
        for t in affected {
            self.crossfade_overlaps(t);
        }
        created
    }

    /// The row a track's clips copy from: its own lane in `order`, else the nearest lane above.
    fn clipboard_row(&self, order: &[usize], index: usize) -> i64 {
        if order.is_empty() {
            return index as i64;
        }
        (0..=index)
            .rev()
            .find_map(|i| order.iter().position(|o| *o == i))
            .map_or(0, |r| r as i64)
    }

    pub fn track_index_of_midi_clip(&self, clip: Uuid) -> Option<usize> {
        self.tracks()
            .iter()
            .position(|t| self.midi_clip_ids(*t).contains(&clip))
    }

    /// The declared rate's conversions a MIDI clip's position takes on the clipboard.
    fn tick_to_sample(&self, tick: i64) -> i64 {
        let sr = self.sample_rate();
        if sr > 0.0 {
            (self.tempo_map().beat_to_time(ticks_to_beats(tick)) * sr) as i64
        } else {
            0
        }
    }

    fn sample_to_tick(&self, sample: i64) -> i64 {
        let sr = self.sample_rate();
        if sr > 0.0 {
            beats_to_ticks(self.tempo_map().time_to_beat(sample as f64 / sr))
        } else {
            0
        }
    }

    /// Copies clips, audio and MIDI, as positions relative to the set's top-left: its earliest
    /// start, and its top row in the view's `order` (empty: the project's own).
    pub fn snapshot_clips(&self, clips: &[Uuid], order: &[usize]) -> Vec<Clipping> {
        let is_midi = |id: Uuid| {
            self.graph
                .get_box(id)
                .is_some_and(|b| b.box_type() == types::MIDI_CLIP)
        };
        let Some((min_start, min_row)) = self.top_left(clips, order) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for &id in clips {
            let Some((start, index)) = self.clip_place(id) else {
                continue;
            };
            let rel_track = self.clipboard_row(order, index) - min_row;
            if is_midi(id) {
                let m = self.midi_clip(id).unwrap();
                out.push(Clipping {
                    name: m.name.clone(),
                    rel_start: start - min_start,
                    rel_track,
                    audio: None,
                    midi: Some(m),
                });
            } else if self.has_audio(id)
                && let Some((name, _, a)) = self.audio_clipping(id)
            {
                out.push(Clipping {
                    name,
                    rel_start: start - min_start,
                    rel_track,
                    audio: Some(a),
                    midi: None,
                });
            }
        }
        out
    }

    /// Where a clip, audio or MIDI, starts (samples) and the track it is on.
    fn clip_place(&self, id: Uuid) -> Option<(i64, usize)> {
        let b = self.graph.get_box(id)?;
        if b.box_type() == types::MIDI_CLIP {
            Some((
                self.tick_to_sample(b.get(key::TIMELINE_TICK).to_int64()),
                self.track_index_of_midi_clip(id)?,
            ))
        } else {
            Some((
                boxtime::start(b, &self.time_conv()),
                self.track_index_of_clip(id)?,
            ))
        }
    }

    /// A set's top-left: its earliest start, and its top row in the view's `order`.
    fn top_left(&self, clips: &[Uuid], order: &[usize]) -> Option<(i64, i64)> {
        let places: Vec<(i64, usize)> = clips.iter().filter_map(|c| self.clip_place(*c)).collect();
        let start = places.iter().map(|p| p.0).min()?;
        let row = places
            .iter()
            .map(|p| self.clipboard_row(order, p.1))
            .min()?;
        Some((start, row))
    }

    /// A copy-drag's drop (the `drag.copy` role held while clips are dragged): `clips`, audio and
    /// MIDI, copied `delta` samples later and `lane_delta` rows down the view's `order`, the
    /// originals left where they are, as the clipboard lays a set out; one undo step. The copies.
    pub fn copy_clips_by(
        &mut self,
        clips: &[Uuid],
        delta: i64,
        lane_delta: i64,
        order: &[usize],
    ) -> Vec<Uuid> {
        let set = self.snapshot_clips(clips, order);
        let Some((start, row)) = self.top_left(clips, order) else {
            return Vec::new();
        };
        let Some(anchor) = self.track_at_row(order, row + lane_delta) else {
            return Vec::new();
        };
        self.paste_clips(anchor, (start + delta).max(0), &set, 0, order)
    }

    /// Lays a copied set back out with its top-left at (`anchor_index`'s row, `anchor_sample`), one
    /// undo step. `ripple` first moves the audio clips at or after the anchor right by the set's
    /// span: 1 on the tracks pasted to, 2 on every track. A row landing on a track that takes no
    /// clips is left out.
    pub fn paste_clips(
        &mut self,
        anchor_index: usize,
        anchor_sample: i64,
        clips: &[Clipping],
        ripple: i32,
        order: &[usize],
    ) -> Vec<Uuid> {
        let mut created = Vec::new();
        if clips.is_empty() || self.num_tracks() == 0 {
            return created;
        }
        let anchor_row = self.clipboard_row(order, anchor_index);
        let track_of = |p: &Self, c: &Clipping| p.track_at_row(order, anchor_row + c.rel_track);
        self.graph.begin_transaction();
        let tc = self.time_conv();
        let mut affected: Vec<Uuid> = Vec::new();
        let touch = |t: Uuid, affected: &mut Vec<Uuid>| {
            if !affected.contains(&t) {
                affected.push(t);
            }
        };
        if ripple != 0 {
            let span = clips
                .iter()
                .map(|c| c.rel_start + c.length())
                .max()
                .unwrap_or(0)
                .max(0);
            if span > 0 {
                let targets: Vec<usize> = if ripple == 2 {
                    (0..self.num_tracks()).collect()
                } else {
                    let mut t: Vec<usize> =
                        clips.iter().filter_map(|c| track_of(self, c)).collect();
                    t.sort_unstable();
                    t.dedup();
                    t
                };
                for idx in targets {
                    let track = self.tracks()[idx];
                    for cid in self.clip_ids(track) {
                        let Some(st) = self.graph.get_box(cid).map(|b| boxtime::start(b, &tc))
                        else {
                            continue;
                        };
                        if st >= anchor_sample {
                            boxtime::set_start(&mut self.graph, cid, st + span, &tc);
                        }
                    }
                    touch(track, &mut affected);
                }
            }
        }
        for c in clips {
            let index = track_of(self, c);
            let start = (anchor_sample + c.rel_start).max(0);
            if !self.track_takes_clips(index) {
                continue;
            }
            let index = index.unwrap();
            let track = self.tracks()[index];
            if let Some(m) = &c.midi {
                let mut copy = m.clone();
                copy.timeline_start_tick = self.sample_to_tick(start);
                let id = self.graph.create_box(types::MIDI_CLIP);
                midi_clip_io::write(&mut self.graph, id, &copy);
                schema::append_child(&mut self.graph, track, key::MIDI_CLIPS, id);
                created.push(id);
                touch(track, &mut affected);
                continue;
            }
            let Some(a) = &c.audio else {
                continue;
            };
            let id = self.materialize_audio_clip(index, &c.name, start, a);
            if id.is_nil() {
                continue;
            }
            schema::apply_clip_playback(&mut self.graph, id, &a.playback);
            self.forget_warp_marker_beats(id);
            if a.source_sample_rate > 0.0 {
                self.graph
                    .set(id, key::SOURCE_SAMPLE_RATE, a.source_sample_rate);
            }
            created.push(id);
            touch(track, &mut affected);
        }
        for t in affected {
            self.crossfade_overlaps(t);
        }
        self.graph.commit_transaction();
        created
    }
}

//! Click as MIDI: filling clips with it, the Metronome device that plays it, and a click track for
//! in-ear monitoring (`fillMidiClipsWithClick` of `ProjectMidiClips.cpp`, `addClickPlayerRaw` and
//! `addClickTrack` of `ProjectTracks.cpp`).

use zonus_box::Uuid;

use super::Project;
use crate::click_notes::{self, Accent, PatternTable, Rate, Voice};
use crate::fx_role::Role;
use crate::midi_clip::{MidiClip, Note};
use crate::midi_clip_io;
use crate::schema::{self, key, types};
use crate::tempo_map::{beats_to_ticks, ticks_to_beats};

/// The Metronome device's registry id, and the value of its "source" choice that makes it play
/// the notes it is sent (`MetronomeDevice::Source::midi`).
pub const CLICK_DEVICE_ID: &str = "metronome";
const CLICK_SOURCE_MIDI: f64 = 1.0;

impl Project {
    /// Fills MIDI clips with click over each one's own span, the selection as one undo step.
    /// `add_player_where_missing` puts a Metronome on each track that has no instrument to play it
    /// (decided before anything is written). Returns how many clips were filled.
    pub fn fill_midi_clips_with_click(
        &mut self,
        clips: &[Uuid],
        voice: &Voice,
        rate: Rate,
        patterns: Option<&PatternTable>,
        add_player_where_missing: bool,
    ) -> i32 {
        if clips.is_empty() {
            return 0;
        }
        let need_player = if add_player_where_missing {
            self.tracks_without_instrument(clips)
        } else {
            Vec::new()
        };
        let meter = self.meter_map();
        let mut filled = 0;
        self.graph.begin_transaction();
        for track in need_player {
            if self.graph.contains(track) {
                self.add_click_player_raw(track, voice);
            }
        }
        for &id in clips {
            let Some(b) = self
                .graph
                .get_box(id)
                .filter(|b| b.box_type() == types::MIDI_CLIP)
            else {
                continue;
            };
            let mut clip = midi_clip_io::read(b);
            // The clip's own span in beats; its notes are relative to the note list, so the window
            // offset is where the fill starts inside them.
            let clip_start = ticks_to_beats(clip.timeline_start_tick);
            let span = ticks_to_beats(clip.window_length_ticks);
            if span <= 0.0 {
                continue;
            }
            let beats = click_notes::beats_in_span(
                &meter,
                clip_start,
                clip_start + span,
                rate,
                patterns,
                click_notes::MAX_BEATS,
            );
            clip.clear_notes();
            for b in beats {
                clip.add_note(Note {
                    start_tick: clip.window_offset_tick + beats_to_ticks(b.beat),
                    length_ticks: beats_to_ticks(voice.length_beats).max(1),
                    note_number: click_notes::note_for(voice, b.accent).clamp(0, 127),
                    velocity: click_notes::velocity_for(voice, b.accent).clamp(1, 127),
                    channel: voice.channel.clamp(1, 16),
                });
            }
            midi_clip_io::write(&mut self.graph, id, &clip);
            filled += 1;
        }
        self.graph.commit_transaction();
        filled
    }

    /// A Metronome set to play the notes it is sent, where an instrument goes, listening for this
    /// voice's downbeat and accent notes (any other note is a beat). No transaction of its own.
    fn add_click_player_raw(&mut self, track: Uuid, voice: &Voice) -> Uuid {
        let (anchor, placement) = self.insert_placement_for(track, Role::Instrument);
        let id = self.add_effect_raw(track, CLICK_DEVICE_ID, anchor, placement, Uuid::nil());
        if self.graph.contains(id) {
            let notes = [
                ("source", CLICK_SOURCE_MIDI),
                (
                    "downNote",
                    f64::from(click_notes::note_for(voice, Accent::Downbeat)),
                ),
                (
                    "accentNote",
                    f64::from(click_notes::note_for(voice, Accent::Accent)),
                ),
            ];
            for (param, v) in notes {
                self.graph.set(id, &schema::param_key(param), v);
            }
        }
        id
    }

    /// A "Click" track for in-ear monitoring: kept out of the master, with a Metronome and one MIDI
    /// clip of click to the end of the bar the content ends in (four bars at least), one undo step.
    /// Nil when there is no Metronome to play it.
    pub fn add_click_track(
        &mut self,
        end_tick: i64,
        voice: &Voice,
        rate: Rate,
        patterns: Option<&PatternTable>,
    ) -> Uuid {
        if self.root_box().is_none() || self.create_device(CLICK_DEVICE_ID).is_none() {
            return Uuid::nil();
        }
        // To the end of the bar the content ends in; content ending ON a bar line ends there.
        let meter = self.meter_map();
        let content_end = ticks_to_beats(end_tick.max(0));
        let end_beat = content_end.max(meter.bar_start_beat(4));
        let last_bar = meter.bar_for_beat(end_beat);
        let last_bar_at = meter.bar_start_beat(last_bar);
        let bar_end = if (last_bar_at - end_beat).abs() < 1.0e-6 {
            last_bar_at
        } else {
            meter.bar_start_beat(last_bar + 1)
        };

        self.graph.begin_transaction();
        let root = self.root;
        let track = schema::add_track_raw(&mut self.graph, root, "Click", Uuid::nil(), true);
        // Not into the master: an in-ear click reaching the front of house is the one mistake
        // this track exists to avoid.
        self.graph.set(track, key::MASTER_SEND, false);
        self.add_click_player_raw(track, voice);
        let mut clip = MidiClip::default();
        clip.name = "Click".into();
        clip.timeline_start_tick = 0;
        clip.window_length_ticks = beats_to_ticks(bar_end);
        let clip = self.materialize_midi_clip(track, &clip);
        self.fill_midi_clips_with_click(&[clip], voice, rate, patterns, false);
        self.graph.commit_transaction();
        track
    }
}

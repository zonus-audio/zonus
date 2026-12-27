//! A track's MIDI (the MIDI half of the C++ `engine::Track`): its clips compiled into plans, the
//! render of a block, the chase of what is already sounding, the activity light and the editor's
//! audition.

use zonus_model::midi_clip::MidiClip;
use zonus_model::tempo_map::TempoMap;
use zonus_plugin_api::{Event, EventList};

use crate::midi_clip_plan::ClipPlan;
use crate::midi_schedule::short_message;
use crate::track::Track;

impl Track {
    /// Add a clip, compiled. Message thread.
    pub fn add_midi_clip(&mut self, clip: MidiClip) {
        self.midi_plans.push(ClipPlan::build(&clip));
        self.midi_clips.push(clip);
    }
    /// Replace every clip, compiled. Message thread.
    pub fn set_midi_clips(&mut self, clips: Vec<MidiClip>) {
        self.midi_plans = clips.iter().map(ClipPlan::build).collect();
        self.midi_clips = clips;
    }
    pub fn midi_clips(&self) -> &[MidiClip] {
        &self.midi_clips
    }

    /// The clips' events in `start .. start + n`. Stopped is silent: no time is passing, and
    /// rendering anyway is what fires notes when somebody drags the playhead.
    pub fn render_midi_clips(
        &self,
        map: &TempoMap,
        sample_rate: f64,
        start: i64,
        n: usize,
        playing: bool,
        dest: &mut EventList,
    ) {
        if !playing || n == 0 {
            return;
        }
        for p in &self.midi_plans {
            p.render_block(map, sample_rate, start, n, dest);
        }
        dest.sort_by_time();
    }

    /// Re-trigger what the clips are already sounding at `at` (a start from stop, from a pause, or
    /// a jump while rolling).
    pub fn chase_midi_clips(
        &mut self,
        map: &TempoMap,
        sample_rate: f64,
        at: i64,
        dest: &mut EventList,
    ) {
        for p in &self.midi_plans {
            p.chase_block(map, sample_rate, at, dest, &mut self.chase_scratch);
        }
        dest.sort_by_time();
    }

    /// True on the block MIDI stopped arriving, so the engine can release what it left sounding.
    pub fn midi_went_inactive(&mut self, active_now: bool) -> bool {
        let fell = self.midi_active_last_block && !active_now;
        self.midi_active_last_block = active_now;
        fell
    }

    /// The editor's audition into this block, at its top. Audio thread; called after the recorder
    /// took its copy, since an auditioned note is already in the clip being edited.
    pub fn drain_preview_into(&mut self, dest: &mut EventList) {
        if let Some(bytes) = self.preview_release
            && dest.push(Event {
                time: 0,
                kind: short_message(&bytes),
            })
        {
            self.preview_release = None;
        }
        let mut drained = 0;
        while let Ok(bytes) = self.preview_rx.pop() {
            if dest.push(Event {
                time: 0,
                kind: short_message(&bytes),
            }) {
                self.preview_sounding =
                    (bytes[0] & 0xf0 == 0x90).then_some([0x80 | (bytes[0] & 0x0f), bytes[1], 0]);
            }
            drained += 1;
        }
        self.params.preview_drained(drained);
        dest.sort_by_time();
    }
}

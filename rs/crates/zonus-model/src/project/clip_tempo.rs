//! Clips that follow the project tempo: the measuring half of `ProjectClipsTempo.cpp`. (Rebuilding
//! every follow-tempo clip on a tempo edit comes with the tempo operations.)

use zonus_box::{BoxData, Uuid, Value};

use super::Project;
use super::clip_internal::box_stretch_ratio;
use crate::boxtime;
use crate::schema::key;
use crate::tempo_map::TempoMap;

impl Project {
    /// The ratio a follow-tempo clip needs where it sits now, 0 when it has nothing to follow.
    ///
    /// WHAT IS HELD CONSTANT IS A NUMBER OF BEATS, told to the clip once (`followBeats`) rather than
    /// derived from a tempo of its own, so this needs no detection: a clip's musical length is how
    /// much of the grid it covers, which the map answers directly. The map is asked how long those
    /// beats take HERE rather than dividing two BPM numbers: over a ramp the two disagree, and a clip
    /// spanning an accelerando has to end where its last beat lands.
    pub(crate) fn follow_tempo_ratio_for(&self, b: &BoxData, map: &TempoMap) -> f64 {
        let tc = self.time_conv();
        let sr = tc.rate();
        if sr <= 0.0 {
            return 0.0;
        }
        let beats = b.get_ref(key::FOLLOW_BEATS).map_or(0.0, Value::to_double);
        if beats <= 0.0 {
            return 0.0; // nothing captured yet: the caller leaves the clip alone
        }
        // The window already carries whatever ratio is applied; the clip's OWN length is what is
        // left after dividing it out.
        let own_seconds = (boxtime::length(b, &tc) as f64 / box_stretch_ratio(b)) / sr;
        if own_seconds <= 0.0 {
            return 0.0;
        }
        let start_sec = boxtime::start(b, &tc) as f64 / sr;
        let start_beat = map.time_to_beat(start_sec);
        let target = map.beat_to_time(start_beat + beats) - start_sec;
        if target <= 0.0 {
            return 0.0;
        }
        target / own_seconds
    }

    /// How much of the grid the clip covers RIGHT NOW, stretch and all: captured at switch-on, so
    /// that switching on changes nothing.
    pub(crate) fn clip_span_in_beats(&self, b: &BoxData, map: &TempoMap) -> f64 {
        let tc = self.time_conv();
        let sr = tc.rate();
        if sr <= 0.0 {
            return 0.0;
        }
        let start = boxtime::start(b, &tc) as f64 / sr;
        let end = start + boxtime::length(b, &tc) as f64 / sr;
        map.time_to_beat(end) - map.time_to_beat(start)
    }

    /// `followBeats` is what follow-tempo holds constant. Left at the span the clip had before its
    /// window changed, the next tempo change pulls it straight back to that length: a trim would not
    /// stay where it was put, and a split's left half would grow back over its right.
    pub(crate) fn remeasure_follow_beats(&mut self, clip: Uuid) {
        let map = self.tempo_map();
        let Some(b) = self.graph.get_box(clip) else {
            return;
        };
        if !b.get(key::FOLLOW_TEMPO).to_bool() {
            return;
        }
        let beats = self.clip_span_in_beats(b, &map);
        if beats > 0.0 {
            self.graph.set(clip, key::FOLLOW_BEATS, beats);
        }
    }
}

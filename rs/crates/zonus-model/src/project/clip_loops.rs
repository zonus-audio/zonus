//! A clip's loop: switching it, the cycle it repeats (`clip_loop::LoopCycle`), and an offset kept
//! inside that cycle by the edits that move a looped clip's head (a split, a trim of its front).

use zonus_box::Uuid;

use super::Project;
use crate::boxtime;
use crate::clip_loop::LoopCycle;
use crate::schema::key;

impl Project {
    /// The loop flag and the re-crossfade, as one step. Switched on, the window as it is now is
    /// the part that repeats (`boxtime::loop_region`, Rust only: C++ repeats the source from the
    /// head to its end). Switched off, the part is forgotten, and a clip longer than its source
    /// from the window's offset is shortened to the source's end in the same step: a plain clip
    /// never runs past its source (and a trim may not take it there). The source's end is where
    /// the clip plays it out -- the media length through the clip's warp, so a stretched clip keeps
    /// its stretched window (C++ the runtime clip's `loopUnit`). A source whose length the runtime
    /// has not reported leaves the length alone, and its whole window repeats.
    pub fn set_clip_looped(&mut self, clip: Uuid, looped: bool) {
        if self.is_clip_edit_locked(clip) || !self.graph.contains(clip) {
            return;
        }
        let tc = self.time_conv();
        let played = self.played_media_length_of(clip);
        let Some((offset, length)) =
            (self.graph.get_box(clip)).map(|b| (boxtime::offset(b, &tc), boxtime::length(b, &tc)))
        else {
            return;
        };
        let room = if played > 0 { played - offset } else { 0 };
        self.graph.begin_transaction();
        self.graph.set(clip, key::LOOP_ENABLED, looped);
        if looped {
            let part = if room > 0 { length.min(room) } else { length };
            boxtime::set_loop_region(&mut self.graph, clip, offset, part, &tc);
        } else {
            boxtime::set_loop_region(&mut self.graph, clip, 0, 0, &tc);
            if room > 0 && length > room {
                boxtime::set_length(&mut self.graph, clip, room, &tc);
            }
        }
        if let Some(t) = self.track_of_clip(clip) {
            self.crossfade_overlaps(t);
        }
        self.graph.commit_transaction();
    }

    /// A looped clip's cycle, in the samples it plays its source in; None for a clip not looped,
    /// or one whose source length the runtime has not reported.
    pub fn clip_loop_cycle(&self, clip: Uuid) -> Option<LoopCycle> {
        let tc = self.time_conv();
        let offset = boxtime::offset(self.graph.get_box(clip)?, &tc);
        self.clip_loop_cycle_from(clip, offset)
    }

    /// The same with the clip's head at `offset`: a window being dragged, before it is written.
    pub fn clip_loop_cycle_from(&self, clip: Uuid, offset: i64) -> Option<LoopCycle> {
        let b = self.graph.get_box(clip)?;
        if !b.get(key::LOOP_ENABLED).to_bool() {
            return None;
        }
        let played = self.played_media_length_of(clip);
        if played <= 0 {
            return None;
        }
        let region = boxtime::loop_region(b, &self.time_conv());
        Some(LoopCycle::of(region, offset, played))
    }

    /// `offset` for `clip`'s head brought inside the part its loop repeats, the same point of the
    /// cycle: what a split half or a trimmed front starts from. Unchanged for a clip that names no
    /// part (C++'s loop), or is not looped.
    pub(super) fn loop_wrapped_offset(&self, clip: Uuid, offset: i64) -> i64 {
        let tc = self.time_conv();
        let named = (self.graph.get_box(clip))
            .filter(|b| b.get(key::LOOP_ENABLED).to_bool())
            .and_then(|b| boxtime::loop_region(b, &tc));
        match named {
            Some(region) => LoopCycle::of(Some(region), offset, i64::MAX / 4).wrap(offset),
            None => offset,
        }
    }
}

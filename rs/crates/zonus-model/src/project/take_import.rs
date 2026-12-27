//! Imported files dropped into a take folder's row (the C++ `ArrangementView::filesDropped`'s
//! take-lane branch with `Project::insertTake`): back to back from the drop point, each a take on
//! that row where the row is free, else a plain clip on the comp's track -- so nothing lands on top
//! of a take. One undo step.

use zonus_box::Uuid;

use super::{ImportedFile, Project};
use crate::boxtime;
use crate::schema::{self, key, types};

impl Project {
    /// The track whose comp group `cg` is.
    fn track_of_comp(&self, cg: Uuid) -> Option<Uuid> {
        self.tracks()
            .into_iter()
            .find(|t| self.comp_group_ids(*t).contains(&cg))
    }

    /// Whether row `lane` of comp group `cg` plays nothing in [from, to) (C++ `laneRangeFree`).
    pub fn take_row_is_free(&self, cg: Uuid, lane: i32, from: i64, to: i64) -> bool {
        let tc = self.time_conv();
        self.graph
            .get_box(cg)
            .is_some_and(|b| self.take_row_free(cg, lane, boxtime::start(b, &tc), from, to))
    }

    fn take_row_free(&self, cg: Uuid, lane: i32, rs: i64, from: i64, to: i64) -> bool {
        self.playing_takes(cg)
            .into_iter()
            .filter(|(_, l)| *l == lane)
            .filter_map(|(t, _)| self.take_window(t, rs))
            .all(|w| w.start + w.length <= from || w.start >= to)
    }

    /// `files` into row `lane` of comp group `cg`, the first at `at`. What was made: takes, and
    /// clips where the row was taken.
    pub fn import_into_take_lane(
        &mut self,
        cg: Uuid,
        lane: i32,
        at: i64,
        files: &[ImportedFile],
    ) -> Vec<Uuid> {
        let tc = self.time_conv();
        let (Some(track), Some(b)) = (self.track_of_comp(cg), self.graph.get_box(cg)) else {
            return Vec::new();
        };
        if files.is_empty() {
            return Vec::new();
        }
        let rs = boxtime::start(b, &tc);
        for f in files {
            self.register_media_source(&f.source_file, f.source_rate);
        }
        let lane = lane.max(0);
        let mut made = Vec::new();
        let mut pos = at.max(0);
        self.graph.begin_transaction();
        for f in files {
            if self.take_row_free(cg, lane, rs, pos, pos + f.length) {
                let g = &mut self.graph;
                let take = g.create_box(types::AUDIO_CLIP);
                g.set(take, key::NAME, f.name.as_str());
                boxtime::set_window(g, take, 0, f.length, &tc);
                boxtime::set_offset(g, take, 0, &tc);
                g.set(take, key::GAIN, 1.0);
                g.set(take, key::RATING, 0);
                g.set(take, key::TAKE_LANE, lane);
                boxtime::set_slide(g, take, pos - rs, &tc);
                boxtime::set_trim_l(g, take, 0, &tc);
                boxtime::set_trim_r(g, take, 0, &tc);
                if !f.source_file.is_empty() {
                    g.set(take, key::SOURCE_FILE, f.source_file.as_str());
                }
                g.set(take, key::MEDIA, f.media.as_str());
                schema::append_child(g, cg, key::TAKES, take);
                made.push(take);
            } else {
                made.push(self.materialize_clip(track, f, pos));
            }
            pos += f.length;
        }
        self.graph.commit_transaction();
        made
    }
}

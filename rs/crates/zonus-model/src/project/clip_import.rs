//! Placing a batch of imported audio files (`ProjectImport.cpp`): one new track each, takes of one
//! comp group, or back to back on one track -- the batch as one undo step. The files are read and
//! named by the runtime (P2); what it hands over is each one's name, length and media.

use zonus_box::Uuid;

use super::Project;
use crate::boxtime;
use crate::schema::{self, ClipSpec, key, types};
use crate::timeline::FadeCurve;

/// Where an import's files go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportDestination {
    /// One new track per file, named after it, each clip at the start position.
    #[default]
    NewTracks,
    /// One comp group on the target track, a take per file on its own lane.
    CompTakes,
    /// Back to back on the target track, in file order.
    Sequential,
}

/// One file the runtime has read: its name (the file's base name), its length in engine-rate
/// samples, where it came from and at what rate, and the media its audio is held under.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedFile {
    pub name: String,
    pub length: i64,
    pub source_file: String,
    pub source_rate: f64,
    pub media: String,
}

/// What a batch created, by mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportBatchResult {
    /// Clip boxes, or take boxes for `CompTakes`.
    pub clips: Vec<Uuid>,
    /// New tracks (`NewTracks` only).
    pub tracks: Vec<Uuid>,
    /// The comp group (`CompTakes` only).
    pub comp_group: Uuid,
}

impl Project {
    /// A clip box on a track box, with no transaction of its own (`materializeClipOnTrackBox`).
    pub(super) fn materialize_clip(
        &mut self,
        track: Uuid,
        file: &ImportedFile,
        start: i64,
    ) -> Uuid {
        let tc = self.time_conv();
        let id = self.graph.create_box(types::AUDIO_CLIP);
        let spec = ClipSpec {
            name: file.name.clone(),
            start,
            offset: 0,
            length: file.length,
            gain: 1.0,
            source_file: file.source_file.clone(),
            media: file.media.clone(),
        };
        schema::init_clip_box(&mut self.graph, id, &tc, &spec);
        boxtime::set_fade_in(&mut self.graph, id, 0, &tc);
        self.graph
            .set(id, key::FADE_IN_CURVE, FadeCurve::EqualPower as i32);
        boxtime::set_fade_out(&mut self.graph, id, 0, &tc);
        self.graph
            .set(id, key::FADE_OUT_CURVE, FadeCurve::EqualPower as i32);
        schema::append_child(&mut self.graph, track, key::CLIPS, id);
        id
    }

    /// Places a batch, one undo step. The positional modes need a target that takes clips (the
    /// master and a VCA take none) and refuse anything else.
    pub fn import_clip_batch(
        &mut self,
        dest: ImportDestination,
        target: Uuid,
        start: i64,
        files: &[ImportedFile],
    ) -> ImportBatchResult {
        let mut out = ImportBatchResult::default();
        if files.is_empty() {
            return out;
        }
        if dest != ImportDestination::NewTracks
            && !self.caps(target).is_some_and(|c| c.allows_clips())
        {
            return out;
        }
        // The registry is view state, outside the transaction, as a single add's is.
        for f in files {
            self.register_media_source(&f.source_file, f.source_rate);
        }
        let tc = self.time_conv();
        self.graph.begin_transaction();
        match dest {
            ImportDestination::NewTracks => {
                let root = self.root;
                for f in files {
                    let tb = self.graph.create_box(types::TRACK);
                    schema::init_track_box(&mut self.graph, tb, &f.name, Uuid::nil());
                    schema::append_child(&mut self.graph, root, key::TRACKS, tb);
                    out.tracks.push(tb);
                    out.clips.push(self.materialize_clip(tb, f, start));
                }
            }
            ImportDestination::CompTakes => {
                // The region is the longest file, from the start position; each take spans its file.
                let region = files.iter().map(|f| f.length).max().unwrap_or(0);
                let xf = super::comp_xfade_samples(self.comp_xfade_ms(), self.sample_rate());
                let cg = self.graph.create_box(types::COMP_GROUP);
                schema::init_comp_group_box(&mut self.graph, cg, &tc, start, region, xf);
                schema::append_child(&mut self.graph, target, key::COMP_GROUPS, cg);
                out.comp_group = cg;
                for (lane, f) in files.iter().enumerate() {
                    let g = &mut self.graph;
                    let take = g.create_box(types::AUDIO_CLIP);
                    g.set(take, key::NAME, f.name.as_str());
                    boxtime::set_start(g, take, 0, &tc);
                    boxtime::set_offset(g, take, 0, &tc);
                    boxtime::set_length(g, take, f.length, &tc);
                    g.set(take, key::GAIN, 1.0);
                    g.set(take, key::RATING, 0);
                    g.set(take, key::TAKE_LANE, lane as i32);
                    boxtime::set_slide(g, take, 0, &tc);
                    boxtime::set_trim_l(g, take, 0, &tc);
                    boxtime::set_trim_r(g, take, 0, &tc);
                    if !f.source_file.is_empty() {
                        g.set(take, key::SOURCE_FILE, f.source_file.as_str());
                    }
                    g.set(take, key::MEDIA, f.media.as_str());
                    schema::append_child(g, cg, key::TAKES, take);
                    out.clips.push(take);
                }
            }
            ImportDestination::Sequential => {
                let mut pos = start;
                for f in files {
                    out.clips.push(self.materialize_clip(target, f, pos));
                    pos += f.length;
                }
            }
        }
        self.graph.commit_transaction();
        out
    }
}

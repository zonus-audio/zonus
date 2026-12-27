//! Takes and clips crossing between comps and tracks (the box side of C++ `moveTakeToComp`,
//! `moveTakeToTrack`, `unpackTakesToTracks` and `clipsToComp`): a take moved into another comp or
//! out onto a track as a plain clip, every take of a comp copied out onto new tracks, and clips made
//! into the takes of a new comp. Each is one undo step. What a take or a clip IS on the timeline is
//! its window -- where it starts, how far into its media, how long -- and these move the window
//! between the two languages: a clip's start/offset/length, a take's slide and trims off its comp's
//! region. A plain clip dragged onto a comp becomes one of its takes (`move_clip_to_comp_as_take`).
//!
//! What a move carries beyond how it plays is C++'s (`carryPlayback`): whether it follows the tempo
//! is decided by the comp it lands in or comes out of, and a following comp measures its takes
//! again. (Flatten is `clip_verbs.rs`.)

use zonus_box::Uuid;

use super::Project;
use crate::boxtime;
use crate::schema::{self, key, types};

/// A take's or a clip's place on the timeline and what it plays: absolute start, offset into the
/// media, visible length, in samples; its gain and edge fades.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TakeWindow {
    pub start: i64,
    pub offset: i64,
    pub length: i64,
    pub fade_in: i64,
    pub fade_out: i64,
    pub gain: f32,
}

/// Which take [`Project::take_from`] makes: one MOVED into a comp (its window, gain, fades and
/// their curves, whatever it says about following), or the RAW take of Convert to Comp -- unity
/// gain, no fades, its media always, following as the comp does (`follows`).
#[derive(Clone, Copy)]
enum TakeKind {
    Moved,
    Raw { follows: bool },
}

impl Project {
    /// Take `take`'s window in its comp whose region starts at `region_start`: set on the box for a
    /// take that follows the tempo, else its slide and trims off its media as the take plays it
    /// (`played_media_length_of`: through its stretch and its warp).
    pub fn take_window(&self, take: Uuid, region_start: i64) -> Option<TakeWindow> {
        let tc = self.time_conv();
        let b = self.graph.get_box(take)?;
        let (fade_in, fade_out) = (boxtime::fade_in(b, &tc), boxtime::fade_out(b, &tc));
        let gain = if b.has(key::GAIN) {
            b.get(key::GAIN).to_double() as f32
        } else {
            1.0
        };
        if b.get(key::FOLLOW_TEMPO).to_bool() && boxtime::has_length(b) {
            return Some(TakeWindow {
                start: boxtime::start(b, &tc),
                offset: boxtime::offset(b, &tc),
                length: boxtime::length(b, &tc),
                fade_in,
                fade_out,
                gain,
            });
        }
        // What it plays its media out at: through its warp, as the engine's window limit.
        let full = self.played_media_length_of(take).max(0);
        let trim_l = boxtime::trim_l(b, &tc).clamp(0, full);
        let trim_r = boxtime::trim_r(b, &tc).clamp(0, (full - trim_l).max(0));
        Some(TakeWindow {
            start: region_start + boxtime::slide(b, &tc) + trim_l,
            offset: trim_l,
            length: full - trim_l - trim_r,
            fade_in,
            fade_out,
            gain,
        })
    }

    /// A comp group's region start and length.
    fn comp_region(&self, cg: Uuid) -> Option<(i64, i64)> {
        let b = self.graph.get_box(cg)?;
        let tc = self.time_conv();
        Some((boxtime::start(b, &tc), boxtime::loop_length(b, &tc)))
    }

    /// A clip box's window, as a take's would read.
    fn clip_window(&self, clip: Uuid) -> Option<TakeWindow> {
        let b = self.graph.get_box(clip)?;
        let tc = self.time_conv();
        Some(TakeWindow {
            start: boxtime::start(b, &tc),
            offset: boxtime::offset(b, &tc),
            length: boxtime::length(b, &tc),
            fade_in: boxtime::fade_in(b, &tc),
            fade_out: boxtime::fade_out(b, &tc),
            gain: if b.has(key::GAIN) {
                b.get(key::GAIN).to_double() as f32
            } else {
                1.0
            },
        })
    }

    /// A plain clip under `track` made from `from` (a take or a clip) at window `w` -- its media,
    /// source file, name and how it plays, fades and their curves. No transaction of its own.
    fn clip_from_in_transaction(&mut self, from: Uuid, track: Uuid, w: TakeWindow) -> Uuid {
        let tc = self.time_conv();
        let Some(src) = self.graph.get_box(from).cloned() else {
            return Uuid::nil();
        };
        let spec = schema::ClipSpec {
            name: src.get(key::NAME).to_text(),
            start: w.start,
            offset: w.offset,
            length: w.length,
            gain: f64::from(w.gain),
            source_file: src.get(key::SOURCE_FILE).to_text(),
            media: src.get(key::MEDIA).to_text(),
        };
        let clip = self.graph.create_box(types::AUDIO_CLIP);
        schema::init_clip_box(&mut self.graph, clip, &tc, &spec);
        schema::copy_clip_playback(&mut self.graph, from, clip);
        boxtime::set_fade_in(&mut self.graph, clip, w.fade_in, &tc);
        boxtime::set_fade_out(&mut self.graph, clip, w.fade_out, &tc);
        for k in [key::FADE_IN_CURVE, key::FADE_OUT_CURVE] {
            if src.has(k) {
                self.graph.set(clip, k, src.get(k));
            }
        }
        schema::append_child(&mut self.graph, track, key::CLIPS, clip);
        clip
    }

    /// A take under comp group `cg` on `lane` (negative: a new lane) made from `from` (a take or a
    /// clip) at window `w`, as slide and trims off the comp's region; it follows the tempo when `cg`
    /// does. No transaction of its own.
    fn take_from_in_transaction(&mut self, from: Uuid, cg: Uuid, lane: i32, w: TakeWindow) -> Uuid {
        self.take_from(from, cg, lane, w, TakeKind::Moved)
    }

    /// The take [`Self::take_from_in_transaction`] makes (C++ `insertTakeInternal`,
    /// `ProjectTakes.cpp:37-108`), or (`TakeKind::Raw`) the one C++ `clipsToComp` makes
    /// (`ProjectTakes.cpp:336-364`): the keys in C++'s order, which is the undo log's. No transaction
    /// of its own.
    fn take_from(
        &mut self,
        from: Uuid,
        cg: Uuid,
        lane: i32,
        w: TakeWindow,
        kind: TakeKind,
    ) -> Uuid {
        let tc = self.time_conv();
        let (Some(src), Some((rs, _))) = (self.graph.get_box(from).cloned(), self.comp_region(cg))
        else {
            return Uuid::nil();
        };
        let lane = if lane < 0 {
            self.next_take_lane(cg)
        } else {
            lane
        };
        let full = self
            .played_media_length_of(from)
            .max(0)
            .max(w.offset + w.length);
        // What C++ reads off the source's RUNTIME clip, which is built from its box: a missing curve
        // is linear (0) on a track clip (`applyClipBox`) and equal power on a take (`applyTakeFades`),
        // and a fade is clamped to the visible length (`AudioClip::setFadeIn`).
        let curve_default = if self.comp_of_take(from).is_some() {
            1
        } else {
            0
        };
        let curve = |k: &str| {
            if src.has(k) {
                src.get(k).to_int()
            } else {
                curve_default
            }
        };
        let (fade_in_curve, fade_out_curve) =
            (curve(key::FADE_IN_CURVE), curve(key::FADE_OUT_CURVE));
        let follows_dest = self.comp_follows_tempo(cg);
        let take = self.graph.create_box(types::AUDIO_CLIP);
        let g = &mut self.graph;
        g.set(take, key::NAME, src.get(key::NAME));
        boxtime::set_start(g, take, 0, &tc);
        boxtime::set_offset(g, take, w.offset, &tc);
        boxtime::set_length(g, take, w.length, &tc);
        // A raw take is at unity: the result carries gain and fades.
        let gain = match kind {
            TakeKind::Raw { .. } => 1.0,
            TakeKind::Moved => f64::from(w.gain),
        };
        g.set(take, key::GAIN, gain);
        g.set(take, key::RATING, 0);
        g.set(take, key::TAKE_LANE, lane);
        boxtime::set_slide(g, take, w.start - w.offset - rs, &tc);
        boxtime::set_trim_l(g, take, w.offset, &tc);
        boxtime::set_trim_r(g, take, (full - w.offset - w.length).max(0), &tc);
        if let TakeKind::Moved = kind {
            // Gain and fades follow the clip, so a dragged one sounds unchanged; its polarity too.
            // (Its channels come with how it plays, below: C++'s clone has none of its own.)
            let len = w.length.max(0);
            boxtime::set_fade_in(g, take, w.fade_in.clamp(0, len), &tc);
            g.set(take, key::FADE_IN_CURVE, fade_in_curve);
            boxtime::set_fade_out(g, take, w.fade_out.clamp(0, len), &tc);
            g.set(take, key::FADE_OUT_CURVE, fade_out_curve);
            g.set(
                take,
                key::PHASE_INVERT,
                src.get(key::PHASE_INVERT).to_bool(),
            );
        }
        let source_file = src.get(key::SOURCE_FILE).to_text();
        let write_source = match kind {
            TakeKind::Raw { .. } => src.has(key::SOURCE_FILE),
            TakeKind::Moved => !source_file.is_empty(),
        };
        if write_source {
            g.set(take, key::SOURCE_FILE, src.get(key::SOURCE_FILE));
        }
        // Always, as C++ writes the media's name: a source without media has no runtime clip there
        // and never gets this far.
        g.set(take, key::MEDIA, src.get(key::MEDIA).to_text());
        schema::copy_clip_playback(g, from, take);
        // Following is the comp's: the source's own flag gives way to it (C++ `carryPlayback`), and
        // a moved take forgets its warp markers' beats -- before it joins the comp, as in C++.
        match kind {
            TakeKind::Raw { follows } => self.carry_follow(take, follows, false),
            TakeKind::Moved => self.carry_follow(take, follows_dest, true),
        }
        schema::append_child(&mut self.graph, cg, key::TAKES, take);
        take
    }

    /// What a move carries beyond how it plays (C++ `carryPlayback`): whether it follows the tempo
    /// is where it LANDS -- the comp a take is in, the comp a clip came out of -- written when it
    /// follows or already said; and a copy that lands somewhere else forgets its warp markers'
    /// beats. No transaction of its own.
    fn carry_follow(&mut self, to: Uuid, follows: bool, landed_elsewhere: bool) {
        if follows
            || self
                .graph
                .get_box(to)
                .is_some_and(|b| b.has(key::FOLLOW_TEMPO))
        {
            self.graph.set(to, key::FOLLOW_TEMPO, follows);
        }
        if landed_elsewhere {
            self.forget_warp_marker_beats(to);
        }
    }

    fn comp_follows_tempo(&self, cg: Uuid) -> bool {
        self.graph
            .get_box(cg)
            .is_some_and(|b| b.get(key::FOLLOW_TEMPO).to_bool())
    }

    /// The lane after a comp group's last row, as C++ counts its rows (`getNumLanes()`, the lane
    /// its new-row strip drops on): a row for each take its reconcile builds, which a take whose
    /// media is missing is not (`ensureLanes`); a take without a lane is on the row of its index.
    fn next_take_lane(&self, cg: Uuid) -> i32 {
        self.take_row_count(cg)
    }

    /// Take `take` into comp group `dest` on `lane` (negative: a new one), starting at `at`: out of
    /// its own comp, whose lanes compact. Nil when it is already in `dest` (a lane move is
    /// `move_take`) or something is missing.
    pub fn move_take_to_comp(&mut self, take: Uuid, dest: Uuid, lane: i32, at: i64) -> Uuid {
        let Some(src_cg) = self.comp_of_take(take) else {
            return Uuid::nil();
        };
        let (Some((rs, _)), true) = (self.comp_region(src_cg), self.graph.contains(dest)) else {
            return Uuid::nil();
        };
        if src_cg == dest {
            return Uuid::nil();
        }
        let Some(mut w) = self.take_window(take, rs) else {
            return Uuid::nil();
        };
        w.start = at;
        self.graph.begin_transaction();
        let id = self.take_from_in_transaction(take, dest, lane, w);
        self.remove_take_in_transaction(src_cg, take);
        // A following comp measures what it holds again, the new take included.
        self.recapture_comp_follow_anchors(dest);
        self.graph.commit_transaction();
        id
    }

    /// Plain clip `clip` into comp group `cg` as a new take on `lane` (negative, or past the last
    /// lane: a new one), starting at `at` (C++ `moveClipToCompAsTake`): its window, gain and fades
    /// and how it plays carried, the clip gone from its track -- which stays, emptied or not. One undo
    /// step; nil when the clip is not a track's or the comp is missing.
    pub fn move_clip_to_comp_as_take(&mut self, clip: Uuid, cg: Uuid, lane: i32, at: i64) -> Uuid {
        let on_track = self
            .tracks()
            .into_iter()
            .any(|t| self.clip_ids(t).contains(&clip));
        if !on_track || self.comp_region(cg).is_none() {
            return Uuid::nil();
        }
        let Some(mut w) = self.clip_window(clip) else {
            return Uuid::nil();
        };
        w.start = at;
        self.graph.begin_transaction();
        let id = self.take_from_in_transaction(clip, cg, lane, w);
        self.remove_clips_in_transaction(&[clip], 0);
        self.recapture_comp_follow_anchors(cg);
        self.graph.commit_transaction();
        id
    }

    /// Take `take` out of its comp onto `track` as a plain clip starting at `at`. Refused (nil) before
    /// anything moves when the track takes no clips: a take that then could not land would vanish.
    pub fn move_take_to_track(&mut self, take: Uuid, track: Uuid, at: i64) -> Uuid {
        if !self.caps(track).is_some_and(|c| c.allows_clips()) {
            return Uuid::nil();
        }
        let Some(cg) = self.comp_of_take(take) else {
            return Uuid::nil();
        };
        let Some(mut w) = self
            .comp_region(cg)
            .and_then(|(rs, _)| self.take_window(take, rs))
        else {
            return Uuid::nil();
        };
        let landed_elsewhere = at != w.start;
        w.start = at;
        let follows = self.comp_follows_tempo(cg);
        self.graph.begin_transaction();
        let clip = self.clip_from_in_transaction(take, track, w);
        // C++ `carryTakeOntoClip`: whether it follows is the comp it came out of; then its own span.
        self.carry_follow(clip, follows, landed_elsewhere);
        self.remeasure_follow_beats(clip);
        self.remove_take_in_transaction(cg, take);
        self.crossfade_overlaps(track);
        self.graph.commit_transaction();
        clip
    }

    /// Every take of comp group `cg` copied out onto new tracks, one per take row and named after
    /// its first take, each take a plain clip where it plays now. The comp stays. The new tracks,
    /// in row order.
    pub fn unpack_takes_to_tracks(&mut self, cg: Uuid) -> Vec<Uuid> {
        let Some((rs, _)) = self.comp_region(cg) else {
            return Vec::new();
        };
        // Rows of takes that play only: C++ unpacks the runtime lanes and skips empty ones.
        let mut rows: Vec<(i32, Vec<Uuid>)> = Vec::new();
        for (t, lane) in self.playing_takes(cg) {
            match rows.iter_mut().find(|(l, _)| *l == lane) {
                Some((_, ts)) => ts.push(t),
                None => rows.push((lane, vec![t])),
            }
        }
        rows.sort_by_key(|(l, _)| *l);
        if rows.is_empty() {
            return Vec::new();
        }
        let root = self.root;
        self.graph.begin_transaction();
        let mut out = Vec::new();
        for (n, (_, ts)) in rows.iter().enumerate() {
            let name = self
                .graph
                .get_box(ts[0])
                .map(|b| b.get(key::NAME).to_text())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Take {}", n + 1));
            let track = schema::add_track_raw(&mut self.graph, root, &name, Uuid::nil(), true);
            for t in ts {
                if let Some(w) = self.take_window(*t, rs) {
                    self.clip_from_in_transaction(*t, track, w);
                }
            }
            out.push(track);
        }
        self.graph.commit_transaction();
        out
    }

    /// Audio clips made into the takes of one new comp on the first clip's track (Convert to
    /// Comp): a take row each, by start and then by track, the region spanning them all, the clips
    /// gone from their tracks. A single clip's gain, fades and colour go to the comp result so it
    /// sounds as it did; the takes are raw (unity gain, no fades). The comp follows the tempo when
    /// every clip did, its anchors captured. One undo step (C++ `clipsToComp`). Nil when none is an
    /// audio clip with media that plays on a track, or the first clip is on no track.
    pub fn clips_to_comp(&mut self, clips: &[Uuid]) -> Uuid {
        let tracks = self.tracks();
        let track_of = |p: &Project, c: Uuid| {
            tracks
                .iter()
                .position(|t| p.clip_ids(*t).contains(&c))
                .map(|i| (i, tracks[i]))
        };
        let mut srcs: Vec<(Uuid, usize, Uuid, TakeWindow)> = clips
            .iter()
            .filter(|c| {
                // C++ takes only a clip with a runtime clip, which only media that resolves
                // makes: none without a name, none for a file noted missing (`resolveMedia`).
                self.graph
                    .get_box(**c)
                    .is_some_and(|b| b.box_type() == types::AUDIO_CLIP)
                    && self.plays_media(**c)
            })
            .filter_map(|c| {
                let (ti, t) = track_of(self, *c)?;
                Some((*c, ti, t, self.clip_window(*c)?))
            })
            .collect();
        // The first clip asked for names the track (nil when it is on none, as in C++); the takes
        // go in by start, then top track first.
        let (Some((_, target)), false) = (
            clips.first().and_then(|c| track_of(self, *c)),
            srcs.is_empty(),
        ) else {
            return Uuid::nil();
        };
        srcs.sort_by_key(|(_, ti, _, w)| (w.start, *ti));
        let start = srcs.iter().map(|s| s.3.start).min().unwrap_or(0);
        let end = srcs
            .iter()
            .map(|s| s.3.start + s.3.length)
            .max()
            .unwrap_or(0);
        let xf = super::comp_xfade_samples(self.comp_xfade_ms(), self.sample_rate());
        let tc = self.time_conv();
        self.graph.begin_transaction();
        let cg = self.graph.create_box(types::COMP_GROUP);
        schema::init_comp_group_box(&mut self.graph, cg, &tc, start, end - start, xf);
        if let [(only, ..)] = srcs.as_slice()
            && let Some(b) = self.graph.get_box(*only).cloned()
        {
            for k in [
                key::FADE_IN_SEC,
                key::FADE_OUT_SEC,
                key::FADE_IN_CURVE,
                key::FADE_OUT_CURVE,
                key::FADE_IN_XFADE,
                key::FADE_OUT_XFADE,
                key::GAIN,
                key::COLOUR,
            ] {
                if b.has(k) {
                    self.graph.set(cg, k, b.get(k));
                }
            }
        }
        schema::append_child(&mut self.graph, target, key::COMP_GROUPS, cg);
        // The comp follows the tempo when every clip it is made from did; the takes then say so,
        // and a clip that followed in a comp that does not says it no longer does.
        let follows = srcs.iter().all(|(c, ..)| {
            self.graph
                .get_box(*c)
                .is_some_and(|b| b.get(key::FOLLOW_TEMPO).to_bool())
        });
        let mut touched = vec![target];
        for (lane, (clip, _, _, w)) in srcs.iter().enumerate() {
            self.take_from(*clip, cg, lane as i32, *w, TakeKind::Raw { follows });
        }
        // Switched on as `set_comp_follow_tempo` does it, anchors captured from where everything is
        // now, so it is silent.
        if follows {
            self.graph.set(cg, key::FOLLOW_TEMPO, true);
            let map = self.tempo_map();
            self.capture_comp_follow_anchors(cg, &map);
        }
        // The clips go after every take is made, as C++ does (the undo log shows the order).
        for (clip, _, track, _) in &srcs {
            schema::remove_child(&mut self.graph, *track, key::CLIPS, *clip);
            self.graph.delete_box(*clip);
            if !touched.contains(track) {
                touched.push(*track);
            }
        }
        for t in touched {
            self.crossfade_overlaps(t);
        }
        self.graph.commit_transaction();
        cg
    }
}

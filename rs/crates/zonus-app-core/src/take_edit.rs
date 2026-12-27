//! Editing a take in its row (the C++ `ArrangementView`'s `hitTestTakeEdit`, the take-edit drag and
//! its release): an edge trims it, an upper corner sets its fade -- measured from where it is
//! VISIBLE in the region, as it is played -- and ⌥ with its body slides it, onto a free stretch of
//! another row of its comp or the strip for a new one. The release stores what the engine plays:
//! the slide and trims are derived from the dragged window the way the engine's
//! `derive_take_window` derives them, so the stored take is the one that was dragged.
//!
//! Slid out of its comp's folder, it lands on a free stretch of a row of another open comp (or that
//! folder's strip for a new row), or on a track's own lane as a plain clip (C++ `dropTargetComp`,
//! `dropTargetTrack`).
//!
//! Not yet: the warp band, a real-time stretch's longer window (the trims measure the unstretched
//! media), a highlight of where a take slid out of its folder will land.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::Arrangement;
use crate::arrangement_folds::take_window;
use crate::clip_drag::MIN_CLIP_LEN;
use crate::clip_hit::PlayheadSnap;
use crate::track_layout::{NEW_LANE_DROP_H, take_row_height_px};
use crate::view_state::ViewState;
use crate::waveform::Window;

/// Pixels either side of a take's edge that trim it, and of a fade's grip.
const EDGE: i32 = 5;
const FADE_GRIP: i32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeEditKind {
    TrimLeft,
    TrimRight,
    FadeIn,
    FadeOut,
    /// ⌥ and the body.
    Slide,
}

/// What a press in a take row is over: the take, its row, and what a drag does -- None for the
/// body without ⌥, which swipes the comp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakeHit {
    pub comp: Uuid,
    pub take: Uuid,
    pub lane: i32,
    pub kind: Option<TakeEditKind>,
}

/// Where a take slid out of its own comp's folder lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlideTarget {
    /// A row of another comp (`lane` -1 a new row).
    Comp { comp: Uuid, lane: i32 },
    /// A track's own lane, as a plain clip.
    Track(Uuid),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TakeEdit {
    pub hit: TakeHit,
    kind: TakeEditKind,
    region: (i64, i64),
    /// The take's window as stored, and its source's length.
    orig: Window,
    full: i64,
    curves: (i32, i32),
    start_x: f64,
    pub moved: bool,
    /// The window and fades the drag has made, and the row a slide would land on.
    pub now: Window,
    pub target_lane: Option<i32>,
    /// Out of its folder: another comp's row, or a track.
    pub away: Option<SlideTarget>,
    /// A plain press on the selected take's name: a release that never moved names it.
    pub rename: Option<Uuid>,
}

/// No take of comp `cg` but `except` on row `lane` overlaps `from..to`.
fn row_free_in(project: &Project, cg: Uuid, except: Uuid, lane: i32, from: i64, to: i64) -> bool {
    let Some(rs) = project
        .graph()
        .get_box(cg)
        .map(|b| boxtime::start(b, &project.time_conv()))
    else {
        return false;
    };
    takes_with_lanes(project, cg)
        .into_iter()
        .filter(|(t, l)| *l == lane && *t != except)
        .filter_map(|(t, _)| take_window(project, t, rs))
        .all(|w| w.start + w.length <= from || w.start >= to)
}

/// The takes of comp `cg` that play, with their rows, in order (C++ walks runtime clips only).
fn takes_with_lanes(project: &Project, cg: Uuid) -> Vec<(Uuid, i32)> {
    project.playing_takes(cg)
}

impl Arrangement {
    /// The take under viewport (x, y) in an open folder, and what a press there edits
    /// (`hitTestTakeEdit`). A row is reached 5 px past the region's ends, so an edge on the
    /// region's boundary still trims.
    pub fn take_edit_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        alt: bool,
    ) -> Option<TakeHit> {
        let lane = *self.lane_at(y)?;
        if lane.small {
            return None;
        }
        let cx = (f64::from(x) + self.scroll_x).floor() as i32;
        let cy = (f64::from(y) + self.scroll_y).floor() as i32;
        let band_top = lane.top + lane.base;
        let tc = project.time_conv();
        let xs = |s| self.x_of_sample(project, view, s);
        for f in &self.rows.tracks[lane.index].folds {
            let row_h = take_row_height_px(f.row_height, self.rows.take_row_base, view.zoom_y());
            if cy < band_top || cy >= band_top + f.lanes.max(1) * row_h {
                continue;
            }
            let k = (cy - band_top) / row_h;
            let row_top = band_top + k * row_h;
            let b = project.graph().get_box(f.comp)?;
            let (rs, rl) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
            let re = rs + rl;
            if cx < xs(rs).max(0) - EDGE || cx > xs(re) + EDGE {
                continue;
            }
            let s = self.sample_at_x(project, view, f64::from(cx));
            let found = takes_with_lanes(project, f.comp)
                .into_iter()
                .filter(|(_, l)| *l == k)
                .find_map(|(t, _)| {
                    let w = take_window(project, t, rs)?;
                    let (x0, x1) = (xs(w.start), xs(w.start + w.length));
                    let near = (cx - x0).abs() <= EDGE || (cx - x1).abs() <= EDGE;
                    (s >= w.start && s < w.start + w.length || near).then_some((t, w, x0, x1))
                });
            let (take, w, x0, x1) = found?;
            let hit = |kind| TakeHit {
                comp: f.comp,
                take,
                lane: k,
                kind,
            };
            if (cx - x0).abs() <= EDGE {
                return Some(hit(Some(TakeEditKind::TrimLeft)));
            }
            if (cx - x1).abs() <= EDGE {
                return Some(hit(Some(TakeEditKind::TrimRight)));
            }
            if !alt && cy < row_top + 20.min(row_h / 2) {
                let (vs, ve) = (rs.max(w.start), re.min(w.start + w.length));
                let (vl, vr) = (xs(vs), xs(ve));
                let fi = xs(vs + w.fade_in).clamp(vl, vr.max(vl));
                let fo = xs(ve - w.fade_out).clamp(vl, vr.max(vl));
                if (cx - fi).abs() <= FADE_GRIP {
                    return Some(hit(Some(TakeEditKind::FadeIn)));
                }
                if (cx - fo).abs() <= FADE_GRIP {
                    return Some(hit(Some(TakeEditKind::FadeOut)));
                }
            }
            return Some(hit(alt.then_some(TakeEditKind::Slide)));
        }
        None
    }

    /// Whether viewport (x, y) is on the new-row strip of comp `cg`'s open folder.
    pub(crate) fn on_new_row_strip(
        &self,
        project: &Project,
        view: &ViewState,
        cg: Uuid,
        x: f32,
        y: f32,
    ) -> bool {
        let Some(lane) = self.lane_at(y) else {
            return false;
        };
        let Some(f) = self.rows.tracks[lane.index]
            .folds
            .iter()
            .find(|f| f.comp == cg)
        else {
            return false;
        };
        let tc = project.time_conv();
        let Some(b) = project.graph().get_box(cg) else {
            return false;
        };
        let (rs, rl) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
        let row_h = take_row_height_px(f.row_height, self.rows.take_row_base, view.zoom_y());
        let top = lane.top + lane.base + f.lanes.max(1) * row_h;
        let (cx, cy) = (
            (f64::from(x) + self.scroll_x).floor() as i32,
            (f64::from(y) + self.scroll_y).floor() as i32,
        );
        cy >= top
            && cy < top + NEW_LANE_DROP_H
            && cx >= self.x_of_sample(project, view, rs).max(0)
            && cx < self.x_of_sample(project, view, rs + rl)
    }
}

impl TakeEdit {
    /// A press on `hit` (an edit, not the body) at viewport x.
    pub fn press(a: &Arrangement, project: &Project, hit: TakeHit, x: f32) -> Option<Self> {
        let kind = hit.kind?;
        let tc = project.time_conv();
        let cb = project.graph().get_box(hit.comp)?;
        let (rs, rl) = (boxtime::start(cb, &tc), boxtime::loop_length(cb, &tc));
        let orig = take_window(project, hit.take, rs)?;
        let tb = project.graph().get_box(hit.take)?;
        let curve = |k: &str| if tb.has(k) { tb.get(k).to_int() } else { 1 };
        Some(Self {
            hit,
            kind,
            region: (rs, rs + rl),
            orig,
            // The source as the take plays it: a stretched take's is its stretched length.
            full: project.played_media_length_of(hit.take).max(0),
            curves: (curve(key::FADE_IN_CURVE), curve(key::FADE_OUT_CURVE)),
            start_x: f64::from(x) + a.scroll_x,
            moved: false,
            now: orig,
            target_lane: None,
            away: None,
            rename: None,
        })
    }

    /// The pointer at viewport (x, y): the take's window or fade again, live. `free` inverts the
    /// snap (⌘); `playhead` is the stopped playhead, a snap target like the grid (C++ `snapSample`).
    #[allow(clippy::too_many_arguments)]
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        free: bool,
        playhead: Option<PlayheadSnap>,
    ) {
        self.moved = true;
        let snap_on = view.is_snap_enabled() != free;
        let at = |cx: f64| {
            let s = a.sample_at_x(project, view, cx);
            a.snap_sample(project, view, s, snap_on, playhead, Uuid::nil())
        };
        let cur = at(f64::from(x) + a.scroll_x);
        let o = self.orig;
        let (rs, re) = self.region;
        let mut now = o;
        match self.kind {
            TakeEditKind::FadeIn | TakeEditKind::FadeOut => {
                // From the edge where the take is visible in the region, as it is played.
                let (vs, ve) = (rs.max(o.start), re.min(o.start + o.length));
                let span = (ve - vs).max(0);
                if self.kind == TakeEditKind::FadeIn {
                    now.fade_in = (cur - vs).clamp(0, span);
                } else {
                    now.fade_out = (ve - cur).clamp(0, span);
                }
            }
            TakeEditKind::TrimLeft => {
                let start = cur.clamp(
                    o.start - o.offset,
                    (o.start + o.length - MIN_CLIP_LEN).max(o.start - o.offset),
                );
                now.offset = o.offset + (start - o.start);
                now.length = o.length - (start - o.start);
                now.start = start;
            }
            TakeEditKind::TrimRight => {
                let hi = (o.start + (self.full - o.offset)).max(o.start + MIN_CLIP_LEN);
                let end = cur.clamp(o.start + MIN_CLIP_LEN, hi);
                now.length = end - o.start;
            }
            TakeEditKind::Slide => {
                now.start = o.start + (cur - at(self.start_x));
                // Onto another row of its comp where it is free, or the strip for a new one.
                self.target_lane = if a.on_new_row_strip(project, view, self.hit.comp, x, y) {
                    Some(project.take_row_count(self.hit.comp))
                } else {
                    a.take_lane_at(project, view, x, y)
                        .filter(|(cg, l)| *cg == self.hit.comp && *l != self.hit.lane)
                        .map(|(_, l)| l)
                        .filter(|l| self.row_free(project, *l, now.start, now.start + now.length))
                };
                self.away = if self.target_lane.is_some() {
                    None
                } else {
                    self.away_target(a, project, view, x, y, now)
                };
            }
        }
        self.now = now;
    }

    /// No other take on row `lane` overlaps `from..to`.
    fn row_free(&self, project: &Project, lane: i32, from: i64, to: i64) -> bool {
        row_free_in(project, self.hit.comp, self.hit.take, lane, from, to)
    }

    /// Where the take would land outside its own folder (C++ `mouseDrag`'s drop targets): a free
    /// stretch of another open comp's row, or that folder's strip for a new row; else, off every
    /// folder, a track's own lane that takes clips.
    fn away_target(
        &self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        w: Window,
    ) -> Option<SlideTarget> {
        let lane = *a.lane_at(y)?;
        if let Some((cg, l)) = a.take_lane_at(project, view, x, y) {
            return (cg != self.hit.comp
                && row_free_in(project, cg, self.hit.take, l, w.start, w.start + w.length))
            .then_some(SlideTarget::Comp { comp: cg, lane: l });
        }
        if let Some(f) = a.rows.tracks[lane.index]
            .folds
            .iter()
            .find(|f| f.comp != self.hit.comp && a.on_new_row_strip(project, view, f.comp, x, y))
        {
            return Some(SlideTarget::Comp {
                comp: f.comp,
                lane: -1,
            });
        }
        let cy = (f64::from(y) + a.scroll_y).floor() as i32;
        let track = a.rows.tracks[lane.index].id;
        (!lane.small
            && cy >= lane.top
            && cy < lane.top + lane.base
            && project.caps(track).is_some_and(|c| c.allows_clips()))
        .then_some(SlideTarget::Track(track))
    }

    /// The release: the fade, or the slide and trims that reproduce the dragged window (moved to
    /// the row it was dropped on), as one undo step. False when it never moved.
    pub fn release(self, project: &mut Project) -> bool {
        if !self.moved {
            return false;
        }
        let n = self.now;
        match self.kind {
            TakeEditKind::FadeIn => {
                project.set_clip_fade_in(self.hit.take, n.fade_in, self.curves.0)
            }
            TakeEditKind::FadeOut => {
                project.set_clip_fade_out(self.hit.take, n.fade_out, self.curves.1)
            }
            TakeEditKind::Slide if self.away.is_some() => match self.away {
                Some(SlideTarget::Comp { comp, lane }) => {
                    project.move_take_to_comp(self.hit.take, comp, lane, n.start);
                }
                Some(SlideTarget::Track(track)) => {
                    project.move_take_to_track(self.hit.take, track, n.start);
                }
                None => {}
            },
            _ => {
                // The engine's own inverse: start = region start + slide + trim left.
                let trim_l = n.offset;
                let trim_r = (self.full - trim_l - n.length).max(0);
                let slide = n.start - self.region.0 - trim_l;
                match self.target_lane {
                    Some(l) if self.kind == TakeEditKind::Slide => {
                        project.move_take(self.hit.take, l, slide, trim_l, trim_r)
                    }
                    _ => project.set_take_edit(self.hit.take, slide, trim_l, trim_r),
                }
            }
        }
        true
    }
}

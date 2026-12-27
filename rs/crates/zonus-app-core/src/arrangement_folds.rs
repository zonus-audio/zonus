//! The take folders under their tracks (C++ `ArrangementViewPaintGrid`'s comp loop): an expanded
//! comp's takes, a row a lane, each take drawn through the window it plays (`apply_take_edit`:
//! the region's start plus its slide, trimmed), the parts the active comp does not use dimmed, the
//! comp's splices down the rows, and the strip under them where a new row would go. And the comp
//! result's disclosure triangle, which opens and closes its folder.
//!
//! Not yet: the rows' mute / solo / star controls, the fold's sub-scroll and resize grip, the comp
//! header's A/B/C chips and its waveform made of the comped segments (3e, with the editing), lane
//! solo (runtime state the model does not hold).

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::comp_map::used_ranges_for_lane;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::{Arrangement, ClipBox, ClipKind, CompBody};
use crate::arrangement_clips::fade_paths;
use crate::clip_drag::Preview;
use crate::clip_hit::gain_of;
use crate::track_layout::{
    FoldView, LaneRow, NEW_LANE_DROP_H, fold_height_px, take_lane_count, take_row_height_px,
};
use crate::view_state::ViewState;
use crate::waveform::Window;

/// A folder's band, in the lanes strip's pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoldDraw {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Each row's top and height.
    pub rows: Vec<(f32, f32)>,
    /// What the active comp does not use, a rect per gap: dimmed.
    pub dims: Vec<(f32, f32, f32, f32)>,
    /// The comp's splices, down the rows.
    pub splices: Vec<f32>,
    /// The bottom of the rows, where the new-row strip starts, and its height.
    pub strip: (f32, f32),
    /// A swipe being drawn on a row: x, y, w, h.
    pub swipe: Option<(f32, f32, f32, f32)>,
    /// A clip or a slid take is aimed at this folder: its strip is lit and says "⊕ new take".
    pub aimed: bool,
    /// The clip or take aimed at it, drawn where it would land -- on its row or the strip, clamped
    /// to the region's window -- as the clip it is, faded to 0.6 (C++ `drawClip` in a transparency
    /// layer: its waveform, fades, name and gain line), and outlined in the accent by the painter.
    pub ghost: Option<ClipBox>,
    /// The ghost is on the strip, which then shows no label under it.
    pub ghost_in_strip: bool,
    /// Each row's mute and star, for the row's first take.
    pub controls: Vec<RowControls>,
}

/// A take row's switches (C++ `takeControlRects`), pinned to the visible left edge just under the
/// take's name: its mute, the row's solo audition and its star, in a box that hugs them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowControls {
    pub take: Uuid,
    pub frame: (f32, f32, f32, f32),
    pub mute: (f32, f32, f32, f32),
    pub solo: (f32, f32, f32, f32),
    pub star: (f32, f32, f32, f32),
    pub muted: bool,
    pub soloed: bool,
    pub starred: bool,
}

/// What a take row's switch does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeControl {
    Mute,
    /// The row's solo audition (runtime only, the engine's): comp `comp`'s row `lane`.
    Solo {
        comp: Uuid,
        lane: i32,
    },
    Star,
}

/// A rect in the strip: x, y, w, h.
type Rect4 = (f32, f32, f32, f32);

/// The switches of a row whose rect starts at strip x `x0` and spans `y`..`y + h`: the frame,
/// the mute, the star.
fn control_rects(x0: f32, y: f32, h: f32) -> (Rect4, Rect4, Rect4, Rect4) {
    let cx = x0.max(0.0);
    let by = (y + 18.0).min(y + h - 16.0);
    let mute = (cx + 2.0, by + 1.0, 13.0, 13.0);
    let solo = (mute.0 + 13.0 + 3.0, by + 1.0, 13.0, 13.0);
    let star = (solo.0 + 13.0 + 3.0, by + 1.0, 13.0, 13.0);
    let frame = (cx, by, star.0 + 13.0 + 2.0 - cx, 15.0);
    (frame, mute, solo, star)
}

fn inside(r: Rect4, x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

/// The first take on row `k` of comp `cg` (C++ `firstLaneClip`): one that plays, since C++ builds
/// no clip for a take whose file is missing.
pub fn first_take_on(project: &Project, cg: Uuid, k: i32) -> Option<Uuid> {
    project
        .take_ids(cg)
        .into_iter()
        .enumerate()
        .filter(|(_, t)| project.plays_media(*t))
        .find(|(i, t)| match project.take_lane(*t) {
            l if l >= 0 => l == k,
            _ => *i as i32 == k,
        })
        .map(|(_, t)| t)
}

/// The disclosure triangle's size (C++ `compHeaderLayout`).
pub const DISCLOSURE_W: i32 = 18;
pub const DISCLOSURE_H: i32 = 16;

/// The window a take plays in its comp region: its own when it follows the tempo, else the
/// region's start plus its slide, trimmed at both ends of its source (`apply_take_edit`).
pub fn take_window(project: &Project, take: Uuid, region_start: i64) -> Option<Window> {
    // The model's, which the moves between comps and tracks read too.
    let w = project.take_window(take, region_start)?;
    let tc = project.time_conv();
    Some(Window {
        start: w.start,
        offset: w.offset,
        length: w.length,
        fade_in: w.fade_in,
        fade_out: w.fade_out,
        gain: w.gain,
        loop_region: (project.graph().get_box(take)).and_then(|b| boxtime::loop_region(b, &tc)),
    })
}

impl Arrangement {
    /// Where comp `cg`'s disclosure triangle is, in content pixels, for its track block at
    /// `block_top` (C++ `compHeaderX` + 12): clear of the fade-in, pinned to the viewport's left
    /// while the comp runs off it, never past the comp's own right end.
    pub fn comp_disclosure(
        &self,
        project: &Project,
        view: &ViewState,
        cg: Uuid,
        block_top: i32,
    ) -> Option<(i32, i32)> {
        let tc = project.time_conv();
        let b = project.graph().get_box(cg)?;
        let (start, len) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
        let fade_in = boxtime::fade_in(b, &tc);
        let xs = |s| self.x_of_sample(project, view, s);
        let x0 = xs(start).max(0);
        let x1 = xs(start + len);
        if x1 <= x0 {
            return None;
        }
        let after_fade = if fade_in > 0 { xs(start + fade_in) } else { x0 };
        let last = x1 - 12 - DISCLOSURE_W;
        let left = self.scroll_x.floor() as i32;
        let header_x = left.clamp(after_fade, after_fade.max(last));
        Some((header_x + 12, block_top + 5))
    }

    /// The comp whose disclosure triangle is under viewport point (x, y)
    /// (`hitTestCompDisclosure`).
    pub fn comp_disclosure_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<Uuid> {
        let lane = *self.lane_at(y)?;
        if lane.small {
            return None;
        }
        let (cx, cy) = (
            (f64::from(x) + self.scroll_x).floor() as i32,
            (f64::from(y) + self.scroll_y).floor() as i32,
        );
        let track = self.rows.tracks.get(lane.index)?.id;
        project.comp_group_ids(track).into_iter().find(|cg| {
            self.comp_disclosure(project, view, *cg, lane.top)
                .is_some_and(|(dx, dy)| {
                    cx >= dx && cx < dx + DISCLOSURE_W && cy >= dy && cy < dy + DISCLOSURE_H
                })
        })
    }

    /// What comp `cg`'s result shows, drawn where `p` (its place now, a drag's preview included)
    /// puts it in a block at strip y `y`, `h` tall: the chips, the takes, a waveform part per
    /// segment from the take that segment plays (the active take over the whole region when it
    /// has none) at the take's gain times the comp's, and the splices.
    pub(crate) fn comp_body(
        &mut self,
        project: &Project,
        view: &ViewState,
        cg: Uuid,
        p: &Preview,
        y: f32,
        h: f32,
    ) -> Option<CompBody> {
        let tc = project.time_conv();
        let b = project.graph().get_box(cg)?;
        let rs = boxtime::start(b, &tc);
        let comp_gain = gain_of(b);
        let comps = project.comps(cg);
        let active = project.active_comp(cg);
        let chips = comps
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let label = if !c.name.is_empty() {
                    c.name.clone()
                } else if i < 26 {
                    char::from(b'A' + i as u8).to_string()
                } else {
                    (i + 1).to_string()
                };
                (label, i as i32 == active)
            })
            .collect();
        let takes = project.take_ids(cg);
        let segs = self.live_segments(project, cg);
        let parts_of: Vec<(i64, i64, i32)> = if segs.is_empty() {
            vec![(rs, rs + p.length, project.active_take(cg))]
        } else {
            segs.iter().map(|s| (s.from, s.to, s.lane)).collect()
        };
        // A drag moves the result: its parts move with it.
        let shift = p.start - rs;
        let lane_of = |i: usize, t: Uuid| match project.take_lane(t) {
            l if l >= 0 => l,
            _ => i as i32,
        };
        let mut parts = Vec::new();
        for (from, to, lane) in parts_of {
            let Some((t, w)) = takes.iter().enumerate().find_map(|(i, t)| {
                (project.plays_media(*t) && lane_of(i, *t) == lane)
                    .then(|| take_window(project, *t, rs).map(|w| (*t, w)))
                    .flatten()
            }) else {
                continue;
            };
            let (vs, ve) = (from.max(w.start), to.min(w.start + w.length));
            if ve <= vs {
                continue;
            }
            let Some(tb) = project.graph().get_box(t) else {
                continue;
            };
            let window = Window {
                start: vs + shift,
                offset: w.offset + (vs - w.start),
                length: ve - vs,
                fade_in: if vs == w.start { w.fade_in } else { 0 },
                fade_out: if ve == w.start + w.length {
                    w.fade_out
                } else {
                    0
                },
                gain: w.gain * comp_gain,
                loop_region: w.loop_region,
            };
            let block = Some((p.start, p.start + p.length));
            parts.extend(self.wave_draw(project, view, tb, t, window, y, h, block, None));
        }
        let ppb = view.pixels_per_beat();
        let x_of = |s: i64| {
            (self.tempo.time_to_beat(tc.to_seconds(s + shift)) * ppb - self.scroll_x) as f32
        };
        let splices = segs
            .iter()
            .take(segs.len().saturating_sub(1))
            .map(|s| x_of(s.to))
            .collect();
        Some(CompBody {
            chips,
            takes: take_lane_count(project, cg) as usize,
            parts,
            splices,
        })
    }

    /// The take row switch under viewport point (x, y): the take it belongs to, and which.
    pub fn take_control_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<(Uuid, TakeControl)> {
        let (cg, k) = self.take_lane_at(project, view, x, y)?;
        let lane = *self.lane_at(y)?;
        let fold = self.rows.tracks[lane.index]
            .folds
            .iter()
            .find(|f| f.comp == cg)?;
        let row_h = take_row_height_px(fold.row_height, self.rows.take_row_base, view.zoom_y());
        let tc = project.time_conv();
        let rs = boxtime::start(project.graph().get_box(cg)?, &tc);
        let x0 = (f64::from(self.x_of_sample(project, view, rs).max(0)) - self.scroll_x) as f32;
        let y0 = (f64::from(lane.top + lane.base + k * row_h) - self.scroll_y) as f32;
        let (_, mute, solo, star) = control_rects(x0, y0, row_h as f32);
        let take = first_take_on(project, cg, k)?;
        if inside(mute, x, y) {
            Some((take, TakeControl::Mute))
        } else if inside(solo, x, y) {
            Some((take, TakeControl::Solo { comp: cg, lane: k }))
        } else if inside(star, x, y) {
            Some((take, TakeControl::Star))
        } else {
            None
        }
    }

    /// An expanded comp's folder under `lane`, and its takes as blocks to draw; None off screen.
    pub(crate) fn fold_scene(
        &mut self,
        project: &Project,
        view: &ViewState,
        lane: &LaneRow,
        fold: &FoldView,
    ) -> Option<(FoldDraw, Vec<ClipBox>)> {
        let tc = project.time_conv();
        let b = project.graph().get_box(fold.comp)?;
        let (rs, rl) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
        let re = rs + rl;
        let ppb = view.pixels_per_beat();
        let tempo = self.tempo.clone();
        let scroll_x = self.scroll_x;
        let x_of = |s: i64| tempo.time_to_beat(tc.to_seconds(s)) * ppb - scroll_x;
        let (x0, x1) = (x_of(rs).max(-scroll_x), x_of(re));
        let row_h = take_row_height_px(fold.row_height, self.rows.take_row_base, view.zoom_y());
        let band_top = f64::from(lane.top + lane.base) - self.scroll_y;
        let band_h = fold_height_px(fold, self.rows.take_row_base, view.zoom_y());
        if x1 <= x0
            || x1 < 0.0
            || x0 > self.width
            || band_top + f64::from(band_h) <= 0.0
            || band_top >= self.height
        {
            return None;
        }
        let lanes = fold.lanes.max(1);
        let row_y = |k: i32| (band_top + f64::from(k * row_h)) as f32;
        let mut draw = FoldDraw {
            x: x0 as f32,
            y: band_top as f32,
            w: (x1 - x0) as f32,
            h: band_h as f32,
            rows: (0..lanes).map(|k| (row_y(k), row_h as f32)).collect(),
            strip: (row_y(lanes), NEW_LANE_DROP_H as f32),
            ..Default::default()
        };
        let segs = self.live_segments(project, fold.comp);
        let active = project.active_take(fold.comp);
        // The rows soloed for audition: a row not among them is silent and dims whole; a single
        // soloed row plays across the region and stays bright; several play by the comp map.
        let soloed = self.lane_solos.get(&fold.comp).cloned().unwrap_or_default();
        for k in 0..lanes {
            let (y, h) = (row_y(k) + 1.0, (row_h - 2) as f32);
            if !soloed.is_empty() && !soloed.contains(&k) {
                let (a, b) = (x_of(rs).max(x0), x_of(re).min(x1));
                if b > a {
                    draw.dims.push((a as f32, y, (b - a) as f32, h));
                }
                continue;
            }
            if soloed.len() == 1 {
                continue;
            }
            let mut used = used_ranges_for_lane(&segs, rs, rl, active, k);
            used.sort_unstable();
            let mut at = rs;
            let mut dim = |from: i64, to: i64| {
                if to > from {
                    let (a, b) = (x_of(from).max(x0), x_of(to).min(x1));
                    if b > a {
                        draw.dims.push((a as f32, y, (b - a) as f32, h));
                    }
                }
            };
            for (from, to) in used {
                dim(at, from.max(rs));
                at = at.max(to.min(re));
            }
            dim(at, re);
        }
        let mut splices: Vec<f32> = segs
            .iter()
            .filter(|s| s.from > rs && s.from < re)
            .map(|s| x_of(s.from) as f32)
            .collect();
        splices.dedup();
        draw.splices = splices;
        for k in 0..lanes {
            let (frame, mute, solo, star) = control_rects(x0 as f32, row_y(k), row_h as f32);
            let Some(take) = first_take_on(project, fold.comp, k) else {
                // A row no take plays on (C++ draws the switches unlit; a click does nothing).
                draw.controls.push(RowControls {
                    take: Uuid::nil(),
                    frame,
                    mute,
                    solo,
                    star,
                    soloed: soloed.contains(&k),
                    muted: false,
                    starred: false,
                });
                continue;
            };
            draw.controls.push(RowControls {
                take,
                frame,
                mute,
                solo,
                star,
                soloed: soloed.contains(&k),
                muted: project
                    .graph()
                    .get_box(take)
                    .is_some_and(|b| b.get(key::MUTED).to_bool()),
                starred: project.clip_rating(take) > 0,
            });
        }
        if let Some(sw) = self.swipe.as_ref().filter(|s| s.comp == fold.comp)
            && let Some((from, to)) = sw.shown()
        {
            let (a, b) = (x_of(from).max(x0), x_of(to).min(x1));
            if b > a {
                draw.swipe = Some((
                    a as f32,
                    row_y(sw.lane) + 1.0,
                    (b - a) as f32,
                    (row_h - 2) as f32,
                ));
            }
        }

        let (track_id, track_colour) = {
            let t = &self.rows.tracks[lane.index];
            (t.id, t.colour)
        };
        // A plain clip dragged, or a take slid out of another folder, aimed at this one: where it
        // would land, clamped to the region's window as the take it becomes, and what it is -- the
        // dragged clip or the slid take, through the window it would have there (C++ `dropClip`).
        let landing = (self.clip_drag.as_ref())
            .and_then(|d| {
                let (comp, row, start, length) = d.take_landing()?;
                let b = project.graph().get_box(d.hit.id)?;
                let w = Window {
                    start,
                    length,
                    ..Window::of(b, &tc)
                };
                Some((comp, row, start, length, d.hit.id, w))
            })
            .or_else(|| {
                let e = self.take_edit.as_ref().filter(|e| e.moved)?;
                match e.away? {
                    crate::take_edit::SlideTarget::Comp { comp, lane } => {
                        Some((comp, lane, e.now.start, e.now.length, e.hit.take, e.now))
                    }
                    crate::take_edit::SlideTarget::Track(_) => None,
                }
            })
            .filter(|(comp, ..)| *comp == fold.comp);
        if let Some((_, row, start, length, source, window)) = landing {
            draw.aimed = true;
            let (vs, ve) = (start.max(rs), (start + length).min(re));
            let in_strip = row < 0 || row >= lanes;
            let (ty, th) = if in_strip {
                draw.strip
            } else {
                (row_y(row), row_h as f32)
            };
            let pad = if th > 20.0 { 1.0 } else { 0.0 };
            if ve > vs {
                draw.ghost = self.fold_ghost(
                    project,
                    view,
                    source,
                    window,
                    (vs, ve),
                    (ty + pad, th - 2.0 * pad),
                    (track_id, track_colour),
                    &x_of,
                );
                draw.ghost_in_strip = in_strip;
            }
        }
        let mut takes = Vec::new();
        let editing = self
            .take_edit
            .as_ref()
            .filter(|e| e.moved && e.hit.comp == fold.comp)
            .map(|e| (e.hit.take, e.now, e.target_lane));
        for (i, t) in project.take_ids(fold.comp).into_iter().enumerate() {
            if !project.plays_media(t) {
                continue; // C++ builds no clip for it
            }
            let mut k = match project.take_lane(t) {
                l if l >= 0 => l,
                _ => i as i32,
            };
            let (Some(mut w), Some(tb)) = (take_window(project, t, rs), project.graph().get_box(t))
            else {
                continue;
            };
            // The take being edited, as the drag has it: its window, the row it would land on.
            if let Some((_, now, target)) = editing.filter(|(id, ..)| *id == t) {
                w = now;
                k = target.unwrap_or(k);
            }
            // Only the part inside the region shows.
            let (vs, ve) = (w.start.max(rs), (w.start + w.length).min(re));
            if ve <= vs {
                continue;
            }
            let shown = Window {
                start: vs,
                offset: w.offset + (vs - w.start),
                length: ve - vs,
                fade_in: if vs == w.start { w.fade_in } else { 0 },
                fade_out: if ve == w.start + w.length {
                    w.fade_out
                } else {
                    0
                },
                gain: w.gain,
                loop_region: w.loop_region,
            };
            let (bx0, bx1) = (x_of(vs), x_of(ve));
            if bx1 < 0.0 || bx0 > self.width {
                continue;
            }
            let (cy, ch) = (row_y(k) + 1.0, (row_h - 2) as f32);
            let curve = |key: &str| if tb.has(key) { tb.get(key).to_int() } else { 1 };
            let fades = (
                (x_of(vs + shown.fade_in) - bx0) as f32,
                (bx1 - x_of(ve - shown.fade_out)) as f32,
            );
            let curves = (curve(key::FADE_IN_CURVE), curve(key::FADE_OUT_CURVE));
            let muted = tb.get(key::MUTED).to_bool();
            let wave = self.wave_draw(project, view, tb, t, shown, cy, ch, None, None);
            // Its warp band, as a clip's (C++ draws a take with the clip painter).
            let x_in = |rel: i64| x_of(vs + rel) as f32;
            let rect = (bx0 as f32, cy, (bx1 - bx0) as f32, ch);
            let warp =
                self.warp_band_of(project, view, t, rect, (shown.offset, shown.length), &x_in);
            takes.push(ClipBox {
                id: t,
                x: bx0 as f32,
                y: cy,
                w: (bx1 - bx0) as f32,
                h: ch,
                colour: track_colour,
                muted,
                name: tb.get(key::NAME).to_text(),
                kind: ClipKind::Audio,
                selected: false,
                wave,
                notes: Vec::new(),
                fade_paths: fade_paths(bx0 as f32, cy, (bx1 - bx0) as f32, ch, fades, curves),
                fades,
                gain_line: (cy, 0.0),
                disclosure: None,
                // A take has no loop switch: nothing would hit it (C++ draws none either).
                loop_badge: None,
                badges: crate::arrangement::ClipBadges::default(),
                loop_edges: Vec::new(),
                warp,
                comp: None,
                spectral_body: project.resolved_waveform_display(t)
                    != zonus_model::project::WaveformDisplay::Plain,
                media_missing: project.is_clip_media_missing(t),
                opacity: 1.0,
            });
        }
        Some((draw, takes))
    }

    /// The ghost of `source` aimed at a folder (C++ `ArrangementViewPaintGrid.cpp:705`): drawn
    /// through `window` clamped to `vs..ve` -- its offset moved on by the part cut at the left, its
    /// fades kept as C++ passes them -- at strip rows `y`, `h`, in its track's colour.
    #[allow(clippy::too_many_arguments)]
    fn fold_ghost(
        &mut self,
        project: &Project,
        view: &ViewState,
        source: Uuid,
        window: Window,
        (vs, ve): (i64, i64),
        (y, h): (f32, f32),
        (track, colour): (Uuid, u32),
        x_of: &impl Fn(i64) -> f64,
    ) -> Option<ClipBox> {
        let b = project.graph().get_box(source)?;
        let shown = Window {
            start: vs,
            offset: window.offset + (vs - window.start),
            length: ve - vs,
            ..window
        };
        let (x0, x1) = (x_of(vs), x_of(ve));
        let (x, w) = (x0 as f32, (x1 - x0) as f32);
        let fades = (
            (x_of(vs + shown.fade_in) - x0) as f32,
            (x1 - x_of(ve - shown.fade_out)) as f32,
        );
        let curve = |k: &str| if b.has(k) { b.get(k).to_int() } else { 1 };
        let curves = (curve(key::FADE_IN_CURVE), curve(key::FADE_OUT_CURVE));
        let muted = b.get(key::MUTED).to_bool();
        let ghost = ClipBox {
            id: source,
            x,
            y,
            w,
            h,
            colour,
            muted,
            name: b.get(key::NAME).to_text(),
            kind: ClipKind::Audio,
            selected: false,
            wave: None,
            notes: Vec::new(),
            fade_paths: Default::default(),
            fades,
            gain_line: (y, 0.0),
            disclosure: None,
            loop_badge: None,
            badges: crate::arrangement::ClipBadges {
                gain: crate::arrangement::clip_gain_label(shown.gain),
                muted,
                ..Default::default()
            },
            loop_edges: Vec::new(),
            warp: None,
            comp: None,
            spectral_body: false,
            media_missing: project.is_clip_media_missing(source),
            opacity: 1.0,
        };
        // The gain line's rows in content pixels, as an ordinary clip's are.
        let content = |v: f32| (f64::from(v) + self.scroll_y).round() as i32;
        let band = (content(y), content(y + h));
        Some(self.dress_ghost(project, view, ghost, shown, band, curves, track))
    }
}

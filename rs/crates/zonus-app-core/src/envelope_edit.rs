//! Editing an automation envelope in its band (the C++ `AutomationLane`'s mouse: `handleToolClick`,
//! `mouseDown`, `mouseDrag`, `mouseUp`): the point lane's one vocabulary (`point_lane`) -- ⇧ adds a
//! point where the curve already is or removes the one under the pointer, a press on a point drags
//! it with its selection, ⌘ toggles it, a press on a segment's midpoint handle bends that segment,
//! a press elsewhere draws a rubber band, a click there locates. A drag is drawn live and committed
//! as one undo step on the release.
//!
//! Not yet: an envelope drawn over the clips (its band is the clips' lane, and it claims only the
//! pixels near its line), the point, segment and lane menus, the label, typing a value, a band's
//! height grip, keys.

use zonus_box::Uuid;
use zonus_model::automation_curve::{AutomationPoint, BEND, HOLD, LINEAR, MAX_TENSION};
use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::arrangement_envelopes::Axis;
use crate::point_lane::{self as pl, Action, ClickMods};
use crate::typed_number::round_to_int;
use crate::view_state::ViewState;

/// How close a click must be to catch a point, the size of a segment's bend handle, and the travel
/// before a handle grab becomes a bend (`kHitRadius`, `kBendRadius`, `kBendThreshold`).
const HIT_RADIUS: i32 = 6;
const BEND_RADIUS: i32 = 5;
const BEND_THRESHOLD: i32 = 3;
/// How close to its line an envelope drawn over the clips claims a press (`kOverlayGrab`).
const OVERLAY_GRAB: i32 = 4;

/// An envelope band under the pointer: the lane, and the band's top and height in content pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BandHit {
    pub lane: Uuid,
    pub top: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EnvelopeGesture {
    /// Points dragged by one delta from where they were.
    Drag {
        band: BandHit,
        indices: Vec<i32>,
        orig: Vec<AutomationPoint>,
        anchor: usize,
        delta_pos: i64,
        delta_value: f64,
        moved: bool,
    },
    /// A segment's tension, live.
    Bend {
        band: BandHit,
        segment: i32,
        orig: f64,
        origin_y: i32,
        tension: Option<f64>,
    },
    Marquee {
        band: BandHit,
        origin: (i32, i32),
        current: (i32, i32),
        base: Vec<i32>,
        add: bool,
    },
}

/// What a release did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeRelease {
    Edited,
    /// A click on empty space: the app locates the playhead there.
    Locate(i64),
    Nothing,
}

/// A band's geometry and its curve, for the point under the pointer and the value at a height.
struct Geometry<'a> {
    a: &'a Arrangement,
    project: &'a Project,
    view: &'a ViewState,
    band: BandHit,
    axis: Axis,
    boolean: bool,
}

impl Geometry<'_> {
    fn of<'a>(
        a: &'a Arrangement,
        project: &'a Project,
        view: &'a ViewState,
        band: BandHit,
    ) -> Geometry<'a> {
        let owner = project.automation_owner_of(band.lane);
        let boolean =
            project.is_automation_target_boolean(owner, &project.automation_key(band.lane));
        Geometry {
            a,
            project,
            view,
            band,
            axis: Axis::of(project, band.lane),
            boolean,
        }
    }

    fn h(&self) -> f32 {
        self.band.height as f32
    }

    /// Content x of a sample, rounded (`xForSample`).
    fn x(&self, s: i64) -> i32 {
        self.a.x_of_sample(self.project, self.view, s)
    }

    /// Content y of a value, rounded (`yForValue`).
    fn y(&self, v: f64) -> i32 {
        self.band.top + round_to_int(f64::from(self.axis.y(v, self.h())))
    }

    /// The point within `HIT_RADIUS` of content (x, y), the nearest (`pointIndexAt`).
    fn point_at(&self, x: i32, y: i32) -> Option<usize> {
        let pts = self.axis.curve.points();
        let r2 = HIT_RADIUS * HIT_RADIUS;
        pts.iter()
            .enumerate()
            .map(|(i, p)| {
                let (dx, dy) = (self.x(p.pos) - x, self.y(p.value) - y);
                (i, dx * dx + dy * dy)
            })
            .filter(|(_, d)| *d <= r2)
            .min_by_key(|(_, d)| *d)
            .map(|(i, _)| i)
    }

    /// The segment whose midpoint handle is under content (x, y) (`segmentIndexAt`): not a held
    /// one, not one too short to hold a handle beside its ends, not a switch's.
    fn segment_at(&self, x: i32, y: i32) -> Option<usize> {
        if self.boolean {
            return None;
        }
        let pts = self.axis.curve.points();
        pts.windows(2).enumerate().find_map(|(i, w)| {
            if w[0].curve == HOLD {
                return None;
            }
            let (xa, xb) = (self.x(w[0].pos), self.x(w[1].pos));
            if xb - xa < 4 * BEND_RADIUS {
                return None;
            }
            let mx = (xa + xb) / 2;
            let my = self.y(self.axis.curve.value_at(self.sample_free(f64::from(mx))));
            ((mx - x).abs() <= BEND_RADIUS && (my - y).abs() <= BEND_RADIUS).then_some(i)
        })
    }

    /// The sample at content x, never snapped (`sampleAtX`).
    fn sample_free(&self, x: f64) -> i64 {
        self.a.sample_at_x(self.project, self.view, x)
    }

    /// The sample at content x, on the grid as the view snaps unless `free` (`sampleForX`).
    fn sample_for(&self, x: f64, free: bool) -> i64 {
        self.a.grid_sample_at_x(
            self.project,
            self.view,
            x,
            self.view.is_snap_enabled() != free,
        )
    }

    /// The value at content y.
    fn value_for(&self, y: i32, free: bool) -> f64 {
        self.axis
            .value_for_y((y - self.band.top) as f32, self.h(), self.boolean, free)
    }

    /// What a new point at `pos` takes: the value in force there, so adding it changes nothing;
    /// on an empty lane the control's value now, else the click's height (`addedValueAt`).
    fn added_value(&self, pos: i64, y: i32, free: bool) -> f64 {
        if !self.axis.curve.is_empty() {
            return self.axis.curve.value_at(pos);
        }
        let owner = self.project.automation_owner_of(self.band.lane);
        let k = self.project.automation_key(self.band.lane);
        self.project
            .live_automation_value(owner, &k)
            .unwrap_or_else(|| self.value_for(y, free))
    }
}

impl Arrangement {
    /// The envelope band (not one drawn over the clips) under viewport point (x, y).
    pub fn envelope_band_at(&self, view: &ViewState, y: f32) -> Option<BandHit> {
        let lane = *self.lane_at(y)?;
        let cy = (f64::from(y) + self.scroll_y).floor() as i32;
        self.rows
            .envelope_bands(&lane, view.zoom_y())
            .into_iter()
            .filter(|b| !b.overlay)
            .find(|b| cy >= b.top && cy < b.top + b.height)
            .map(|b| BandHit {
                lane: b.lane,
                top: b.top,
                height: b.height,
            })
    }

    /// An envelope drawn over the clips under viewport (x, y): only on one of its points, a bend
    /// handle, or within `OVERLAY_GRAB` px of its curve -- everything else is the clip's, which is
    /// what keeps the audio under it draggable (C++ `AutomationLane::hitTest`). The overlay drawn
    /// last is asked first.
    pub fn envelope_overlay_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<BandHit> {
        let lane = *self.lane_at(y)?;
        let (cx, cy) = (
            (f64::from(x) + self.scroll_x).floor() as i32,
            (f64::from(y) + self.scroll_y).floor() as i32,
        );
        self.rows
            .envelope_bands(&lane, view.zoom_y())
            .into_iter()
            .filter(|b| b.overlay)
            .rev()
            .map(|b| BandHit {
                lane: b.lane,
                top: b.top,
                height: b.height,
            })
            .find(|band| {
                let g = Geometry::of(self, project, view, *band);
                if g.point_at(cx, cy).is_some() || g.segment_at(cx, cy).is_some() {
                    return true;
                }
                if g.axis.curve.is_empty() {
                    return false;
                }
                let v = g.axis.curve.value_at(g.sample_free(f64::from(cx)));
                (g.y(v) - cy).abs() <= OVERLAY_GRAB
            })
    }

    /// The band or the envelope over the clips under viewport (x, y): what a press or a
    /// right-click in the lanes edits before the clips are asked.
    pub fn envelope_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<BandHit> {
        self.envelope_band_at(view, y)
            .or_else(|| self.envelope_overlay_at(project, view, x, y))
    }

    /// The point of `band` under viewport (x, y), as a press there would find it (`pointIndexAt`).
    pub fn envelope_point_at(
        &self,
        project: &Project,
        view: &ViewState,
        band: BandHit,
        x: f32,
        y: f32,
    ) -> Option<usize> {
        let (cx, cy) = (
            (f64::from(x) + self.scroll_x).floor() as i32,
            (f64::from(y) + self.scroll_y).floor() as i32,
        );
        Geometry::of(self, project, view, band).point_at(cx, cy)
    }

    /// The points of `lane` as a gesture under way has them, for the scene; None when no gesture
    /// is on it.
    pub(crate) fn envelope_preview(
        &self,
        project: &Project,
        lane: Uuid,
    ) -> Option<Vec<AutomationPoint>> {
        let mut pts = project.automation_points(lane);
        match self.envelope_gesture.as_ref()? {
            EnvelopeGesture::Drag {
                band,
                indices,
                orig,
                delta_pos,
                delta_value,
                moved,
                ..
            } if band.lane == lane && *moved => {
                let (lo, hi) = Self::clamp_range(project, lane);
                for (k, &i) in indices.iter().enumerate() {
                    if let (Some(p), Some(o)) = (
                        usize::try_from(i).ok().and_then(|i| pts.get_mut(i)),
                        orig.get(k),
                    ) {
                        p.pos = (o.pos + delta_pos).max(0);
                        p.value = (o.value + delta_value).clamp(lo, hi);
                    }
                }
                Some(pts)
            }
            EnvelopeGesture::Bend {
                band,
                segment,
                tension: Some(t),
                ..
            } if band.lane == lane => {
                if let Some(p) = usize::try_from(*segment).ok().and_then(|i| pts.get_mut(i)) {
                    p.curve = BEND;
                    p.tension = *t;
                }
                Some(pts)
            }
            _ => None,
        }
    }

    /// The range a lane's values are held to: the target's, else a fader's.
    fn clamp_range(project: &Project, lane: Uuid) -> (f64, f64) {
        let owner = project.automation_owner_of(lane);
        let k = project.automation_key(lane);
        project
            .automation_value_range(owner, &k)
            .or_else(|| project.automation_range(owner, &k))
            .unwrap_or((f64::MIN, f64::MAX))
    }
}

impl Arrangement {
    /// What a right-click at viewport (x, y) in `band` is about (C++ `mouseDown` with the popup
    /// button): a point (selected first, unless it is part of a larger selection, which makes it
    /// the lane's menu), the segment between two points, or the lane.
    pub fn envelope_menu_at(
        &self,
        project: &Project,
        view: &mut ViewState,
        band: BandHit,
        x: f32,
        y: f32,
    ) -> crate::envelope_menu::EnvelopeMenuKind {
        use crate::envelope_menu::EnvelopeMenuKind as K;
        let (cx, cy) = (
            (f64::from(x) + self.scroll_x).floor() as i32,
            (f64::from(y) + self.scroll_y).floor() as i32,
        );
        let (hit, xs) = {
            let g = Geometry::of(self, project, view, band);
            let xs: Vec<i32> = g.axis.curve.points().iter().map(|p| g.x(p.pos)).collect();
            (g.point_at(cx, cy), xs)
        };
        let popup = ClickMods {
            popup: true,
            ..Default::default()
        };
        let in_lane = view.selected_automation_lane() == Some(band.lane);
        let sel = if in_lane {
            view.selected_automation_points().len()
        } else {
            0
        };
        let hit_selected =
            hit.is_some_and(|i| view.is_automation_point_selected(band.lane, i as i32));
        let what = pl::classify_click(hit, popup, sel, hit_selected, false);
        match (what.action, hit) {
            (Action::PointMenu, Some(i)) => {
                if what.select_before_menu {
                    view.select_automation_point(band.lane, i as i32);
                }
                K::Point(i)
            }
            _ => xs
                .windows(2)
                .position(|w| cx >= w[0] && cx < w[1])
                .map_or(K::Lane, K::Segment),
        }
    }
}

impl Arrangement {
    /// A double click in `band` at viewport (x, y) (C++ `AutomationLane::mouseDoubleClick`): on
    /// empty band a point where it was clicked, on the curve's value there (⌘ frees the snap); ⌥
    /// on a point flips its segment between hold and linear (not a switch's). True when it edited.
    pub fn envelope_double_click(
        &self,
        project: &mut Project,
        view: &ViewState,
        band: BandHit,
        x: f32,
        y: f32,
        mods: ClickMods,
    ) -> bool {
        let (cx, cy) = (
            (f64::from(x) + self.scroll_x).floor() as i32,
            (f64::from(y) + self.scroll_y).floor() as i32,
        );
        let (hit, add, boolean, curve) = {
            let g = Geometry::of(self, project, view, band);
            let pos = g.sample_for(f64::from(cx), mods.free_place);
            let hit = g.point_at(cx, cy);
            let curve = hit.and_then(|i| g.axis.curve.points().get(i).map(|p| p.curve));
            (
                hit,
                (pos, g.added_value(pos, cy, mods.free_place)),
                g.boolean,
                curve,
            )
        };
        match hit {
            None => {
                project.add_automation_point(band.lane, add.0, add.1, LINEAR, 0.0);
                true
            }
            Some(i) if mods.toggle_shape && !boolean => {
                let next = if curve == Some(HOLD) { LINEAR } else { HOLD };
                project.set_automation_point_curve(band.lane, i as i32, next, 0.0);
                true
            }
            Some(_) => false,
        }
    }
}

impl EnvelopeGesture {
    /// A press in `band` at viewport (x, y). A ⇧ click edits at once (`Edited` in the second
    /// value); otherwise the gesture begins.
    pub fn press(
        a: &Arrangement,
        project: &mut Project,
        view: &mut ViewState,
        band: BandHit,
        x: f32,
        y: f32,
        mods: ClickMods,
    ) -> (Option<Self>, bool) {
        let (cx, cy) = (
            (f64::from(x) + a.scroll_x).floor() as i32,
            (f64::from(y) + a.scroll_y).floor() as i32,
        );
        // Everything the press asks of the band, before anything changes.
        let (hit, segment, pts, add) = {
            let g = Geometry::of(a, project, view, band);
            let pos = g.sample_for(f64::from(cx), mods.free_place);
            (
                g.point_at(cx, cy),
                g.segment_at(cx, cy),
                g.axis.curve.points().to_vec(),
                (pos, g.added_value(pos, cy, mods.free_place)),
            )
        };
        let selected = |v: &ViewState, i: Option<usize>| {
            i.is_some_and(|i| v.is_automation_point_selected(band.lane, i as i32))
        };
        let in_lane = |v: &ViewState| {
            if v.selected_automation_lane() == Some(band.lane) {
                v.selected_automation_points().to_vec()
            } else {
                Vec::new()
            }
        };
        let what = pl::classify_click(hit, mods, in_lane(view).len(), selected(view, hit), false);
        match what.action {
            Action::AddPoint => {
                let (pos, value) = add;
                project.add_automation_point(
                    band.lane,
                    pos,
                    value,
                    zonus_model::automation_curve::LINEAR,
                    0.0,
                );
                (None, true)
            }
            Action::RemovePoint => {
                project.remove_automation_point(band.lane, hit.map_or(-1, |i| i as i32));
                view.clear_automation_point_selection();
                (None, true)
            }
            Action::Marquee => {
                if let Some(seg) = segment {
                    let orig = pts[seg].tension;
                    return (
                        Some(Self::Bend {
                            band,
                            segment: seg as i32,
                            orig,
                            origin_y: cy,
                            tension: None,
                        }),
                        false,
                    );
                }
                let base = in_lane(view);
                if !what.marquee_adds {
                    view.select_automation_points(band.lane, Vec::new());
                }
                (
                    Some(Self::Marquee {
                        band,
                        origin: (cx, cy),
                        current: (cx, cy),
                        base,
                        add: what.marquee_adds,
                    }),
                    false,
                )
            }
            Action::Drag => {
                let i = hit.unwrap_or(0);
                if what.toggle_selection {
                    let current: Vec<usize> = in_lane(view).iter().map(|i| *i as usize).collect();
                    let next = pl::toggled(&current, i);
                    view.select_automation_points(
                        band.lane,
                        next.iter().map(|i| *i as i32).collect(),
                    );
                } else if what.replace_selection {
                    view.select_automation_point(band.lane, i as i32);
                }
                let sel: Vec<usize> = in_lane(view).iter().map(|i| *i as usize).collect();
                let set = pl::drag_set(Some(i), &sel);
                let indices: Vec<i32> = set
                    .iter()
                    .filter(|&&k| k < pts.len())
                    .map(|&k| k as i32)
                    .collect();
                let orig = indices.iter().map(|&k| pts[k as usize]).collect();
                let anchor = indices.iter().position(|&k| k as usize == i).unwrap_or(0);
                (
                    Some(Self::Drag {
                        band,
                        indices,
                        orig,
                        anchor,
                        delta_pos: 0,
                        delta_value: 0.0,
                        moved: false,
                    }),
                    false,
                )
            }
            _ => (None, false),
        }
    }

    /// The pointer at viewport (x, y); `free` is ⌘ (no snap, no neutral line).
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &mut ViewState,
        x: f32,
        y: f32,
        free: bool,
    ) {
        let (cx, cy) = (
            (f64::from(x) + a.scroll_x).floor() as i32,
            (f64::from(y) + a.scroll_y).floor() as i32,
        );
        match self {
            Self::Drag {
                band,
                orig,
                anchor,
                delta_pos,
                delta_value,
                moved,
                ..
            } => {
                let g = Geometry::of(a, project, view, *band);
                let Some(o) = orig.get(*anchor) else { return };
                *moved = true;
                *delta_pos = g.sample_for(f64::from(cx), free) - o.pos;
                *delta_value = g.value_for(cy, free) - o.value;
            }
            Self::Bend {
                band,
                segment,
                orig,
                origin_y,
                tension,
            } => {
                let raw = *origin_y - cy;
                if raw.abs() < BEND_THRESHOLD && tension.is_none() {
                    return;
                }
                let pts = project.automation_points(band.lane);
                let (Some(p0), Some(p1)) =
                    (pts.get(*segment as usize), pts.get(*segment as usize + 1))
                else {
                    return;
                };
                // Up raises the curve whether the segment rises or falls; measured past the
                // threshold so the bend starts from the shape it had.
                let rising = p1.value > p0.value;
                let past = if raw > 0 {
                    raw - BEND_THRESHOLD
                } else {
                    raw + BEND_THRESHOLD
                };
                let travel = f64::from(past) / (f64::from(band.height) * 0.5).max(20.0);
                *tension = Some(
                    (*orig + if rising { travel } else { -travel })
                        .clamp(-MAX_TENSION, MAX_TENSION),
                );
            }
            Self::Marquee {
                band,
                origin,
                current,
                base,
                add,
            } => {
                *current = (cx, cy);
                let positions: Vec<pl::Pt> = {
                    let g = Geometry::of(a, project, view, *band);
                    g.axis
                        .curve
                        .points()
                        .iter()
                        .map(|p| pl::Pt {
                            x: g.x(p.pos),
                            y: g.y(p.value),
                        })
                        .collect()
                };
                let o = pl::Pt {
                    x: origin.0,
                    y: origin.1,
                };
                let c = pl::Pt { x: cx, y: cy };
                let enclosed = pl::enclosed_by(o, c, &positions);
                let base: Vec<usize> = base.iter().map(|i| *i as usize).collect();
                let sel = pl::marquee_selection(&base, &enclosed, *add);
                view.select_automation_points(band.lane, sel.iter().map(|i| *i as i32).collect());
            }
        }
    }

    /// The release: the drag or the bend as one undo step, or a click's locate.
    pub fn release(
        self,
        a: &Arrangement,
        project: &mut Project,
        view: &ViewState,
    ) -> EnvelopeRelease {
        match self {
            Self::Drag {
                band,
                indices,
                delta_pos,
                delta_value,
                moved: true,
                ..
            } => {
                project.move_automation_points(band.lane, &indices, delta_pos, delta_value);
                EnvelopeRelease::Edited
            }
            Self::Bend {
                band,
                segment,
                tension: Some(t),
                ..
            } => {
                project.set_automation_point_curve(band.lane, segment, BEND, t);
                EnvelopeRelease::Edited
            }
            Self::Marquee {
                band,
                origin,
                current,
                ..
            } if origin == current => {
                let g = Geometry::of(a, project, view, band);
                EnvelopeRelease::Locate(g.sample_for(f64::from(origin.0), false))
            }
            _ => EnvelopeRelease::Nothing,
        }
    }
}

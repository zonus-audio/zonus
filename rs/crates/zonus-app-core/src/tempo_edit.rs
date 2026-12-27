//! Editing the tempo lane (the C++ `TempoLane`'s mouse): the point lane's vocabulary
//! (`point_lane`) over the tempo map -- ⇧ adds a point holding the tempo already in force there or
//! removes one (never the start anchor), a press on a point drags it with its selection (⌘ toggles
//! it), a press elsewhere draws a rubber band, and a click there locates. A drag is drawn live and
//! committed as one undo step. A point's beat is stored without the grid's offset, so every x goes
//! through `grid_beat_for_point_beat` and back.
//!
//! Its right-click menu is `timeline_menus`. Not yet: the point editor, keys.

use zonus_model::project::Project;
use zonus_model::timeline::TempoPoint;

use crate::arrangement::Arrangement;
use crate::arrangement_lanes::{MAX_BPM, MIN_BPM, y_for_bpm};
use crate::point_lane::{self as pl, Action, ClickMods};
use crate::typed_number::round_to_int;
use crate::view_state::ViewState;

/// How close a click must be to catch a point.
const HIT_RADIUS: f64 = 7.0;

#[derive(Clone, Debug, PartialEq)]
pub enum TempoGesture {
    Drag {
        indices: Vec<i32>,
        orig: Vec<TempoPoint>,
        anchor: usize,
        beat_delta: f64,
        bpm_delta: f64,
        moved: bool,
    },
    Marquee {
        origin: (i32, i32),
        current: (i32, i32),
        base: Vec<i32>,
        add: bool,
        /// A plain press on a point's BPM label: a click there types its tempo.
        label: Option<usize>,
    },
}

/// What a release did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TempoRelease {
    Edited,
    /// A click on empty space: the app locates the playhead there, in samples.
    Locate(i64),
    /// A click on point `index`'s BPM: the app opens its field there.
    EditBpm(usize),
    Nothing,
}

/// The tempo at y in a lane `height` tall (`bpmForY`).
pub fn bpm_for_y(y: i32, height: f32) -> f64 {
    let t = 1.0 - f64::from(y) / f64::from((height - 1.0).max(1.0));
    (MIN_BPM + t * (MAX_BPM - MIN_BPM)).clamp(MIN_BPM, MAX_BPM)
}

impl Arrangement {
    /// Strip x of a point's beat (`xForBeat`), where the lane draws it.
    fn tempo_x(&self, project: &Project, view: &ViewState, beat: f64) -> f64 {
        let map = project.tempo_map();
        f64::from(round_to_int(
            map.grid_beat_for_point_beat(beat) * view.pixels_per_beat(),
        )) - self.scroll_x
    }

    /// The point beat at strip x, on the grid as the view snaps unless `free` (`snappedBeatAt`).
    fn tempo_beat_at(&self, project: &Project, view: &ViewState, x: f32, free: bool) -> f64 {
        let map = project.tempo_map();
        let ppb = view.pixels_per_beat().max(1.0e-9);
        let grid = (f64::from(x) + self.scroll_x) / ppb;
        if view.is_snap_enabled() == free {
            return map.point_beat_for_grid_beat(grid);
        }
        let snapped = view
            .meter_map()
            .nearest_grid_beat_step(grid, view.snap_step_at(grid));
        map.point_beat_for_grid_beat(snapped)
    }

    /// The tempo point within 7 px of strip (x, y) in a lane `height` tall (`pointIndexAt`).
    pub fn tempo_point_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        height: f32,
    ) -> Option<usize> {
        project.tempo_map().points().iter().position(|p| {
            let (px, py) = (
                self.tempo_x(project, view, p.beat),
                y_for_bpm(p.bpm, height),
            );
            (px - f64::from(x)).hypot(f64::from(py) - f64::from(y)) <= HIT_RADIUS
        })
    }

    /// Where point `index`'s BPM label is in a lane `height` tall (`bpmLabelArea`): x, y, w, h.
    pub fn tempo_label_rect(
        &self,
        project: &Project,
        view: &ViewState,
        index: usize,
        height: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        self.tempo_scene(project, view, height)
            .dots
            .iter()
            .find(|d| d.index == index)
            .map(|d| (d.label_at.0, d.label_at.1, 36.0, 12.0))
    }

    /// The point whose BPM label is under strip (x, y) (`bpmLabelAt`).
    pub fn tempo_label_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        height: f32,
    ) -> Option<usize> {
        self.tempo_scene(project, view, height)
            .dots
            .iter()
            .find_map(|d| {
                let (lx, ly) = d.label_at;
                (x >= lx && x < lx + 36.0 && y >= ly && y < ly + 12.0).then_some(d.index)
            })
    }

    /// The tempo map's points as a drag under way has them; None when none is.
    pub(crate) fn tempo_preview(&self, project: &Project) -> Option<Vec<TempoPoint>> {
        let Some(TempoGesture::Drag {
            indices,
            orig,
            beat_delta,
            bpm_delta,
            moved: true,
            ..
        }) = self.tempo_gesture.as_ref()
        else {
            return None;
        };
        let mut pts = project.tempo_map().points().to_vec();
        for (k, &i) in indices.iter().enumerate() {
            if let (Some(p), Some(o)) = (
                usize::try_from(i).ok().and_then(|i| pts.get_mut(i)),
                orig.get(k),
            ) {
                // The start anchor keeps its beat; nothing goes before it.
                if i > 0 {
                    p.beat = (o.beat + beat_delta).max(0.0);
                }
                p.bpm = (o.bpm + bpm_delta).clamp(MIN_BPM, MAX_BPM);
            }
        }
        Some(pts)
    }
}

impl Arrangement {
    /// A double click at strip (x, y) of a lane `height` tall (C++ `TempoLane::mouseDoubleClick`):
    /// on empty lane a point holding the tempo already there -- a ramp, or with ⌥ a jump (⌘ frees
    /// the snap); ⌥ on a point flips it between ramp and jump. True when it edited.
    pub fn tempo_double_click(
        &self,
        project: &mut Project,
        view: &ViewState,
        x: f32,
        y: f32,
        height: f32,
        mods: ClickMods,
    ) -> bool {
        match self.tempo_point_at(project, view, x, y, height) {
            None => {
                let beat = self.tempo_beat_at(project, view, x, mods.free_place);
                let bpm = project.tempo_at_point_beat(beat);
                project.add_tempo_point(beat, bpm, !mods.toggle_shape);
                true
            }
            Some(i) if mods.toggle_shape => {
                let ramp = project.tempo_map().points().get(i).is_some_and(|p| p.ramp);
                project.set_tempo_point_ramp(i as i32, !ramp);
                true
            }
            Some(_) => false,
        }
    }
}

impl TempoGesture {
    /// A press at strip (x, y) of a lane `height` tall. A ⇧ click edits at once (true).
    pub fn press(
        a: &Arrangement,
        project: &mut Project,
        view: &mut ViewState,
        x: f32,
        y: f32,
        height: f32,
        mods: ClickMods,
    ) -> (Option<Self>, bool) {
        let hit = a.tempo_point_at(project, view, x, y, height);
        let selected = hit.is_some_and(|i| view.is_tempo_point_selected(i as i32));
        let what = pl::classify_click(
            hit,
            mods,
            view.selected_tempo_points().len(),
            selected,
            true,
        );
        match what.action {
            Action::AddPoint => {
                // The tempo already in force there: placing a point does not bend the curve.
                let beat = a.tempo_beat_at(project, view, x, mods.free_place);
                let bpm = project.tempo_at_point_beat(beat);
                project.add_tempo_point(beat, bpm, false);
                (None, true)
            }
            Action::RemovePoint => {
                project.remove_tempo_point(hit.map_or(-1, |i| i as i32));
                view.select_tempo_points(Vec::new());
                (None, true)
            }
            Action::Marquee => {
                let label = (!mods.select_toggle && !mods.toggle_shape)
                    .then(|| a.tempo_label_at(project, view, x, y, height))
                    .flatten();
                let base = view.selected_tempo_points().to_vec();
                if !what.marquee_adds {
                    view.select_tempo_points(Vec::new());
                }
                let at = (x.floor() as i32, y.floor() as i32);
                (
                    Some(Self::Marquee {
                        origin: at,
                        current: at,
                        base,
                        add: what.marquee_adds,
                        label,
                    }),
                    false,
                )
            }
            Action::Drag => {
                let i = hit.unwrap_or(0);
                if what.toggle_selection {
                    view.toggle_tempo_point_selection(i as i32);
                } else if what.replace_selection {
                    view.select_tempo_point(i as i32);
                }
                let sel: Vec<usize> = view
                    .selected_tempo_points()
                    .iter()
                    .map(|i| *i as usize)
                    .collect();
                let pts = project.tempo_map().points().to_vec();
                let indices: Vec<i32> = pl::drag_set(Some(i), &sel)
                    .into_iter()
                    .filter(|&k| k < pts.len())
                    .map(|k| k as i32)
                    .collect();
                let orig = indices.iter().map(|&k| pts[k as usize]).collect();
                let anchor = indices.iter().position(|&k| k as usize == i).unwrap_or(0);
                (
                    Some(Self::Drag {
                        indices,
                        orig,
                        anchor,
                        beat_delta: 0.0,
                        bpm_delta: 0.0,
                        moved: false,
                    }),
                    false,
                )
            }
            _ => (None, false),
        }
    }

    /// The pointer at strip (x, y); `free` is ⌘.
    #[allow(clippy::too_many_arguments)]
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &mut ViewState,
        x: f32,
        y: f32,
        height: f32,
        free: bool,
    ) {
        match self {
            Self::Drag {
                orig,
                anchor,
                beat_delta,
                bpm_delta,
                moved,
                ..
            } => {
                let Some(o) = orig.get(*anchor) else { return };
                *moved = true;
                *beat_delta = a.tempo_beat_at(project, view, x, free) - o.beat;
                *bpm_delta = bpm_for_y(y.floor() as i32, height) - o.bpm;
            }
            Self::Marquee {
                origin,
                current,
                base,
                add,
                ..
            } => {
                *current = (x.floor() as i32, y.floor() as i32);
                let positions: Vec<pl::Pt> = project
                    .tempo_map()
                    .points()
                    .iter()
                    .map(|p| pl::Pt {
                        x: a.tempo_x(project, view, p.beat).round() as i32,
                        y: round_to_int(f64::from(y_for_bpm(p.bpm, height))),
                    })
                    .collect();
                let o = pl::Pt {
                    x: origin.0,
                    y: origin.1,
                };
                let c = pl::Pt {
                    x: current.0,
                    y: current.1,
                };
                let base: Vec<usize> = base.iter().map(|i| *i as usize).collect();
                let sel = pl::marquee_selection(&base, &pl::enclosed_by(o, c, &positions), *add);
                view.select_tempo_points(sel.iter().map(|i| *i as i32).collect());
            }
        }
    }

    /// The release: the drag as one undo step, or a click's locate. `free` is ⌘.
    pub fn release(
        self,
        a: &Arrangement,
        project: &mut Project,
        view: &ViewState,
        free: bool,
    ) -> TempoRelease {
        match self {
            Self::Drag {
                indices,
                beat_delta,
                bpm_delta,
                moved: true,
                ..
            } => {
                project.move_tempo_points(&indices, beat_delta, bpm_delta);
                TempoRelease::Edited
            }
            Self::Marquee {
                origin,
                current,
                label: Some(i),
                ..
            } if origin == current => TempoRelease::EditBpm(i),
            Self::Marquee {
                origin, current, ..
            } if origin == current => {
                // The grid only (C++ `timelineSampleForX`): no playhead, clip edge or marker.
                let snap = view.is_snap_enabled() != free;
                let x = f64::from(origin.0) + a.scroll_x;
                TempoRelease::Locate(a.grid_sample_at_x(project, view, x, snap))
            }
            _ => TempoRelease::Nothing,
        }
    }
}

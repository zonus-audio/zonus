//! Editing the marker lane (the C++ `MarkerLane`'s mouse): ⇧ adds a marker (named as the list
//! suggests) or removes the one under the pointer; a region's edge resizes it with the other edge
//! pinned; a flag or a region's body moves the selection (⌘ toggles a marker in it); a drag over
//! empty space draws a new region, and a click there locates. Each one undo step, drawn live.
//!
//! A flag's painted name is part of its target (the lane measures the text and says which name a
//! press is on), and a second plain click on the name of THE selected marker names it on the
//! release (`ClickToEdit.h`). Its right-click menus are `timeline_menus`.

use zonus_model::project::Project;
use zonus_model::timeline::Marker;

use crate::arrangement::Arrangement;
use crate::view_state::ViewState;

/// Pixels either side of a region's edge, and of a flag, that take it; a drag's threshold.
const EDGE: i32 = 4;
const FLAG: i32 = 6;
const DRAG_THRESHOLD: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerZone {
    LeftEdge,
    RightEdge,
    Flag,
    Body,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkerGesture {
    Resize {
        index: i32,
        /// The edge that stays.
        fixed: i64,
        start: i64,
        length: i64,
        moved: bool,
        origin_x: f64,
    },
    Move {
        indices: Vec<i32>,
        orig: Vec<i64>,
        anchor: usize,
        delta: i64,
        moved: bool,
        /// Where the press was, in content x, and how far right of the anchor marker: the drag
        /// keeps that grip, so a marker taken by its name does not jump to the pointer.
        origin_x: f64,
        grip: f64,
        /// A plain press on the name of the marker that alone was selected: a release that did
        /// not move names it.
        rename: bool,
    },
    /// From empty space: a click, or a new region.
    Create {
        anchor: i64,
        start: i64,
        length: i64,
        moved: bool,
        origin_x: f64,
    },
}

/// What a release did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerRelease {
    Edited,
    Locate(i64),
    Nothing,
    /// A second plain click on the selected marker's name: the app opens its field.
    Rename(i32),
}

impl Arrangement {
    /// Strip x of a sample, rounded on the content as the lane draws it.
    fn marker_x(&self, project: &Project, view: &ViewState, s: i64) -> f64 {
        f64::from(self.x_of_sample(project, view, s)) - self.scroll_x
    }

    /// The marker under a press: `marker_at`, where a point marker's painted name (`on_name`, the
    /// marker whose text the press is on, as the lane measured it) is its flag too, before the
    /// regions' bodies (`markerAt`'s pass 1b: the name was otherwise no target at all, and left
    /// nothing to click to name a selected marker).
    pub fn marker_hit(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        on_name: Option<i32>,
    ) -> Option<(i32, MarkerZone)> {
        let hit = self.marker_at(project, view, x);
        if matches!(
            hit,
            Some((
                _,
                MarkerZone::LeftEdge | MarkerZone::RightEdge | MarkerZone::Flag
            ))
        ) {
            return hit;
        }
        let markers = project.markers();
        let flag = on_name.filter(|&i| {
            usize::try_from(i)
                .ok()
                .and_then(|i| markers.markers().get(i))
                .is_some_and(|m| m.length == 0)
        });
        flag.map(|i| (i, MarkerZone::Flag)).or(hit)
    }

    /// The marker under strip x, and which part (`markerAt`): edges and flags first, then bodies.
    pub fn marker_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
    ) -> Option<(i32, MarkerZone)> {
        let ms = project.markers().markers().to_vec();
        let x = f64::from(x);
        let near = |at: f64, by: i32| (x - at).abs() <= f64::from(by);
        for (i, m) in ms.iter().enumerate() {
            let x0 = self.marker_x(project, view, m.start);
            if m.length > 0 {
                let x1 = self.marker_x(project, view, m.start + m.length);
                if near(x0, EDGE) {
                    return Some((i as i32, MarkerZone::LeftEdge));
                }
                if near(x1, EDGE) {
                    return Some((i as i32, MarkerZone::RightEdge));
                }
            } else if near(x0, FLAG) {
                return Some((i as i32, MarkerZone::Flag));
            }
        }
        ms.iter().enumerate().find_map(|(i, m)| {
            let (x0, x1) = (
                self.marker_x(project, view, m.start),
                self.marker_x(project, view, m.start + m.length),
            );
            (m.length > 0 && x > x0 && x < x1).then_some((i as i32, MarkerZone::Body))
        })
    }

    /// Where marker `index`'s name field goes in a lane `height` tall (`labelArea`): a region's
    /// along its body, a flag's to its right; at least 120 px wide to type in.
    pub fn marker_name_rect(
        &self,
        project: &Project,
        view: &ViewState,
        index: i32,
        height: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        let m = project
            .markers()
            .markers()
            .get(usize::try_from(index).ok()?)?
            .clone();
        let x0 = self.marker_x(project, view, m.start) as f32;
        let (x, w, h) = if m.length > 0 {
            let x1 = self.marker_x(project, view, m.start + m.length) as f32;
            (x0 + 5.0, (x1 - x0 - 8.0).max(0.0), height)
        } else {
            (
                x0 + 12.0,
                (self.width as f32 - x0 - 14.0).max(0.0),
                height.min(14.0),
            )
        };
        Some((x, 0.0, w.max(120.0), h))
    }

    /// The markers as a gesture under way has them; None when none is.
    pub(crate) fn marker_preview(&self, project: &Project) -> Option<Vec<Marker>> {
        let mut ms = project.markers().markers().to_vec();
        match self.marker_gesture.as_ref()? {
            MarkerGesture::Resize {
                index,
                start,
                length,
                moved: true,
                ..
            } => {
                let m = usize::try_from(*index).ok().and_then(|i| ms.get_mut(i))?;
                m.start = *start;
                m.length = *length;
            }
            MarkerGesture::Move {
                indices,
                orig,
                delta,
                moved: true,
                ..
            } => {
                for (k, &i) in indices.iter().enumerate() {
                    if let (Some(m), Some(o)) = (
                        usize::try_from(i).ok().and_then(|i| ms.get_mut(i)),
                        orig.get(k),
                    ) {
                        m.start = (o + delta).max(0);
                    }
                }
            }
            MarkerGesture::Create {
                start,
                length,
                moved: true,
                ..
            } if *length > 0 => ms.push(Marker {
                start: *start,
                length: *length,
                name: String::new(),
                colour: 0,
            }),
            _ => return None,
        }
        Some(ms)
    }
}

impl MarkerGesture {
    /// A press at strip x; `command` toggles (and frees the snap), `shift` is the add/remove tool,
    /// `on_name` the marker whose painted name the press is on, `plain` no modifier held. A ⇧
    /// press edits at once (true).
    #[allow(clippy::too_many_arguments)]
    pub fn press(
        a: &Arrangement,
        project: &mut Project,
        view: &mut ViewState,
        x: f32,
        command: bool,
        shift: bool,
        on_name: Option<i32>,
        plain: bool,
    ) -> (Option<Self>, bool) {
        let snap = view.is_snap_enabled() != command;
        let cx = f64::from(x) + a.scroll_x;
        let hit = a.marker_hit(project, view, x, on_name);
        if shift {
            match hit {
                Some((i, _)) => {
                    project.remove_marker(i);
                    view.select_markers(Vec::new());
                }
                None => {
                    let at = a.grid_sample_at_x(project, view, cx, snap);
                    let name = project.markers().suggest_name();
                    let i = project.add_marker(at, &name, 0, 0);
                    view.select_marker(i);
                }
            }
            return (None, true);
        }
        let ms = project.markers().markers().to_vec();
        match hit {
            Some((i, zone @ (MarkerZone::LeftEdge | MarkerZone::RightEdge))) => {
                let m = &ms[i as usize];
                let fixed = if zone == MarkerZone::LeftEdge {
                    m.start + m.length
                } else {
                    m.start
                };
                if !view.is_marker_selected(i) {
                    view.select_marker(i);
                }
                (
                    Some(Self::Resize {
                        index: i,
                        fixed,
                        start: m.start,
                        length: m.length,
                        moved: false,
                        origin_x: cx,
                    }),
                    false,
                )
            }
            Some((i, _)) => {
                // Asked before this press selects anything.
                let rename = plain && on_name == Some(i) && view.selected_markers() == [i];
                if command {
                    view.toggle_marker_selection(i);
                } else if !view.is_marker_selected(i) {
                    view.select_marker(i);
                }
                let sel = view.selected_markers().to_vec();
                let indices = if sel.len() > 1 && sel.contains(&i) {
                    sel.into_iter()
                        .filter(|&k| (k as usize) < ms.len())
                        .collect()
                } else {
                    vec![i]
                };
                let orig = indices.iter().map(|&k| ms[k as usize].start).collect();
                let anchor = indices.iter().position(|&k| k == i).unwrap_or(0);
                let grip = cx - (a.marker_x(project, view, ms[i as usize].start) + a.scroll_x);
                (
                    Some(Self::Move {
                        indices,
                        orig,
                        anchor,
                        delta: 0,
                        moved: false,
                        origin_x: cx,
                        grip,
                        rename,
                    }),
                    false,
                )
            }
            None => {
                view.select_markers(Vec::new());
                let anchor = a.grid_sample_at_x(project, view, cx, snap);
                (
                    Some(Self::Create {
                        anchor,
                        start: anchor,
                        length: 0,
                        moved: false,
                        origin_x: cx,
                    }),
                    false,
                )
            }
        }
    }

    /// The pointer at strip x; `command` frees the snap.
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        command: bool,
    ) {
        let snap = view.is_snap_enabled() != command;
        let cx = f64::from(x) + a.scroll_x;
        let cur = a.grid_sample_at_x(project, view, cx, snap);
        match self {
            Self::Resize {
                fixed,
                start,
                length,
                moved,
                origin_x,
                ..
            }
            | Self::Create {
                anchor: fixed,
                start,
                length,
                moved,
                origin_x,
            } => {
                if !*moved && (cx - *origin_x).abs() < DRAG_THRESHOLD {
                    return;
                }
                *moved = true;
                *start = (*fixed).min(cur);
                *length = (*fixed).max(cur) - *start;
            }
            Self::Move {
                orig,
                anchor,
                delta,
                moved,
                origin_x,
                grip,
                ..
            } => {
                let Some(o) = orig.get(*anchor) else { return };
                if !*moved && (cx - *origin_x).abs() < DRAG_THRESHOLD {
                    return;
                }
                *moved = true;
                *delta = a.grid_sample_at_x(project, view, cx - *grip, snap) - o;
            }
        }
    }

    /// The release: one undo step, or a click's locate. `command` frees the snap.
    pub fn release(
        self,
        a: &Arrangement,
        project: &mut Project,
        view: &mut ViewState,
        command: bool,
    ) -> MarkerRelease {
        match self {
            Self::Resize {
                index,
                start,
                length,
                moved: true,
                ..
            } => {
                project.set_marker_region(index, start, length);
                MarkerRelease::Edited
            }
            Self::Move {
                indices,
                delta,
                moved: true,
                ..
            } if delta != 0 => {
                project.move_markers(&indices, delta);
                MarkerRelease::Edited
            }
            Self::Create {
                start,
                length,
                moved: true,
                ..
            } if length > 0 => {
                let name = project.markers().suggest_name();
                let i = project.add_marker(start, &name, 0, length);
                view.select_marker(i);
                MarkerRelease::Edited
            }
            Self::Create {
                origin_x,
                moved: false,
                ..
            } => {
                let snap = view.is_snap_enabled() != command;
                MarkerRelease::Locate(a.grid_sample_at_x(project, view, origin_x, snap))
            }
            Self::Move {
                indices,
                anchor,
                rename: true,
                ..
            } => indices
                .get(anchor)
                .map_or(MarkerRelease::Nothing, |&i| MarkerRelease::Rename(i)),
            _ => MarkerRelease::Nothing,
        }
    }
}

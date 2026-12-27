//! The rubber band over empty lanes (C++ `ArrangementView`'s marquee and
//! `updateMarqueeSelection`): a drag selects every clip, comp result and MIDI clip the box touches,
//! added to the selection it began with when ⌘ or ⇧ was held; a press that never drags is a click,
//! which lets the selection go and locates the playhead.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::arrangement::{Arrangement, ClipKind};
use crate::clip_hit::spans;
use crate::view_state::ViewState;

/// Pixels the pointer must move before a press draws a box.
const DRAG_THRESHOLD: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Marquee {
    /// The press in viewport pixels, for detecting movement independently of scrolling.
    pointer_origin: (f32, f32),
    /// Its corners in content pixels.
    origin: (f64, f64),
    current: (f64, f64),
    add: bool,
    base_clips: Vec<Uuid>,
    base_comps: Vec<Uuid>,
    pub moved: bool,
}

/// Whether two rectangles (x, y, w, h) share any area.
fn intersects(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.2 > 0
        && a.3 > 0
        && b.2 > 0
        && b.3 > 0
        && a.0 + a.2 > b.0
        && a.1 + a.3 > b.1
        && a.0 < b.0 + b.2
        && a.1 < b.1 + b.3
}

impl Marquee {
    /// A press on an empty lane at viewport (x, y): the lane's track is selected now; the rest waits
    /// for the drag or the release.
    pub fn press(
        a: &Arrangement,
        project: &Project,
        view: &mut ViewState,
        x: f32,
        y: f32,
        add: bool,
    ) -> Self {
        if let Some(lane) = a.lane_at(y) {
            view.select_track(project.tracks().get(lane.index).copied());
        }
        let at = (f64::from(x) + a.scroll_x, f64::from(y) + a.scroll_y);
        Self {
            pointer_origin: (x, y),
            origin: at,
            current: at,
            add,
            base_clips: view.selected_clips().to_vec(),
            base_comps: view.selected_comps().to_vec(),
            moved: false,
        }
    }

    /// The box in content pixels, normalised.
    fn content_rect(&self) -> (i32, i32, i32, i32) {
        let (x0, x1) = (
            self.origin.0.min(self.current.0),
            self.origin.0.max(self.current.0),
        );
        let (y0, y1) = (
            self.origin.1.min(self.current.1),
            self.origin.1.max(self.current.1),
        );
        let (x0, y0) = (x0.floor() as i32, y0.floor() as i32);
        (x0, y0, x1.floor() as i32 - x0, y1.floor() as i32 - y0)
    }

    /// The box as the lanes draw it, once it is one.
    pub fn rect(&self, a: &Arrangement) -> Option<(f32, f32, f32, f32)> {
        self.moved.then(|| {
            let (x, y, w, h) = self.content_rect();
            (
                (f64::from(x) - a.scroll_x) as f32,
                (f64::from(y) - a.scroll_y) as f32,
                w as f32,
                h as f32,
            )
        })
    }

    /// The pointer at viewport (x, y): the selection is what the box touches. False until it moved.
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &mut ViewState,
        x: f32,
        y: f32,
    ) -> bool {
        let dx = f64::from(x) - f64::from(self.pointer_origin.0);
        let dy = f64::from(y) - f64::from(self.pointer_origin.1);
        if !self.moved && dx.hypot(dy) <= DRAG_THRESHOLD {
            // Until it becomes a drag, locate against the timeline visible at the press.
            self.current = (self.origin.0 + dx, self.origin.1 + dy);
            return false;
        }
        self.moved = true;
        self.current = (f64::from(x) + a.scroll_x, f64::from(y) + a.scroll_y);
        let rect = self.content_rect();
        let (mut clips, mut comps) = (Vec::new(), Vec::new());
        for lane in a.lanes() {
            // Clips sit in a track's own lane, not in its envelope bands.
            if !intersects(rect, (rect.0, lane.top, rect.2.max(1), lane.base)) {
                continue;
            }
            let Some(track) = project.tracks().get(lane.index).copied() else {
                continue;
            };
            for s in spans(project, track) {
                let (x0, x1) = (
                    a.x_of_sample(project, view, s.start),
                    a.x_of_sample(project, view, s.end),
                );
                if x1 > x0 && intersects(rect, (x0, lane.top, x1 - x0, lane.base)) {
                    if s.kind == ClipKind::Comp {
                        comps.push(s.id);
                    } else {
                        clips.push(s.id);
                    }
                }
            }
        }
        if self.add {
            for id in &self.base_clips {
                if !clips.contains(id) {
                    clips.push(*id);
                }
            }
            for id in &self.base_comps {
                if !comps.contains(id) {
                    comps.push(*id);
                }
            }
        }
        view.set_selection(clips, comps);
        true
    }

    /// Esc during the drag: the selection is put back as it was when the box began.
    pub fn cancel(self, view: &mut ViewState) {
        if self.moved {
            view.set_selection(self.base_clips, self.base_comps);
        }
    }

    /// The release: a press that never drew a box is a click -- the selection goes (unless ⌘ or ⇧)
    /// and the playhead goes to the click, snapped unless `free`.
    pub fn release(
        self,
        a: &Arrangement,
        project: &Project,
        view: &mut ViewState,
        free: bool,
    ) -> Option<i64> {
        if self.moved {
            return None;
        }
        if !self.add {
            view.clear_clip_selection();
            view.clear_comp_selection();
        }
        let at = a.sample_at_x(project, view, self.current.0);
        let snap = view.is_snap_enabled() != free;
        Some(a.snap_sample(project, view, at, snap, None, Uuid::nil()))
    }
}

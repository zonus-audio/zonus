//! Resizing an open take folder by its bottom edge (the C++ `ArrangementView`'s
//! `overTakeFolderBottom` and the `takeRowResize` drag): the bottom 6 px of a fold's band, inside
//! its comp's region, drag its row height (36..160); with ⌘ every fold's, and the app-wide height
//! new comps get. The drag shows live on the arrangement's rows and is kept on the release, one
//! undo step.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::track_layout::{TAKE_ROW_HEIGHT_MAX, TAKE_ROW_HEIGHT_MIN, fold_height_px};
use crate::view_state::ViewState;

/// The resize band at a fold's bottom.
const GRIP: i32 = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoldResize {
    pub comp: Uuid,
    /// ⌘: every fold, and the default.
    pub all: bool,
    start_y: f64,
    start_h: i32,
    pub now: i32,
}

impl Arrangement {
    /// The fold whose bottom edge is under viewport (x, y).
    pub fn fold_bottom_at(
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
        let cy = (f64::from(y) + self.scroll_y).floor() as i32;
        let cx = (f64::from(x) + self.scroll_x).floor() as i32;
        let band_top = lane.top + lane.base;
        let tc = project.time_conv();
        self.rows.tracks[lane.index].folds.iter().find_map(|f| {
            let bottom = band_top + fold_height_px(f, self.rows.take_row_base, view.zoom_y());
            let b = project.graph().get_box(f.comp)?;
            let (rs, rl) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
            let (x0, x1) = (
                self.x_of_sample(project, view, rs).max(0),
                self.x_of_sample(project, view, rs + rl),
            );
            (cx >= x0 && cx < x1 && cy >= bottom - GRIP && cy < bottom).then_some(f.comp)
        })
    }

    /// A fold's stored row height, or the default it takes.
    fn fold_row_height(&self, comp: Uuid) -> i32 {
        self.rows
            .tracks
            .iter()
            .flat_map(|t| t.folds.iter())
            .find(|f| f.comp == comp)
            .map_or(self.rows.take_row_base, |f| {
                if f.row_height > 0 {
                    f.row_height
                } else {
                    self.rows.take_row_base
                }
            })
    }

    /// `h` shown on the rows: one fold's, or every fold's and the default.
    fn show_fold_height(&mut self, view: &ViewState, comp: Uuid, all: bool, h: i32) {
        for t in &mut self.rows.tracks {
            for f in &mut t.folds {
                if all || f.comp == comp {
                    f.row_height = h;
                }
            }
        }
        if all {
            self.rows.take_row_base = h;
        }
        self.relayout(view);
    }
}

impl FoldResize {
    pub fn press(a: &Arrangement, comp: Uuid, all: bool, y: f32) -> Self {
        let start_h = a.fold_row_height(comp);
        Self {
            comp,
            all,
            start_y: f64::from(y),
            start_h,
            now: start_h,
        }
    }

    /// The pointer at viewport y: the height, shown at once.
    pub fn drag_to(&mut self, a: &mut Arrangement, view: &ViewState, y: f32) {
        let dy = (f64::from(y) - self.start_y).round() as i32;
        self.now = (self.start_h + dy).clamp(TAKE_ROW_HEIGHT_MIN, TAKE_ROW_HEIGHT_MAX);
        a.show_fold_height(view, self.comp, self.all, self.now);
    }

    /// The release: the height kept -- this fold's, or every fold's -- one undo step. Returns the
    /// new app-wide default when ⌘ set one; None for one fold or no change.
    pub fn release(self, project: &mut Project) -> Option<i32> {
        if self.now == self.start_h {
            return None;
        }
        if self.all {
            project.set_all_comp_take_row_heights(self.now);
            Some(self.now)
        } else {
            project.set_comp_take_row_height(self.comp, self.now);
            None
        }
    }
}

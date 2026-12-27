//! Editing a comp's splices and parts without swiping (the C++ `ArrangementView`'s splice grab,
//! `nudgeSpliceUnderPlayhead`, `assignTakeUnderPlayhead`, and the phantom splice's double click):
//! a splice -- the boundary between two parts -- is grabbed within 4 px in the comp's result block
//! or its open folder and dragged (kept strictly inside its two parts: merging is not a drag); a
//! double click removes one only when the same take plays on both sides; `[` and `]` move the
//! splice nearest the playhead 10 ms; 1..9 give the part under the playhead to that take. The
//! keys act on the one selected comp, while the playhead is inside it. Each one undo step.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::comp_map::{move_splice, overlay_segment, segment_range_at};
use zonus_model::project::Project;
use zonus_model::timeline::CompSegment;

use crate::arrangement::{Arrangement, ClipKind};
use crate::clip_hit::PlayheadSnap;
use crate::track_layout::take_lane_count;
use crate::view_state::ViewState;

/// How near a splice a press takes it.
const GRAB: i32 = 4;

/// A splice: the boundary after part `left` of comp group `comp`'s map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpliceHit {
    pub comp: Uuid,
    pub left: usize,
}

/// A splice being dragged: the map when it was grabbed, and the map now.
#[derive(Clone, Debug, PartialEq)]
pub struct SpliceDrag {
    pub hit: SpliceHit,
    orig: Vec<CompSegment>,
    pub now: Vec<CompSegment>,
}

/// The comp's region: its start and length in samples.
fn region(project: &Project, cg: Uuid) -> Option<(i64, i64)> {
    let b = project.graph().get_box(cg)?;
    let tc = project.time_conv();
    Some((boxtime::start(b, &tc), boxtime::loop_length(b, &tc)))
}

impl Arrangement {
    /// The splice under viewport (x, y): in a comp result's block, or in its open folder's rows.
    pub fn splice_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<SpliceHit> {
        let cg = self
            .clip_at(project, view, x, y)
            .filter(|h| h.kind == ClipKind::Comp)
            .map(|h| h.id)
            .or_else(|| self.take_lane_at(project, view, x, y).map(|(cg, _)| cg))?;
        let segs = project.comp_segments(cg);
        let cx = (f64::from(x) + self.scroll_x).floor() as i32;
        segs.windows(2)
            .position(|w| (self.x_of_sample(project, view, w[0].to) - cx).abs() <= GRAB)
            .map(|left| SpliceHit { comp: cg, left })
    }

    /// The comp map a drawing shows for `cg`: a splice drag's while one is under way.
    pub(crate) fn live_segments(&self, project: &Project, cg: Uuid) -> Vec<CompSegment> {
        match &self.splice_drag {
            Some(d) if d.hit.comp == cg => d.now.clone(),
            _ => project.comp_segments(cg),
        }
    }
}

impl SpliceDrag {
    pub fn press(project: &Project, hit: SpliceHit) -> Self {
        let orig = project.comp_segments(hit.comp);
        Self {
            hit,
            now: orig.clone(),
            orig,
        }
    }

    /// The pointer at viewport x: the splice there, snapped as a clip's edge is (⌘ frees it), kept
    /// strictly inside its two parts.
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        command: bool,
        playhead: Option<PlayheadSnap>,
    ) {
        let l = self.hit.left;
        let Some((lo, hi)) = self
            .orig
            .get(l)
            .zip(self.orig.get(l + 1))
            .map(|(a, b)| (a.from, b.to))
        else {
            return;
        };
        let snap = view.is_snap_enabled() != command;
        let at = a.sample_at_x(project, view, f64::from(x) + a.scroll_x);
        let target = a.snap_sample(project, view, at, snap, playhead, self.hit.comp);
        let target = if hi - lo >= 2 {
            target.clamp(lo + 1, hi - 1)
        } else {
            lo
        };
        self.now = move_splice(&self.orig, l as i32, target);
    }

    /// The release: the moved map as one undo step. False when it did not move.
    pub fn release(self, project: &mut Project) -> bool {
        if self.now == self.orig {
            return false;
        }
        project.set_comp_segments(self.hit.comp, &self.now);
        true
    }
}

/// A double click on a splice: removed when the same take plays either side of it (a phantom), and
/// left alone otherwise -- merging two takes' parts would silently drop one. True when removed.
pub fn remove_phantom_splice(project: &mut Project, hit: SpliceHit) -> bool {
    let segs = project.comp_segments(hit.comp);
    let l = hit.left;
    match (segs.get(l), segs.get(l + 1)) {
        (Some(a), Some(b)) if a.lane == b.lane => {
            project.set_comp_segments(hit.comp, &move_splice(&segs, l as i32, b.to));
            true
        }
        _ => false,
    }
}

/// The one selected comp, while `playhead` is inside its region (`selectedCompAtPlayhead`).
pub fn selected_comp_at(project: &Project, view: &ViewState, playhead: i64) -> Option<Uuid> {
    let [cg] = view.selected_comps() else {
        return None;
    };
    let (rs, rl) = region(project, *cg)?;
    (playhead >= rs && playhead < rs + rl).then_some(*cg)
}

/// `[` / `]`: the splice nearest the playhead 10 ms earlier (`dir` < 0) or later. True when moved.
pub fn nudge_splice(project: &mut Project, view: &ViewState, playhead: i64, dir: i32) -> bool {
    let Some(cg) = selected_comp_at(project, view, playhead) else {
        return false;
    };
    let segs = project.comp_segments(cg);
    let Some(nearest) =
        (0..segs.len().saturating_sub(1)).min_by_key(|&i| (segs[i].to - playhead).abs())
    else {
        return false;
    };
    let step = (0.01 * project.time_conv().rate()) as i64;
    let cur = segs[nearest].to;
    let next = move_splice(
        &segs,
        nearest as i32,
        if dir < 0 { cur - step } else { cur + step },
    );
    if next == segs {
        return false;
    }
    project.set_comp_segments(cg, &next);
    true
}

/// 1..9: the part under the playhead given to take `take` (0-based). True when it changed.
pub fn assign_take(project: &mut Project, view: &ViewState, playhead: i64, take: i32) -> bool {
    let Some(cg) = selected_comp_at(project, view, playhead) else {
        return false;
    };
    if take < 0 || take >= take_lane_count(project, cg) {
        return false;
    }
    let Some((rs, rl)) = region(project, cg) else {
        return false;
    };
    let segs = project.comp_segments(cg);
    let (from, to) = segment_range_at(&segs, rs, rl, playhead.clamp(rs, rs + rl - 1));
    let active = project.active_take(cg);
    let next = overlay_segment(&segs, rs, rs + rl, active, from, to, take);
    if next == segs {
        return false;
    }
    project.set_comp_segments(cg, &next);
    true
}

//! Warp markers edited in a clip's band (C++ `ArrangementViewMouse`'s warp tool and
//! `ArrangementViewDrag`'s warp drag, W-2): ⇧ in the band removes the marker under the pointer or
//! adds one there, taken before anything selects; a press on a hand-placed marker drags it, the
//! band showing the previewed set and its rates as it moves, and the model is touched once, on the
//! release (a warp costs a re-render: one per drag, not one per pixel). A double click on a marker
//! removes it, as the add verbs have their pair.
//!
//! What is under the pointer is asked of the bands the lanes last drew (`Arrangement::warp_bands`),
//! so the band hit and the band seen cannot disagree.

use zonus_box::Uuid;
use zonus_model::project::{Project, WarpMarker};

use crate::arrangement::Arrangement;
use crate::clip_hit::PlayheadSnap;
use crate::time_pitch::in_clip;
use crate::view_state::ViewState;
use crate::warp_band;

/// A clip's band under the pointer, and the hand-placed marker there if there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarpTarget {
    pub clip: Uuid,
    pub marker: Option<usize>,
}

impl Arrangement {
    /// The band at viewport (x, y), as the lanes last drew it.
    pub fn warp_at(&self, x: f32, y: f32) -> Option<WarpTarget> {
        self.warp_bands.iter().find_map(|(clip, b)| {
            let inside = x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h;
            inside.then(|| WarpTarget {
                clip: *clip,
                marker: warp_band::marker_at(b, x),
            })
        })
    }

    /// A clip's or a take's band, drawn in `rect` over the part of it shown (`window`: its offset
    /// into the media and its length), and
    /// remembered for what a press hits -- the empty band's rectangle too when nothing is drawn, as
    /// C++ hits it, so ⇧ adds a first marker. While one of its markers is dragged, the previewed set, so
    /// the rates count with the mouse. `x_of` maps a position in the window to strip x.
    pub(crate) fn warp_band_of(
        &mut self,
        project: &Project,
        view: &ViewState,
        clip: Uuid,
        rect: (f32, f32, f32, f32),
        window: (i64, i64),
        x_of: &dyn Fn(i64) -> f32,
    ) -> Option<warp_band::WarpBand> {
        let dragged = self.warp_drag.filter(|d| d.clip == clip);
        let markers = match dragged {
            Some(d) => d.markers(project),
            None => project.warp_markers(clip),
        };
        let rate = |i: i32| project.warp_segment_rate(clip, &markers, i);
        let band = warp_band::band(&warp_band::BandInput {
            rect,
            offset: window.0,
            length: window.1,
            markers: &markers,
            rate: &rate,
            x_of,
            show_generated: view.show_generated_warp(),
            dragging: dragged.map(|d| d.index),
        });
        let hit = band.clone().unwrap_or_else(|| warp_band::frame(rect));
        self.warp_bands.push((clip, hit));
        band
    }

    /// The clip warp markers would go on at viewport (x, y) (C++ `warpableClipAt`): a take in an
    /// open folder first -- inside a fold the hit test reports the comp result, and a result is
    /// several takes spliced, no one piece of audio to pin -- else an audio clip.
    pub fn warpable_clip_at(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
    ) -> Option<Uuid> {
        if let Some(hit) = self.take_edit_at(project, view, x, y, false) {
            return Some(hit.take);
        }
        (self.clip_at(project, view, x, y))
            .filter(|h| h.kind == crate::arrangement::ClipKind::Audio)
            .map(|h| h.id)
    }

    /// Timeline position of viewport x, in the clip's own frame, unsnapped.
    fn in_clip_at(&self, project: &Project, view: &ViewState, clip: Uuid, x: f32) -> i64 {
        let at = self.sample_at_x(project, view, f64::from(x) + self.scroll_x);
        in_clip(project, clip, at)
    }
}

/// ⇧ in the band (C++ `handleWarpToolClick`): the marker under the pointer removed, else one added
/// at it. False when the clip cannot be stretched (nothing happens) or a marker is already there.
pub fn tool_click(
    arr: &Arrangement,
    project: &mut Project,
    view: &ViewState,
    target: WarpTarget,
    x: f32,
) -> bool {
    if project.can_warp_clip(target.clip).is_err() {
        return false;
    }
    match target.marker {
        Some(i) => {
            project.remove_warp_marker(target.clip, i as i32);
            true
        }
        None => {
            let at = arr.in_clip_at(project, view, target.clip, x);
            project.add_warp_marker_at_output(target.clip, at) >= 0
        }
    }
}

/// A hand-placed marker being dragged: where it was, and where it would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarpDrag {
    pub clip: Uuid,
    pub index: usize,
    pub orig: i64,
    pub preview: i64,
}

impl WarpDrag {
    /// A press on a marker; None off one, or on a clip whose markers cannot be edited (frozen).
    pub fn press(project: &Project, target: WarpTarget) -> Option<Self> {
        let index = target.marker?;
        project.can_warp_clip(target.clip).ok()?;
        let dst = project.warp_markers(target.clip).get(index)?.dst;
        Some(Self {
            clip: target.clip,
            index,
            orig: dst,
            preview: dst,
        })
    }

    /// The pointer at viewport x: snapped on the TIMELINE, where the grid is, then taken into the
    /// clip's frame -- snapping there would snap to a grid offset by wherever the clip starts.
    /// Sideways only.
    pub fn drag_to(
        &mut self,
        arr: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        snap: bool,
        playhead: Option<PlayheadSnap>,
    ) {
        let at = arr.sample_at_x(project, view, f64::from(x) + arr.scroll_x);
        let at = arr.snap_sample(project, view, at, snap, playhead, self.clip);
        self.preview = in_clip(project, self.clip, at).max(0);
    }

    /// The markers as they would stand: what the band draws while dragging.
    pub fn markers(&self, project: &Project) -> Vec<WarpMarker> {
        project.warp_markers_after_move(self.clip, self.index as i32, self.preview)
    }

    /// Let go: one undo step when it moved. True when the project changed.
    pub fn release(self, project: &mut Project) -> bool {
        if self.preview == self.orig {
            return false;
        }
        project.move_warp_marker(self.clip, self.index as i32, self.preview);
        true
    }
}

/// A double click on a hand-placed marker removes it. False off one.
pub fn double_click(project: &mut Project, target: WarpTarget) -> bool {
    match target.marker {
        Some(i) if project.can_warp_clip(target.clip).is_ok() => {
            project.remove_warp_marker(target.clip, i as i32);
            true
        }
        _ => false,
    }
}

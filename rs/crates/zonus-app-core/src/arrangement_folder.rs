//! A folder's lane summarising what is inside it (C++ `ArrangementView::paintFolderSummary`): a
//! translucent block over each stretch some descendant's audio clip occupies (butted or
//! overlapping clips fuse, real gaps stay empty) and their waveforms merged into one, fainter while
//! the folder is open and its children show below, full when it is collapsed and this is all there
//! is. Never hit: a click there is the folder's own lane.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::track_layout::LaneRow;
use crate::view_state::ViewState;
use crate::waveform::Window;

/// One folder lane's summary, in the strip's pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderSummary {
    /// The band it is drawn in: y and height.
    pub y: f32,
    pub h: f32,
    /// The folder's colour, packed ARGB.
    pub colour: u32,
    /// The occupied stretches: x and width.
    pub blocks: Vec<(f32, f32)>,
    /// The merged waveform from `wave_x`, a (min, max) pair per pixel column (-1..1).
    pub wave_x: f32,
    pub wave: Vec<(f32, f32)>,
    /// How strongly the blocks and the waveform are drawn.
    pub block_alpha: f32,
    pub wave_alpha: f32,
}

impl Arrangement {
    /// Whether track `id` sits somewhere inside folder `folder`.
    fn is_inside(&self, id: Uuid, folder: Uuid) -> bool {
        let mut at = id;
        for _ in 0..self.rows.tracks.len() {
            let Some(t) = self.rows.tracks.iter().find(|t| t.id == at) else {
                return false;
            };
            if t.parent == folder {
                return true;
            }
            if t.parent.is_nil() {
                return false;
            }
            at = t.parent;
        }
        false
    }

    /// The summary of the folder whose lane `lane` is; None for a lane that is no folder's, or a
    /// folder with no audio inside.
    pub(crate) fn folder_summary(
        &mut self,
        project: &Project,
        view: &ViewState,
        lane: &LaneRow,
    ) -> Option<FolderSummary> {
        let folder = &self.rows.tracks[lane.index];
        if !folder.folder || lane.small {
            return None;
        }
        let (folder_id, colour, collapse) = (folder.id, folder.colour, folder.collapse);
        let intensity = match collapse {
            c if c >= 2 => 1.0,
            1 => 0.55,
            _ => 0.18,
        };
        let tc = project.time_conv();
        let g = project.graph();
        let kids: Vec<(Uuid, Window, bool)> = self
            .rows
            .tracks
            .iter()
            .filter(|t| self.is_inside(t.id, folder_id))
            .flat_map(|t| project.clip_ids(t.id))
            .filter_map(|c| {
                let b = g.get_box(c)?;
                let w = Window::of(b, &tc);
                let muted = b.get(zonus_model::schema::key::MUTED).to_bool();
                (w.length > 0).then_some((c, w, muted))
            })
            .collect();
        if kids.is_empty() {
            return None;
        }
        let mut spans: Vec<(i64, i64)> = kids
            .iter()
            .map(|(_, w, _)| (w.start, w.start + w.length))
            .collect();
        spans.sort_unstable();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for (a, b) in spans {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        let left = self.scroll_x;
        let x_of = |s: i64| f64::from(self.x_of_sample(project, view, s)) - left;
        let blocks: Vec<(f32, f32)> = merged
            .iter()
            .map(|&(a, b)| (x_of(a).max(0.0), x_of(b)))
            .filter(|&(x0, x1)| x1 > x0 && x0 < self.width)
            .map(|(x0, x1)| (x0 as f32, (x1 - x0) as f32))
            .collect();
        if blocks.is_empty() {
            return None;
        }
        // The band: the lane less 4 px above and below, the waveform 2 px inside that.
        let band_y = (f64::from(lane.top) - self.scroll_y) as f32 + 4.0;
        let band_h = (lane.base - 8).max(0) as f32;
        let wave_h = band_h - 4.0;
        // Every audible descendant's columns over the visible stretch, merged.
        let from = left.max(0.0).floor() as i32;
        let to = (left + self.width).ceil() as i32;
        let mut wave = vec![(0.0f32, 0.0f32); (to - from).max(0) as usize];
        if wave_h >= 2.0 {
            let ppb = view.pixels_per_beat();
            let tempo = self.tempo.clone();
            let sample_at =
                |x: f64| tc.to_samples(tempo.beat_to_time(if ppb > 0.0 { x / ppb } else { 0.0 }));
            for (c, w, muted) in &kids {
                if *muted {
                    continue;
                }
                let Some(b) = g.get_box(*c) else { continue };
                let (c0, c1) = (
                    (f64::from(self.x_of_sample(project, view, w.start))).max(f64::from(from)),
                    f64::from(self.x_of_sample(project, view, w.start + w.length))
                        .min(f64::from(to)),
                );
                let (c0, c1) = (c0.floor() as i32, c1.ceil() as i32);
                if c1 <= c0 {
                    continue;
                }
                // Through the clip's committed map, as the clip's own picture, so a folder and the
                // clips inside it cannot disagree (C++ `paintFolderSummary`).
                let markers = self.map_markers(project, *c, false);
                let source_at = |o: i64| {
                    project.warp_output_to_source(*c, markers.as_deref().unwrap_or(&[]), o)
                };
                let warp = markers.is_some().then(|| crate::waveform::Warp {
                    source_at: &source_at,
                    played: project.played_media_length_of(*c),
                });
                let Some(cols) = self.peaks.columns(
                    b,
                    *w,
                    project.media_length_of(*c),
                    c0,
                    c1,
                    wave_h,
                    true,
                    &sample_at,
                    &crate::waveform::Tint::Plain,
                    warp.as_ref(),
                ) else {
                    continue;
                };
                for (i, &(mn, mx)) in cols.cols.iter().enumerate() {
                    if let Some(slot) = wave.get_mut((c0 - from) as usize + i) {
                        slot.0 = slot.0.min(mn);
                        slot.1 = slot.1.max(mx);
                    }
                }
            }
        }
        Some(FolderSummary {
            y: band_y,
            h: band_h,
            colour,
            blocks,
            wave_x: (f64::from(from) - left) as f32,
            wave: if wave_h >= 2.0 { wave } else { Vec::new() },
            block_alpha: 0.10 + 0.30 * intensity,
            wave_alpha: 0.30 + 0.50 * intensity,
        })
    }
}

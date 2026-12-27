//! Where a clip drag below the last track would land (the person's request of 2026-10-27, Rust
//! only): a placeholder lane for each track the drop would add, and in it a ghost of each clip
//! that lands there, in its track's colour (as a clip aimed at a take folder is ghosted). The drop
//! itself is `ClipDrag::release`, through `Project::with_new_tracks`.

use zonus_model::timeline::DEFAULT_TRACK_HEIGHT_PX;

use crate::arrangement::{Arrangement, LanesScene};
use crate::clip_hit::spans;
use crate::view_state::ViewState;
use zonus_model::project::Project;

/// One placeholder: its band in the lanes' viewport (y, height), and the ghosts in it (x, y, w, h
/// and the colour).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewTrackBand {
    pub y: f32,
    pub height: f32,
    pub ghosts: Vec<(f32, f32, f32, f32, u32)>,
}

impl Arrangement {
    /// The placeholders a clip drag shows below the last lane, into `s`.
    pub(crate) fn new_track_placeholders(
        &self,
        project: &Project,
        view: &ViewState,
        s: &mut LanesScene,
    ) {
        let Some(drag) = self
            .clip_drag
            .as_ref()
            .filter(|d| d.moved && d.new_tracks > 0)
        else {
            return;
        };
        let Some(last) = self.lanes().last() else {
            return;
        };
        let h = DEFAULT_TRACK_HEIGHT_PX as f32;
        let below = (f64::from(last.top + last.height) - self.scroll_y) as f32;
        let mut bands: Vec<NewTrackBand> = (0..drag.new_tracks)
            .map(|k| NewTrackBand {
                y: below + k as f32 * h,
                height: h,
                ghosts: Vec::new(),
            })
            .collect();
        let x_of = |sample: i64| {
            (f64::from(self.x_of_sample(project, view, sample)) - self.scroll_x) as f32
        };
        for (i, t) in project.tracks().iter().enumerate() {
            let Some(k) = drag.new_row_of(i) else {
                continue;
            };
            let colour = self.rows.tracks.get(i).map_or(0, |r| r.colour);
            for c in spans(project, *t) {
                if !drag.moves(view, c.id, c.kind) {
                    continue;
                }
                let (x0, x1) = (
                    x_of((c.start + drag.delta).max(0)),
                    x_of((c.end + drag.delta).max(0)),
                );
                if let Some(b) = bands.get_mut(k) {
                    b.ghosts
                        .push((x0, b.y + 4.0, x1 - x0, (h - 10.0).max(1.0), colour));
                }
            }
        }
        s.new_tracks = bands;
    }
}

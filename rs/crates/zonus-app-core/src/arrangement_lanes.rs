//! The tempo lane and the marker lane under the ruler (the drawing halves of the C++ `TempoLane` and
//! `MarkerLane`): what each shows of the part of the timeline on screen, in its own pixels, from
//! the arrangement's one scroll.

use zonus_model::project::Project;

use crate::arrangement::{Arrangement, GridLine};
use crate::typed_number::round_to_int;
use crate::view_state::ViewState;

/// The tempo the lane spans, bottom to top (`TempoLane::kMinBpm`, `kMaxBpm`).
pub const MIN_BPM: f64 = 40.0;
pub const MAX_BPM: f64 = 240.0;

/// One tempo point: where, whether it jumps (a square handle) or ramps (a round one), selected.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoDot {
    /// Its index in the tempo map.
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub step: bool,
    pub selected: bool,
    /// Its BPM, rounded, and where the label goes (C++ `bpmLabelArea`).
    pub label: String,
    pub label_at: (f32, f32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TempoScene {
    pub lines: Vec<GridLine>,
    /// The tempo curve: held flat to each point, a riser at a jump, a slope along a ramp, flat
    /// before the first point and after the last.
    pub curve: Vec<(f32, f32)>,
    pub dots: Vec<TempoDot>,
}

/// A region (a span) or a point marker (a flag) in the marker lane.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkerMark {
    /// Its index in the project's markers.
    pub index: i32,
    pub x0: f32,
    /// The region's end; equal to `x0` for a point marker.
    pub x1: f32,
    pub region: bool,
    /// Packed ARGB; 0 is the theme's marker colour.
    pub colour: u32,
    pub name: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkerScene {
    pub lines: Vec<GridLine>,
    pub marks: Vec<MarkerMark>,
}

/// The y of `bpm` in a lane `height` tall: high tempo at the top (`TempoLane::yForBpm`).
pub fn y_for_bpm(bpm: f64, height: f32) -> f32 {
    let t = (bpm.clamp(MIN_BPM, MAX_BPM) - MIN_BPM) / (MAX_BPM - MIN_BPM);
    round_to_int((1.0 - t) * f64::from(height - 1.0)) as f32
}

impl Arrangement {
    /// The tempo lane `height` tall (C++ `TempoLane::paint`).
    pub fn tempo_scene(&self, project: &Project, view: &ViewState, height: f32) -> TempoScene {
        let map = project.tempo_map();
        let preview = self.tempo_preview(project);
        let pts = preview.as_deref().unwrap_or(map.points());
        let ppb = view.pixels_per_beat();
        // A point's beat is stored without the grid's offset; the timeline speaks grid beats.
        let x_of = |beat: f64| {
            (round_to_int(map.grid_beat_for_point_beat(beat) * ppb) as f64 - self.scroll_x) as f32
        };
        let y_of = |bpm: f64| y_for_bpm(bpm, height);
        let mut curve = Vec::new();
        if let Some(first) = pts.first() {
            curve.push((-1.0, y_of(first.bpm)));
            curve.push((x_of(first.beat), y_of(first.bpm)));
            for w in pts.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                if b.ramp {
                    curve.push((x_of(b.beat), y_of(b.bpm)));
                } else {
                    curve.push((x_of(b.beat), y_of(a.bpm)));
                    curve.push((x_of(b.beat), y_of(b.bpm)));
                }
            }
            let last = pts.last().unwrap_or(first);
            curve.push((self.width as f32 + 1.0, y_of(last.bpm)));
        }
        let dots = pts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (x, y) = (x_of(p.beat), y_of(p.bpm));
                // Beside the point, on the side the outgoing curve leaves free.
                let mut below = y < height / 2.0;
                if let Some(next) = pts.get(i + 1).filter(|n| n.ramp) {
                    let yn = y_of(next.bpm);
                    if yn != y {
                        below = yn < y;
                    }
                }
                let ly = if below { y + 6.0 } else { y - 18.0 };
                TempoDot {
                    index: i,
                    x,
                    y,
                    step: i > 0 && !p.ramp,
                    selected: view.is_tempo_point_selected(i as i32),
                    label: round_to_int(p.bpm).to_string(),
                    label_at: (x + 6.0, ly.clamp(0.0, (height - 12.0).max(0.0))),
                }
            })
            .filter(|d| d.x > -60.0 && d.x < self.width as f32 + 10.0)
            .collect();
        TempoScene {
            lines: self.grid(view, true, true),
            curve,
            dots,
        }
    }

    /// The marker lane (C++ `MarkerLane::paint`): regions and point markers on screen.
    pub fn marker_scene(&self, project: &Project, view: &ViewState) -> MarkerScene {
        let tc = project.time_conv();
        let x_of = |samples: i64| {
            let beats = self.tempo.time_to_beat(tc.to_seconds(samples));
            (f64::from(round_to_int(beats * view.pixels_per_beat())) - self.scroll_x) as f32
        };
        // A gesture under way: the markers as it has them.
        let list = self
            .marker_preview(project)
            .unwrap_or_else(|| project.markers().markers().to_vec());
        let marks = list
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let x0 = x_of(m.start);
                MarkerMark {
                    index: i as i32,
                    x0,
                    x1: if m.length > 0 {
                        x_of(m.start + m.length)
                    } else {
                        x0
                    },
                    region: m.length > 0,
                    colour: m.colour,
                    name: m.name.clone(),
                    selected: view.is_marker_selected(i as i32),
                }
            })
            .filter(|m| m.x1 >= -200.0 && m.x0 <= self.width as f32)
            .collect();
        MarkerScene {
            lines: self.grid(view, true, true),
            marks,
        }
    }
}

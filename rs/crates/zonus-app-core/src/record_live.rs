//! A recording drawn as it runs (the C++ `ArrangementView` live record block, `drawLivePeaks`,
//! `drawLiveNotes`): on each armed lane a block from the record point to the playhead (to the
//! punch-out when punch is on), with the take's waveform from the recorder's own min/max trail, or
//! its notes as they are played. The count-in's pre-roll is not drawn: the block starts at the
//! record point.

use zonus_box::Uuid;
use zonus_engine::live_record::RecordTrail;
use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::view_state::ViewState;

/// One armed lane's block, in the lanes' viewport.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveBlock {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Per pixel column from `x`: the trail's lowest and highest sample there (-1..1).
    pub peaks: Vec<(f32, f32)>,
    /// The notes so far: x, y, w, h.
    pub notes: Vec<(f32, f32, f32, f32)>,
}

/// Note spans (start, end, key) from what was played, the ones still held ending at `now`.
fn note_spans(trail: &RecordTrail, now: i64) -> Vec<(i64, i64, u8)> {
    let mut open: Vec<(u8, u8, i64)> = Vec::new(); // channel, key, start
    let mut out = Vec::new();
    for e in &trail.midi {
        let (status, ch) = (e.status & 0xf0, e.status & 0x0f);
        let on = status == 0x90 && e.data2 > 0;
        let off = status == 0x80 || (status == 0x90 && e.data2 == 0);
        if on {
            open.push((ch, e.data1, e.timeline_sample));
        } else if off && let Some(i) = open.iter().position(|o| o.0 == ch && o.1 == e.data1) {
            let (_, key, start) = open.remove(i);
            out.push((start, e.timeline_sample, key));
        }
    }
    out.extend(open.into_iter().map(|(_, key, start)| (start, now, key)));
    out
}

impl Arrangement {
    /// The blocks of a pass recording from `visible_start` with the playhead at `now` and the
    /// captures anchored at `anchor`; `trail` reads a track's capture so far.
    pub fn live_blocks(
        &self,
        project: &Project,
        view: &ViewState,
        visible_start: i64,
        now: i64,
        anchor: i64,
        trail: &dyn Fn(Uuid) -> Option<RecordTrail>,
    ) -> Vec<LiveBlock> {
        let sx = |s: i64| f64::from(self.x_of_sample(project, view, s)) - self.scroll_x;
        let (x0, x1) = (sx(visible_start).max(0.0), sx(now).min(self.width));
        if x1 <= x0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for lane in self.lanes() {
            let t = &self.rows.tracks[lane.index];
            if !t.state.armed || lane.small {
                continue;
            }
            let y = (f64::from(lane.top) - self.scroll_y) as f32 + 4.0;
            let h = (lane.base - 10).max(0) as f32;
            let mut block = LiveBlock {
                x: x0 as f32,
                y,
                w: (x1 - x0) as f32,
                h,
                ..Default::default()
            };
            if let Some(trail) = trail(t.id) {
                if let Some(peaks) = trail.peaks.as_ref().filter(|_| anchor >= 0) {
                    let spp = peaks.samples_per_peak().max(1) as i64;
                    let sample_at = |x: f64| self.sample_at_x(project, view, x + self.scroll_x);
                    let mut px = x0;
                    while px < x1 {
                        let (a, b) = (sample_at(px), sample_at(px + 1.0));
                        let (i0, i1) = (
                            (a - anchor) / spp,
                            ((b - anchor) / spp).max((a - anchor) / spp + 1),
                        );
                        let (mut lo, mut hi) = (0.0f32, 0.0f32);
                        for i in i0.max(0)..i1 {
                            if (i as usize) >= peaks.len() {
                                break;
                            }
                            let (l, h) = peaks.get(i as usize);
                            lo = lo.min(l);
                            hi = hi.max(h);
                        }
                        block.peaks.push((lo, hi));
                        px += 1.0;
                    }
                }
                // Placed in the range played so far, at least an octave tall (one note is a thin
                // bar, not a slab), below the "● Rec" caption (C++ `drawLiveNotes`).
                let spans = note_spans(&trail, now);
                let keys = spans.iter().map(|&(.., k)| i32::from(k));
                let (low, high) = (keys.clone().min(), keys.max());
                let (top, bottom) = (y + 3.0 + 12.0, y + h - 3.0);
                if let (Some(low), Some(high)) = (low, high)
                    && bottom - top >= 4.0
                {
                    let span = (high - low + 1).max(12);
                    let lo = (low + high) / 2 - span / 2;
                    let row = ((bottom - top) / span as f32).max(1.5);
                    for (s, e, key) in spans {
                        let (a, b) = (sx(s.max(visible_start)), sx(e.min(now)));
                        if b <= a {
                            continue;
                        }
                        let ny = bottom - (i32::from(key) - lo + 1) as f32 * row;
                        block
                            .notes
                            .push((a as f32, ny, (b - a) as f32, (row - 1.0).max(1.5)));
                    }
                }
            }
            out.push(block);
        }
        out
    }
}

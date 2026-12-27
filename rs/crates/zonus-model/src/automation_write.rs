//! Turning a pass of the hand into an envelope (the C++ `model::autowrite`, `AutomationWrite.h`).
//!
//! A write pass samples a control while the transport rolls -- at the UI's rate -- so eight bars
//! hold hundreds of points describing what is usually a line and two curves. A pass is **thinned**
//! before it is committed, then **merged** into what was already there. Both are arithmetic, so
//! they are tested with no transport, no window and no hands.

use crate::automation_curve::AutomationPoint;
use crate::automation_target::AutoMode;

/// Douglas-Peucker in the value's own units: a straight sweep survives as two points however long
/// it is, a wiggle keeps its wiggle. `tolerance` is in the parameter's units, so the caller scales
/// it to the control it was writing.
///
/// The distance is VERTICAL, from the chord: the axes are a time and a value with no common unit,
/// so a perpendicular distance would mean something different at every zoom and rate. Iterative,
/// as a pass can hold thousands of points.
pub fn thin(pts: &[AutomationPoint], tolerance: f64) -> Vec<AutomationPoint> {
    if pts.len() < 3 || tolerance <= 0.0 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut work = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = work.pop() {
        if b <= a + 1 {
            continue;
        }
        let (x0, y0) = (pts[a].pos as f64, pts[a].value);
        let (x1, y1) = (pts[b].pos as f64, pts[b].value);
        let dx = x1 - x0;
        let mut worst = a;
        let mut worst_dist = 0.0;
        for (i, p) in pts.iter().enumerate().take(b).skip(a + 1) {
            let on_chord = if dx != 0.0 {
                y0 + (y1 - y0) * ((p.pos as f64 - x0) / dx)
            } else {
                y0
            };
            let d = (p.value - on_chord).abs();
            if d > worst_dist {
                worst_dist = d;
                worst = i;
            }
        }
        if worst_dist > tolerance {
            keep[worst] = true;
            work.push((a, worst));
            work.push((worst, b));
        }
    }
    pts.iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

/// A written pass into an existing envelope: what the pass covers, the pass wins; what it does not
/// touch is untouched. The old curve stays in force right up to the pass's first point, so it
/// jumps there -- the write began where somebody grabbed the control, and bending the old envelope
/// to meet it would invent automation nobody performed.
pub fn merge_write(
    existing: &[AutomationPoint],
    written: &[AutomationPoint],
) -> Vec<AutomationPoint> {
    let (Some(first), Some(last)) = (written.first(), written.last()) else {
        return existing.to_vec();
    };
    let (from, to) = (first.pos, last.pos);
    let mut out: Vec<AutomationPoint> = existing.iter().filter(|p| p.pos < from).copied().collect();
    out.extend_from_slice(written);
    out.extend(existing.iter().filter(|p| p.pos > to));
    out
}

/// Should a lane be writing now? Touch writes while held; Latch from the first touch until the
/// transport stops; Write whenever the transport rolls; Read never, which makes it the safe default.
pub fn should_write(mode: AutoMode, rolling: bool, held: bool, latched: bool) -> bool {
    if !rolling {
        return false;
    }
    match mode {
        AutoMode::Read => false,
        AutoMode::Touch => held,
        AutoMode::Latch => held || latched,
        AutoMode::Write => true,
    }
}

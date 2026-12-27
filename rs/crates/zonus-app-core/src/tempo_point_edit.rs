//! A tempo point's editor, as data (the C++ `TempoLane::openPointEditor` and its
//! `TempoPointEditor`): its exact musical position as one "bar:beat:tick" field -- the format of the
//! Tempo Map table's Position column -- its BPM and its kind (a jump or a ramp into it). The first
//! point anchors bar 1 and shows no position. Apply is one undo step; text that is no BPM writes
//! nothing.

use zonus_model::project::Project;

use crate::music_time::{TICKS_PER_BEAT, bbt_to_beat, beat_to_bbt};

/// What the editor opens with for point `index`.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoPointForm {
    pub index: usize,
    /// "bar:beat:tick", None for the first point.
    pub position: Option<String>,
    /// To two decimals.
    pub bpm: String,
    /// A step to its tempo, rather than a ramp into it.
    pub jump: bool,
}

/// The form for point `index`; None when there is no such point.
pub fn form(project: &Project, index: usize) -> Option<TempoPointForm> {
    let map = project.tempo_map();
    let p = *map.points().get(index)?;
    let position = (index > 0).then(|| {
        let b = beat_to_bbt(&project.meter_map(), p.beat);
        format!("{}:{}:{}", b.bar, b.beat, b.tick)
    });
    Some(TempoPointForm {
        index,
        position,
        bpm: format!("{:.2}", p.bpm),
        jump: !p.ramp,
    })
}

/// "bar:beat:tick" read as C++ reads it: a missing part is its first value, a bar and a beat at
/// least 1, a tick within the beat.
pub fn parse_position(text: &str) -> (i32, i32, i32) {
    // An empty part is 0 ("4::2" is bar 4, beat 1, tick 2).
    let mut parts = text
        .split(':')
        .map(|s| s.trim().parse::<i32>().unwrap_or(0));
    let bar = parts.next().unwrap_or(1).max(1);
    let beat = parts.next().unwrap_or(1).max(1);
    let tick = parts.next().unwrap_or(0).clamp(0, TICKS_PER_BEAT - 1);
    (bar, beat, tick)
}

/// The editor's Apply for point `index`: at the typed position (the point's own when none is
/// shown), the typed BPM and kind. False when the BPM is not one or the point is gone.
pub fn apply(
    project: &mut Project,
    index: usize,
    position: Option<&str>,
    bpm: &str,
    jump: bool,
) -> bool {
    let Ok(bpm) = bpm.trim().parse::<f64>() else {
        return false;
    };
    if bpm.is_nan() || bpm <= 0.0 {
        return false;
    }
    let Some(p) = project.tempo_map().points().get(index).copied() else {
        return false;
    };
    let beat = match position.filter(|_| index > 0) {
        Some(text) => {
            let (bar, beat, tick) = parse_position(text);
            bbt_to_beat(&project.meter_map(), bar, beat, tick)
        }
        None => p.beat,
    };
    project.set_tempo_point(index as i32, beat, bpm, !jump);
    true
}

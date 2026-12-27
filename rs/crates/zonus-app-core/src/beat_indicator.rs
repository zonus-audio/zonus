//! The beat indicator's cells (the C++ `model/BeatIndicatorCells`, MT-11): the LIT cell and its
//! accent are the engine's -- the beat the pulse walk reached, which the click is made from -- and
//! the others only show the bar's shape, from the pattern for the published signature. Stopped:
//! the same shape, nothing lit. Before anything was published: a plain 4/4.

use zonus_engine::metronome::BeatState;
use zonus_model::click_notes::{Accent, Pattern, PatternTable};
use zonus_model::timeline::TimeSignature;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BeatCell {
    pub accent: Accent,
    pub lit: bool,
}

pub fn beat_indicator_cells(
    state: &BeatState,
    playing: bool,
    patterns: &PatternTable,
) -> Vec<BeatCell> {
    let known = state.beat_in_bar >= 0 && state.beats_in_bar > 0;
    let sig = if known {
        state.sig
    } else {
        TimeSignature::default()
    };
    let n = (if known { state.beats_in_bar } else { 4 }).clamp(1, Pattern::CAPACITY as i32);
    let pattern = patterns.pattern_for(sig);
    let mut cells: Vec<BeatCell> = (0..n)
        .map(|i| BeatCell {
            accent: pattern.at(i),
            lit: false,
        })
        .collect();
    if playing && known && state.beat_in_bar < n {
        let c = &mut cells[state.beat_in_bar as usize];
        c.lit = true;
        c.accent = state.accent;
    }
    cells
}

//! The mixer fader's numbers (the C++ `faderlook::drawVerticalFader`): where a gain sits on the
//! travel and back, and the dB marks. The fader is drawn, and its pixels laid out, by zonus-ui's
//! `paint_fader` (the same geometry, in the toolkit since v0.62.0); the app gives it proportions.
//! A track header's fader draws the same law on a slider.

use crate::strip_math::{db_to_gain, fader_range, fader_top_gain};

/// The fader's own marks, dB: it is tapered, so it carries its own scale beside the meter's.
pub const MARKS: [i32; 6] = [6, 0, -6, -12, -24, -48];

/// Where `gain` sits on the fader's travel (0..1): the skewed law, -8 dB at mid-travel.
pub fn gain_proportion(gain: f32) -> f32 {
    fader_range().convert_to_0to1(gain.clamp(0.0, fader_top_gain()))
}

/// The gain at `proportion` of the travel: `gain_proportion`'s inverse, clamped to the law's ends.
pub fn gain_at_proportion(proportion: f32) -> f32 {
    fader_range().convert_from_0to1(proportion.clamp(0.0, 1.0))
}

/// The proportions of `MARKS` on the travel, for a fader drawn as a slider (a track header's).
pub fn mark_proportions() -> [f32; MARKS.len()] {
    MARKS.map(|db| gain_proportion(db_to_gain(db as f32)))
}

/// One dB mark left of the cap.
#[derive(Clone, Debug, PartialEq)]
pub struct FaderMark {
    pub db: i32,
    pub proportion: f32,
    /// 0 dB: the default, emphasised and flanked on the cap's right too.
    pub unity: bool,
    pub label: String,
}

/// Everything a fader draws, as proportions of its travel.
#[derive(Clone, Debug, PartialEq)]
pub struct FaderDraw {
    /// The cap.
    pub proportion: f32,
    /// A VCA member's second mark: the level that is heard, with the groove tinted from the cap
    /// to it. A level above the fader's top sits at the top; the read-out carries the number.
    pub heard: Option<f32>,
    pub marks: Vec<FaderMark>,
}

impl FaderDraw {
    /// The default's (0 dB) proportion.
    pub fn unity(&self) -> Option<f32> {
        self.marks.iter().find(|m| m.unity).map(|m| m.proportion)
    }
}

/// The fader at `gain`; `heard` the level a VCA makes of it, when one does.
pub fn fader_draw(gain: f32, heard: Option<f32>) -> FaderDraw {
    let marks = MARKS
        .iter()
        .map(|&db| FaderMark {
            db,
            proportion: gain_proportion(db_to_gain(db as f32)),
            unity: db == 0,
            label: if db > 0 {
                format!("+{db}")
            } else {
                db.to_string()
            },
        })
        .collect();
    FaderDraw {
        proportion: gain_proportion(gain),
        heard: heard.map(gain_proportion),
        marks,
    }
}

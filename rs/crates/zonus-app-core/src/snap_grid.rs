//! The snap-grid resolution (the C++ `ui::SnapGrid`). `Beat` is the meter-aware FELT beat (the
//! default: a quarter in 4/4, a dotted quarter in 6/8); the note values are absolute quarter-note
//! fractions, so a 1/8 grid is half a beat whatever the meter; triplets are the note value times
//! 2/3; `Bar` snaps to bar lines.
//!
//! The integer is the persisted value (declaration order): append, never reorder.

use zonus_model::meter_map::MeterMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SnapGrid {
    Bar,
    #[default]
    Beat,
    Div2,
    Div4,
    Div8,
    Div16,
    Div32,
    Div8T,
    Div16T,
}

/// In the picker's order, which is the persisted order.
pub const ALL: [SnapGrid; 9] = [
    SnapGrid::Bar,
    SnapGrid::Beat,
    SnapGrid::Div2,
    SnapGrid::Div4,
    SnapGrid::Div8,
    SnapGrid::Div16,
    SnapGrid::Div32,
    SnapGrid::Div8T,
    SnapGrid::Div16T,
];

impl SnapGrid {
    /// The step in quarter-note beats (`Bar`: 0, snap to bar lines); `beat` picks the meter for the
    /// felt beat.
    pub fn step_in_beats(self, meter: &MeterMap, beat: f64) -> f64 {
        match self {
            Self::Bar => 0.0,
            Self::Beat => meter.meter_at(beat).beat_length_in_beats(),
            Self::Div2 => 2.0,
            Self::Div4 => 1.0,
            Self::Div8 => 0.5,
            Self::Div16 => 0.25,
            Self::Div32 => 0.125,
            Self::Div8T => 1.0 / 3.0,
            Self::Div16T => 1.0 / 6.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Beat => "Beat",
            Self::Div2 => "1/2",
            Self::Div4 => "1/4",
            Self::Div8 => "1/8",
            Self::Div16 => "1/16",
            Self::Div32 => "1/32",
            Self::Div8T => "1/8T",
            Self::Div16T => "1/16T",
        }
    }

    pub fn to_int(self) -> i32 {
        ALL.iter().position(|g| *g == self).unwrap_or(1) as i32
    }

    /// The persisted value; anything out of range is the default, `Beat`.
    pub fn from_int(v: i32) -> Self {
        usize::try_from(v)
            .ok()
            .and_then(|i| ALL.get(i).copied())
            .unwrap_or_default()
    }

    /// The next resolution, wrapping (Cycle Snap Resolution).
    pub fn next(self) -> Self {
        ALL[(self.to_int() as usize + 1) % ALL.len()]
    }
}

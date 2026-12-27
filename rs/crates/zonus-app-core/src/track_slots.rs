//! Where a track header's controls sit, as data (the C++ `model/TrackSlots.h` and
//! `model/TrackHeaderCaps.h`): a layout is rows of cells, `resolve` turns it into one rect per
//! slot, and the painter and the hit-test read that one table, so a control that is not in it is
//! neither painted nor clickable.

use zonus_model::project::TrackCaps;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The track's name (its colour and folder glyph are the host's).
    Name,
    /// I · R · M · S.
    Monitor,
    Arm,
    Mute,
    Solo,
    /// What is in the chain and whether it runs: one pad split in two.
    Fx,
    /// S/R: one pad, two halves.
    SendsReceives,
    Input,
    Output,
    /// The VCA group, only where the project has a group.
    Vca,
    Pan,
    Fader,
    Phase,
    /// The pan and the fader's dB as numbers: a click types them.
    PanValue,
    GainValue,
}

pub const NUM_SLOTS: usize = 15;

impl Slot {
    pub const ALL: [Slot; NUM_SLOTS] = [
        Slot::Name,
        Slot::Monitor,
        Slot::Arm,
        Slot::Mute,
        Slot::Solo,
        Slot::Fx,
        Slot::SendsReceives,
        Slot::Input,
        Slot::Output,
        Slot::Vca,
        Slot::Pan,
        Slot::Fader,
        Slot::Phase,
        Slot::PanValue,
        Slot::GainValue,
    ];

    fn index(self) -> usize {
        self as usize
    }
}

/// Four ints. Empty means the slot is not on screen for this track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        !self.is_empty() && px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

/// One control in a row. A stretch cell absorbs what the fixed ones leave (shared evenly among
/// several); every cell after the first stretch packs from the right edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub slot: Slot,
    pub width: i32,
    pub stretch: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub height: i32,
    pub cell_gap: i32,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub rows: Vec<Row>,
    pub top_margin: i32,
    pub bottom_margin: i32,
    pub row_gap: i32,
}

impl Layout {
    /// The height a lane needs to show the first `n` rows: also the threshold below which a row is
    /// dropped.
    pub fn height_for_rows(&self, n: usize) -> i32 {
        if n == 0 || self.rows.is_empty() {
            return 0;
        }
        let n = n.min(self.rows.len());
        let mut h = self.top_margin + self.bottom_margin;
        for (i, r) in self.rows.iter().take(n).enumerate() {
            h += r.height + if i > 0 { self.row_gap } else { 0 };
        }
        h
    }

    pub fn minimum_height(&self) -> i32 {
        self.height_for_rows(1)
    }

    pub fn preferred_height(&self) -> i32 {
        self.height_for_rows(self.rows.len())
    }
}

/// One rect per slot; everything not laid out stays empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    pub rects: [Rect; NUM_SLOTS],
    pub rows_shown: usize,
}

impl Resolved {
    pub fn get(&self, s: Slot) -> Rect {
        self.rects[s.index()]
    }

    /// The slot at a point: the hit-test, over the table the painter used.
    pub fn at(&self, px: i32, py: i32) -> Option<Slot> {
        Slot::ALL
            .into_iter()
            .find(|s| self.rects[s.index()].contains(px, py))
    }
}

/// What a track's header may show, from its capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderCaps {
    pub monitoring: bool,
    pub arm: bool,
    pub solo: bool,
    pub fx: bool,
    pub sends: bool,
    pub output: bool,
    pub pan: bool,
    pub phase: bool,
    pub vca_membership: bool,
    pub project_has_vca: bool,
}

impl Default for HeaderCaps {
    fn default() -> Self {
        Self {
            monitoring: true,
            arm: true,
            solo: true,
            fx: true,
            sends: true,
            output: true,
            pan: true,
            phase: true,
            vca_membership: true,
            project_has_vca: false,
        }
    }
}

/// A track's capability answers, gathered for its header (`headerCapsOf`).
pub fn header_caps_of(c: &TrackCaps, project_has_vca: bool) -> HeaderCaps {
    HeaderCaps {
        monitoring: c.allows_monitoring(),
        arm: c.allows_arm(),
        solo: c.allows_solo(),
        fx: c.allows_fx(),
        sends: c.allows_sends(),
        output: c.allows_hardware_output(),
        pan: c.allows_pan(),
        phase: c.allows_phase_invert(),
        vca_membership: c.allows_vca_membership(),
        project_has_vca,
    }
}

/// Whether a track with these capabilities shows `s`: the name, mute and the fader every track
/// has; everything else is a capability.
pub fn slot_allowed(s: Slot, c: &HeaderCaps) -> bool {
    match s {
        Slot::Name | Slot::Mute | Slot::Fader | Slot::GainValue => true,
        Slot::Monitor | Slot::Input => c.monitoring,
        Slot::Arm => c.arm,
        Slot::Solo => c.solo,
        Slot::Fx => c.fx,
        Slot::SendsReceives => c.sends,
        Slot::Output => c.output,
        Slot::Vca => c.project_has_vca && c.vca_membership,
        Slot::Pan | Slot::PanValue => c.pan,
        Slot::Phase => c.phase,
    }
}

/// Places `layout` inside `content`. As many rows as fit, the first always. A slot `allows`
/// refuses keeps its width and its row its height, so a VCA between two tracks does not shift
/// their controls; it only has no rect. A row wider than the lane squeezes its fixed cells
/// proportionally, by accumulated edge so the rounding cannot drift past the lane.
pub fn resolve(layout: &Layout, content: Rect, allows: &dyn Fn(Slot) -> bool) -> Resolved {
    let mut out = Resolved::default();
    if layout.rows.is_empty() || content.w <= 0 {
        return out;
    }
    let mut n = 1;
    while n < layout.rows.len() && layout.height_for_rows(n + 1) <= content.h {
        n += 1;
    }
    out.rows_shown = n;

    let mut y = content.y + layout.top_margin;
    for row in layout.rows.iter().take(n) {
        let cells = &row.cells;
        let fixed: i32 = cells.iter().filter(|c| !c.stretch).map(|c| c.width).sum();
        let gaps = row.cell_gap * (cells.len() as i32 - 1).max(0);
        let budget = (content.w - gaps).max(0);
        let squeeze = if fixed + gaps > content.w && fixed > 0 {
            f64::from(budget) / f64::from(fixed)
        } else {
            1.0
        };
        let mut widths = vec![0i32; cells.len()];
        let (mut natural, mut edge_so_far) = (0i32, 0i64);
        for (i, c) in cells.iter().enumerate() {
            if c.stretch {
                continue;
            }
            natural += c.width;
            let edge = (f64::from(natural) * squeeze).round() as i64;
            widths[i] = ((edge - edge_so_far) as i32).max(1);
            edge_so_far = edge;
        }
        let used: i32 = cells
            .iter()
            .zip(&widths)
            .filter(|(c, _)| !c.stretch)
            .map(|(_, w)| *w)
            .sum();
        let stretches = cells.iter().filter(|c| c.stretch).count() as i64;
        let leftover = (content.w - used - gaps).max(0);
        let (mut seen, mut edge_so_far) = (0i64, 0i32);
        for (i, c) in cells.iter().enumerate() {
            if c.stretch {
                seen += 1;
                let edge = (i64::from(leftover) * seen / stretches) as i32;
                widths[i] = edge - edge_so_far;
                edge_so_far = edge;
            }
        }

        let mut left = content.x;
        let right = content.right();
        let mut after_stretch = false;
        for (i, c) in cells.iter().enumerate() {
            let w = widths[i];
            let mut rect = if !after_stretch {
                let r = Rect {
                    x: left,
                    y,
                    w,
                    h: row.height,
                };
                left += w + row.cell_gap;
                r
            } else {
                let tail: i32 = (i..cells.len())
                    .map(|j| widths[j] + if j > i { row.cell_gap } else { 0 })
                    .sum();
                Rect {
                    x: right - tail,
                    y,
                    w,
                    h: row.height,
                }
            };
            if c.stretch {
                after_stretch = true;
            }
            if !allows(c.slot) {
                rect = Rect::default();
            }
            out.rects[c.slot.index()] = rect;
        }
        y += row.height + layout.row_gap;
    }
    out
}

/// The arrangement's track header: the name with I R M S pinned right of it; the FX, S/R, IN, OUT
/// and VCA pads; the pan knob and its number, the fader and its dB, and Ø.
pub fn default_track_header() -> Layout {
    track_header(true, true)
}

/// The column's width from which the pan shows its number. Asked of the column, not of a lane, so
/// the faders of the tracks at one level start at one x.
const PAN_VALUE_FROM: i32 = 228;
/// The shortest fader a read-out may leave: a deeply indented track gives up its numbers first.
const FADER_MIN: i32 = 40;

/// The header of a lane whose controls have `room` px, in a column `column` px wide.
pub fn track_header_for(column: i32, room: i32) -> Layout {
    let fits = |pan, gain| {
        let l = track_header(pan, gain);
        l.rows.last().is_some_and(|r| {
            let fixed: i32 = r.cells.iter().map(|c| c.width).sum();
            fixed + r.cell_gap * (r.cells.len() as i32 - 1) + FADER_MIN <= room
        })
    };
    let pan = column >= PAN_VALUE_FROM && fits(true, true);
    track_header(pan, pan || fits(false, true))
}

/// The header with the pan's number, the fader's, both or neither.
fn track_header(pan_value: bool, gain_value: bool) -> Layout {
    let c = |slot, width| Cell {
        slot,
        width,
        stretch: false,
    };
    let s = |slot| Cell {
        slot,
        width: 0,
        stretch: true,
    };
    Layout {
        rows: vec![
            Row {
                height: 18,
                cell_gap: 2,
                cells: vec![
                    s(Slot::Name),
                    c(Slot::Monitor, 19),
                    c(Slot::Arm, 19),
                    c(Slot::Mute, 19),
                    c(Slot::Solo, 19),
                ],
            },
            Row {
                height: 18,
                cell_gap: 3,
                cells: vec![
                    c(Slot::Fx, 40),
                    c(Slot::SendsReceives, 28),
                    c(Slot::Input, 28),
                    c(Slot::Output, 28),
                    c(Slot::Vca, 28),
                ],
            },
            // The knob at 28 px (the person's pick of 2026-10-30 over 24): the margins give up
            // the 4 px, so all three rows still fit the default lane.
            Row {
                height: 28,
                cell_gap: if pan_value || gain_value { 6 } else { 8 },
                cells: [
                    Some(c(Slot::Pan, 28)),
                    pan_value.then(|| c(Slot::PanValue, 28)),
                    Some(s(Slot::Fader)),
                    gain_value.then(|| c(Slot::GainValue, 36)),
                    Some(c(Slot::Phase, 24)),
                ]
                .into_iter()
                .flatten()
                .collect(),
            },
        ],
        top_margin: 8,
        bottom_margin: 4,
        row_gap: 4,
    }
}

//! What the routing matrix draws, resolved from the project (the data side of the C++
//! `SendMatrixViewPaint.cpp`): the column names, each row's header, and per cell whether it is the
//! parent feed, blocked, empty, one send or several -- with a send's channels, level, pan and
//! buttons as heard now, a drag or a wheel included. The view only paints it, in theme colours.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::channel_picks::SourcePick;
use crate::geometry::Rect;
use crate::routing_matrix::{Row, in_group};
use crate::send_level::to_proportion;
use crate::send_matrix::ColumnKind;
use crate::send_matrix_edit::{Live, MatrixEdit, SendRef};
use crate::strip_math::{gain_db_label, pan_label};

/// A destination's name over its column.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnHead {
    /// "Bus", or "Bus  6 ch" when it is not stereo.
    pub text: String,
    pub x: i32,
    pub w: i32,
    pub hardware: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowHead {
    /// A track: its name and colour, "6 ch", and its fold triangle when it has groups (open).
    Track {
        name: String,
        colour: u32,
        channels: String,
        fold: Option<bool>,
        /// "2 ch": the channels that do not arrive, the header's marker; none when all do.
        lost: Option<String>,
    },
    /// A channel group under its track, indented, in the track's colour.
    Group { label: String, colour: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParentCell {
    /// The feed comes from this row: what it carries ("3/4→1/2").
    Here(String),
    /// A track whose feed is off.
    Off,
    /// A group the feed does not take.
    Take,
}

/// One send as heard now.
#[derive(Clone, Debug, PartialEq)]
pub struct OneSend {
    /// "3/4→1/2".
    pub badge: String,
    /// It takes other channels than all of them onto the first: the badge drawn lit.
    pub routed: bool,
    /// The level as a share of the control, 0..1.
    pub level: f32,
    pub db: String,
    pub pan: f32,
    /// "C", "L30", "R100".
    pub pan_text: String,
    pub tap: i32,
    pub mute: bool,
    pub phase: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Parent(ParentCell),
    /// A track's own column.
    Blocked,
    /// Click to make a send.
    Empty,
    One(OneSend),
    /// "3 sends" and each one's channels.
    Several {
        title: String,
        badges: Vec<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub size: (i32, i32),
    /// The parent column's x and width.
    pub parent: Option<(i32, i32)>,
    pub columns: Vec<ColumnHead>,
    /// Where the hardware columns start, for their caption and the line before them.
    pub hardware_x: Option<i32>,
    pub rows: Vec<(Rect, RowHead)>,
    pub cells: Vec<(Rect, Cell)>,
}

/// A track's colour as its box names it (`track_layout`'s default when it names none).
fn colour_of(p: &Project, t: Uuid) -> u32 {
    let c = p.graph().get_box(t).map_or(0, |b| {
        zonus_model::schema::colour_argb(&b.get(zonus_model::schema::key::COLOUR))
    });
    if c != 0 {
        c
    } else {
        crate::track_layout::DEFAULT_TRACK_COLOUR
    }
}

fn parent_cell(p: &Project, row: &Row) -> ParentCell {
    let t = row.track;
    let on = p.master_send(t);
    let m = p.track_parent_mapping(t);
    let width = p.track_channels(t);
    let pick = SourcePick {
        first: m.src_first,
        count: m.count,
    };
    let here = match row.group {
        None => on,
        Some(_) => on && in_group(pick, width, &row.channels),
    };
    if here {
        let label = crate::channel_routes::parent_route_label(p, t);
        return ParentCell::Here(label);
    }
    if row.group.is_none() {
        ParentCell::Off
    } else {
        ParentCell::Take
    }
}

fn one_send(m: &MatrixEdit, p: &Project, r: SendRef, live: Option<Live>) -> Option<OneSend> {
    let (mut gain, mut pan, tap, mute, phase) = if r.hw {
        let h = p.hw_sends(r.track).get(r.index).cloned()?;
        (h.gain, h.pan, h.tap, h.mute, h.phase)
    } else {
        let s = p.sends(r.track).get(r.index).cloned()?;
        (s.gain, s.pan, s.tap, s.mute, s.phase)
    };
    match live {
        Some(Live::Gain(l, g)) if l == r => gain = g,
        Some(Live::Pan(l, v)) if l == r => pan = v,
        _ => {}
    }
    let route = m.route_of(p, r);
    Some(OneSend {
        badge: m.badge_of(p, r),
        routed: route.pick != SourcePick::default() || route.dst_first != 0,
        level: to_proportion(gain),
        db: gain_db_label(gain),
        pan,
        pan_text: pan_label(pan),
        tap,
        mute,
        phase,
    })
}

/// The matrix `m` over `p`, as it draws now.
pub fn scene(m: &MatrixEdit, p: &Project) -> Scene {
    let grid = m.grid();
    let live = m.live();
    let mut s = Scene {
        size: grid.size(),
        ..Scene::default()
    };
    for c in &grid.columns {
        match c.kind {
            ColumnKind::Parent => s.parent = Some((c.x, c.w)),
            kind => {
                let hardware = kind == ColumnKind::Hardware;
                if hardware && s.hardware_x.is_none() {
                    s.hardware_x = Some(c.x);
                }
                let text = if c.width != 2 {
                    format!("{}  {} ch", c.name, c.width)
                } else {
                    c.name.clone()
                };
                s.columns.push(ColumnHead {
                    text,
                    x: c.x,
                    w: c.w,
                    hardware,
                });
            }
        }
    }
    for (ri, row) in m.rows().iter().enumerate() {
        let colour = colour_of(p, row.track);
        let head = match row.group {
            Some(_) => RowHead::Group {
                label: row.channels.label.clone(),
                colour,
            },
            None => RowHead::Track {
                name: p.track_name(row.track),
                colour,
                channels: format!("{} ch", p.track_channels(row.track)),
                fold: row.expandable.then_some(row.expanded),
                lost: Some(m.lost_of(row.track))
                    .filter(|n| *n > 0)
                    .map(|n| format!("{n} ch")),
            },
        };
        s.rows.push((grid.row_header_bounds(ri), head));
        for (ci, col) in grid.columns.iter().enumerate() {
            let rect = grid.cell_bounds(ri, ci);
            let cell = if col.kind == ColumnKind::Parent {
                Cell::Parent(parent_cell(p, row))
            } else if m.is_blocked(ri, ci) {
                Cell::Blocked
            } else {
                match m.sends_in(p, ri, ci)[..] {
                    [] => Cell::Empty,
                    [r] => one_send(m, p, r, live).map_or(Cell::Empty, Cell::One),
                    ref many => Cell::Several {
                        title: format!("{} sends", many.len()),
                        badges: many.iter().map(|r| m.badge_of(p, *r)).collect(),
                    },
                }
            };
            s.cells.push((rect, cell));
        }
    }
    s
}

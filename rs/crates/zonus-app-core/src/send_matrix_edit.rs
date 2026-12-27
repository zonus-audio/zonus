//! The routing matrix answering the pointer (the C++ `SendMatrixViewMouse.cpp` and
//! `SendMatrixView`'s one-send edits): a track's name folds its groups; the parent column switches
//! the feed, or feeds it from a group; an empty cell makes a unity post-fader send of its row's
//! channels; several sends unfold the track or pick one from a menu; one send's channels badge,
//! tap, mute, phase and remove; its level dragged live and committed once (⌘: 0 dB, a click types
//! it), its pan bar likewise (⌘: centre); the wheel; the menus. A send to a track and one to a
//! hardware bus are edited alike.

use zonus_box::Uuid;
use zonus_model::project::{Project, SendChannels};
use zonus_model::sendedit;

use crate::menu_rows::{MenuRow, item, ticked};
use crate::route_menu::{self as rmenu, Route, RouteChoice};
use crate::routing_matrix::{self as mx, Group, Row};
use crate::send_level::{clamp_gain, dragged_knob, from_proportion, to_proportion};
use crate::send_matrix::{ColumnKind, Grid, cell_buttons};
use crate::strip_math::db_to_gain;
use crate::strip_math::dragged_pan;

/// Vertical travel from one end of a cell's knob to the other: silence to the top, or left to right.
const LEVEL_DRAG_PX: i32 = 160;
/// A wheel's `delta` of 1 moves this share of the control (C++ `mouseWheelMove`).
const WHEEL_STEP: f32 = 0.36;
const MENU_BASE: u32 = 0xF330_0000;
const FEED: u32 = MENU_BASE + 1;
const DELETE: u32 = MENU_BASE + 2;
/// Several sends' Delete items follow it; their channel blocks start here.
const ROUTE_BASE: u32 = MENU_BASE + 0x1000;

pub use crate::channel_routes::SendRef;

/// A value heard while it moves, before the release commits it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Live {
    Gain(SendRef, f32),
    Pan(SendRef, f32),
}

/// What a menu was opened on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuFor {
    /// A row's parent cell: the feed, and its channels.
    Parent { track: Uuid, route: Route },
    /// A cell's sends, each with its channels' route.
    Cell { sends: Vec<(SendRef, Route)> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Nothing,
    /// The project changed.
    Edited,
    /// Rows folded or unfolded.
    Unfolded,
    Menu(Vec<MenuRow>, MenuFor),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Release {
    Nothing,
    Committed,
    /// A press on a level that never moved: type into it, holding this text.
    TypeLevel(crate::geometry::Rect, SendRef, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Nothing,
    Edited,
    /// "Range…": a range is typed, then `typed_range` applies it.
    TypeRange,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    send: SendRef,
    pan: bool,
    start: f32,
    value: f32,
    start_y: i32,
    moved: bool,
    /// Pressed on the level's read-out: a click there types it.
    type_at: Option<crate::geometry::Rect>,
}

/// The matrix: its rows and grid, the tracks unfolded, and a gesture under way.
#[derive(Clone, Debug, Default)]
pub struct MatrixEdit {
    rows: Vec<Row>,
    groups: Vec<(Uuid, Vec<Group>)>,
    grid: Grid,
    /// Unfolded tracks: a way of looking, never saved.
    expanded: Vec<Uuid>,
    busses: Vec<(String, i32)>,
    drag: Option<Drag>,
    wheel: Option<(SendRef, f32)>,
    /// How many of each track's channels do not arrive (`channel_routes::lost_channels`, from the
    /// engine's facts): the row's marker.
    lost: Vec<(Uuid, i32)>,
}

pub(crate) fn values(p: &Project, r: SendRef) -> Option<(f32, f32, i32, bool, bool)> {
    if r.hw {
        let h = p.hw_sends(r.track).get(r.index).cloned()?;
        Some((h.gain, h.pan, h.tap, h.mute, h.phase))
    } else {
        let s = p.sends(r.track).get(r.index).cloned()?;
        Some((s.gain, s.pan, s.tap, s.mute, s.phase))
    }
}

pub use crate::channel_routes::parent_width_of;

/// Where a level is typed: across the cell over its knobs, tall enough for a field.
fn type_field(b: &crate::send_matrix::CellButtons) -> crate::geometry::Rect {
    crate::geometry::Rect::new(b.badge.x, b.badge.bottom(), b.badge.w, 22)
}

impl MatrixEdit {
    /// Its rows and columns again, from the project and the output busses (name, width).
    pub fn refresh(&mut self, p: &Project, busses: &[(String, i32)]) {
        self.groups = p
            .tracks()
            .into_iter()
            .map(|t| (t, mx::channel_groups_of(p, t)))
            .collect();
        self.expanded.retain(|t| p.track_box(*t).is_some());
        self.rows = mx::rows_of(p, &self.expanded);
        let tracks: Vec<(Uuid, String, i32)> = p
            .tracks()
            .into_iter()
            .filter(|t| !p.caps(*t).is_some_and(|c| c.is_master()))
            .map(|t| (t, p.track_name(t), p.track_channels(t)))
            .collect();
        self.busses = busses.to_vec();
        self.grid = Grid::new(&tracks, busses, self.rows.len());
    }

    /// The tracks' lost channels, as the app works them out on a refresh.
    pub fn set_lost(&mut self, lost: Vec<(Uuid, i32)>) {
        self.lost = lost;
    }

    /// `track`'s lost channels; 0 when none or unknown.
    pub fn lost_of(&self, track: Uuid) -> i32 {
        self.lost
            .iter()
            .find(|(t, _)| *t == track)
            .map_or(0, |(_, n)| *n)
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn groups_of(&self, track: Uuid) -> &[Group] {
        self.groups
            .iter()
            .find(|(t, _)| *t == track)
            .map_or(&[], |(_, g)| g.as_slice())
    }

    /// The send being dragged, and its value now.
    pub fn held(&self) -> Option<Live> {
        let d = self.drag.filter(|d| d.moved)?;
        Some(if d.pan {
            Live::Pan(d.send, d.value)
        } else {
            Live::Gain(d.send, d.value)
        })
    }

    /// What moves now and is heard before it is written: a drag, else the wheel.
    pub fn live(&self) -> Option<Live> {
        self.held()
            .or_else(|| self.wheel.map(|(r, g)| Live::Gain(r, g)))
    }

    /// A track's own column: no send to itself.
    pub fn is_blocked(&self, row: usize, col: usize) -> bool {
        self.grid.columns[col].kind == ColumnKind::Track(self.rows[row].track)
    }

    /// The sends cell (row, col) holds, by index into its track's (hardware) sends.
    pub fn sends_in(&self, p: &Project, row: usize, col: usize) -> Vec<SendRef> {
        let r = &self.rows[row];
        let groups = self.groups_of(r.track);
        let make = |hw, index| SendRef {
            hw,
            track: r.track,
            index,
        };
        match self.grid.columns[col].kind {
            ColumnKind::Parent => Vec::new(),
            _ if self.is_blocked(row, col) => Vec::new(),
            ColumnKind::Hardware => {
                mx::hw_sends_in_cell(p, r.track, &self.grid.columns[col].bus, r, groups)
                    .into_iter()
                    .map(|i| make(true, i))
                    .collect()
            }
            ColumnKind::Track(dst) => mx::sends_in_cell(p, r.track, dst, r, groups)
                .into_iter()
                .map(|i| make(false, i))
                .collect(),
        }
    }

    /// One send's channels as the route menu asks about them (a bus not among the busses: two).
    pub fn route_of(&self, p: &Project, r: SendRef) -> Route {
        crate::channel_routes::send_route(p, r, &|bus| {
            self.busses
                .iter()
                .find(|(b, _)| b == bus)
                .map_or(2, |(_, w)| (*w).max(1))
        })
    }

    fn toggle_expanded(&mut self, p: &Project, row: usize) {
        let r = &self.rows[row];
        if !r.expandable || r.group.is_some() {
            return;
        }
        let t = r.track;
        if let Some(i) = self.expanded.iter().position(|e| *e == t) {
            self.expanded.remove(i);
        } else {
            self.expanded.push(t);
        }
        let busses = self.busses.clone();
        self.refresh(p, &busses);
    }

    /// A press at (x, y); `reset` (⌘, or a knob's second click) puts a knob back to its default --
    /// 0 dB, the centre --, `context` is the menu's button.
    pub fn press(&mut self, p: &mut Project, x: i32, y: i32, reset: bool, context: bool) -> Press {
        self.drag = None;
        let Some(row) = self.grid.row_at(y) else {
            return Press::Nothing;
        };
        if x < crate::send_matrix::ROW_HEADER_W {
            if self.rows[row].group.is_none() && self.rows[row].expandable {
                self.toggle_expanded(p, row);
                return Press::Unfolded;
            }
            return Press::Nothing;
        }
        let Some(col) = self.grid.column_at(x) else {
            return Press::Nothing;
        };
        if self.grid.columns[col].kind == ColumnKind::Parent {
            return if context {
                self.parent_menu(p, row)
            } else {
                self.click_parent(p, row)
            };
        }
        if self.is_blocked(row, col) {
            return Press::Nothing;
        }
        let sends = self.sends_in(p, row, col);
        if context {
            return self.cell_menu(p, &sends);
        }
        match sends.as_slice() {
            [] => {
                self.create_send(p, row, col);
                Press::Edited
            }
            [one] => self.press_send(p, *one, row, col, x, y, reset),
            _ => {
                let r = &self.rows[row];
                if r.group.is_none() && r.expandable && !r.expanded {
                    self.toggle_expanded(p, row);
                    Press::Unfolded
                } else {
                    self.cell_menu(p, &sends)
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn press_send(
        &mut self,
        p: &mut Project,
        r: SendRef,
        row: usize,
        col: usize,
        x: i32,
        y: i32,
        reset: bool,
    ) -> Press {
        let Some((gain, pan, tap, mute, phase)) = values(p, r) else {
            return Press::Nothing;
        };
        let b = cell_buttons(self.grid.cell_bounds(row, col));
        let i = r.index as i32;
        let set = |p: &mut Project, f: &dyn Fn(&mut Project)| {
            f(p);
            Press::Edited
        };
        if b.badge.contains(x, y) {
            return self.cell_menu(p, &[r]);
        }
        if b.tap.contains(x, y) {
            let next = (tap + 1) % 3;
            return set(p, &|p| {
                if r.hw {
                    p.set_hw_send_tap(r.track, i, next)
                } else {
                    p.set_send_tap(r.track, i, next)
                }
            });
        }
        if b.mute.contains(x, y) {
            return set(p, &|p| {
                if r.hw {
                    p.set_hw_send_mute(r.track, i, !mute)
                } else {
                    sendedit::commit_mute(p, r.track, i, !mute);
                }
            });
        }
        if b.phase.contains(x, y) {
            return set(p, &|p| {
                if r.hw {
                    p.set_hw_send_phase(r.track, i, !phase)
                } else {
                    p.set_send_phase(r.track, i, !phase)
                }
            });
        }
        if b.remove.contains(x, y) {
            return set(p, &|p| {
                if r.hw {
                    p.remove_hw_send(r.track, i)
                } else {
                    p.remove_send(r.track, i)
                }
            });
        }
        if b.pan.contains(x, y) || b.pan_label.contains(x, y) {
            if reset {
                Self::commit(p, Live::Pan(r, 0.0));
                return Press::Edited;
            }
            self.drag = Some(Drag {
                send: r,
                pan: true,
                start: pan,
                value: pan,
                start_y: y,
                moved: false,
                type_at: None,
            });
            return Press::Nothing;
        }
        let on_read_out = b.level_label.contains(x, y);
        if reset && !on_read_out {
            Self::commit(p, Live::Gain(r, 1.0));
            return Press::Edited;
        }
        self.drag = Some(Drag {
            send: r,
            pan: false,
            start: gain,
            value: gain,
            start_y: y,
            moved: false,
            type_at: on_read_out.then(|| type_field(&b)),
        });
        Press::Nothing
    }

    /// The pointer at (x, y) with a level or pan held: what to hear now. Both knobs follow it
    /// upwards; `x` is not read.
    pub fn drag_to(&mut self, _x: i32, y: i32) -> Option<Live> {
        let d = self.drag.as_mut()?;
        // A click wobbles: it is a drag only once it has gone 4 px.
        if !d.moved && (d.start_y - y).abs() < crate::mixer_sends::DRAG_SLACK {
            return None;
        }
        d.moved = true;
        d.value = if d.pan {
            dragged_pan(d.start, (d.start_y - y) as f32, LEVEL_DRAG_PX as f32)
        } else {
            dragged_knob(d.start, d.start_y - y, LEVEL_DRAG_PX)
        };
        self.held()
    }

    /// The press let go: a drag committed as one undo step, or a level's read-out clicked to type
    /// into.
    pub fn release(&mut self, p: &mut Project) -> Release {
        let Some(d) = self.drag.take() else {
            return Release::Nothing;
        };
        if d.moved {
            let live = if d.pan {
                Live::Pan(d.send, d.value)
            } else {
                Live::Gain(d.send, d.value)
            };
            Self::commit(p, live);
            return Release::Committed;
        }
        let Some(at) = d.type_at else {
            return Release::Nothing;
        };
        let db = 20.0 * d.start.max(1.0e-6).log10();
        Release::TypeLevel(at, d.send, format!("{db:.1}"))
    }

    /// A typed level, in dB: committed clamped; text that is no number changes nothing.
    pub fn type_level(p: &mut Project, r: SendRef, text: &str) -> bool {
        let Some(db) = zonus_model::typed_value::number(text) else {
            return false;
        };
        Self::commit(p, Live::Gain(r, clamp_gain(db_to_gain(db as f32))));
        true
    }

    /// A value written to the project, one undo step.
    pub fn commit(p: &mut Project, v: Live) {
        match v {
            Live::Gain(r, g) if r.hw => p.set_hw_send_gain(r.track, r.index as i32, g),
            Live::Gain(r, g) => {
                sendedit::commit_gain(p, r.track, r.index as i32, g);
            }
            Live::Pan(r, v) if r.hw => p.set_hw_send_pan(r.track, r.index as i32, v),
            Live::Pan(r, v) => {
                sendedit::commit_pan(p, r.track, r.index as i32, v);
            }
        }
    }

    /// A wheel's `delta` (`send_level::wheel_delta`) over (x, y): the level of the one send there,
    /// heard now and committed by `commit_wheel` once the wheel stops; None anywhere else (the view
    /// scrolls).
    pub fn wheel(&mut self, p: &Project, x: i32, y: i32, delta: f32) -> Option<Live> {
        let (row, col) = (self.grid.row_at(y)?, self.grid.column_at(x)?);
        let [r] = self.sends_in(p, row, col)[..] else {
            return None;
        };
        let base = match self.wheel {
            Some((w, g)) if w == r => g,
            _ => values(p, r)?.0,
        };
        let g = from_proportion(to_proportion(base) + delta * WHEEL_STEP);
        self.wheel = Some((r, g));
        Some(Live::Gain(r, g))
    }

    /// The wheel stopped: its level committed once. True when there was one.
    pub fn commit_wheel(&mut self, p: &mut Project) -> bool {
        let Some((r, g)) = self.wheel.take() else {
            return false;
        };
        Self::commit(p, Live::Gain(r, g));
        true
    }

    fn create_send(&self, p: &mut Project, row: usize, col: usize) {
        let r = &self.rows[row];
        let (first, count) = match r.group {
            Some(_) => (r.channels.first, r.channels.count),
            None => (0, 0),
        };
        let ch = SendChannels {
            src_first: first,
            src_count: count,
            dst_first: 0,
        };
        match self.grid.columns[col].kind {
            ColumnKind::Hardware => {
                let bus = self.grid.columns[col].bus.clone();
                p.add_hw_send(r.track, &bus, 1.0, false, 0.0, ch);
            }
            ColumnKind::Track(dst) => {
                p.add_send(r.track, dst, 1.0, false, 0.0, ch);
            }
            ColumnKind::Parent => {}
        }
    }

    fn click_parent(&self, p: &mut Project, row: usize) -> Press {
        let r = &self.rows[row];
        let t = r.track;
        if r.group.is_none() {
            let on = p.master_send(t);
            p.set_master_send(t, !on);
            return Press::Edited;
        }
        // A group's row: the parent fed from these channels, landing where the feed lands now if
        // they fit there.
        let width = parent_width_of(p, t);
        let reach = crate::channel_picks::send_reach(
            r.channels.first,
            r.channels.count,
            p.track_channels(t),
        )
        .min(width);
        let dst = p
            .track_parent_mapping(t)
            .dst_first
            .min((width - reach).max(0));
        p.set_track_parent_mapping(t, r.channels.first, r.channels.count, dst, true);
        Press::Edited
    }

    fn parent_route(p: &Project, t: Uuid) -> Route {
        crate::channel_routes::parent_route(p, t, &p.track_name(t))
    }

    fn parent_menu(&self, p: &Project, row: usize) -> Press {
        let t = self.rows[row].track;
        let route = Self::parent_route(p, t);
        let feed = if p.parent_of(t).is_nil() {
            "Feed master"
        } else {
            "Feed parent folder"
        };
        let mut rows = vec![ticked(FEED, feed, p.master_send(t)), MenuRow::Separator];
        rows.extend(rmenu::rows(&route, ROUTE_BASE));
        Press::Menu(rows, MenuFor::Parent { track: t, route })
    }

    fn cell_menu(&self, p: &Project, sends: &[SendRef]) -> Press {
        let items: Vec<(SendRef, Route)> =
            sends.iter().map(|r| (*r, self.route_of(p, *r))).collect();
        let rows = match items.as_slice() {
            [] => return Press::Nothing,
            [(_, route)] => {
                let mut rows = rmenu::rows(route, ROUTE_BASE);
                rows.push(MenuRow::Separator);
                rows.push(item(DELETE, "Delete send"));
                rows
            }
            many => many
                .iter()
                .enumerate()
                .map(|(k, (r, route))| {
                    let mut sub = rmenu::rows(route, ROUTE_BASE + k as u32 * rmenu::ID_BLOCK);
                    sub.push(MenuRow::Separator);
                    sub.push(item(DELETE + 1 + k as u32, "Delete send"));
                    MenuRow::Submenu {
                        title: self.badge_of(p, *r),
                        rows: sub,
                    }
                })
                .collect(),
        };
        Press::Menu(rows, MenuFor::Cell { sends: items })
    }

    /// "3/4→1/2": what a send takes and where it lands.
    pub fn badge_of(&self, p: &Project, r: SendRef) -> String {
        let route = self.route_of(p, r);
        crate::channel_picks::route_label(
            route.pick.first,
            route.pick.count,
            route.dst_first,
            route.src_width,
            route.dst_width,
        )
    }

    /// A choice `id` from a menu opened on `what`.
    pub fn menu_choice(&mut self, p: &mut Project, what: &MenuFor, id: u32) -> Choice {
        match what {
            MenuFor::Parent { track, route } => {
                if id == FEED {
                    let on = p.master_send(*track);
                    p.set_master_send(*track, !on);
                    return Choice::Edited;
                }
                match rmenu::choice(id, route, ROUTE_BASE) {
                    Some(RouteChoice::Apply(pick, dst)) => {
                        p.set_track_parent_mapping(*track, pick.first, pick.count, dst, false);
                        Choice::Edited
                    }
                    Some(RouteChoice::TypeRange) => Choice::TypeRange,
                    None => Choice::Nothing,
                }
            }
            MenuFor::Cell { sends } => {
                let one = sends.len() == 1;
                let remove = |p: &mut Project, r: SendRef| {
                    if r.hw {
                        p.remove_hw_send(r.track, r.index as i32)
                    } else {
                        p.remove_send(r.track, r.index as i32)
                    }
                };
                if one && id == DELETE {
                    remove(p, sends[0].0);
                    return Choice::Edited;
                }
                if !one && id > DELETE && id <= DELETE + sends.len() as u32 {
                    remove(p, sends[(id - DELETE - 1) as usize].0);
                    return Choice::Edited;
                }
                for (k, (r, route)) in sends.iter().enumerate() {
                    let base = if one {
                        ROUTE_BASE
                    } else {
                        ROUTE_BASE + k as u32 * rmenu::ID_BLOCK
                    };
                    match rmenu::choice(id, route, base) {
                        Some(RouteChoice::Apply(pick, dst)) => {
                            crate::channel_routes::set_send_channels(p, *r, pick, dst);
                            return Choice::Edited;
                        }
                        Some(RouteChoice::TypeRange) => return Choice::TypeRange,
                        None => {}
                    }
                }
                Choice::Nothing
            }
        }
    }

    /// A range typed after "Range…" on `what`'s first route.
    pub fn typed_range(&mut self, p: &mut Project, what: &MenuFor, text: &str) -> bool {
        match what {
            MenuFor::Parent { track, route } => {
                let Some(pick) =
                    crate::channel_picks::channel_range_from_text(text, route.src_width)
                else {
                    return false;
                };
                let (pick, dst) = rmenu::typed(pick, route);
                p.set_track_parent_mapping(*track, pick.first, pick.count, dst, false);
                true
            }
            MenuFor::Cell { sends } => sends.first().is_some_and(|(r, route)| {
                crate::channel_routes::typed_send_range(p, *r, route, text)
            }),
        }
    }
}

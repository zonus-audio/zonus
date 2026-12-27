//! A track's send lists (the C++ `SendListView`): its sends, the sends into it, and its hardware
//! outputs. A row per send, each with its level and pan knobs, its tap, mute and phase switches
//! and a remove button, and a button that adds one. The S/R pad's halves open the first two; the
//! Routing panel shows all three.
//!
//! A row edits the send on its SOURCE: for a receive, that is another track's send. A hardware
//! output is a send to an output bus, edited by its own verbs. A held knob is heard through the
//! engine's live sends (`live`) and written on the release.
//!
//! A send whose source or destination is wider than stereo, or that was mapped, has a channel cell
//! ("3/4→1/2") left of its level knob; it opens the route menu (`route_menu`) for that send.

use zonus_box::Uuid;
use zonus_model::project::{Project, TrackSend};
use zonus_model::{sendedit, sendroute};

use crate::channel_picks::span_label;
use crate::channel_routes::{self as routes, SendRef};
use crate::geometry::Rect;
use crate::menu_rows::{MenuRow, item_if};
use crate::route_menu::{self as rmenu, Route, RouteChoice};
use crate::send_level;
use crate::strip_math::gain_db_label;

pub const WIDTH: i32 = 340;
pub const ROW_H: i32 = 30;
pub const GAP: i32 = 2;
pub const ADD_H: i32 = 26;
pub const ADD_W: i32 = 96;
/// Vertical travel of a knob drag from one end to the other.
const DRAG_PIXELS: i32 = 120;

/// + the track's index in the project.
const ADD_BASE: u32 = 0xF430_0000;
/// The channel cell's route menu.
const CHANNEL_BASE: u32 = 0xF431_0000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListKind {
    #[default]
    Sends,
    Receives,
    /// Sends to the machine's output busses (C++ `HardwareOut`).
    Hardware,
}

/// A row's cells, right to left as C++ lays them out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowRects {
    pub row: Rect,
    pub name: Rect,
    pub level: Rect,
    pub db: Rect,
    pub pan: Rect,
    pub tap: Rect,
    pub mute: Rect,
    pub phase: Rect,
    pub remove: Rect,
    /// Which channels the send carries; empty when the row shows none.
    pub chan: Rect,
}

impl RowRects {
    fn of(row: Rect, channels: bool) -> Self {
        let sq = |k: Rect| {
            let s = k.w.min(k.h);
            Rect::new(k.x + (k.w - s) / 2, k.y + (k.h - s) / 2, s, s)
        };
        let mut x = row.reduced(0, 3);
        let mut cut = |w: i32, gap: i32| {
            let c = x.cut_right(w);
            x.cut_right(gap);
            c
        };
        let remove = cut(24, 3);
        let phase = cut(24, 2);
        let mute = cut(24, 3);
        let tap = cut(44, 5);
        let pan = sq(cut(26, 4));
        let db = cut(40, 2);
        let level = sq(cut(26, 6));
        let chan = if channels {
            cut(58, 4)
        } else {
            Rect::default()
        };
        Self {
            row,
            chan,
            name: x,
            level,
            db,
            pan,
            tap,
            mute,
            phase,
            remove,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SendRow {
    /// The track whose send this row edits (the source, for a receive) and its index there.
    pub owner: Uuid,
    pub index: i32,
    /// "→ Reverb", or "← Vocals" for a receive.
    pub name: String,
    pub send: TrackSend,
    pub rects: RowRects,
    /// The channel cell, when the row shows one.
    pub channels: Option<RowChannels>,
}

/// A row's channel cell: what it reads, lit when mapped, and the route its menu edits.
#[derive(Clone, Debug, PartialEq)]
pub struct RowChannels {
    /// "3/4→1/2", as the render reads the mapping.
    pub label: String,
    pub mapped: bool,
    pub send: SendRef,
    pub route: Route,
}

/// What a choice from a channel cell's menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelChoice {
    Edited,
    /// "Range…": the range is typed first (`typed_range`).
    TypeRange,
    Nothing,
}

/// Row `r`'s channel cell (C++ `rowShowsChannels`): a source or destination wider than stereo, or
/// a mapping; never for a hardware send to a bus not bound on this machine.
fn channels_of(p: &Project, r: SendRef) -> Option<RowChannels> {
    let exists = if r.hw {
        r.index < p.hw_sends(r.track).len()
    } else {
        r.index < p.sends(r.track).len()
    };
    if !exists {
        return None;
    }
    let layout = p.output_bus_layout();
    let route = routes::send_route(p, r, &|bus| {
        layout.iter().find(|b| b.name == bus).map_or(0, |b| b.width)
    });
    if r.hw && route.dst_width <= 0 {
        return None;
    }
    let mapped = routes::is_mapped(&route);
    if route.src_width <= 2 && route.dst_width <= 2 && !mapped {
        return None;
    }
    Some(RowChannels {
        label: span_label(routes::send_span_of(r, &route), route.dst_width),
        mapped,
        send: r,
        route,
    })
}

/// A knob held: the value it shows until the release commits it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    row: usize,
    pan: bool,
    start_y: i32,
    start: f32,
    value: f32,
}

/// What a press did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// The document changed: the list and the engine follow.
    Edited,
    /// A knob is held.
    Drag,
    /// The add button: its menu opens.
    Add,
    /// A row's channel cell: its route menu opens (`channel_menu`).
    Channels(usize),
    Nothing,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendList {
    pub track: Uuid,
    pub kind: ListKind,
    pub rows: Vec<SendRow>,
    pub add: Rect,
    drag: Option<Drag>,
    /// The row whose channel cell opened the menu; none for the add button's.
    menu_row: Option<usize>,
}

/// "pre-fader", "pre-FX", "post" (C++ `sends::tapLabel`, full).
pub fn tap_label(tap: i32) -> &'static str {
    match tap {
        1 => "pre-fader",
        2 => "pre-FX",
        _ => "post",
    }
}

impl SendList {
    /// The list of `kind` on `track`, as the document has it now, `WIDTH` wide (the S/R popup's).
    pub fn of(p: &Project, track: Uuid, kind: ListKind) -> Self {
        Self::of_width(p, track, kind, WIDTH)
    }

    /// As `of`, `width` wide: the Routing panel's lists fill the panel, the name taking what the
    /// cells on the right leave.
    pub fn of_width(p: &Project, track: Uuid, kind: ListKind, width: i32) -> Self {
        let name = |t: Uuid| {
            if p.track_box(t).is_some() {
                p.track_name(t)
            } else {
                "(missing)".to_string()
            }
        };
        let mut rows: Vec<(Uuid, i32, String, TrackSend)> = Vec::new();
        match kind {
            ListKind::Sends => {
                for (i, s) in p.sends(track).into_iter().enumerate() {
                    rows.push((track, i as i32, format!("\u{2192} {}", name(s.target)), s));
                }
            }
            ListKind::Hardware => {
                for (i, h) in p.hw_sends(track).into_iter().enumerate() {
                    let send = TrackSend {
                        target: Uuid::nil(),
                        gain: h.gain,
                        pan: h.pan,
                        tap: h.tap,
                        mute: h.mute,
                        phase: h.phase,
                        src_first: h.src_first,
                        src_count: h.src_count,
                        dst_first: h.dst_first,
                    };
                    rows.push((track, i as i32, format!("\u{21d2} {}", h.bus), send));
                }
            }
            ListKind::Receives => {
                for src in p.tracks().into_iter().filter(|&t| t != track) {
                    for (i, s) in p.sends(src).into_iter().enumerate() {
                        if s.target == track {
                            rows.push((src, i as i32, format!("\u{2190} {}", name(src)), s));
                        }
                    }
                }
            }
        }
        let hw = kind == ListKind::Hardware;
        let mut y = 0;
        let rows = rows
            .into_iter()
            .map(|(owner, index, name, send)| {
                let r = Rect::new(0, y, width, ROW_H);
                y += ROW_H + GAP;
                let channels = channels_of(
                    p,
                    SendRef {
                        hw,
                        track: owner,
                        index: index as usize,
                    },
                );
                SendRow {
                    owner,
                    index,
                    name,
                    send,
                    rects: RowRects::of(r, channels.is_some()),
                    channels,
                }
            })
            .collect();
        Self {
            track,
            kind,
            rows,
            add: Rect::new(0, y, ADD_W, ADD_H),
            drag: None,
            menu_row: None,
        }
    }

    /// The rows and the add button (C++ `preferredHeight`).
    pub fn height(&self) -> i32 {
        self.rows.len() as i32 * (ROW_H + GAP) + ADD_H + 4
    }

    pub fn add_label(&self) -> &'static str {
        match self.kind {
            ListKind::Sends => "+ Send",
            ListKind::Receives => "+ Receive",
            ListKind::Hardware => "+ Output",
        }
    }

    /// A row's level and pan as shown: a held knob's value until it is let go.
    pub fn shown(&self, row: usize) -> (f32, f32) {
        let s = &self.rows[row].send;
        match self.drag {
            Some(d) if d.row == row && d.pan => (s.gain, d.value),
            Some(d) if d.row == row => (d.value, s.pan),
            _ => (s.gain, s.pan),
        }
    }

    /// A row's level as its knob shows it (0..1) and its dB.
    pub fn level(&self, row: usize) -> (f32, String) {
        let g = self.shown(row).0;
        (send_level::to_proportion(g), gain_db_label(g))
    }

    /// A press at (x, y) in the list. `reset` (⌘, or a knob's second click) puts a knob back:
    /// unity, or the centre.
    pub fn press(&mut self, p: &mut Project, x: i32, y: i32, reset: bool) -> Press {
        if self.add.contains(x, y) {
            self.menu_row = None;
            return Press::Add;
        }
        let Some(i) = self.rows.iter().position(|r| r.rects.row.contains(x, y)) else {
            return Press::Nothing;
        };
        let (t, idx, s, r) = {
            let r = &self.rows[i];
            (r.owner, r.index, r.send.clone(), r.rects)
        };
        let hw = self.kind == ListKind::Hardware;
        let edited = if r.chan.contains(x, y) {
            self.menu_row = Some(i);
            return Press::Channels(i);
        } else if r.tap.contains(x, y) {
            if hw {
                p.set_hw_send_tap(t, idx, (s.tap + 1) % 3);
            } else {
                p.set_send_tap(t, idx, (s.tap + 1) % 3);
            }
            true
        } else if r.mute.contains(x, y) {
            if hw {
                p.set_hw_send_mute(t, idx, !s.mute);
                true
            } else {
                sendedit::commit_mute(p, t, idx, !s.mute)
            }
        } else if r.phase.contains(x, y) {
            if hw {
                p.set_hw_send_phase(t, idx, !s.phase);
            } else {
                p.set_send_phase(t, idx, !s.phase);
            }
            true
        } else if r.remove.contains(x, y) {
            if hw {
                p.remove_hw_send(t, idx);
            } else {
                p.remove_send(t, idx);
            }
            true
        } else if r.level.contains(x, y) || r.pan.contains(x, y) {
            let pan = r.pan.contains(x, y);
            if reset {
                self.commit(p, i, pan, if pan { 0.0 } else { 1.0 })
            } else {
                let start = if pan { s.pan } else { s.gain };
                self.drag = Some(Drag {
                    row: i,
                    pan,
                    start_y: y,
                    start,
                    value: start,
                });
                return Press::Drag;
            }
        } else {
            return Press::Nothing;
        };
        if edited {
            Press::Edited
        } else {
            Press::Nothing
        }
    }

    /// The held knob follows the pointer: 120 px a sweep, upwards.
    pub fn drag_to(&mut self, y: i32) {
        if let Some(d) = self.drag.as_mut() {
            let up = d.start_y - y;
            d.value = if d.pan {
                crate::strip_math::dragged_pan(d.start, up as f32, DRAG_PIXELS as f32)
            } else {
                send_level::dragged_knob(d.start, up, DRAG_PIXELS)
            };
        }
    }

    /// The knob let go: its value committed as one undo step. True when it was.
    pub fn release(&mut self, p: &mut Project) -> bool {
        let Some(d) = self.drag.take() else {
            return false;
        };
        d.value != d.start && self.commit(p, d.row, d.pan, d.value)
    }

    /// Row `row`'s level or pan written, one undo step, by its kind's verb.
    fn commit(&self, p: &mut Project, row: usize, pan: bool, value: f32) -> bool {
        let Some(r) = self.rows.get(row) else {
            return false;
        };
        match (self.kind == ListKind::Hardware, pan) {
            (true, true) => p.set_hw_send_pan(r.owner, r.index, value),
            (true, false) => p.set_hw_send_gain(r.owner, r.index, value),
            (false, true) => return sendedit::commit_pan(p, r.owner, r.index, value),
            (false, false) => return sendedit::commit_gain(p, r.owner, r.index, value),
        }
        true
    }

    /// Row `row`'s channel cell's menu: which channels leave and where they land.
    pub fn channel_menu(&self, row: usize) -> Vec<MenuRow> {
        self.rows
            .get(row)
            .and_then(|r| r.channels.as_ref())
            .map_or_else(Vec::new, |c| rmenu::rows(&c.route, CHANNEL_BASE))
    }

    /// What the open menu stands under: the channel cell that opened it, else the add button.
    pub fn menu_anchor(&self) -> Rect {
        self.menu_row
            .and_then(|i| self.rows.get(i))
            .map_or(self.add, |r| r.rects.chan)
    }

    /// The channel cell whose menu is open: its send and route.
    pub fn menu_channels(&self) -> Option<&RowChannels> {
        self.menu_row
            .and_then(|i| self.rows.get(i))
            .and_then(|r| r.channels.as_ref())
    }

    /// Whether `id` is a channel menu's (else the add button's).
    pub fn is_channel_item(id: u32) -> bool {
        (CHANNEL_BASE..CHANNEL_BASE + rmenu::ID_BLOCK).contains(&id)
    }

    /// A choice `id` from the open channel menu (`Press::Channels`), carried out: one undo step.
    pub fn channel_choice(&self, p: &mut Project, id: u32) -> ChannelChoice {
        let Some(c) = self.menu_channels() else {
            return ChannelChoice::Nothing;
        };
        match rmenu::choice(id, &c.route, CHANNEL_BASE) {
            Some(RouteChoice::Apply(pick, dst)) => {
                routes::set_send_channels(p, c.send, pick, dst);
                ChannelChoice::Edited
            }
            Some(RouteChoice::TypeRange) => ChannelChoice::TypeRange,
            None => ChannelChoice::Nothing,
        }
    }

    /// The output menu of a hardware list: every bus of `busses` this track does not output to yet
    /// (one send per bus), or a disabled line saying where to add one.
    pub fn add_output_menu(&self, p: &Project, busses: &[String]) -> Vec<MenuRow> {
        if busses.is_empty() {
            return vec![item_if(
                0,
                "(no output busses - add them in Audio Settings)",
                false,
            )];
        }
        let taken = p.hw_send_buses(self.track);
        busses
            .iter()
            .enumerate()
            .filter(|(_, b)| !taken.contains(b))
            .map(|(i, b)| item_if(ADD_BASE + i as u32, &format!("Output to {b}"), true))
            .collect()
    }

    /// A choice from `add_output_menu`: the send to that bus. True when one was added.
    pub fn add_output(&self, p: &mut Project, id: u32, busses: &[String]) -> bool {
        let Some(bus) = id
            .checked_sub(ADD_BASE)
            .and_then(|i| busses.get(i as usize))
        else {
            return false;
        };
        if p.hw_send_buses(self.track).contains(bus) {
            return false;
        }
        p.add_hw_send(self.track, bus, 1.0, false, 0.0, Default::default());
        true
    }

    /// The held knob's send and value while it has moved, for the engine to hear before the
    /// release commits it: the send's track, its index, whether it is the pan, the value.
    pub fn live(&self) -> Option<(Uuid, usize, bool, f32)> {
        let d = self.drag.as_ref().filter(|d| d.value != d.start)?;
        let r = self.rows.get(d.row)?;
        Some((r.owner, r.index as usize, d.pan, d.value))
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The add button's menu: every track a send could go to (or come from), one that cannot now
    /// greyed with the reason -- the verdict a dragged cable gets; one that never can is left out.
    pub fn add_menu(&self, p: &Project) -> Vec<MenuRow> {
        p.tracks()
            .into_iter()
            .enumerate()
            .filter_map(|(i, other)| {
                let (src, dst) = self.ends(other);
                let v = sendroute::check(p, src, dst);
                if !sendroute::worth_listing(v) {
                    return None;
                }
                let verb = match self.kind {
                    ListKind::Receives => "Receive from",
                    _ => "Send to",
                };
                let ok = v == sendroute::Verdict::Ok;
                let mut label = format!("{verb} {}", p.track_name(other));
                if !ok {
                    label = format!("{label}  ({})", sendroute::reason(v));
                }
                Some(item_if(ADD_BASE + i as u32, &label, ok))
            })
            .collect()
    }

    /// A choice from `add_menu`: the send, checked again (the project may have moved). True when
    /// one was added.
    pub fn add(&self, p: &mut Project, id: u32) -> bool {
        let Some(other) = id
            .checked_sub(ADD_BASE)
            .and_then(|i| p.tracks().get(i as usize).copied())
        else {
            return false;
        };
        let (src, dst) = self.ends(other);
        sendroute::add_if_allowed(p, src, dst, false) >= 0
    }

    fn ends(&self, other: Uuid) -> (Uuid, Uuid) {
        match self.kind {
            ListKind::Receives => (other, self.track),
            _ => (self.track, other),
        }
    }
}

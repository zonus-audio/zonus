//! The piano roll's state beside the document (the C++ `PianoRollPanel`'s members and its
//! non-drawing verbs): which MIDI clip it shows -- the arrangement's selected one --, its notes,
//! window and loop as last read, the view, the grid and swing, the lane, the edit cursor and the
//! selection; where its parts are; the scroll extent with its lead-in, and the wheel.
//!
//! What a note is on screen and what an edit does are `midi_editor`'s; what the roll draws is
//! `piano_roll_scene`'s.

use zonus_box::Uuid;
use zonus_model::midi_clip::Note;
use zonus_model::project::Project;
use zonus_model::tempo_map::PPQN;

use crate::geometry::Rect;
use crate::midi_editor::{PianoRollView, Selection};
use crate::midi_event_list::Lists;
use crate::midi_lane::Spec;

const PQ: i64 = PPQN as i64;

/// The header strip of controls (`resized`'s 24 px).
pub const HEADER_H: i32 = 24;
/// The piano strip down the left: 56 for the keys and a 3 px seam.
pub const KEY_GUTTER: i32 = 59;
pub const KEYS_W: i32 = 56;
/// The lane under the grid: velocity, or one controller.
pub const LANE_H: i32 = 74;
pub const SCROLL_H: i32 = 10;
/// Empty space kept reachable before the earliest content: four bars of 4/4, enough to write a
/// pickup into, short enough that the bar still says where you are.
pub const LEAD_IN_TICKS: i64 = 16 * PQ;

/// The grid divisions offered, by name and ticks (C++ `gridBox`): sixteenths by default, what a
/// drum part wants.
pub const GRIDS: [(&str, i64); 6] = [
    ("1/4", PQ),
    ("1/8", PQ / 2),
    ("1/8 triplet", PQ / 3),
    ("1/16", PQ / 4),
    ("1/16 triplet", PQ / 6),
    ("1/32", PQ / 8),
];
pub const DEFAULT_GRID: usize = 3;

/// The swing offered (C++ `swingBox`); the triplet is the real 2/3, not 0.66.
pub const SWINGS: [(&str, f64); 5] = [
    ("Straight", 0.5),
    ("54%", 0.54),
    ("58%", 0.58),
    ("62%", 0.62),
    ("66%  (triplet)", 2.0 / 3.0),
];

/// Where the roll's parts are, in the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Areas {
    pub header: Rect,
    pub keys: Rect,
    pub grid: Rect,
    pub lane: Rect,
    /// The lane picker, in the lane's own gutter.
    pub lane_button: Rect,
    pub scroll: Rect,
}

/// What a turn of the wheel asks of the roll (the keymap's wheel roles, resolved by the app).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RollWheel {
    /// Rows taller (up) or shorter.
    ZoomRows { up: bool },
    /// Time zoomed in (up) or out, about the tick under `x` (grid coordinates).
    ZoomTime { up: bool, x: f64 },
    /// Sideways by this many ticks.
    Time(i64),
    /// Up (positive) or down by this many rows.
    Pitch(i32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PianoRoll {
    /// The MIDI clip shown; nil shows "No MIDI clip selected", never an empty grid.
    pub clip: Uuid,
    pub view: PianoRollView,
    pub grid: usize,
    pub swing: usize,
    pub lane: Spec,
    /// The clip's notes, events, window and loop unit as last read (`refresh`).
    pub lists: Lists,
    pub window: (i64, i64),
    pub loop_ticks: i64,
    /// Where a paste lands and a split cuts.
    pub edit_cursor: i64,
    pub selection: Selection,
    /// The key the strip or an audition sounds, for the key to light.
    pub sounding: Option<i32>,
    pub areas: Areas,
    /// The header's switches: snap to the grid, to other notes; a new note's velocity.
    pub snap_grid: bool,
    pub snap_notes: bool,
    pub new_velocity: i32,
    /// What the last note written looked like: the copy-length role makes another just like it.
    pub last_note: Note,
    /// Cut and copied notes, rebased to start at 0: working state, never saved.
    pub clipboard: Vec<Note>,
    /// A press under way (`piano_roll_edit`).
    pub gesture: Option<crate::piano_roll_edit::Gesture>,
}

impl Default for PianoRoll {
    fn default() -> Self {
        Self {
            clip: Uuid::nil(),
            view: PianoRollView::default(),
            grid: DEFAULT_GRID,
            swing: 0,
            lane: Spec::default(),
            lists: Lists::default(),
            window: (0, 0),
            loop_ticks: 0,
            edit_cursor: 0,
            selection: Vec::new(),
            sounding: None,
            areas: Areas::default(),
            snap_grid: true,
            snap_notes: false,
            new_velocity: 100,
            last_note: Note {
                start_tick: 0,
                length_ticks: PQ / 4,
                note_number: 60,
                velocity: 100,
                channel: 1,
            },
            clipboard: Vec::new(),
            gesture: None,
        }
    }
}

impl PianoRoll {
    pub fn grid_ticks(&self) -> i64 {
        GRIDS[self.grid.min(GRIDS.len() - 1)].1
    }

    pub fn swing_amount(&self) -> f64 {
        SWINGS[self.swing.min(SWINGS.len() - 1)].1
    }

    pub fn notes(&self) -> &[Note] {
        &self.lists.notes
    }

    /// Follows the arrangement's selection (C++ `changeListenerCallback`): the first selected clip
    /// that is a MIDI clip is the one shown. A selection with none keeps the clip shown. True when
    /// the clip changed.
    pub fn follow(&mut self, p: &Project, selected: &[Uuid]) -> bool {
        let Some(id) = selected.iter().copied().find(|c| p.midi_clip(*c).is_some()) else {
            return false;
        };
        if id == self.clip {
            return false;
        }
        self.set_clip(p, id);
        true
    }

    /// Shows `clip`: its notes and window read, nothing selected, and the view framing them.
    pub fn set_clip(&mut self, p: &Project, clip: Uuid) {
        self.clip = clip;
        self.selection.clear();
        self.gesture = None;
        self.sounding = None;
        self.refresh(p);
        let (mut lo, mut hi) = self.window;
        for n in self.notes() {
            lo = lo.min(n.start_tick);
            hi = hi.max(n.end_tick());
        }
        self.view.first_tick = lo;
        self.view.tick_span = PQ.max(hi - lo);
        self.view.clamp_span(self.grid_ticks());
        self.view.clamp_rows();
        self.clamp_scroll();
    }

    /// Reads the clip again -- its notes AND its window: a trim happens in the arrangement and
    /// leaves the selection alone, so this is how the roll sees it. A clip gone shows nothing.
    pub fn refresh(&mut self, p: &Project) {
        let Some(c) = p.midi_clip(self.clip) else {
            *self = Self {
                view: self.view,
                grid: self.grid,
                swing: self.swing,
                lane: self.lane,
                areas: self.areas,
                snap_grid: self.snap_grid,
                snap_notes: self.snap_notes,
                new_velocity: self.new_velocity,
                clipboard: std::mem::take(&mut self.clipboard),
                ..Self::default()
            };
            return;
        };
        self.lists = Lists::from_clip(&c);
        self.window = (c.window_offset_tick, c.window_end_tick());
        self.loop_ticks = c.loop_length_ticks;
        let n = self.lists.notes.len();
        self.selection.retain(|i| *i < n);
    }

    /// Lays the parts out in a panel `w` x `h` (C++ `resized`).
    pub fn layout(&mut self, w: i32, h: i32) {
        let mut area = Rect::new(0, 0, w, h);
        let header = area.cut_top(HEADER_H);
        let keys = area.cut_left(KEY_GUTTER);
        let scroll = area.cut_bottom(SCROLL_H);
        let lane = area.cut_bottom(LANE_H);
        let lane_button = Rect::new(keys.x + 2, lane.y + 3, KEY_GUTTER - 4, 20);
        self.areas = Areas {
            header,
            keys: Rect::new(keys.x, area.y, KEYS_W, area.h),
            grid: area,
            lane,
            lane_button,
            scroll,
        };
        self.view.width_px = area.w.max(0);
        self.view.height_px = area.h.max(0);
        self.view.clamp_rows();
        self.view.clamp_span(self.grid_ticks());
        self.clamp_scroll();
    }

    /// The earliest and latest tick worth scrolling to: the window, the notes, and the lead-in
    /// before the earliest -- the only way to reach a place before the content's origin.
    pub fn scroll_extent(&self) -> (i64, i64) {
        let mut lo = self.window.0.min(0);
        let mut hi = self.window.1.max(PQ);
        for n in self.notes() {
            lo = lo.min(n.start_tick);
            hi = hi.max(n.end_tick());
        }
        (lo - LEAD_IN_TICKS, hi + LEAD_IN_TICKS)
    }

    /// The scroll bar's range and where the view is in it: (total start, total end, view start,
    /// view span).
    pub fn scroll_range(&self) -> (i64, i64, i64, i64) {
        let (lo, hi) = self.scroll_extent();
        let v = &self.view;
        (
            lo.min(v.first_tick),
            hi.max(v.first_tick + v.tick_span),
            v.first_tick,
            v.tick_span,
        )
    }

    pub fn clamp_scroll(&mut self) {
        let (lo, hi) = self.scroll_extent();
        let top = lo.max(hi - self.view.tick_span);
        self.view.first_tick = self.view.first_tick.clamp(lo, top);
    }

    /// The scroll bar moved to `first`.
    pub fn scroll_to(&mut self, first: i64) {
        self.view.first_tick = first;
    }

    /// A turn of the wheel (C++ `mouseWheelMove`).
    pub fn wheel(&mut self, w: RollWheel) {
        match w {
            RollWheel::ZoomRows { up } => self.view.zoom_rows(if up { 0.8 } else { 1.25 }),
            RollWheel::ZoomTime { up, x } => {
                let v = &mut self.view;
                let anchor = v.x_to_tick(x);
                let frac = if v.tick_span > 0 {
                    (anchor - v.first_tick) as f64 / v.tick_span as f64
                } else {
                    0.0
                };
                let factor = if up { 0.8 } else { 1.25 };
                v.tick_span = (v.tick_span as f64 * factor).clamp(240.0, 200.0 * PQ as f64) as i64;
                v.clamp_span(GRIDS[self.grid.min(GRIDS.len() - 1)].1);
                v.first_tick = anchor - (frac * v.tick_span as f64) as i64;
                self.clamp_scroll();
            }
            RollWheel::Time(dt) => {
                self.view.first_tick += dt;
                self.clamp_scroll();
            }
            RollWheel::Pitch(rows) => {
                let v = &mut self.view;
                let span = v.highest_note - v.lowest_note;
                v.lowest_note = (v.lowest_note + rows).clamp(0, 127 - span);
                v.highest_note = v.lowest_note + span;
            }
        }
    }

    /// A new grid division: it also sets the horizontal zoom's limits (C++ `setGridDivision`).
    pub fn set_grid(&mut self, index: usize) {
        self.grid = index.min(GRIDS.len() - 1);
        self.view.clamp_span(self.grid_ticks());
        self.clamp_scroll();
    }

    /// The track playing the clip, for the audition.
    pub fn track(&self, p: &Project) -> Option<Uuid> {
        let t = p.track_of_midi_clip(self.clip);
        (!t.is_nil()).then_some(t)
    }
}

const LANE_BASE: u32 = 0xF500_0000;
/// "All Controllers": CC n is `LANE_CC + n`.
const LANE_CC: u32 = LANE_BASE + 1000;

/// The lane picker's menu (C++ `showLaneMenu`): the quick lanes ticked, then every controller
/// 0..127 under "All Controllers", sixteen to a group -- the quick picks are a shortlist.
pub fn lane_menu(current: &Spec) -> Vec<crate::menu_rows::MenuRow> {
    use crate::menu_rows::{MenuRow, ticked};
    use crate::midi_lane::{LaneKind, controller_name, default_lanes, lane_name};
    let same =
        |a: &Spec, b: &Spec| a.kind == b.kind && (a.kind != LaneKind::Controller || a.cc == b.cc);
    let mut rows: Vec<MenuRow> = default_lanes()
        .iter()
        .enumerate()
        .map(|(i, s)| ticked(LANE_BASE + 1 + i as u32, &lane_name(s), same(s, current)))
        .collect();
    let groups = (0..128)
        .step_by(16)
        .map(|base| MenuRow::Submenu {
            title: format!("CC {base}\u{2013}{}", base + 15),
            rows: (base..base + 16)
                .map(|cc| {
                    let on = current.kind == LaneKind::Controller && current.cc == cc;
                    ticked(LANE_CC + cc as u32, &controller_name(cc), on)
                })
                .collect(),
        })
        .collect();
    rows.push(MenuRow::Separator);
    rows.push(MenuRow::Submenu {
        title: "All Controllers".into(),
        rows: groups,
    });
    rows
}

/// The lane a choice `id` from `lane_menu` picks.
pub fn lane_choice(id: u32) -> Option<Spec> {
    use crate::midi_lane::{LaneKind, default_lanes};
    if (LANE_CC..LANE_CC + 128).contains(&id) {
        return Some(Spec::new(LaneKind::Controller, (id - LANE_CC) as i32));
    }
    let i = id.checked_sub(LANE_BASE + 1)? as usize;
    default_lanes().get(i).copied()
}

impl PianoRoll {
    /// What a turn of the wheel asks (`w`, resolved from the keymap's roles: ⌥ the rows, ⌘ the
    /// time, ⇧ sideways), `dy` the turn's own vertical amount, at panel `x`: a vertical turn moves
    /// the pitch -- a line a row, pixels by the rows' height --, a sideways one the time, by the
    /// pixels' ticks or a tenth of the view a line. Up zooms in.
    pub fn wheel_of(
        &self,
        w: crate::gestures::Wheel,
        dy: f32,
        x: f32,
        lines: bool,
    ) -> Option<RollWheel> {
        use crate::gestures::Wheel;
        let up = dy > 0.0;
        match w {
            Wheel::ZoomV => Some(RollWheel::ZoomRows { up }),
            Wheel::ZoomH => Some(RollWheel::ZoomTime {
                up,
                x: f64::from(x) - f64::from(self.areas.grid.x),
            }),
            Wheel::Scroll { dx, dy } if dx.abs() > dy.abs() => {
                let ticks = if lines {
                    f64::from(dx) * self.view.tick_span as f64 / 10.0
                } else {
                    let per = self.view.px_per_tick();
                    if per <= 0.0 {
                        return None;
                    }
                    f64::from(dx) / per
                };
                Some(RollWheel::Time(-(ticks.round() as i64)))
            }
            Wheel::Scroll { dy, .. } => {
                let rows = if lines {
                    dy.round()
                } else {
                    let h = self.view.note_height_px() as f32;
                    if h <= 0.0 {
                        return None;
                    }
                    (dy / h).round()
                };
                (rows != 0.0).then_some(RollWheel::Pitch(rows as i32))
            }
        }
    }
}

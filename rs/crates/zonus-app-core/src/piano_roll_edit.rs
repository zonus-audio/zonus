//! The piano roll's editing (the C++ `PianoRollPanelMouse.cpp` and `PianoRollPanel`'s verbs): a
//! press on the key strip plays it; in the lane it sets velocities or draws and erases a
//! controller; on the grid it draws a note, selects, moves, resizes from either edge (moving the
//! line two butted notes share), or drags a velocity; the marquee; the note verbs, the grid's menu
//! and the keys. A drag changes a PREVIEW, and the release is one edit -- the app writes it as one
//! undo step (`commit_notes`, `commit_lists`).
//!
//! Which gesture a press is comes from the keymap's roles, resolved by the app (`RollMods`).

use zonus_box::Uuid;
use zonus_model::midi_clip::{ClipEvent, Note};
use zonus_model::project::Project;

use crate::command_state::MidiEditorFacts;
use crate::menu_rows::{MenuRow, item, item_if};
use crate::midi_editor::{
    self as me, Edit, HumanizeOptions, Selection, SnapOptions, hit_test, is_selected, marks,
    sort_carrying_selection, velocity_line_grab, velocity_line_is_grabbable, velocity_line_y,
};
use crate::midi_event_list::Lists;
use crate::midi_lane::{remove_at, set_value_at};
use crate::piano_roll::{GRIDS, PianoRoll, SWINGS};
use crate::piano_roll_scene::{FRect, hit_velocity, lane_value_at, lane_y_for, velocity_marks};

/// What the modifiers held on a press mean, from the keymap's roles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RollMods {
    /// `pianoRoll.marquee` (⇧): a note's selection toggled; on empty grid, a marquee.
    pub marquee: bool,
    /// `pianoRoll.velocity` (⌥): a drag on a note sets velocities, relative to where it began.
    pub velocity: bool,
    /// `pianoRoll.copyLength` (⌘): a click on empty grid writes the last note again, as it was.
    pub copy_length: bool,
    /// `pianoRoll.deleteNote` (⌘): a right-click on a note deletes it.
    pub delete_note: bool,
    /// `pianoRoll.erase` (⌥): in the lane, a drag removes controller points.
    pub erase: bool,
}

/// A drag on the grid that started on a note or drew one.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteDrag {
    note: usize,
    is_new: bool,
    /// A note being drawn: sideways is its length, up and down its pitch.
    draw: bool,
    /// On the velocity line: the first real movement decides, vertical the velocity, sideways
    /// the note.
    line_pending: bool,
    velocity: bool,
    resize_right: bool,
    resize_left: bool,
    /// The two notes sharing the boundary dragged.
    roll: Option<(usize, usize)>,
    from: (f64, f64),
    grab_offset: i64,
    from_velocity_y: f64,
    origin: Vec<Note>,
    preview: Vec<Note>,
    moved: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    /// The key strip played: an instrument, not an edit.
    KeyStrip,
    /// A controller edit in the lane.
    Lane {
        lists: Lists,
        changed: bool,
        erase: bool,
    },
    /// A note's velocity handle grabbed in the lane.
    Velocity {
        note: usize,
        from_y: f32,
        selection: Selection,
        origin: Vec<Note>,
        preview: Vec<Note>,
    },
    /// The marquee, in the grid's pixels.
    Marquee {
        from: (f64, f64),
        to: (f64, f64),
    },
    Note(Box<NoteDrag>),
}

/// What a press or a move asks the app to do beside redrawing.
#[derive(Clone, Debug, PartialEq)]
pub enum RollOutcome {
    Nothing,
    /// Sound this note on the clip's track (note, velocity, channel).
    Audition(i32, i32, i32),
    /// The grid's menu, at the press.
    Menu,
    /// The notes to write, one undo step.
    Write(Vec<Note>),
    /// The notes and controllers to write (a lane gesture), one undo step.
    WriteLists(Lists),
}

/// The ids of the grid's menu.
const MENU: u32 = 0xF510_0000;
const QUANTISE: u32 = MENU + 10;
const TRANSPOSE: u32 = MENU + 20;
const LEGATO: u32 = MENU + 30;
const SELECT_ALL: u32 = MENU + 40;
const DELETE: u32 = MENU + 41;
const QUANTISE_ENDS: u32 = MENU + 50;
const HUMANISE: u32 = MENU + 60;
const STRENGTHS: [f64; 4] = [1.0, 0.75, 0.5, 0.25];
const SEMITONES: [i32; 4] = [12, 1, -1, -12];

impl PianoRoll {
    /// The snap the switches and the zoom ask for: note edges attract within 8 px.
    pub fn snap_options(&self) -> SnapOptions {
        let per = self.view.px_per_tick();
        SnapOptions {
            to_grid: self.snap_grid,
            to_notes: self.snap_notes,
            division_ticks: self.grid_ticks(),
            swing: self.swing_amount(),
            tolerance_ticks: if per > 0.0 {
                (8.0 / per).round() as i64
            } else {
                self.grid_ticks()
            },
        }
    }

    /// The notes drawn now: a drag's preview, else the clip's.
    pub fn shown_notes(&self) -> &[Note] {
        match &self.gesture {
            Some(Gesture::Note(d)) => &d.preview,
            Some(Gesture::Velocity { preview, .. }) => preview,
            Some(Gesture::Lane { lists, .. }) => &lists.notes,
            _ => &self.lists.notes,
        }
    }

    /// The controller events to draw, including any lane edit in progress.
    pub fn shown_events(&self) -> &[ClipEvent] {
        match &self.gesture {
            Some(Gesture::Lane { lists, .. }) => &lists.events,
            _ => &self.lists.events,
        }
    }

    /// The marquee, in the panel's pixels, while one is dragged.
    pub fn marquee(&self) -> Option<FRect> {
        let Some(Gesture::Marquee { from, to }) = &self.gesture else {
            return None;
        };
        let g = self.areas.grid;
        let (x0, x1) = (from.0.min(to.0), from.0.max(to.0));
        let (y0, y1) = (from.1.min(to.1), from.1.max(to.1));
        Some(FRect::new(
            (g.x as f64 + x0) as f32,
            (g.y as f64 + y0) as f32,
            (x1 - x0) as f32,
            (y1 - y0) as f32,
        ))
    }

    fn lane_frect(&self) -> FRect {
        let l = self.areas.lane;
        FRect::new(l.x as f32, l.y as f32, l.w as f32, l.h as f32)
    }

    /// The key strip played at `y`: the row under it sounds.
    fn key_at(&self, y: f64) -> i32 {
        self.view.y_to_note(y - f64::from(self.areas.grid.y))
    }

    /// A press at panel (x, y), with the secondary button when `secondary`.
    pub fn press(&mut self, x: f64, y: f64, secondary: bool, m: RollMods) -> RollOutcome {
        let a = self.areas;
        if self.clip.is_nil() {
            return RollOutcome::Nothing;
        }
        if a.keys.contains(x as i32, y as i32) && !secondary {
            self.gesture = Some(Gesture::KeyStrip);
            let n = self.key_at(y);
            self.sounding = Some(n);
            return RollOutcome::Audition(n, self.new_velocity.clamp(1, 127), 1);
        }
        if a.lane.contains(x as i32, y as i32) {
            return self.lane_press(x, y, secondary, m);
        }
        if !a.grid.contains(x as i32, y as i32) {
            return RollOutcome::Nothing;
        }
        let (gx, gy) = (x - f64::from(a.grid.x), y - f64::from(a.grid.y));
        let notes = self.lists.notes.clone();
        let hit = hit_test(&notes, &self.view, gx, gy);
        self.edit_cursor =
            me::snap_tick(self.view.x_to_tick(gx), &notes, &self.snap_options(), &[]);
        if secondary {
            if m.delete_note {
                if let Some(h) = hit {
                    let e = me::delete_selected(notes, &[h]);
                    return self.apply(e);
                }
                return RollOutcome::Nothing;
            }
            if let Some(h) = hit
                && !is_selected(&self.selection, h)
            {
                self.selection = vec![h];
            }
            return RollOutcome::Menu;
        }
        if let Some(h) = hit {
            if m.marquee {
                if let Some(i) = self.selection.iter().position(|s| *s == h) {
                    self.selection.remove(i);
                } else {
                    self.selection.push(h);
                    self.selection.sort_unstable();
                }
                return RollOutcome::Nothing;
            }
            if !is_selected(&self.selection, h) {
                self.selection = vec![h];
            }
            let n = notes[h];
            let v = &self.view;
            let (start_x, end_x) = (v.tick_to_x(n.start_tick), v.tick_to_x(n.end_tick()));
            let width = n.length_ticks as f64 * v.px_per_tick();
            let zone = (width * 0.25).min(6.0);
            let row_h = v.note_height_px();
            let line_y = velocity_line_y(n.velocity, v.note_to_y(n.note_number), row_h);
            let line_pending = velocity_line_is_grabbable(row_h)
                && (gy - line_y).abs() <= velocity_line_grab(row_h);
            let velocity = m.velocity;
            let free = !velocity && !line_pending;
            let resize_right = free && (gx - end_x).abs() <= zone;
            let resize_left = free && !resize_right && (gx - start_x).abs() <= zone;
            let roll = if resize_right {
                me::butted_after(&notes, h).map(|r| (h, r))
            } else if resize_left {
                me::butted_before(&notes, h).map(|l| (l, h))
            } else {
                None
            };
            self.gesture = Some(Gesture::Note(Box::new(NoteDrag {
                note: h,
                is_new: false,
                draw: false,
                line_pending,
                velocity,
                resize_right,
                resize_left,
                roll,
                from: (gx, gy),
                grab_offset: n.start_tick - v.x_to_tick(gx),
                from_velocity_y: y,
                origin: notes.clone(),
                preview: notes,
                moved: false,
            })));
            self.sounding = Some(n.note_number);
            return RollOutcome::Audition(n.note_number, n.velocity, n.channel);
        }
        if m.marquee {
            self.selection.clear();
            self.gesture = Some(Gesture::Marquee {
                from: (gx, gy),
                to: (gx, gy),
            });
            return RollOutcome::Nothing;
        }
        // Empty grid: a note drawn where the press was, shaped by the drag.
        let mut n = Note {
            start_tick: self.edit_cursor,
            length_ticks: self.grid_ticks(),
            note_number: self.view.y_to_note(gy),
            velocity: self.new_velocity.clamp(1, 127),
            channel: 1,
        };
        if m.copy_length {
            n.length_ticks = self.last_note.length_ticks;
            n.velocity = self.last_note.velocity;
            n.channel = self.last_note.channel;
        }
        let mut preview = notes;
        preview.push(n);
        let index = preview.len() - 1;
        self.selection = vec![index];
        self.gesture = Some(Gesture::Note(Box::new(NoteDrag {
            note: index,
            is_new: true,
            draw: !m.copy_length,
            line_pending: false,
            velocity: false,
            resize_right: false,
            resize_left: false,
            roll: None,
            from: (gx, gy),
            grab_offset: 0,
            from_velocity_y: y,
            origin: preview.clone(),
            preview,
            moved: false,
        })));
        self.sounding = Some(n.note_number);
        RollOutcome::Audition(n.note_number, n.velocity, n.channel)
    }

    fn lane_press(&mut self, x: f64, y: f64, secondary: bool, m: RollMods) -> RollOutcome {
        if self.lane.is_note_property() {
            if secondary || m.erase {
                return RollOutcome::Nothing;
            }
            let lane = self.lane_frect();
            let Some(hit) = hit_velocity(lane, velocity_marks(self, lane), x as f32, y as f32)
            else {
                return RollOutcome::Nothing;
            };
            if !hit.picked {
                self.selection = vec![hit.note];
            }
            self.gesture = Some(Gesture::Velocity {
                note: hit.note,
                from_y: y as f32,
                selection: self.selection.clone(),
                origin: self.lists.notes.clone(),
                preview: self.lists.notes.clone(),
            });
            return RollOutcome::Nothing;
        }
        self.gesture = Some(Gesture::Lane {
            lists: self.lists.clone(),
            changed: false,
            erase: secondary || m.erase,
        });
        self.lane_drag(x, y)
    }

    fn velocity_drag(&mut self, y: f32) -> RollOutcome {
        let lane = self.lane_frect();
        let span = lane_y_for(lane, 0, 127) - lane_y_for(lane, 127, 127);
        let Some(Gesture::Velocity {
            note,
            from_y,
            selection,
            origin,
            preview,
        }) = self.gesture.as_mut()
        else {
            return RollOutcome::Nothing;
        };
        if *origin != self.lists.notes {
            return RollOutcome::Nothing;
        }
        let delta = (((*from_y - y) * 127.0 / span).round() as i32).clamp(-126, 126);
        let previous = preview[*note].velocity;
        *preview = me::nudge_velocity_of_selected(origin.clone(), selection, delta).notes;
        let n = preview[*note];
        if n.velocity == previous {
            RollOutcome::Nothing
        } else {
            RollOutcome::Audition(n.note_number, n.velocity, n.channel)
        }
    }

    /// Draw or erase a controller point at (x, y).
    fn lane_drag(&mut self, x: f64, y: f64) -> RollOutcome {
        let lane = self.lane_frect();
        let spec = self.lane;
        let tick = me::snap_tick(
            self.view.x_to_tick(x - f64::from(self.areas.lane.x)),
            &self.lists.notes,
            &self.snap_options(),
            &[],
        );
        let per = self.view.px_per_tick();
        let reach = if per > 0.0 {
            (6.0 / per).round() as i64
        } else {
            self.grid_ticks()
        };
        let Some(Gesture::Lane {
            lists,
            erase,
            changed,
        }) = self.gesture.take()
        else {
            return RollOutcome::Nothing;
        };
        let mut edited = lists.clone();
        let value = lane_value_at(lane, y as f32, spec.max_value());
        let did = if erase {
            remove_at(&mut edited, &spec, tick, reach)
        } else {
            set_value_at(&mut edited, &spec, tick, value, reach)
        };
        self.gesture = Some(Gesture::Lane {
            lists: if did { edited } else { lists },
            changed: changed || did,
            erase,
        });
        RollOutcome::Nothing
    }

    /// The pointer moved to panel (x, y) with the button down; `nudge` is the velocity role held
    /// (a velocity drag relative to where it began).
    pub fn drag(&mut self, x: f64, y: f64, nudge: bool) -> RollOutcome {
        let a = self.areas;
        let (gx, gy) = (x - f64::from(a.grid.x), y - f64::from(a.grid.y));
        match self.gesture.as_ref() {
            None => RollOutcome::Nothing,
            Some(Gesture::KeyStrip) => {
                let n = self.key_at(y);
                if self.sounding == Some(n) {
                    return RollOutcome::Nothing;
                }
                self.sounding = Some(n);
                RollOutcome::Audition(n, self.new_velocity.clamp(1, 127), 1)
            }
            Some(Gesture::Lane { .. }) => self.lane_drag(x, y),
            Some(Gesture::Velocity { .. }) => self.velocity_drag(y as f32),
            Some(Gesture::Marquee { from, .. }) => {
                let from = *from;
                self.selection =
                    me::notes_in_rect(&self.lists.notes, &self.view, from.0, from.1, gx, gy);
                self.gesture = Some(Gesture::Marquee { from, to: (gx, gy) });
                RollOutcome::Nothing
            }
            Some(Gesture::Note(_)) => self.note_drag(gx, gy, y, nudge),
        }
    }

    fn note_drag(&mut self, gx: f64, gy: f64, y: f64, nudge: bool) -> RollOutcome {
        let opt = self.snap_options();
        let grid = self.grid_ticks();
        let sel = self.selection.clone();
        let view = self.view;
        let Some(Gesture::Note(d)) = self.gesture.as_mut() else {
            return RollOutcome::Nothing;
        };
        if d.line_pending {
            let (dx, dy) = ((gx - d.from.0).abs(), (gy - d.from.1).abs());
            if dx <= 3.0 && dy <= 3.0 {
                return RollOutcome::Nothing;
            }
            d.velocity = dy >= dx;
            d.line_pending = false;
        }
        d.moved = true;
        let origin = d.origin[d.note];
        let snapped =
            |at: f64, extra: i64| me::snap_tick(view.x_to_tick(at) + extra, &d.origin, &opt, &sel);
        let preview = if d.draw {
            let mut n = origin;
            let end = me::snap_tick(view.x_to_tick(gx), &d.origin, &opt, &sel);
            n.length_ticks = grid.max(end - n.start_tick);
            n.note_number = view.y_to_note(gy);
            let mut p = d.origin.clone();
            p[d.note] = n;
            p
        } else if d.velocity {
            if nudge {
                let delta = ((d.from_velocity_y - y) * 0.5).round() as i32;
                me::nudge_velocity_of_selected(d.origin.clone(), &sel, delta).notes
            } else {
                let row_h = view.note_height_px();
                let v = me::velocity_for_y(gy, view.note_to_y(origin.note_number), row_h);
                me::set_velocity_of_selected(d.origin.clone(), &sel, v).notes
            }
        } else if let Some((l, r)) = d.roll {
            me::move_boundary(
                d.origin.clone(),
                &sel,
                Some(l),
                Some(r),
                snapped(gx, 0),
                grid,
            )
            .notes
        } else if d.resize_right {
            let target = snapped(gx, 0);
            let delta = grid.max(target - origin.start_tick) - origin.length_ticks;
            me::resize_selected(d.origin.clone(), &sel, delta, grid).notes
        } else if d.resize_left {
            let delta = snapped(gx, 0) - origin.start_tick;
            me::resize_selected_from_start(d.origin.clone(), &sel, delta, grid).notes
        } else {
            let dt = snapped(gx, d.grab_offset) - origin.start_tick;
            let dn = view.y_to_note(gy) - origin.note_number;
            me::move_selected(d.origin.clone(), &sel, dt, dn).notes
        };
        d.preview = preview;
        // A move re-sorts: the dragged note is found again by the selection it carries.
        let index = if d.draw || d.velocity || d.roll.is_some() || d.resize_right || d.resize_left {
            Some(d.note)
        } else {
            None
        };
        let sounding = index
            .and_then(|i| d.preview.get(i))
            .or_else(|| {
                d.preview
                    .iter()
                    .find(|n| n.note_number == view.y_to_note(gy))
            })
            .copied();
        match sounding {
            Some(n) if self.sounding != Some(n.note_number) || d.velocity => {
                self.sounding = Some(n.note_number);
                RollOutcome::Audition(n.note_number, n.velocity, n.channel)
            }
            _ => RollOutcome::Nothing,
        }
    }

    /// The press let go: what to write, if anything.
    pub fn release(&mut self) -> RollOutcome {
        self.sounding = None;
        match self.gesture.take() {
            Some(Gesture::Velocity {
                origin, preview, ..
            }) if origin == self.lists.notes && preview != origin => {
                self.lists.notes = preview.clone();
                RollOutcome::Write(preview)
            }
            Some(Gesture::Lane { lists, changed, .. }) if changed => {
                self.lists = lists.clone();
                RollOutcome::WriteLists(lists)
            }
            Some(Gesture::Note(d)) if d.is_new || d.moved => {
                self.last_note = d.preview[d.note];
                let e = sort_carrying_selection(
                    d.preview.clone(),
                    &marks(d.preview.len(), &self.selection),
                );
                self.apply(e)
            }
            _ => RollOutcome::Nothing,
        }
    }

    /// An edit taken: the notes and the selection replaced together, the notes to write.
    fn apply(&mut self, e: Edit) -> RollOutcome {
        self.lists.notes = e.notes.clone();
        self.selection = e.selection;
        RollOutcome::Write(e.notes)
    }

    /// The selection, or every note when nothing is selected: the verbs act on the whole part then.
    fn scope(&self) -> Vec<usize> {
        if self.selection.is_empty() {
            (0..self.lists.notes.len()).collect()
        } else {
            self.selection.clone()
        }
    }

    pub fn select_all(&mut self) {
        self.selection = (0..self.lists.notes.len()).collect();
    }

    pub fn copy(&mut self) {
        let picked = me::copy_selected(&self.lists.notes, &self.selection);
        if !picked.is_empty() {
            self.clipboard = picked;
        }
    }

    pub fn cut(&mut self) -> RollOutcome {
        if self.selection.is_empty() {
            return RollOutcome::Nothing;
        }
        self.copy();
        self.delete()
    }

    pub fn paste(&mut self) -> RollOutcome {
        if self.clipboard.is_empty() {
            return RollOutcome::Nothing;
        }
        let e = me::paste(self.lists.notes.clone(), &self.clipboard, self.edit_cursor);
        self.apply(e)
    }

    pub fn duplicate(&mut self) -> RollOutcome {
        if self.selection.is_empty() {
            return RollOutcome::Nothing;
        }
        let e = me::duplicate_selected(self.lists.notes.clone(), &self.selection);
        self.apply(e)
    }

    pub fn delete(&mut self) -> RollOutcome {
        if self.selection.is_empty() {
            return RollOutcome::Nothing;
        }
        let e = me::delete_selected(self.lists.notes.clone(), &self.selection);
        self.apply(e)
    }

    /// The selected notes nudged a grid division sideways, or moved `semitones`.
    pub fn nudge(&mut self, divisions: i64, semitones: i32) -> RollOutcome {
        if self.selection.is_empty() {
            return RollOutcome::Nothing;
        }
        let e = me::move_selected(
            self.lists.notes.clone(),
            &self.selection,
            divisions * self.grid_ticks(),
            semitones,
        );
        self.apply(e)
    }

    /// Whether the edit cursor passes through a note it would cut.
    pub fn can_split(&self) -> bool {
        let t = self.edit_cursor;
        self.lists.notes.iter().enumerate().any(|(i, n)| {
            (self.selection.is_empty() || is_selected(&self.selection, i))
                && n.start_tick < t
                && n.end_tick() > t
        })
    }

    pub fn split_at_cursor(&mut self) -> RollOutcome {
        if !self.can_split() {
            return RollOutcome::Nothing;
        }
        let e = me::split_at(self.lists.notes.clone(), &self.selection, self.edit_cursor);
        self.apply(e)
    }

    /// The Edit menu's Quantize while the roll has the focus (C++ `quantiseNotes (1.0)`): the
    /// selection, or every note, fully onto the grid.
    pub fn quantise(&mut self) -> RollOutcome {
        self.grid_choice(QUANTISE, 0)
    }

    /// What the Edit verbs read while the roll has the focus (C++ `hasNotes`, `hasSelectedNotes`,
    /// `hasClipboard`, `canSplitAtCursor`).
    pub fn command_facts(&self) -> MidiEditorFacts {
        MidiEditorFacts {
            has_notes: !self.lists.notes.is_empty(),
            has_selected_notes: !self.selection.is_empty(),
            has_clipboard: !self.clipboard.is_empty(),
            can_split_at_cursor: self.can_split(),
        }
    }

    /// The grid's menu (C++ `showGridMenu`): the verbs on the selection, or on every note.
    pub fn grid_menu(&self) -> Vec<MenuRow> {
        let count = if self.selection.is_empty() {
            self.lists.notes.len()
        } else {
            self.selection.len()
        };
        if count == 0 {
            return Vec::new();
        }
        let strengths = |base: u32, first: &str| -> Vec<MenuRow> {
            ["", "75%", "50%", "25%"]
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let label = if i == 0 {
                        first.to_string()
                    } else {
                        l.to_string()
                    };
                    item(base + i as u32, &label)
                })
                .collect()
        };
        let grid_name = {
            let g = GRIDS[self.grid.min(GRIDS.len() - 1)].0;
            if self.swing == 0 {
                g.to_string()
            } else {
                format!("{g} swing {}", SWINGS[self.swing.min(SWINGS.len() - 1)].0)
            }
        };
        let mut quantise = strengths(QUANTISE, "100%  (on the grid)");
        if let MenuRow::Item { label, .. } = &mut quantise[2] {
            *label = "50%  (tighten, keep the feel)".into();
        }
        vec![
            MenuRow::Header(if self.selection.is_empty() {
                format!("All {count} notes")
            } else {
                format!("{count} selected")
            }),
            MenuRow::Submenu {
                title: format!("Quantise to {grid_name}"),
                rows: quantise,
            },
            MenuRow::Submenu {
                title: format!("Quantise Ends to {grid_name}"),
                rows: strengths(QUANTISE_ENDS, "100%  (on the grid)"),
            },
            MenuRow::Submenu {
                title: "Humanise".into(),
                rows: vec![
                    item(HUMANISE, "Subtle"),
                    item(HUMANISE + 1, "Medium"),
                    item(HUMANISE + 2, "Loose"),
                    MenuRow::Separator,
                    item(HUMANISE + 3, "Timing only"),
                    item(HUMANISE + 4, "Velocity only"),
                ],
            },
            MenuRow::Submenu {
                title: "Transpose".into(),
                rows: vec![
                    item(TRANSPOSE, "Octave Up"),
                    item(TRANSPOSE + 1, "Semitone Up"),
                    item(TRANSPOSE + 2, "Semitone Down"),
                    item(TRANSPOSE + 3, "Octave Down"),
                ],
            },
            item(LEGATO, "Legato"),
            MenuRow::Separator,
            item(SELECT_ALL, "Select All"),
            item_if(DELETE, "Delete", !self.selection.is_empty()),
        ]
    }

    /// Whether `id` is the grid menu's.
    pub fn is_grid_item(id: u32) -> bool {
        (MENU..MENU + 100).contains(&id)
    }

    /// A choice from the grid's menu; `seed` makes a humanise reproducible.
    pub fn grid_choice(&mut self, id: u32, seed: u32) -> RollOutcome {
        let notes = self.lists.notes.clone();
        let sel = self.selection.clone();
        let (grid, swing) = (self.grid_ticks(), self.swing_amount());
        let e = match id {
            x if (QUANTISE..QUANTISE + 4).contains(&x) => {
                me::quantise_selected(notes, &sel, grid, STRENGTHS[(x - QUANTISE) as usize], swing)
            }
            x if (QUANTISE_ENDS..QUANTISE_ENDS + 4).contains(&x) => me::quantise_ends_selected(
                notes,
                &sel,
                grid,
                STRENGTHS[(x - QUANTISE_ENDS) as usize],
                swing,
            ),
            x if (HUMANISE..HUMANISE + 5).contains(&x) => {
                let (timing, velocity) = match x - HUMANISE {
                    0 => (grid / 12, 4),
                    1 => (grid / 6, 10),
                    2 => (grid / 3, 20),
                    3 => (grid / 6, 0),
                    _ => (0, 12),
                };
                let opt = HumanizeOptions {
                    timing_ticks: timing,
                    velocity,
                };
                me::humanize_selected(notes, &sel, opt, seed)
            }
            x if (TRANSPOSE..TRANSPOSE + 4).contains(&x) => {
                let scope = self.scope();
                me::move_selected(notes, &scope, 0, SEMITONES[(x - TRANSPOSE) as usize])
            }
            LEGATO => me::legato_selected(notes, &sel),
            SELECT_ALL => {
                self.select_all();
                return RollOutcome::Nothing;
            }
            DELETE => return self.delete(),
            _ => return RollOutcome::Nothing,
        };
        self.apply(e)
    }
}

/// `notes` written into `clip` as its notes, one undo step. False when the clip is gone.
pub fn commit_notes(p: &mut Project, clip: Uuid, notes: &[Note]) -> bool {
    let Some(mut c) = p.midi_clip(clip) else {
        return false;
    };
    c.clear_notes();
    for n in notes {
        c.add_note(*n);
    }
    p.set_midi_clip_content(clip, &c);
    true
}

/// A lane gesture's notes and controllers written into `clip`, one undo step.
pub fn commit_lists(p: &mut Project, clip: Uuid, lists: &Lists) -> bool {
    let Some(c) = p.midi_clip(clip) else {
        return false;
    };
    let c = lists.into_clip(c);
    p.set_midi_clip_content(clip, &c);
    true
}

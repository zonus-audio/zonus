//! The piano roll in the app (C++ `PianoRollPanel` beside `MainComponent`): it follows the
//! arrangement's selected MIDI clip each time the arrangement is shown, reads the clip again when
//! the document has changed, and carries out what its view reports -- the grid, the swing, the
//! rows, the lane, the scroll bar, the wheel (through the keymap's wheel roles), and the editing:
//! presses read through the keymap's piano roll roles, the audition on the clip's track, each
//! gesture written as one undo step, the grid's menu, and the `pianoRoll` context's keys.

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::keymap_defaults::{self as kd, role};
use zonus_app_core::piano_roll::{PianoRoll, RollWheel, lane_choice, lane_menu};
use zonus_app_core::piano_roll_edit::{RollMods, RollOutcome, commit_lists, commit_notes};
use zonus_app_ui::piano_roll_view::RollAction;
use zonus_box::HistoryMark;
use zonus_ui::Ui;

use super::ZonusApp;

/// The roll's state beside the document: the model, and when it last read the document.
#[derive(Default)]
pub(crate) struct RollState {
    pub(crate) roll: PianoRoll,
    read_at: Option<HistoryMark>,
    /// Where the grid's menu was asked for.
    menu_at: (f32, f32),
    /// The roll has the keyboard's focus: the Edit verbs act on its notes (C++
    /// `midiEditorHasFocus`).
    focused: bool,
}

impl ZonusApp {
    /// The roll as the arrangement's selection and the document stand now.
    pub(crate) fn show_piano_roll(&mut self, ui: &mut Ui) {
        let Some(i) = self.main_view() else {
            return;
        };
        if self.views[i].1.piano_roll.is_none() {
            return;
        }
        let p = &self.session.project;
        let r = &mut self.piano_roll;
        let selected = zonus_app_core::click_fill::selected_midi_clips(p, &self.view);
        let mark = p.graph().history_mark();
        if !r.roll.follow(p, &selected) && r.read_at != Some(mark) {
            // A trim or an edit made elsewhere: the notes and the window read again.
            r.roll.refresh(p);
        }
        r.read_at = Some(mark);
        let scene = zonus_app_core::piano_roll_scene::scene(&r.roll);
        // The scroll bar in ticks, scaled to the grid's pixels.
        let (lo, hi, first, span) = r.roll.scroll_range();
        let per = r.roll.view.px_per_tick() as f32;
        let metrics = (
            (hi - lo) as f32 * per,
            span as f32 * per,
            (first - lo) as f32 * per,
        );
        if let Some(panel) = self.views[i].1.piano_roll.as_ref() {
            panel.show(ui, scene, metrics);
        }
        self.tint_velocity_slider(ui, self.piano_roll.roll.new_velocity);
    }

    /// The Velocity slider takes the colour of the new note's velocity, in the roll's view.
    fn tint_velocity_slider(&self, ui: &mut Ui, velocity: i32) {
        if let Some(i) = self.main_view()
            && let Some(panel) = self.views[i].1.piano_roll.as_ref()
        {
            panel.tint_velocity_slider(ui, velocity);
        }
    }

    pub(crate) fn piano_roll_event(&mut self, ui: &mut Ui, a: RollAction) {
        let r = &mut self.piano_roll;
        match a {
            RollAction::Resized(s) => r.roll.layout(s.w as i32, s.h as i32),
            RollAction::Grid(i) => r.roll.set_grid(i),
            RollAction::Swing(i) => r.roll.swing = i,
            RollAction::Velocity(v) => {
                r.roll.new_velocity = v;
                self.tint_velocity_slider(ui, v);
            }
            RollAction::Rows { taller } => r.roll.wheel(RollWheel::ZoomRows { up: taller }),
            RollAction::SnapGrid(on) => r.roll.snap_grid = on,
            RollAction::SnapNotes(on) => r.roll.snap_notes = on,
            RollAction::Press {
                x,
                y,
                secondary,
                mods,
            } => {
                let held = self.held(mods);
                let m = RollMods {
                    marquee: held.is(role::PIANO_ROLL_MARQUEE),
                    velocity: held.is(role::PIANO_ROLL_VELOCITY),
                    copy_length: held.is(role::PIANO_ROLL_COPY_LENGTH),
                    delete_note: held.is(role::PIANO_ROLL_DELETE_NOTE),
                    erase: held.is(role::PIANO_ROLL_ERASE),
                };
                self.piano_roll.menu_at = (x, y);
                let o = self
                    .piano_roll
                    .roll
                    .press(f64::from(x), f64::from(y), secondary, m);
                self.roll_outcome(ui, o);
                return;
            }
            RollAction::Drag { x, y, mods } => {
                let nudge = self.held(mods).is(role::PIANO_ROLL_VELOCITY);
                let o = self.piano_roll.roll.drag(f64::from(x), f64::from(y), nudge);
                self.roll_outcome(ui, o);
                return;
            }
            RollAction::Focus(on) => {
                r.focused = on;
                // The Split and Quantize items are named for what they act on.
                self.ctx.midi_editor_focus = on;
                for (_, v) in &mut self.views {
                    v.refresh(ui, &self.model, &self.ctx);
                }
            }
            RollAction::Release => {
                self.stop_audition();
                let o = self.piano_roll.roll.release();
                self.roll_outcome(ui, o);
                return;
            }
            RollAction::LanePicker => {
                let rows = lane_menu(&r.roll.lane);
                if let Some(i) = self.main_view() {
                    self.views[i].1.show_roll_lane_menu(ui, &rows);
                }
                return;
            }
            RollAction::Menu(id) if PianoRoll::is_grid_item(id) => {
                let seed = rand_seed();
                let o = r.roll.grid_choice(id, seed);
                self.roll_outcome(ui, o);
                return;
            }
            RollAction::Menu(id) => {
                if let Some(spec) = lane_choice(id) {
                    r.roll.lane = spec;
                }
            }
            RollAction::Scrolled(px) => {
                let per = r.roll.view.px_per_tick();
                if per > 0.0 {
                    let (lo, ..) = r.roll.scroll_range();
                    r.roll.scroll_to(lo + (f64::from(px) / per).round() as i64);
                }
            }
            RollAction::Wheel {
                x,
                dx,
                dy,
                lines,
                mods,
                ..
            } => {
                let w = self.held(mods).wheel(dx, dy);
                let r = &mut self.piano_roll;
                if let Some(w) = r.roll.wheel_of(w, dy, x, lines) {
                    r.roll.wheel(w);
                }
            }
        }
        self.show_piano_roll(ui);
    }

    /// What a gesture or a verb came to: a note heard, the grid's menu, or an edit written as one
    /// undo step (the engine takes the clip again).
    fn roll_outcome(&mut self, ui: &mut Ui, o: RollOutcome) {
        let clip = self.piano_roll.roll.clip;
        match o {
            RollOutcome::Nothing => {}
            RollOutcome::Audition(note, velocity, channel) => {
                if let Some(t) = self.piano_roll.roll.track(&self.session.project)
                    && let Some(p) = self.audio.handle.track_params(t)
                {
                    p.preview_note_on(note, velocity, channel);
                }
            }
            RollOutcome::Menu => {
                let rows = self.piano_roll.roll.grid_menu();
                let (x, y) = self.piano_roll.menu_at;
                if !rows.is_empty()
                    && let Some(i) = self.main_view()
                {
                    self.views[i].1.show_roll_menu(ui, &rows, x, y);
                }
            }
            RollOutcome::Write(notes) => {
                if commit_notes(&mut self.session.project, clip, &notes) {
                    self.after_clip_edit(ui);
                }
                return;
            }
            RollOutcome::WriteLists(lists) => {
                if commit_lists(&mut self.session.project, clip, &lists) {
                    self.after_clip_edit(ui);
                }
                return;
            }
        }
        self.show_piano_roll(ui);
    }

    /// The audition stopped: every way a gesture ends calls it, and it may be called twice.
    fn stop_audition(&mut self) {
        if let Some(t) = self.piano_roll.roll.track(&self.session.project)
            && let Some(p) = self.audio.handle.track_params(t)
        {
            p.preview_note_off();
        }
    }

    /// Whether the roll has the keyboard's focus: its `pianoRoll` context then comes first.
    pub(crate) fn roll_focused(&self, ui: &Ui) -> bool {
        self.main_view()
            .and_then(|i| self.views[i].1.piano_roll.as_ref())
            .is_some_and(|r| r.focused(ui))
    }

    /// The roll is shown and has the focus: the Edit verbs are its (C++ `midiEditorHasFocus`).
    pub(crate) fn roll_has_focus(&self) -> bool {
        self.piano_roll.focused
            && self
                .main_view()
                .is_some_and(|i| self.views[i].1.piano_roll.is_some())
    }

    /// An Edit command while the roll has the focus, on its notes (C++ `perform`'s
    /// `midiEditorHasFocus` branches). False when it is not one, or the roll does not have it.
    pub(crate) fn roll_command(&mut self, ui: &mut Ui, id: CommandId) -> bool {
        if !self.roll_has_focus() || self.piano_roll.roll.clip.is_nil() {
            return false;
        }
        let r = &mut self.piano_roll.roll;
        let o = match id {
            commands::SPLIT_CLIPS => r.split_at_cursor(),
            commands::DELETE_CLIPS => r.delete(),
            commands::DUPLICATE_CLIPS => r.duplicate(),
            commands::CUT_CLIPS => r.cut(),
            commands::COPY_CLIPS => {
                r.copy();
                RollOutcome::Nothing
            }
            commands::PASTE_CLIPS => r.paste(),
            commands::QUANTIZE_STARTS => r.quantise(),
            _ => return false,
        };
        self.roll_outcome(ui, o);
        true
    }

    /// A key of the `pianoRoll` context (C++ `PianoRollPanel::keyPressed`).
    pub(crate) fn roll_key_action(&mut self, ui: &mut Ui, id: &str) -> bool {
        let r = &mut self.piano_roll.roll;
        if r.clip.is_nil() {
            return false;
        }
        let o = match id {
            kd::PR_DELETE => r.delete(),
            kd::PR_SELECT_ALL => {
                r.select_all();
                RollOutcome::Nothing
            }
            kd::PR_COPY => {
                r.copy();
                RollOutcome::Nothing
            }
            kd::PR_CUT => r.cut(),
            kd::PR_PASTE => r.paste(),
            kd::PR_DUPLICATE => r.duplicate(),
            kd::PR_LEFT => r.nudge(-1, 0),
            kd::PR_RIGHT => r.nudge(1, 0),
            kd::PR_UP => r.nudge(0, 1),
            kd::PR_DOWN => r.nudge(0, -1),
            kd::PR_OCTAVE_UP => r.nudge(0, 12),
            kd::PR_OCTAVE_DOWN => r.nudge(0, -12),
            _ => return false,
        };
        self.roll_outcome(ui, o);
        true
    }
}

/// A humanise's seed: a different feel each time, as C++ `Random::getSystemRandom`.
fn rand_seed() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos())
}

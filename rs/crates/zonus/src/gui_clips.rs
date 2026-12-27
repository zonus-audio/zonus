//! The smart tool in the lanes (C++ `ArrangementView::mouseDown`, `mouseDrag`, `mouseUp`,
//! `mouseMove` for clips): a press selects and grabs what is under it, a drag previews, the release
//! makes one undoable edit and the engine builds the tracks again. A drag over empty lanes draws a
//! rubber band; a click on a clip's body or on an empty lane locates the playhead.

use zonus_app_core::arrangement_folds::TakeControl;
use zonus_app_core::arrangement_folds::first_take_on;
use zonus_app_core::arrangement_naming as naming;
use zonus_app_core::clip_commands::{self as cc, KeyFocus};
use zonus_app_core::clip_drag::{ClipDrag, Release};
use zonus_app_core::clip_hit::{ClipZone, PlayheadSnap};
use zonus_app_core::clip_marquee::Marquee;
use zonus_app_core::clip_menu;
use zonus_app_core::clip_swipe::TakeSwipe;
use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::comp_menus::CompMenuTarget;
use zonus_app_core::envelope_edit::{EnvelopeGesture, EnvelopeRelease};
use zonus_app_core::keymap_defaults::role;
use zonus_app_core::keys::Mods;
use zonus_app_core::lane_cursor::LaneCursor;
use zonus_app_core::shell_model::ContextScope;
use zonus_app_core::take_edit::TakeEdit;
use zonus_ui::{CursorIcon, Ui};

use zonus_app_ui::name_field::NameAction;
use zonus_box::Uuid;

use super::{Host, ZonusApp};

/// What the open name field names: something in the lanes (`arrangement_naming`), or a track in
/// its header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NameTarget {
    Lanes(naming::Target),
    Track(Uuid),
    /// The pan (`Slot::PanValue`) or the volume (`Slot::GainValue`) in a track's header.
    TrackValue(Uuid, zonus_app_core::track_slots::Slot),
    /// An envelope point's value: its lane, its index when the field opened, and its position
    /// to find it again.
    EnvelopeValue {
        lane: Uuid,
        index: usize,
        pos: i64,
    },
    /// A tempo point's BPM: its index when the field opened, and its beat to find it again.
    TempoBpm {
        index: usize,
        beat: f64,
    },
    /// A bar's time signature, typed on the ruler.
    Meter(i32),
    /// A marker's name: its index, and its span to find it again.
    Marker {
        index: i32,
        start: i64,
        length: i64,
    },
    /// The arrangement's track layout, typed in the corner: a new one's name, or the active one's.
    Layout {
        new: bool,
    },
}

impl ZonusApp {
    /// The playhead as the snap seam takes it: where it is and whether the transport rolls. The
    /// rule that it is a target only while stopped is the seam's (`Arrangement::snap_sample`).
    pub(super) fn snap_playhead(&self) -> Option<PlayheadSnap> {
        let t = self.audio.transport();
        Some(PlayheadSnap {
            position: t.position(),
            playing: t.is_playing(),
        })
    }

    /// A press in the lanes with `held` modifiers, read through the keymap's roles here.
    pub(crate) fn lane_press(&mut self, ui: &mut Ui, x: f32, y: f32, clicks: u8, held: Mods) {
        let h = self.held(held);
        let mods = h.lane_click();
        let adds = h.adds_to_selection();
        let plain = h.plain();
        let (slide, every_fold) = (h.is(role::TAKE_SLIDE), h.is(role::FOLD_RESIZE_ALL));
        // An envelope's name plate over the clips: its menu, whatever is held.
        if self.overlay_label_menu(ui, x, y) {
            return;
        }
        // An envelope's band, or one over the clips where its line is: its points, its bends, a
        // rubber band over them.
        let p = &self.session.project;
        if let Some(band) = self.arrangement.envelope_at(p, &self.view, x, y) {
            self.key_focus = KeyFocus::Envelope(band.lane);
            // A double click: a point on empty band, or ⌥ on a point flips hold and linear.
            if clicks >= 2 && !mods.point_tool {
                self.arrangement.envelope_gesture = None;
                let p = &mut self.session.project;
                if self
                    .arrangement
                    .envelope_double_click(p, &self.view, band, x, y, mods)
                {
                    self.after_automation_edit(ui, None);
                }
                return;
            }
            let before = self.session.project.graph().history_mark();
            let (g, edited) = EnvelopeGesture::press(
                &self.arrangement,
                &mut self.session.project,
                &mut self.view,
                band,
                x,
                y,
                mods,
            );
            self.arrangement.envelope_gesture = g;
            if edited {
                self.after_automation_edit(ui, Some(before));
            } else {
                self.show_arrangement(ui);
            }
            return;
        }
        self.key_focus = KeyFocus::Lanes;
        // A clip's warp band: its markers, taken before anything selects.
        if self.warp_press(ui, x, y, clicks, held) {
            return;
        }
        // A double click on a clip's gain line: back to 0 dB, that clip alone.
        if clicks >= 2
            && let Some(hit) = self
                .arrangement
                .clip_at(&self.session.project, &self.view, x, y)
                .filter(|h| h.zone == ClipZone::Gain)
        {
            self.arrangement.clip_drag = None;
            cc::reset_gain(&mut self.session.project, hit.id, hit.kind);
            return self.after_clip_edit(ui);
        }
        // A comp's disclosure triangle opens or shuts its take folder: looking, not an edit.
        let p = &self.session.project;
        if let Some(cg) = self.arrangement.comp_disclosure_at(p, &self.view, x, y) {
            let open = p
                .graph()
                .get_box(cg)
                .is_some_and(|b| b.get(zonus_model::schema::key::COMP_EXPANDED).to_bool());
            self.session.project.set_comp_expanded(cg, !open);
            // Shut, its rows cannot be heard alone: their solos go (C++ `toggleCompExpanded`).
            if open {
                let _ = self.audio.handle.clear_lane_solos(cg);
                self.arrangement.lane_solos.remove(&cg);
            }
            self.refresh_arrangement(ui);
            return;
        }
        // A take folder's bottom edge: its rows' height (⌘ every fold's).
        if self.fold_press(x, y, every_fold) {
            return;
        }
        // A take row's switch: its take's mute, or its star. One undo step each.
        let p = &self.session.project;
        if let Some((take, control)) = self.arrangement.take_control_at(p, &self.view, x, y) {
            let p = &mut self.session.project;
            match control {
                TakeControl::Mute => {
                    let muted = p
                        .graph()
                        .get_box(take)
                        .is_some_and(|b| b.get(zonus_model::schema::key::MUTED).to_bool());
                    p.set_clip_muted(take, !muted);
                    self.after_clip_edit(ui);
                }
                // Runtime only: the engine's, not the project's -- no undo, nothing saved.
                TakeControl::Solo { comp, lane } => {
                    if let Err(e) = self.audio.handle.toggle_lane_solo(comp, lane) {
                        self.status(ui, &e);
                    }
                    let soloed = self.audio.handle.soloed_lanes(comp);
                    self.arrangement.lane_solos.insert(comp, soloed);
                    self.show_arrangement(ui);
                }
                TakeControl::Star => {
                    let rating = p.clip_rating(take);
                    p.set_clip_rating(take, if rating > 0 { 0 } else { 1 });
                    self.refresh_arrangement(ui);
                }
            }
            return;
        }
        // A comp's splice: moved by a drag, a phantom one removed by a double click.
        if self.splice_press(ui, x, y, clicks) {
            return self.show_arrangement(ui);
        }
        // A take's edge, fade corner, or ⌥ and its body: trimmed, faded or slid in its row.
        let p = &self.session.project;
        if let Some(hit) = self.arrangement.take_edit_at(p, &self.view, x, y, slide)
            && hit.kind.is_some()
        {
            let rename = self.take_name_press(hit.take, x, y, plain);
            let p = &self.session.project;
            self.arrangement.take_edit =
                TakeEdit::press(&self.arrangement, p, hit, x).map(|mut e| {
                    e.rename = rename;
                    e
                });
            return;
        }
        // A row of an open take folder: a click or a swipe into the comp; its take selected, and
        // a second plain click on the selected take's name names it (`ClickToEdit.h`).
        let p = &self.session.project;
        if let Some((cg, lane)) = self.arrangement.take_lane_at(p, &self.view, x, y) {
            let take = first_take_on(p, cg, lane);
            let mut swipe = TakeSwipe::press(&self.arrangement, p, &self.view, cg, lane, x);
            if let (Some(take), Some(s)) = (take, swipe.as_mut()) {
                s.rename = self.take_name_press(take, x, y, plain);
            }
            self.arrangement.swipe = swipe;
            self.show_arrangement(ui);
            return;
        }
        let a = &self.arrangement;
        let Some(hit) = a.clip_at(&self.session.project, &self.view, x, y) else {
            // An empty lane: a rubber band, or a click that locates on the release.
            let m = Marquee::press(a, &self.session.project, &mut self.view, x, y, adds);
            self.arrangement.marquee = Some(m);
            self.show_arrangement(ui);
            return;
        };
        // The loop switch works itself, before any selection: a click on a control on the clip
        // should not also drag what it sits on (C++ `mouseDown`).
        if hit.zone == ClipZone::LoopToggle {
            if cc::toggle_clip_loop(&mut self.session.project, hit.id) {
                self.after_clip_edit(ui);
            }
            return;
        }
        let drag = ClipDrag::press(a, &self.session.project, &mut self.view, hit, x, y, adds);
        self.arrangement.clip_drag = Some(drag);
        self.show_arrangement(ui);
    }

    pub(crate) fn lane_drag(&mut self, ui: &mut Ui, x: f32, y: f32, command: bool) {
        if self.warp_drag_to(ui, x, command)
            || self.splice_drag_to(ui, x, command)
            || self.fold_drag_to(ui, y)
        {
            return;
        }
        let playhead = self.snap_playhead();
        if let Some(mut g) = self.arrangement.envelope_gesture.take() {
            g.drag_to(
                &self.arrangement,
                &self.session.project,
                &mut self.view,
                x,
                y,
                command,
            );
            self.arrangement.envelope_gesture = Some(g);
            self.show_arrangement(ui);
            return;
        }
        if let Some(mut e) = self.arrangement.take_edit.take() {
            e.drag_to(
                &self.arrangement,
                &self.session.project,
                &self.view,
                x,
                y,
                command,
                playhead,
            );
            self.arrangement.take_edit = Some(e);
            self.show_arrangement(ui);
            return;
        }
        if let Some(mut sw) = self.arrangement.swipe.take() {
            sw.drag_to(&self.arrangement, &self.session.project, &self.view, x);
            self.arrangement.swipe = Some(sw);
            self.show_arrangement(ui);
            return;
        }
        if let Some(mut m) = self.arrangement.marquee.take() {
            let moved = m.drag_to(
                &self.arrangement,
                &self.session.project,
                &mut self.view,
                x,
                y,
            );
            self.arrangement.marquee = Some(m);
            if moved {
                self.show_arrangement(ui);
            }
            return;
        }
        let Some(mut drag) = self.arrangement.clip_drag.take() else {
            return;
        };
        let moved = drag.drag_to(
            &self.arrangement,
            &self.session.project,
            &self.view,
            x,
            y,
            command,
            playhead,
        );
        // The gain line is heard as it moves (C++ writes the runtime clip's gain); the release
        // commits it, one undo step.
        if moved && drag.hit.zone == ClipZone::Gain {
            self.audio
                .handle
                .set_clip_gain_live(drag.hit.id, Some(drag.gain));
        }
        self.arrangement.clip_drag = Some(drag);
        if moved {
            self.show_arrangement(ui);
        }
    }

    /// The `drag.copy` role (⌥) as it is now, told to a clip drag: held, a body drag copies.
    /// Whether that changed what the drag does.
    pub(crate) fn clip_drag_copy(&mut self, mods: zonus_app_core::keys::Mods) -> bool {
        let copy = self.held(mods).is(role::DRAG_COPY);
        (self.arrangement.clip_drag.as_mut()).is_some_and(|d| d.set_copy(copy))
    }

    /// While a clip's body is dragged, the cursor says whether it moves or copies: the grab, or
    /// the arrow with a plus.
    pub(crate) fn clip_drag_cursor(&mut self, ui: &mut Ui) {
        let Some(d) = self.arrangement.clip_drag.as_ref() else {
            return;
        };
        if !d.moved || d.hit.zone != ClipZone::Body {
            return;
        }
        let cursor = if d.copying() {
            CursorIcon::Copy
        } else {
            CursorIcon::Grab
        };
        if let Some(panel) = self.main_arrangement() {
            panel.set_lanes_cursor(ui, Some(cursor));
        }
    }

    /// A gain drag ending, let go or dropped: the clip plays its own gain again, before the
    /// release commits the new one.
    fn end_live_gain(&self, drag: &ClipDrag) {
        if drag.hit.zone == ClipZone::Gain {
            self.audio.handle.set_clip_gain_live(drag.hit.id, None);
        }
    }

    pub(crate) fn lane_release(&mut self, ui: &mut Ui, command: bool) {
        if self.warp_release(ui) || self.splice_release(ui) || self.fold_release(ui) {
            return;
        }
        if let Some(g) = self.arrangement.envelope_gesture.take() {
            match g.release(&self.arrangement, &mut self.session.project, &self.view) {
                EnvelopeRelease::Edited => self.after_automation_edit(ui, None),
                EnvelopeRelease::Locate(at) => {
                    self.locate(ui, at);
                    self.show_arrangement(ui);
                }
                EnvelopeRelease::Nothing => self.show_arrangement(ui),
            }
            return;
        }
        if let Some(e) = self.arrangement.take_edit.take() {
            if let Some(take) = e.rename.filter(|_| !e.moved) {
                return self.open_take_name(ui, e.hit.comp, take);
            }
            if e.release(&mut self.session.project) {
                self.after_clip_edit(ui);
            } else {
                self.show_arrangement(ui);
            }
            return;
        }
        if let Some(sw) = self.arrangement.swipe.take() {
            if let Some(take) = sw.rename.filter(|_| sw.is_click()) {
                return self.open_take_name(ui, sw.comp, take);
            }
            if sw.release(&mut self.session.project) {
                self.after_clip_edit(ui);
            } else {
                self.show_arrangement(ui);
            }
            return;
        }
        let locate = if let Some(drag) = self.arrangement.clip_drag.take() {
            self.end_live_gain(&drag);
            match drag.release(
                &self.arrangement,
                &mut self.session.project,
                &mut self.view,
                command,
            ) {
                Release::Click { at } => Some(at),
                Release::Rename(id) => {
                    self.refresh_arrangement(ui);
                    self.open_clip_name(ui, id);
                    return;
                }
                Release::Edited => {
                    // Clips moved, were trimmed or faded: the engine plays them from the boxes.
                    if let Err(e) = self.adopt_engine() {
                        eprintln!("zonus: {e}");
                    }
                    None
                }
                Release::Nothing => None,
            }
        } else if let Some(m) = self.arrangement.marquee.take() {
            m.release(
                &self.arrangement,
                &self.session.project,
                &mut self.view,
                command,
            )
        } else {
            None
        };
        if let Some(pos) = locate {
            self.locate(ui, pos);
        }
        self.refresh_arrangement(ui);
    }

    /// The cursor over the lanes says what a press would do (C++ `cursorForZone`).
    pub(crate) fn lane_hover(&mut self, ui: &mut Ui, x: f32, y: f32) {
        if self.splice_hover(ui, x, y) || self.fold_hover(ui, x, y) {
            return;
        }
        let h = self.held(zonus_app_ui::convert::mods(&ui.modifiers()));
        let (tool, slide) = (h.is(role::POINT_TOOL), h.is(role::TAKE_SLIDE));
        // An envelope's name plate over the clips opens a menu, as every label that does.
        let on_plate = (self.main_arrangement())
            .is_some_and(|panel| panel.overlay_label_at(ui, x, y).is_some());
        let p = &self.session.project;
        let at = if on_plate {
            zonus_app_core::lane_cursor::LaneCursor::Hand
        } else {
            self.arrangement
                .lane_cursor(p, &self.view, x, y, tool, slide)
        };
        let cursor = lane_cursor_icon(at);
        if let Some(panel) = self.main_arrangement() {
            panel.set_lanes_cursor(ui, cursor);
        }
    }

    /// A right-click in the lanes: the clip under it is selected (unless it already is, so a group
    /// keeps itself) and its menu opens there.
    pub(crate) fn lane_context(&mut self, ui: &mut Ui, x: f32, y: f32) {
        if let Some(lanes) = self.main_arrangement().map(|p| p.lanes) {
            self.remember_menu_at(ui, lanes, x, y);
        }
        // An envelope's band: its point's, its segment's or its lane's menu.
        if self.envelope_context(ui, x, y) {
            return;
        }
        // A take in an open folder: its own menu.
        if self.take_context(ui, x, y) {
            return;
        }
        let Some(hit) = self
            .arrangement
            .clip_at(&self.session.project, &self.view, x, y)
        else {
            self.empty_lane_context(ui, x, y);
            return;
        };
        let selected = if hit.kind == zonus_app_core::arrangement::ClipKind::Comp {
            self.view.is_comp_selected(hit.id)
        } else {
            self.view.is_clip_selected(hit.id)
        };
        if !selected {
            if hit.kind == zonus_app_core::arrangement::ClipKind::Comp {
                self.view.set_selection(Vec::new(), vec![hit.id]);
            } else {
                self.view.select_clip(hit.id);
            }
        }
        let can_explode = self.can_explode_selection();
        // An audio clip's Time & Pitch, at the playhead (C++ builds it in the clip menu).
        let p = &self.session.project;
        // A MIDI clip in a mixed selection opens the menu the audio side builds.
        let hit = clip_menu::menu_hit(p, &self.view, hit);
        let time_pitch = (hit.kind == zonus_app_core::arrangement::ClipKind::Audio).then(|| {
            let one = self.view.selected_clips().len() == 1;
            let playhead = self.audio.transport().position();
            zonus_app_core::time_pitch::menu(p, hit.id, one, playhead, self.warp_tolerance())
        });
        let rows = clip_menu::clip_menu(p, &self.view, &hit, can_explode, time_pitch);
        let scope = if hit.kind == zonus_app_core::arrangement::ClipKind::Comp {
            ContextScope::Comp
        } else {
            ContextScope::Clip
        };
        let rows = self.with_section(rows, scope);
        self.menu_hit = Some(hit);
        self.envelope_menu = None;
        self.comp_menu = None;
        self.show_arrangement(ui);
        if let Some(panel) = self.main_arrangement() {
            panel.show_lanes_menu(ui, &rows, x, y);
        }
    }

    /// The sample under the mouse line, snapped as a drop is; None while the pointer is off the
    /// lanes (C++ `snappedMouseSample`).
    fn snapped_mouse_sample(&self) -> Option<i64> {
        let a = &self.arrangement;
        let p = &self.session.project;
        let s = zonus_app_core::at_cursor::mouse_sample(a, p, &self.view, self.mouse_x)?;
        let snap = self.view.is_snap_enabled();
        Some(a.snap_sample(p, &self.view, s, snap, self.snap_playhead(), Uuid::nil()))
    }

    /// A right-click on an empty stretch of a lane: its menu, and where a clip made from it goes
    /// (the click, snapped as a drop is).
    fn empty_lane_context(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let a = &self.arrangement;
        let Some(lane) = a.lane_at(y).copied() else {
            return;
        };
        let p = &self.session.project;
        let track = a.rows.tracks[lane.index].id;
        let s = a.sample_at_x(p, &self.view, f64::from(x) + a.scroll_x);
        let snap = self.view.is_snap_enabled();
        let playhead = self.snap_playhead();
        self.new_clip_anchor = Some(a.snap_sample(p, &self.view, s, snap, playhead, Uuid::nil()));
        self.lane_menu_track = Some(track);
        self.menu_hit = None;
        self.envelope_menu = None;
        self.comp_menu = None;
        let rows = cc::empty_lane_menu(p, track);
        let rows = self.with_section(rows, ContextScope::Track);
        if let Some(panel) = self.main_arrangement() {
            panel.show_lanes_menu(ui, &rows, x, y);
        }
    }

    /// Add MIDI Clip (the command, a track's menu, an empty lane's): four bars on the selected
    /// track, at the playhead with ⌘ held, else where an empty lane was right-clicked, else under
    /// the mouse line (snapped, as C++ `snappedMouseSample`), else at the playhead -- a command
    /// from the menu bar has no pointer over the lanes; selected, and the MIDI editor shown (C++
    /// `addMidiClip`).
    pub(crate) fn add_midi_clip(&mut self, host: &mut dyn Host) {
        let anchor = self.new_clip_anchor.take();
        let playhead = self.audio.transport().position();
        let held = zonus_app_ui::convert::mods(&host.ui().modifiers());
        let at = if self.held(held).is(role::AT_PLAYHEAD) {
            playhead
        } else {
            anchor
                .or_else(|| self.snapped_mouse_sample())
                .unwrap_or(playhead)
        };
        let Some(track) = self.view.selected_track() else {
            return;
        };
        if cc::add_midi_clip(&mut self.session.project, &mut self.view, track, at).is_none() {
            return;
        }
        self.after_clip_edit(host.ui());
        if self
            .model
            .layout
            .show_panel(zonus_app_core::dock_layout::PIANO_ROLL)
        {
            self.sync_windows(host);
        }
        self.show_title(host);
    }

    /// A clip item of the lanes' menu was chosen (a command's id goes to `command`).
    pub(crate) fn lane_menu(&mut self, ui: &mut Ui, id: u32) {
        if let Some((lane, kind)) = self.envelope_menu.take() {
            return self.envelope_menu_choice(ui, lane, kind, id);
        }
        if let Some(target) = self.comp_menu.take() {
            return self.comp_menu_choice(ui, target, id);
        }
        let Some(hit) = self.menu_hit.take() else {
            return;
        };
        if id == clip_menu::RENAME {
            self.open_clip_name(ui, hit.id);
            return;
        }
        if id == clip_menu::COMP_FOLLOW_TEMPO {
            let outcome =
                zonus_app_core::time_pitch::toggle_comp_follow(&mut self.session.project, hit.id);
            self.time_pitch_outcome(ui, outcome);
            return;
        }
        // The picker stays on the clip clicked: it previews live on one clip (C++).
        if id == clip_menu::COLOUR_CUSTOM {
            let target = zonus_app_core::colour_pick::ColourTarget::Clip(hit.id);
            self.open_colour(ui, target);
            return;
        }
        // Over every selected audio clip the right-click reached, or the clicked one.
        if id == clip_menu::NORMALIZE {
            let clips = if self.view.is_clip_selected(hit.id) {
                self.view.selected_clips().to_vec()
            } else {
                vec![hit.id]
            };
            self.normalize_clips(ui, &clips);
            return;
        }
        {
            use zonus_app_core::clip_waveform_menu as wm;
            use zonus_app_core::waveform_colours::ColoursTarget;
            if id == wm::COLOURS_EDIT {
                let clips = clip_menu::audio_targets(&self.session.project, &self.view, &hit);
                self.open_waveform_colours(ui, ColoursTarget::Clips(clips));
                return;
            }
            if id == wm::COLOURS_PROJECT {
                self.open_waveform_colours(ui, ColoursTarget::Project);
                return;
            }
        }
        if zonus_app_core::clip_waveform_menu::is_waveform_item(id) {
            // View properties: the lanes again, nothing for the engine.
            if clip_menu::perform(&mut self.session.project, &self.view, &hit, id) {
                self.refresh_arrangement(ui);
            }
            return;
        }
        if clip_menu::perform(&mut self.session.project, &self.view, &hit, id) {
            self.after_clip_edit(ui);
        }
    }

    /// A comp's chip: that comp plays; the "+" (`index` -1) copies the playing one, which then
    /// plays (C++ `duplicateComp`). One undo step.
    pub(crate) fn comp_chip(&mut self, ui: &mut Ui, comp: Uuid, index: i32) {
        let p = &mut self.session.project;
        // The compact switcher: its menu, under the pointer's chip.
        if index == -2 {
            return self.chip_dropdown(ui, comp);
        }
        // A second click on the active chip names it (click-to-edit).
        if index >= 0 && p.active_comp(comp) == index {
            return self.rename_chip(ui, comp, index);
        }
        if index < 0 {
            let active = p.active_comp(comp);
            p.duplicate_comp(comp, active, "");
        } else if p.active_comp(comp) != index {
            p.set_active_comp(comp, index);
        } else {
            return;
        }
        self.after_clip_edit(ui);
    }

    /// The clips changed in the boxes: the engine plays them from there, the lanes show them.
    pub(super) fn after_clip_edit(&mut self, ui: &mut Ui) {
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.refresh_arrangement(ui);
    }

    /// The clip commands (Edit menu, keys, the clip menu); false for any other command.
    pub(crate) fn clip_command(&mut self, ui: &mut Ui, id: CommandId) -> bool {
        let ripple = self.model.settings.ripple_mode;
        match id {
            // Off, per track, all tracks (C++ `cycleRippleMode`), kept in `ui.json`.
            commands::CYCLE_RIPPLE_MODE => {
                self.model.settings.ripple_mode = (ripple + 1).rem_euclid(3);
                self.store_view_settings();
                self.ctx.ripple_mode = self.model.settings.ripple_mode;
                for (_, v) in &mut self.views {
                    v.refresh(ui, &self.model, &self.ctx);
                }
                return true;
            }
            commands::RENAME_CLIP => {
                if let &[c] = self.view.selected_clips() {
                    self.open_clip_name(ui, c);
                }
                return true;
            }
            _ => {}
        }
        let order: Vec<usize> = self.arrangement.lanes().iter().map(|l| l.index).collect();
        let playhead = self.audio.transport().position();
        let (p, v) = (&mut self.session.project, &mut self.view);
        let edited = match id {
            // The strip pressed last takes Delete: its markers, tempo points or envelope points.
            commands::DELETE_CLIPS => match cc::delete_in_strip(p, v, self.key_focus) {
                Some(done) => done,
                None => cc::delete_selection(p, v, ripple),
            },
            commands::DELETE_MARKERS => {
                cc::delete_in_strip(p, v, KeyFocus::Markers).unwrap_or(false)
            }
            commands::DELETE_TEMPO_POINTS => {
                cc::delete_in_strip(p, v, KeyFocus::Tempo).unwrap_or(false)
            }
            commands::DUPLICATE_CLIPS => cc::duplicate_selection(p, v),
            commands::SPLIT_CLIPS => {
                cc::split_at(p, v, playhead, self.model.settings.split_selection)
            }
            commands::COPY_CLIPS => {
                if let Some(c) = cc::copy(p, v, &order) {
                    self.clipboard = c;
                }
                false
            }
            commands::CUT_CLIPS => match cc::cut(p, v, &order, ripple) {
                Some(c) => {
                    self.clipboard = c;
                    true
                }
                None => false,
            },
            commands::PASTE_CLIPS => cc::paste(p, v, &self.clipboard, playhead, &order, ripple),
            commands::QUANTIZE_STARTS => cc::quantize_starts(p, v),
            commands::UNPACK_TAKES => cc::unpack_takes(p, v),
            commands::CONVERT_TO_COMP => cc::convert_to_comp(p, v),
            commands::SELECT_ALL_CLIPS => {
                cc::select_all(p, v);
                false
            }
            commands::DESELECT_ALL => {
                cc::deselect_all(v);
                false
            }
            // Reverse, Mute, Loop, Remove Fades, Reset Gain: on the one selected clip.
            _ => match clip_menu::perform_on_selection(p, v, id) {
                Some(done) => done,
                None => return false,
            },
        };
        if edited {
            self.after_clip_edit(ui);
        } else {
            self.show_arrangement(ui);
        }
        true
    }

    /// Opens the name field over clip `id`'s name, when it is on screen and wide enough.
    pub(crate) fn open_clip_name(&mut self, ui: &mut Ui, id: Uuid) {
        // Scroll first, then measure: Tab can reach a clip off screen (C++ `beginRename`).
        let p = &self.session.project;
        if let Some(area) = self.arrangement.clip_name_area(p, &self.view, id)
            && self.arrangement.reveal(&self.view, area, true, true)
        {
            self.show_arrangement(ui);
        }
        let p = &self.session.project;
        let Some(rect) = self.arrangement.clip_name_rect(p, &self.view, id) else {
            return;
        };
        let name = if cc::is_midi(p, id) {
            p.midi_clip(id).map(|c| c.name.clone()).unwrap_or_default()
        } else {
            p.graph()
                .get_box(id)
                .map(|b| b.get(zonus_model::schema::key::NAME).to_text())
                .unwrap_or_default()
        };
        // A comp result's name is the comp group's, and may be emptied.
        let comp = p
            .graph()
            .get_box(id)
            .is_some_and(|b| b.box_type() == zonus_model::schema::types::COMP_GROUP);
        self.begin_naming(NameTarget::Lanes(naming::Target {
            kind: if comp {
                naming::Kind::CompResult
            } else {
                naming::Kind::Clip
            },
            id,
            index: None,
        }));
        if let Some(panel) = self.main_arrangement() {
            panel.open_lanes_field(ui, rect, &name);
        }
    }

    /// Opens the name field over track `id`'s name in its header.
    pub(crate) fn open_track_name(&mut self, ui: &mut Ui, id: Uuid) {
        // Scroll first, then measure: Tab can reach a track below the view (the column scrolls
        // only down and up with the lanes).
        if let Some(area) = self.arrangement.track_name_rect(id)
            && self.arrangement.reveal(&self.view, area, false, true)
        {
            self.show_arrangement(ui);
        }
        let Some(rect) = self.arrangement.track_name_rect(id) else {
            return;
        };
        let name = self
            .arrangement
            .rows
            .find(id)
            .map(|i| self.arrangement.rows.tracks[i].name.clone())
            .unwrap_or_default();
        self.begin_naming(NameTarget::Track(id));
        if let Some(panel) = self.main_arrangement() {
            panel.open_track_name(ui, rect, &name);
        }
    }

    /// The name field closed: a name typed (trimmed, not empty, changed) is one undo step.
    pub(crate) fn name_done(&mut self, ui: &mut Ui, action: NameAction) {
        if let NameAction::Tab { forward } = action {
            if let Some(from) = self.named.take() {
                self.name_tab(ui, from, forward);
            }
            return;
        }
        let Some(target) = self.naming.take() else {
            return;
        };
        let NameAction::Committed(text) = action else {
            return;
        };
        self.named = Some(target);
        match target {
            NameTarget::TempoBpm { index, beat } => {
                return self.tempo_bpm_typed(ui, index, beat, &text);
            }
            NameTarget::Marker {
                index,
                start,
                length,
            } => return self.marker_named(ui, index, (start, length), &text),
            NameTarget::EnvelopeValue { lane, index, pos } => {
                return self.envelope_value_typed(ui, lane, index, pos, &text);
            }
            NameTarget::TrackValue(id, v) => return self.header_value_typed(ui, id, v, &text),
            NameTarget::Meter(bar) => return self.meter_typed(ui, bar, &text),
            NameTarget::Layout { new } => return self.corner_named(ui, new, &text),
            // A clip's number: its tempo, transpose or a stretch (Time & Pitch).
            NameTarget::Lanes(t) if t.kind.is_clip_value() => {
                return self.clip_value_typed(ui, t.kind, t.id, &text);
            }
            _ => {}
        }
        let name = text.trim();
        if let NameTarget::Lanes(t) = target
            && t.kind == naming::Kind::CompResult
        {
            self.session.project.set_comp_result_name(t.id, name);
            return self.refresh_arrangement(ui);
        }
        if name.is_empty() {
            return;
        }
        let p = &mut self.session.project;
        match target {
            // Either kind of clip keeps its name on its box.
            NameTarget::Lanes(t) if matches!(t.kind, naming::Kind::Clip | naming::Kind::Take) => {
                p.set_clip_name(t.id, name)
            }
            NameTarget::Lanes(t) if t.kind == naming::Kind::CompChip => {
                p.set_comp_name(t.id, t.index.unwrap_or(0) as i32, name)
            }
            NameTarget::Lanes(_) => {}
            NameTarget::Track(id) => p.set_track_name(id, name),
            NameTarget::TrackValue(..)
            | NameTarget::TempoBpm { .. }
            | NameTarget::Meter(_)
            | NameTarget::Marker { .. }
            | NameTarget::Layout { .. }
            | NameTarget::EnvelopeValue { .. } => {}
        }
        self.refresh_arrangement(ui);
    }

    /// A press on take `take` at viewport (x, y) selects it (editing a take focuses it) -- and the
    /// take to name on the release when it was a plain press on its name and it was selected
    /// already (asked before this press selects it; `ClickToEdit.h`).
    fn take_name_press(&mut self, take: Uuid, x: f32, y: f32, plain: bool) -> Option<Uuid> {
        let selected = self.view.is_take_selected(take);
        let p = &self.session.project;
        let r = self.arrangement.take_name_rect(p, &self.view, take);
        let on_name = r.is_some_and(|r| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3);
        self.view.select_take(take);
        (plain && selected && on_name).then_some(take)
    }

    /// The release of a second click on a take's name: its field, the comp left as it was.
    fn open_take_name(&mut self, ui: &mut Ui, comp: Uuid, take: Uuid) {
        self.show_arrangement(ui);
        let target = CompMenuTarget::Take {
            comp,
            take,
            zone: None,
        };
        self.open_comp_name(ui, target);
    }

    /// Whether a lane gesture is under way: what Esc gives up.
    pub(crate) fn lane_gesture_active(&self) -> bool {
        let a = &self.arrangement;
        a.clip_drag.is_some()
            || a.warp_drag.is_some()
            || a.swipe.is_some()
            || a.take_edit.is_some()
            || a.splice_drag.is_some()
            || a.fold_resize.is_some()
            || a.envelope_gesture.is_some()
            || a.tempo_gesture.is_some()
            || a.marker_gesture.is_some()
            || a.marquee.is_some()
    }

    /// Esc while a clip is dragged or a box is drawn: the drag is dropped, the box's selection put
    /// back. False when nothing was under way.
    pub(crate) fn cancel_lane_gesture(&mut self, ui: &mut Ui) -> bool {
        let clip_drag = self.arrangement.clip_drag.take();
        if let Some(d) = &clip_drag {
            self.end_live_gain(d);
        }
        let dragged = clip_drag.is_some()
            | self.arrangement.warp_drag.take().is_some()
            | self.arrangement.swipe.take().is_some()
            | self.arrangement.take_edit.take().is_some()
            | self.arrangement.splice_drag.take().is_some()
            | self.fold_cancel()
            | self.arrangement.envelope_gesture.take().is_some()
            | self.arrangement.tempo_gesture.take().is_some()
            | self.arrangement.marker_gesture.take().is_some();
        let boxed = match self.arrangement.marquee.take() {
            Some(m) => {
                m.cancel(&mut self.view);
                true
            }
            None => false,
        };
        if dragged || boxed {
            self.show_arrangement(ui);
        }
        dragged || boxed
    }

    /// The playhead to `pos`, its audio read first.
    pub(crate) fn locate(&mut self, ui: &mut Ui, pos: i64) {
        self.prime(pos);
        self.audio.transport().set_position(pos.max(0));
        self.refresh_readouts(ui);
    }
}

/// The toolkit's shape for a lane cursor. The ⇧ tool's diamonds wait for an image cursor in
/// zonus-ui; until then both are the crosshair, which at least says a point goes where it points.
pub(super) fn lane_cursor_icon(c: LaneCursor) -> Option<CursorIcon> {
    match c {
        LaneCursor::Normal => None,
        LaneCursor::Sideways => Some(CursorIcon::EwResize),
        LaneCursor::UpDown => Some(CursorIcon::NsResize),
        LaneCursor::Roll => Some(CursorIcon::ColResize),
        LaneCursor::Hand => Some(CursorIcon::Pointer),
        LaneCursor::Grab => Some(CursorIcon::Grab),
        // The toolkit draws these two (C++ `EditToolCursors`): a diamond with a plus or a minus.
        LaneCursor::AddPoint => Some(CursorIcon::AddPoint),
        LaneCursor::RemovePoint => Some(CursorIcon::RemovePoint),
    }
}

//! The mixer in the app (P6 step 4): its strips derived beside the arrangement's rows, shown with
//! the meters, and the pointer answered -- a switch flips, a fader or a pan knob is held live and
//! committed on the release as one undo step (the header column's gesture, so either view shows a
//! value the other is dragging), a name or a strip's ground selects, a meter's click resets its
//! peak.

use zonus_app_core::fader_look::gain_at_proportion;
use zonus_app_core::geometry::Rect as IRect;
use zonus_app_core::meter_style::MeterConfig;
use zonus_app_core::mixer::{Mixer, MixerOptions, MixerSlot, readout_halves};
use zonus_app_core::mixer_menu::{self as mm, MixerMenuOutcome};
use zonus_app_core::param_gesture::ParamGesture;
use zonus_app_core::strip_math::{dragged_pan, fader_top_gain};
use zonus_app_core::strip_math::{gain_db_label, pan_label, parse_db_to_gain, parse_pan_label};
use zonus_app_core::track_slots::Slot;
use zonus_app_ui::mixer::MixerAction;
use zonus_app_ui::name_field::NameAction;
use zonus_box::Uuid;
use zonus_model::schema::key;
use zonus_ui::Ui;

use super::ZonusApp;

/// A press in the mixer that is not a control's: a strip's width grip being dragged, or a
/// read-out that a click (not a drag) types into.
pub enum MixerPress {
    Width {
        id: Uuid,
        start_x: f32,
        start_w: i32,
    },
    /// A strip's name pressed: dragged, it moves the strip (`mixer_reorder`); a click on the name
    /// of the track already selected alone names it (`name`).
    Reorder { name: Option<Uuid> },
    /// The stereo width knob: heard while it moves, one undo step on the release.
    StereoWidth { id: Uuid, start_y: f32, start: f32 },
    Readout {
        id: Uuid,
        slot: MixerSlot,
        /// Where it was pressed: a click wobbles, and is a drag only past 4 px.
        at: (f32, f32),
        moved: bool,
    },
    /// A send position's level, and the position (where its list opens on a click).
    /// A send cable armed on a pad or an empty send position, and what a click there does.
    Cable(super::mixer_sends::CableClick),
    SendLevel(
        zonus_app_core::mixer_sends::SendDrag,
        zonus_app_core::geometry::Rect,
    ),
    /// A strip's fader or pan held in a cue mix: its send's.
    CueLevel(super::mixer_cue::CueDrag),
    /// A handle the device put in its own picture: what dragging it has set so far.
    MiniHandle(super::mixer_inserts::HandleDrag),
    /// A mini graph's bottom edge: its device, where it was pressed, and its height then.
    PreviewEdge {
        device: Uuid,
        start_y: f32,
        start_h: i32,
    },
}

/// A mixer fader or pan knob being dragged: the pan from its value at the press, 120 px a sweep.
pub struct MixerDrag {
    id: Uuid,
    slot: Slot,
    fader: zonus_app_core::geometry::Rect,
    start_y: f32,
    start: f32,
    gesture: ParamGesture,
}

fn st_tap_pre(st: &zonus_app_core::ui_settings::UiSettings) -> bool {
    st.mixer_meter_tap == 1
}

/// What the modifiers held on a press on a strip mean, read through the keymap's roles.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StripIntent {
    /// On a solo: solo this track alone.
    pub solo_exclusive: bool,
    /// On the name or the body: add the track to the selection, or take it out.
    pub toggle: bool,
    /// On the name or the body: select the run to it.
    pub range: bool,
    /// On a send: back to its default level.
    pub reset: bool,
}

impl StripIntent {
    pub(crate) fn of(held: &zonus_app_core::gestures::Held) -> Self {
        use zonus_app_core::keymap_defaults::role;
        Self {
            solo_exclusive: held.is(role::SOLO_EXCLUSIVE),
            toggle: held.is(role::SELECT_TOGGLE),
            range: held.is(role::SELECT_RANGE),
            reset: held.is(role::VALUE_RESET),
        }
    }
}

impl ZonusApp {
    /// The strips again, from the project and the settings.
    pub(crate) fn refresh_mixer(&mut self, ui: &mut Ui) {
        let st = &self.model.settings;
        self.mixer.options = MixerOptions::of(st);
        self.mixer.set_skin(&st.mixer_skin);
        // What the app knows and the document does not.
        self.mixer.registry = self.fx.panel.registry().to_vec();
        self.mixer.fx_open = self.arrangement.fx_open.clone();
        let live = self.audio.handle.live();
        (self.mixer.mono, self.mixer.dim) = (live.is_mono(), live.is_dim());
        self.mixer.master_out = zonus_app_core::audio_routing::effective_master_output_bus(
            &self.session.project,
            &self.audio_settings,
        );
        self.mixer.mini_views = self.mixer_mini_views();
        self.mixer.missing = self.missing_devices();
        self.mixer.stand_ins = (self.audio.handle.devices_mut())
            .map(|set| set.missing().into_iter().map(|m| m.device_box).collect())
            .unwrap_or_default();
        self.mixer.refresh(&self.session.project, &self.view);
        let channels = self
            .mixer
            .strips
            .iter()
            .chain(self.mixer.master.iter())
            .map(|s| (s.id, self.metering.track(s.id).num_channels))
            .collect();
        self.mixer.set_channels(channels);
        self.metering
            .set_pre_fader(st_tap_pre(&self.model.settings));
        self.show_mixer(ui);
        self.refresh_matrix(ui);
        self.refresh_routing_panel(ui);
    }

    /// The strips as they are now, a held control's live value included.
    pub(crate) fn show_mixer(&self, ui: &mut Ui) {
        let Some(i) = self.main_view() else {
            return;
        };
        let st = &self.model.settings;
        let config = MeterConfig::from_stored(
            st.mixer_meter_style,
            st.mixer_meter_scale,
            st.mixer_meter_mode,
        );
        let held = self.arrangement.held.and_then(|(id, slot, v)| {
            let s = match slot {
                Slot::Fader => MixerSlot::Fader,
                Slot::Pan => MixerSlot::Pan,
                _ => return None,
            };
            Some((id, s, v))
        });
        let held = self.mixer_cue_held().or(held);
        let mut scene = self.mixer.scene(&self.view, &self.metering, config, held);
        scene.tips = zonus_app_core::mixer_tips::tips(&self.mixer, &self.session.project);
        // The master's correlation and loudness move with the meters: read on their tick, as
        // C++'s paint read them.
        let live = self.audio.handle.live();
        let loud = live.loudness();
        // They measure the main output: a cue bus in the column leaves them blank.
        for s in scene
            .strips
            .iter_mut()
            .filter(|s| s.master && s.cue.is_none())
        {
            s.correlation = live.correlation();
            s.loudness = Mixer::loudness_labels(loud.momentary_lufs(), loud.integrated_lufs());
        }
        self.show_mixer_minis(ui, &scene);
        self.views[i].1.show_mixer(ui, scene, &self.mixer);
    }

    pub(crate) fn mixer_event(&mut self, ui: &mut Ui, a: MixerAction) {
        match a {
            MixerAction::Resized(size) => {
                self.mixer.set_size(size.w as i32, size.h as i32);
                self.show_mixer(ui);
            }
            MixerAction::Scroll(dx) => {
                self.mixer.scroll_by(dx.round() as i32);
                self.show_mixer(ui);
            }
            MixerAction::ScrollTo(x) => {
                let by = x.round() as i32 - self.mixer.scroll_x;
                self.mixer.scroll_by(by);
                self.show_mixer(ui);
            }
            MixerAction::Press { x, y, clicks, mods } => {
                let m = StripIntent::of(&self.held(mods));
                if self.mixer_press(ui, x, y, clicks, m) {
                    self.after_track_edit(ui);
                } else {
                    self.refresh_arrangement(ui);
                }
            }
            MixerAction::Drag { x, y } => {
                if !self.mixer_press_move(ui, x, y, false) {
                    self.mixer_move(ui, y, false);
                }
            }
            MixerAction::Release { x, y } => {
                if !self.mixer_press_move(ui, x, y, true) {
                    self.mixer_move(ui, y, true);
                }
            }
            MixerAction::Context { x, y } => self.mixer_context(ui, x, y),
            MixerAction::Menu(id) => self.mixer_menu_choice(ui, id),
            MixerAction::PresetOver(at) => self.mixer_preset_over(ui, at),
            MixerAction::PresetDrop { x, y } => self.mixer_preset_drop(ui, x, y),
        }
    }

    /// A width grip dragged or a read-out pressed: the move, or on `released` the end of it. False
    /// when no such press is under way.
    fn mixer_press_move(&mut self, ui: &mut Ui, x: f32, y: f32, released: bool) -> bool {
        let Some(press) = self.mixer_press.take() else {
            return false;
        };
        match press {
            MixerPress::SendLevel(d, pad) => self.mixer_send_drag(ui, d, pad, y, released),
            MixerPress::Cable(click) => self.mixer_cable_move(ui, click, x, y, released),
            MixerPress::CueLevel(d) => self.mixer_cue_drag(ui, d, y, released),
            MixerPress::MiniHandle(d) => self.mixer_handle_drag(ui, d, x, y, released),
            MixerPress::PreviewEdge {
                device,
                start_y,
                start_h,
            } => {
                self.mixer_preview_drag(ui, device, (y - start_y).round() as i32, start_h);
                if !released {
                    self.mixer_press = Some(press);
                }
            }
            MixerPress::Reorder { name } => self.mixer_reorder_move(ui, x, name, released),
            MixerPress::StereoWidth { id, start_y, start } => {
                let w = Mixer::dragged_stereo_width(start, start_y - y);
                if let Some(p) = self.audio.handle.track_params(id) {
                    p.set_width(w);
                }
                if released {
                    self.mixer.held_width = None;
                    if w != start {
                        self.session.project.set_track_width(id, w);
                        self.after_track_edit(ui);
                        return true;
                    }
                } else {
                    self.mixer.held_width = Some((id, w));
                    self.mixer_press = Some(press);
                }
                self.show_mixer(ui);
            }
            MixerPress::Width {
                id,
                start_x,
                start_w,
            } => {
                // A view property: written as it goes, never an undo step.
                let w = Mixer::dragged_width(start_w, (x - start_x).round() as i32);
                self.session.project.set_track_mixer_width(id, w);
                if !released {
                    self.mixer_press = Some(press);
                }
                self.refresh_mixer(ui);
            }
            MixerPress::Readout {
                id,
                slot,
                at,
                moved,
            } => {
                let far =
                    (x - at.0).hypot(y - at.1) >= zonus_app_core::mixer_sends::DRAG_SLACK as f32;
                if !released {
                    self.mixer_press = Some(MixerPress::Readout {
                        id,
                        slot,
                        at,
                        moved: moved || far,
                    });
                } else if !moved && !far {
                    self.open_readout(ui, id, slot);
                }
            }
        }
        true
    }

    /// The field over a strip's gain or pan read-out, holding what it shows.
    fn open_readout(&mut self, ui: &mut Ui, id: Uuid, slot: MixerSlot) {
        let Some((_, r)) = self.mixer.placed().into_iter().find(|(s, _)| s.id == id) else {
            return;
        };
        let st = self.mixer_state(id);
        let Some(strip) = self
            .mixer
            .strips
            .iter()
            .chain(self.mixer.master.iter())
            .find(|s| s.id == id)
        else {
            return;
        };
        let (gain_ro, pan_ro) = readout_halves(r.readouts, self.mixer.shows_pan_readout(strip));
        let (rect, text) = if slot == MixerSlot::GainReadout {
            (gain_ro, gain_db_label(st.gain))
        } else {
            (pan_ro, pan_label(st.pan))
        };
        // In a cue mix the read-out is the send's, as the control above it is.
        let text = self.mixer_cue_readout(id, slot).unwrap_or(text);
        self.mixer_typing = Some((id, slot));
        let Some(i) = self.main_view() else {
            return;
        };
        let rect = zonus_ui::Rect::new(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
        self.views[i].1.open_mixer_field(ui, rect, &text);
    }

    /// The read-out typed: the gain in dB or the pan, clamped, as one undo step; text that is
    /// neither changes nothing.
    pub(crate) fn mixer_field(&mut self, ui: &mut Ui, n: NameAction) {
        // Tab after a strip's name was typed: the next strip's name.
        if let NameAction::Tab { forward } = n {
            if let Some(from) = self.mixer.named.take() {
                self.strip_name_tab(ui, from, forward);
            }
            return;
        }
        if let Some(what) = self.mixer.layout_typing.take() {
            if let NameAction::Committed(text) = n {
                self.layout_named(ui, &what, &text);
            }
            return;
        }
        let (Some((id, slot)), NameAction::Committed(text)) = (self.mixer_typing.take(), n) else {
            return;
        };
        if slot == MixerSlot::Name {
            self.strip_named(ui, id, &text);
            return;
        }
        if self.mixer_cue_typed(ui, id, slot, &text).is_some() {
            return;
        }
        let p = &mut self.session.project;
        // Not while an envelope reads the control (C++ `commitTrackValue`).
        let k = if slot == MixerSlot::GainReadout {
            key::GAIN
        } else {
            key::PAN
        };
        if p.is_automation_reading_now(id, k) {
            return;
        }
        if slot == MixerSlot::GainReadout {
            let Some(g) = parse_db_to_gain(&text) else {
                return;
            };
            p.set_track_gain(id, g.clamp(0.0, fader_top_gain()));
        } else {
            let Some(pan) = parse_pan_label(&text) else {
                return;
            };
            p.set_track_pan(id, pan.clamp(-1.0, 1.0));
        }
        self.after_track_edit(ui);
    }

    fn mixer_state(&self, id: Uuid) -> zonus_app_core::track_layout::TrackState {
        self.mixer
            .strips
            .iter()
            .chain(self.mixer.master.iter())
            .find(|s| s.id == id)
            .map(|s| s.state)
            .unwrap_or_default()
    }

    /// A right-click: a strip's menu on a track's strip, the mixer's own elsewhere.
    fn mixer_context(&mut self, ui: &mut Ui, x: f32, y: f32) {
        if let Some((id, slot, rect)) = self.mixer.slot_at(x as i32, y as i32) {
            // S's right-click: solo-safe, isolated from other solos (C++ `SoloButton`).
            if slot == zonus_app_core::mixer::MixerSlot::Solo {
                let safe = self.mixer_state(id).solo_safe;
                self.session.project.set_track_solo_safe(id, !safe);
                self.after_track_edit(ui);
                return;
            }
            // FX's right-click: always live, as S takes solo-safe; the master keeps its menu.
            if slot == zonus_app_core::mixer::MixerSlot::Fx {
                let live = self.mixer_state(id).always_live;
                let p = &mut self.session.project;
                if zonus_app_core::track_commands::toggle_always_live(p, id, live) {
                    self.after_track_edit(ui);
                    return;
                }
            }
            if self.mixer_send_context(ui, id, slot, rect) {
                return;
            }
            if let zonus_app_core::mixer::MixerSlot::Insert(i) = slot
                && self.mixer_insert_context(ui, id, i, rect)
            {
                return;
            }
        }
        let track = self
            .mixer
            .slot_at(x as i32, y as i32)
            .map(|(id, ..)| id)
            .filter(|id| self.mixer.master.as_ref().is_none_or(|m| m.id != *id));
        let rows = match track {
            Some(t) => {
                let mut rows = mm::strip_menu(&self.session.project, t);
                rows.extend(self.mixer_cue_strip_items(t));
                rows
            }
            None => {
                // The cue mix's section first: what is on screen is not the main mix.
                let mut rows = self.mixer_cue_section();
                rows.extend(mm::mixer_menu(
                    &self.session.project,
                    &self.view,
                    &self.model.settings,
                ));
                self.with_section(rows, zonus_app_core::shell_model::ContextScope::Mixer)
            }
        };
        self.mixer_menu_track = Some(track);
        let Some(i) = self.main_view() else {
            return;
        };
        self.views[i].1.show_mixer_menu(ui, &rows, x, y);
    }

    pub(crate) fn mixer_menu_choice(&mut self, ui: &mut Ui, id: u32) {
        if self.mixer_route_choice(ui, id) {
            return;
        }
        let Some(track) = self.mixer_menu_track.take() else {
            return;
        };
        if self.mixer_cue_choice(ui, track, id) {
            return;
        }
        let before = (
            self.session.project.pan_law(),
            self.session.project.tracks().len(),
        );
        let p = &mut self.session.project;
        match mm::perform(p, &mut self.view, &mut self.model.settings, track, id) {
            MixerMenuOutcome::Project => {
                // The pan law and a track added (a VCA) build the engine again; a gain baked in (a
                // VCA coalesced) is a live parameter.
                let after = (
                    self.session.project.pan_law(),
                    self.session.project.tracks().len(),
                );
                if after != before {
                    if let Err(e) = self.adopt_engine() {
                        eprintln!("zonus: {e}");
                    }
                    self.refresh_arrangement(ui);
                } else {
                    self.after_track_edit(ui);
                }
            }
            MixerMenuOutcome::Settings => {
                self.store_mixer_settings();
                self.refresh_mixer(ui);
            }
            MixerMenuOutcome::View => {
                self.store_hidden_tracks();
                self.refresh_mixer(ui);
            }
            MixerMenuOutcome::Refused(why) => self.status(ui, &why),
            MixerMenuOutcome::TypeLayout(what, text) => {
                self.refresh_arrangement(ui);
                self.open_layout_name(ui, what, &text);
            }
            MixerMenuOutcome::Nothing => {}
        }
    }

    /// A press on a strip; true when it edited the project.
    fn mixer_press(&mut self, ui: &mut Ui, x: f32, y: f32, clicks: u8, m: StripIntent) -> bool {
        // A mini graph's edge resizes it: checked before anything under it, which the grip overlaps.
        // Then a handle inside a device's own picture, before the positions around it.
        if self.mixer_preview_press(x, y) || self.mixer_handle_press(x, y) {
            return false;
        }
        // The layout's name in the header is text to type into (a named layout's).
        if self.mixer_layout_name_press(ui, x, y) {
            return false;
        }
        let Some((id, slot, rect)) = self.mixer.slot_at(x as i32, y as i32) else {
            return false;
        };
        // In a cue mix the strips' fader, pan, M, Ø and OUT are their sends', the master's M and S
        // the bus's.
        if self
            .mixer_cue_press(ui, (id, slot, rect), y, clicks, m.solo_exclusive)
            .is_some()
        {
            return false;
        }
        let st = self
            .mixer
            .strips
            .iter()
            .chain(self.mixer.master.iter())
            .find(|s| s.id == id)
            .map(|s| s.state)
            .unwrap_or_default();
        let p = &mut self.session.project;
        match slot {
            MixerSlot::Input => p.set_track_monitoring(id, !st.monitoring),
            MixerSlot::Arm => p.set_track_armed(id, !st.armed),
            MixerSlot::Mute if p.is_automation_reading_now(id, key::MUTED) => return false,
            MixerSlot::Mute => p.set_track_muted(id, !st.muted),
            MixerSlot::Solo if m.solo_exclusive => p.set_track_solo_exclusive(id),
            MixerSlot::Solo => p.set_track_soloed(id, !st.soloed),
            MixerSlot::Fader if clicks >= 2 => p.set_track_gain(id, 1.0),
            MixerSlot::Pan if clicks >= 2 => p.set_track_pan(id, 0.0),
            MixerSlot::Fader | MixerSlot::Pan => {
                let fader = slot == MixerSlot::Fader;
                let (gesture, value, hslot) = if fader {
                    (
                        ParamGesture::new(0.0, f64::from(fader_top_gain()), 1.0),
                        fader_gain_at(rect, y),
                        Slot::Fader,
                    )
                } else {
                    (ParamGesture::new(-1.0, 1.0, 0.0), st.pan, Slot::Pan)
                };
                let mut drag = MixerDrag {
                    id,
                    slot: hslot,
                    fader: rect,
                    start_y: y,
                    start: value,
                    gesture,
                };
                let mut steps = drag.gesture.grab();
                // A press on the fader jumps it to where it was pressed.
                steps.extend(drag.gesture.changed(f64::from(value)));
                self.mixer_drag = Some(drag);
                self.apply_steps(id, hslot, steps);
                return false;
            }
            // The master's meter is the output's; a click on it also restarts LUFS-I.
            // (A cue bus in the column meters the bus: its own peak, below.)
            MixerSlot::Meter
                if self.mixer.cue_bus().is_none()
                    && self.mixer.master.as_ref().is_some_and(|m| m.id == id) =>
            {
                self.metering.reset_output_peak();
                self.audio.handle.live().loudness().reset_integrated();
            }
            MixerSlot::Meter => self.metering.reset_track_peak(id),
            MixerSlot::WidthGrip if clicks >= 2 => p.set_track_mixer_width(id, 0),
            MixerSlot::WidthGrip => {
                let start_w = self.mixer.strip_width(id);
                self.mixer_press = Some(MixerPress::Width {
                    id,
                    start_x: x,
                    start_w,
                });
            }
            // A click, or a double click, opens the field on its release; a drag does not.
            MixerSlot::GainReadout | MixerSlot::PanReadout => {
                self.mixer_press = Some(MixerPress::Readout {
                    id,
                    slot,
                    at: (x, y),
                    moved: false,
                });
            }
            // A plain press on a name also arms the strip's move; ⌘ or ⇧ make it a selection edit
            // alone. Asked before this press selects it: a second click on the selected track's
            // name names it, on the release.
            MixerSlot::Name if !m.toggle && !m.range => {
                let name = (clicks == 1 && self.view.is_sole_selected_track(id)).then_some(id);
                self.mixer_reorder_arm(id, x, name);
                self.mixer_select(id, false, false);
            }
            MixerSlot::Name | MixerSlot::Body => self.mixer_select(id, m.toggle, m.range),
            MixerSlot::Phase => p.set_track_phase_invert(id, !st.phase),
            MixerSlot::Fx => {
                // The power half switches the chain; the FX half opens its panel. Stacked on a
                // strip, side by side on the master's row.
                let master = self.mixer.master.as_ref().is_some_and(|m| m.id == id);
                let power = if master {
                    x >= (rect.x + rect.w / 2) as f32
                } else {
                    y >= (rect.y + rect.h / 2) as f32
                };
                if power {
                    // Heard and shown already.
                    self.set_chain_bypass(ui, id, !st.fx_bypassed);
                    return false;
                } else {
                    let pad = self.mixer_pad_for_fx(ui, rect);
                    self.request_track_fx(id, pad);
                    return false;
                }
            }
            MixerSlot::Mono | MixerSlot::Dim => {
                // Monitor only, the engine's: nothing in the document changes.
                let live = self.audio.handle.live();
                if slot == MixerSlot::Mono {
                    live.set_mono(!live.is_mono());
                } else {
                    live.set_dim(!live.is_dim());
                }
                return false;
            }
            // The pads and the send positions: menus, lists and a level drag of their own.
            MixerSlot::SendsPad
            | MixerSlot::ReceivesPad
            | MixerSlot::InPad
            | MixerSlot::OutPad
            | MixerSlot::Send(_)
            | MixerSlot::VcaSlot => {
                return self
                    .mixer_route_press(ui, id, slot, rect, (x, y), m.reset)
                    .unwrap_or(false);
            }
            MixerSlot::Insert(i) => {
                self.mixer_insert_press(ui, id, i, rect);
                return false;
            }
            // Double-click: 100 %, normal.
            MixerSlot::Width if clicks >= 2 => p.set_track_width(id, 1.0),
            MixerSlot::Width => {
                let start = p.track_width(id);
                self.mixer_press = Some(MixerPress::StereoWidth {
                    id,
                    start_y: y,
                    start,
                });
                return false;
            }
        }
        matches!(
            slot,
            MixerSlot::Input
                | MixerSlot::Arm
                | MixerSlot::Mute
                | MixerSlot::Solo
                | MixerSlot::Fader
                | MixerSlot::Pan
                | MixerSlot::Width
                | MixerSlot::Phase
                | MixerSlot::Fx
        )
    }

    /// A pad of the mixer's, in the coordinates the track FX panel's request takes: the header
    /// column's, which `request_track_fx` places on the screen.
    pub(crate) fn mixer_pad_for_fx(
        &self,
        ui: &Ui,
        r: zonus_app_core::geometry::Rect,
    ) -> zonus_app_core::track_slots::Rect {
        use super::cables::CableView;
        // On the screen, so a mixer floating in its own window is placed where it is.
        let at = |v| {
            self.cable_view_rect(ui, v)
                .map_or((0, 0), |r| (r.x as i32, r.y as i32))
        };
        let (mixer, headers) = (at(CableView::Mixer), at(CableView::Headers));
        zonus_app_core::track_slots::Rect {
            x: mixer.0 - headers.0 + r.x,
            y: mixer.1 - headers.1 + r.y,
            w: r.w,
            h: r.h,
        }
    }

    /// A plain click selects the track alone, `select.toggle` adds or removes it, `select.range`
    /// selects the run in strip order.
    fn mixer_select(&mut self, id: Uuid, toggle: bool, range: bool) {
        self.view.clear_clip_selection();
        self.view.clear_comp_selection();
        if toggle {
            self.view.toggle_track_selection(id);
        } else if range {
            let order: Vec<Uuid> = self.mixer.strips.iter().map(|s| s.id).collect();
            let range = self.view.range_to_track(&order, id);
            self.view.set_selected_tracks(range, Some(id));
        } else {
            self.view.select_track(Some(id));
        }
    }

    /// The held control follows the pointer, and the release commits it.
    fn mixer_move(&mut self, ui: &mut Ui, y: f32, released: bool) {
        let Some(mut d) = self.mixer_drag.take() else {
            return;
        };
        let value = match d.slot {
            Slot::Fader => fader_gain_at(d.fader, y),
            _ => dragged_pan(d.start, d.start_y - y, 120.0),
        };
        let steps = if released {
            d.gesture.release(f64::from(value))
        } else {
            d.gesture.changed(f64::from(value))
        };
        let (id, slot) = (d.id, d.slot);
        if !released {
            self.mixer_drag = Some(d);
        }
        self.apply_steps(id, slot, steps);
        if released {
            self.after_track_edit(ui);
        } else {
            self.show_arrangement(ui);
        }
    }
}

/// The fader's rect in the toolkit's terms.
fn fader_rect(r: IRect) -> zonus_ui::Rect {
    zonus_ui::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

/// The gain a pointer at `y` stands for on a strip's fader in `r`, read back the way zonus-ui's
/// `paint_fader` drew it.
pub(crate) fn fader_gain_at(r: IRect, y: f32) -> f32 {
    gain_at_proportion(zonus_ui::fader_proportion_at(fader_rect(r), y))
}

/// The height of `gain`'s cap centre on a strip's fader in `r` (the tests' pointer).
#[cfg(test)]
pub(crate) fn fader_pos(r: IRect, gain: f32) -> f32 {
    zonus_ui::fader_y(
        fader_rect(r),
        zonus_app_core::fader_look::gain_proportion(gain),
    )
}

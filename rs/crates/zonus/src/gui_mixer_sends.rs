//! The mixer's routing pads and send positions in the app (C++ `MixerViewMouse`'s pads,
//! `MixerViewSends`, `showMasterOutMenu`): S/R's halves open the send and receive lists under the
//! strip, IN, OUT and the VCA slot open their menus, the master's OUT picks the bus the mix leaves
//! on, and a send position adds a send, opens the list, or drags its level and commits once.

use zonus_app_core::geometry::Rect as IRect;
use zonus_app_core::mixer::MixerSlot;
use zonus_app_core::mixer_menu as mm;
use zonus_app_core::mixer_sends::{self as ms, Release, SendDrag, SlotMenu, SlotPress};
use zonus_app_core::routing_menus as rm;
use zonus_app_core::send_cable::{CableDrag, Source};
use zonus_app_core::send_list::{ListKind, SendList};
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;

/// What a cable armed in the mixer does when the press never moves: the click it was.
#[derive(Clone, Debug, PartialEq)]
pub enum CableClick {
    /// S/R's half: its list, under the pad.
    List(ListKind, IRect),
    /// An empty send position: the tracks a send could go to.
    AddMenu(Vec<zonus_app_core::menu_rows::MenuRow>, IRect),
}

/// What a menu opened from a strip's pad or position is about, so its choice goes back there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerMenuFor {
    /// IN, OUT or the VCA slot of a track: `routing_menus`.
    Routing(Uuid),
    /// The master's OUT.
    MasterOut,
    /// An empty send position: the tracks a send could go to.
    AddSend(Uuid),
    /// Send `index` of a track, opened while it went to `target`.
    SendSlot {
        track: Uuid,
        index: usize,
        target: Uuid,
    },
    /// A strip's tap pad in a cue mix: its send into the bus.
    CueTap(Uuid),
    /// An insert position's device.
    Insert { track: Uuid, device: Uuid },
}

impl ZonusApp {
    /// The project's output busses, by name: what the master's OUT offers.
    fn mixer_out_busses(&self) -> Vec<String> {
        self.session
            .project
            .output_bus_layout()
            .iter()
            .map(|b| b.name.clone())
            .collect()
    }

    /// A list opened under `pad` (the strips' pixels): `track`'s sends or receives.
    fn open_mixer_send_list(&mut self, ui: &mut Ui, track: Uuid, kind: ListKind, pad: IRect) {
        let list = SendList::of(&self.session.project, track, kind);
        let anchor = zonus_ui::Rect::new(pad.x as f32, pad.y as f32, pad.w as f32, pad.h as f32);
        let popup = self
            .main_view()
            .and_then(|i| self.views[i].1.mixer.as_ref())
            .and_then(|m| m.open_send_list(ui, list.clone(), anchor));
        self.send_list = popup.map(|id| (id, list));
    }

    pub(crate) fn show_mixer_menu_for(
        &mut self,
        ui: &mut Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        at: IRect,
        what: MixerMenuFor,
    ) {
        self.mixer_menu_for = Some(what);
        if let Some(i) = self.main_view() {
            self.views[i]
                .1
                .show_mixer_menu(ui, rows, at.x as f32, (at.y + at.h) as f32);
        }
    }

    /// A press on a pad or a send position of `track`, at `rect`. True when it edited the
    /// project; `None` when `slot` is not one of these.
    pub(crate) fn mixer_route_press(
        &mut self,
        ui: &mut Ui,
        track: Uuid,
        slot: MixerSlot,
        rect: IRect,
        (x, y): (f32, f32),
        reset: bool,
    ) -> Option<bool> {
        let master = self.mixer.master.as_ref().is_some_and(|m| m.id == track);
        match slot {
            // Armed, not started: a press that never moves opens the half's list on the release.
            MixerSlot::SendsPad => {
                self.arm_mixer_cable(track, false, x, y, CableClick::List(ListKind::Sends, rect))
            }
            MixerSlot::ReceivesPad => self.arm_mixer_cable(
                track,
                true,
                x,
                y,
                CableClick::List(ListKind::Receives, rect),
            ),
            MixerSlot::OutPad if master => {
                let current = self.session.project.master_output_bus_name();
                let rows = mm::master_out_menu(&current, &self.mixer_out_busses());
                self.show_mixer_menu_for(ui, &rows, rect, MixerMenuFor::MasterOut);
            }
            MixerSlot::InPad | MixerSlot::OutPad | MixerSlot::VcaSlot => {
                let l = self.routing_lists();
                let p = &self.session.project;
                let rows = match slot {
                    MixerSlot::InPad => rm::input_menu(p, track, &l.in_busses, &l.sources),
                    MixerSlot::OutPad => rm::output_menu(p, track, &l.out_busses, &l.ports),
                    _ => rm::vca_menu(p, track),
                };
                self.show_mixer_menu_for(ui, &rows, rect, MixerMenuFor::Routing(track));
            }
            MixerSlot::Send(position) => {
                let positions = self.mixer_send_positions(track);
                match ms::press(&mut self.session.project, track, position, positions, reset) {
                    // An empty position is where a cable starts; a click offers the tracks instead.
                    SlotPress::AddMenu(rows) => {
                        self.arm_mixer_cable(track, false, x, y, CableClick::AddMenu(rows, rect));
                    }
                    SlotPress::OpenList => {
                        self.open_mixer_send_list(ui, track, ListKind::Sends, rect)
                    }
                    SlotPress::Edited => return Some(true),
                    SlotPress::Drag(mut d) => {
                        d.start_at(y.round() as i32);
                        self.mixer_press = Some(super::mixer::MixerPress::SendLevel(d, rect));
                    }
                    SlotPress::Nothing => {}
                }
            }
            _ => return None,
        }
        Some(false)
    }

    /// How many send positions `track`'s strip shows now.
    fn mixer_send_positions(&self, track: Uuid) -> usize {
        self.mixer
            .placed()
            .into_iter()
            .find(|(s, _)| s.id == track)
            .map_or(0, |(_, r)| r.sends.len())
    }

    /// A right-click on a send position holding a send: its menu. False anywhere else.
    pub(crate) fn mixer_send_context(
        &mut self,
        ui: &mut Ui,
        track: Uuid,
        slot: MixerSlot,
        rect: IRect,
    ) -> bool {
        let MixerSlot::Send(position) = slot else {
            return false;
        };
        let sends = self.session.project.sends(track);
        let positions = self.mixer_send_positions(track);
        let content = zonus_app_core::mixer_send_layout::content_at(
            position as i32,
            positions as i32,
            sends.len() as i32,
        );
        let zonus_app_core::mixer_send_layout::Content::Send(index) = content else {
            return false;
        };
        let mut rows = ms::slot_menu(&self.session.project, track, index);
        rows.extend(self.mixer_cue_send_items(sends[index].target));
        let what = MixerMenuFor::SendSlot {
            track,
            index,
            target: sends[index].target,
        };
        self.show_mixer_menu_for(ui, &rows, rect, what);
        true
    }

    /// A send level being dragged: live in the strip, committed on `released`.
    pub(crate) fn mixer_send_drag(
        &mut self,
        ui: &mut Ui,
        mut d: SendDrag,
        pad: IRect,
        y: f32,
        released: bool,
    ) {
        if !released {
            let mods = zonus_app_ui::convert::mods(&ui.modifiers());
            let fine = self
                .held(mods)
                .is(zonus_app_core::keymap_defaults::role::DRAG_FINE);
            let key = zonus_model::automation_target::send_gain_key(d.target);
            let was_moving = d.moved();
            if let Some(gain) = d.drag_to(&self.session.project, y.round() as i32, fine) {
                // A write pass opens on the first real movement, not on the press: a click on a
                // position is not a touch of the level.
                if !was_moving {
                    self.automation_touch_key(d.track, &key, true);
                }
                // Heard while held; the box is written on the release.
                self.audio.handle.set_send_gain_live(d.track, d.index, gain);
                self.automation_sample_key(d.track, &key, gain);
                self.mixer.held_send = Some((d.track, d.index, gain));
                self.show_mixer(ui);
            }
            self.mixer_press = Some(super::mixer::MixerPress::SendLevel(d, pad));
            return;
        }
        self.mixer.held_send = None;
        // Touch closes BEFORE the commit, as the fader's gesture keeps it: the pass ends, then the
        // box takes the value (which `sendedit` refuses while an envelope reads it).
        if d.moved() {
            let key = zonus_model::automation_target::send_gain_key(d.target);
            self.automation_touch_key(d.track, &key, false);
        }
        match d.release(&mut self.session.project) {
            Release::Committed => self.after_send_edit(ui),
            Release::Click => self.open_mixer_send_list(ui, d.track, ListKind::Sends, pad),
            Release::Nothing => self.show_mixer(ui),
        }
    }

    /// The engine takes the sends again, and every view shows them.
    pub(crate) fn after_send_edit(&mut self, ui: &mut Ui) {
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.refresh_arrangement(ui);
    }

    /// A choice from a menu a pad or a position opened. False when none was open.
    pub(crate) fn mixer_route_choice(&mut self, ui: &mut Ui, id: u32) -> bool {
        let Some(what) = self.mixer_menu_for.take() else {
            return false;
        };
        let edited = match what {
            MixerMenuFor::CueTap(track) => return self.mixer_cue_choice(ui, Some(track), id),
            MixerMenuFor::Insert { track, device } => {
                self.mixer_insert_choice(ui, track, device, id);
                return true;
            }
            MixerMenuFor::SendSlot { target, .. } if zonus_app_core::cue_mix::is_cue_item(id) => {
                return self.mixer_cue_choice(ui, Some(target), id);
            }
            MixerMenuFor::Routing(track) => {
                self.routing_choice(ui, track, id);
                return true;
            }
            MixerMenuFor::MasterOut => match mm::master_out_choice(id, &self.mixer_out_busses()) {
                Some(bus) => {
                    // The project keeps the portable choice; the machine's settings, which bind the
                    // bus to channels, the live one (in memory: the settings are read only).
                    self.session.project.set_master_output_bus_name(&bus);
                    self.audio_settings.master_output_bus = bus;
                    true
                }
                None => false,
            },
            MixerMenuFor::AddSend(track) => ms::add(&mut self.session.project, track, id),
            MixerMenuFor::SendSlot {
                track,
                index,
                target,
            } => match ms::perform(&mut self.session.project, track, index, target, id) {
                SlotMenu::Edited => true,
                SlotMenu::OpenList => {
                    let pad = self
                        .mixer
                        .placed()
                        .into_iter()
                        .find(|(s, _)| s.id == track)
                        .and_then(|(_, r)| r.sends.get(index).copied())
                        .unwrap_or_default();
                    self.open_mixer_send_list(ui, track, ListKind::Sends, pad);
                    false
                }
                SlotMenu::Nothing => false,
            },
        };
        if edited {
            self.after_send_edit(ui);
        }
        true
    }

    /// A cable armed on `track` at (x, y): the selection's when the track is part of one.
    fn arm_mixer_cable(&mut self, track: Uuid, receive: bool, x: f32, y: f32, click: CableClick) {
        let source = Source::pulled_from(track, receive, self.view.selected_tracks());
        self.mixer.cable = Some(CableDrag::arm(&self.session.project, source, x, y));
        self.mixer_press = Some(super::mixer::MixerPress::Cable(click));
    }

    /// The pointer at (x, y) with a cable armed in the mixer, or let go there (`alt`: pre-fader).
    pub(crate) fn mixer_cable_move(
        &mut self,
        ui: &mut Ui,
        click: CableClick,
        x: f32,
        y: f32,
        released: bool,
    ) {
        use super::cables::CableView;
        if !released {
            // Near either end of the strips, scroll: the track wanted is as likely as not off
            // screen.
            if self.mixer.cable.as_ref().is_some_and(|c| c.started)
                && self.mixer.edge_scroll(x.round() as i32)
            {
                self.show_mixer(ui);
            }
            self.cable_follow(ui, CableView::Mixer, x, y);
            self.mixer_press = Some(super::mixer::MixerPress::Cable(click));
            return;
        }
        // `send.preFader` held on the release: pre-fader, the tap a monitor send wants.
        let mods = zonus_app_ui::convert::mods(&ui.modifiers());
        let pre = self
            .held(mods)
            .is(zonus_app_core::keymap_defaults::role::SEND_PRE_FADER);
        if self.cable_drop(ui, CableView::Mixer, x, y, pre) != Some(false) {
            return;
        }
        // It never moved: the click it was.
        let Some(c) = self.mixer.cable.take() else {
            return;
        };
        match click {
            CableClick::List(kind, pad) => self.open_mixer_send_list(ui, c.source.track, kind, pad),
            CableClick::AddMenu(rows, pad) => {
                self.show_mixer_menu_for(ui, &rows, pad, MixerMenuFor::AddSend(c.source.track));
            }
        }
        self.show_mixer(ui);
    }
}

//! The S/R, IN, OUT and VCA pads in the app (C++ `trackio::showInputMenu`, `showOutputMenu` and
//! `showVcaMenu`, opened from `handleSlotMouseDown`): a press opens the pad's menu under it, the
//! choice is `routing_menus::perform`'s, and the engine takes the routing again. And the Routing
//! panel (C++ `RoutingPanel`, its host's `setTrack`): the selected track's input, feed and lists
//! shown on every refresh; the input through the IN pad's own menu, the feed as
//! `set_master_send`, a list's events as the S/R popup's are (`apply_list_event`).

use zonus_app_core::audio_settings::AudioBus;
use zonus_app_core::routing_menus as rm;
use zonus_app_core::routing_panel::RoutingPanel;
use zonus_app_core::track_slots::Slot;
use zonus_app_ui::routing_panel_view::RoutingAction;
use zonus_app_ui::shell_view::ShellEvent;
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;
use super::header_menus::HeaderMenuTarget;
use super::send_list::ListOutcome;

/// What the routing menus are built from and chosen against: the machine's busses and the
/// engine's MIDI sources and open output ports. Read again for the choice -- they change only
/// with the audio and MIDI settings, which a menu open over the header cannot.
pub(crate) struct Lists {
    pub(crate) in_busses: Vec<AudioBus>,
    pub(crate) sources: Vec<String>,
    pub(crate) out_busses: Vec<String>,
    pub(crate) ports: Vec<String>,
}

impl ZonusApp {
    pub(crate) fn routing_lists(&self) -> Lists {
        let s = &self.audio_settings;
        Lists {
            in_busses: s.input_busses.clone(),
            sources: self.audio.handle.midi_source_names().to_vec(),
            out_busses: s.output_busses.iter().map(|b| b.name.clone()).collect(),
            ports: self.audio.handle.midi_output_names(),
        }
    }

    /// A press on a track's IN, OUT or VCA pad opens its menu under the pad, on S/R the list of
    /// the half pressed. False anywhere else.
    pub(crate) fn routing_pad_press(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        let Some((track, slot, r)) = self.arrangement.slot_at(x, y).filter(|(_, s, _)| {
            matches!(
                s,
                Slot::SendsReceives | Slot::Input | Slot::Output | Slot::Vca
            )
        }) else {
            return false;
        };
        if slot == Slot::SendsReceives {
            // Armed, not started: a press that never moves opens the half's list on the release.
            self.arm_cable(track, r, x, y);
            return true;
        }
        let l = self.routing_lists();
        let p = &self.session.project;
        let rows = match slot {
            Slot::Input => rm::input_menu(p, track, &l.in_busses, &l.sources),
            Slot::Output => rm::output_menu(p, track, &l.out_busses, &l.ports),
            _ => rm::vca_menu(p, track),
        };
        self.header_menu_target = Some(HeaderMenuTarget::Routing(track));
        if let Some(panel) = self.main_arrangement() {
            panel.show_headers_menu(ui, &rows, r.x as f32, (r.y + r.h) as f32);
        }
        true
    }

    /// The IN (`input`) or OUT menu of `track` where the track's menu was opened (its Input... and
    /// Output... items): the cells' own menus, reached on a lane too short to show them.
    pub(crate) fn routing_menu_here(&mut self, ui: &mut Ui, track: Uuid, input: bool) {
        let Some((headers, at)) = self.menu_anchor else {
            return;
        };
        let Some(r) = ui.rect(headers) else {
            return;
        };
        let l = self.routing_lists();
        let p = &self.session.project;
        let rows = if input {
            rm::input_menu(p, track, &l.in_busses, &l.sources)
        } else {
            rm::output_menu(p, track, &l.out_busses, &l.ports)
        };
        self.header_menu_target = Some(HeaderMenuTarget::Routing(track));
        if let Some(panel) = self.main_arrangement() {
            panel.show_headers_menu(ui, &rows, at.x - r.x, at.y - r.y);
        }
    }

    /// A choice from a routing menu on `track`.
    pub(crate) fn routing_choice(&mut self, ui: &mut Ui, track: Uuid, id: u32) {
        // OUT's "Range…": a range is typed first.
        if rm::wants_parent_range(&self.session.project, track, id) {
            self.ask_range(ui, super::matrix::RangeFor::Parent(track), None);
            return;
        }
        let l = self.routing_lists();
        let p = &mut self.session.project;
        if rm::perform(
            p,
            track,
            id,
            &l.in_busses,
            &l.sources,
            &l.out_busses,
            &l.ports,
        ) {
            // Busses, feeds, ports and groups are all the engine's to resolve.
            if let Err(e) = self.adopt_engine() {
                eprintln!("zonus: {e}");
            }
            self.refresh_arrangement(ui);
        }
    }
}

impl ZonusApp {
    /// The routing matrix's or the Routing panel's report (one arm in the event loop for both).
    pub(crate) fn routing_view_event(&mut self, ui: &mut Ui, e: ShellEvent) {
        match e {
            ShellEvent::Matrix(e) => self.matrix_event(ui, e),
            ShellEvent::Routing(a) => self.routing_panel_event(ui, a),
            ShellEvent::Prompt(id, a) => self.prompt_answer(ui, id, a),
            ShellEvent::PianoRoll(a) => self.piano_roll_event(ui, a),
            _ => {}
        }
    }

    /// The panel shows the selected track as the project has it now.
    pub(crate) fn refresh_routing_panel(&mut self, ui: &mut Ui) {
        let model = RoutingPanel::of(
            &self.session.project,
            self.view.selected_track(),
            &self.audio_settings.input_busses,
            self.routing_views
                .panel_width
                .unwrap_or(zonus_app_core::send_list::WIDTH),
        );
        if let Some(i) = self.main_view()
            && let Some(panel) = &self.views[i].1.routing
        {
            panel.show(ui, &model);
        }
        self.routing_views.panel = model;
    }

    pub(crate) fn routing_panel_event(&mut self, ui: &mut Ui, a: RoutingAction) {
        // The width first: the lists are laid out before any track is selected.
        if let RoutingAction::List(_, zonus_app_ui::send_list::SendListEvent::Resized(w)) = a {
            let w = w.round() as i32;
            if self.routing_views.panel_width != Some(w) {
                self.routing_views.panel_width = Some(w);
                self.refresh_routing_panel(ui);
            }
            return;
        }
        let Some(track) = self.routing_views.panel.track else {
            return;
        };
        match a {
            RoutingAction::Input => {
                let l = self.routing_lists();
                let rows = rm::input_menu(&self.session.project, track, &l.in_busses, &l.sources);
                self.show_routing_menu(ui, None, &rows);
            }
            RoutingAction::InputMenu(id) => self.routing_choice(ui, track, id),
            RoutingAction::Feed(on) => {
                self.session.project.set_master_send(track, on);
                if let Err(e) = self.adopt_engine() {
                    eprintln!("zonus: {e}");
                }
                self.refresh_arrangement(ui);
            }
            RoutingAction::List(n, e) => {
                let Some(mut list) = self.routing_views.panel.lists.get(n).cloned() else {
                    return;
                };
                let outcome = self.apply_list_event(&mut list, e);
                if let ListOutcome::Edited = outcome {
                    self.after_list_edit(ui, &mut list);
                }
                if let Some(slot) = self.routing_views.panel.lists.get_mut(n) {
                    *slot = list;
                }
                // The lists first: a menu stands under the cell its list says opened it.
                self.show_routing_lists(ui);
                match outcome {
                    ListOutcome::Menu(rows) => self.show_routing_menu(ui, Some(n), &rows),
                    ListOutcome::Range(r, route) => {
                        self.ask_range(ui, super::matrix::RangeFor::Send(r, route), None)
                    }
                    ListOutcome::Edited | ListOutcome::Nothing => {}
                }
            }
        }
    }

    fn show_routing_menu(
        &self,
        ui: &mut Ui,
        list: Option<usize>,
        rows: &[zonus_app_core::menu_rows::MenuRow],
    ) {
        if let Some(i) = self.main_view() {
            self.views[i].1.show_routing_menu(ui, list, rows);
        }
    }

    /// The lists as they stand now, a held knob included (the rest of the panel is unchanged).
    fn show_routing_lists(&self, ui: &mut Ui) {
        if let Some(i) = self.main_view()
            && let Some(panel) = &self.views[i].1.routing
        {
            panel.show(ui, &self.routing_views.panel);
        }
    }
}

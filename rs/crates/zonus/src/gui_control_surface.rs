//! The MIDI control surface in the app (lane I, P6 step 9; C++ `ControlSurfaceHost` with its
//! panel): the library loaded from the settings folder, its claims published on the engine's MIDI
//! sources, the claimed messages drained and carried out -- a command through the app's command
//! path, a fader or pan written live and committed after a pause as one undo step, a switch as its
//! own step, the bank, a controller sent back out on the Control Surface source -- and Settings >
//! MIDI Control. Every change to the library is saved at once. The MIDI thread wakes the loop when
//! it queues a message (C++: an `AsyncUpdater`), and the loop's idle drains the queue dry.

use std::time::Instant;

use zonus_app_core::commands::CommandId;
use zonus_app_core::control_surface_host::{Commit, SurfaceHost, TrackRef};
use zonus_app_core::midi_control_page::{
    MappingEdit, MappingEditor, MappingRow, MidiControlPage, bank_text, describe_target,
    device_items, edit_mapping, editor_for, mapping_rows,
};
use zonus_app_core::name_edit::accepted;
use zonus_app_ui::midi_control_view::{MidiControlAction, MidiControlShown, config_menu};
use zonus_box::Uuid;
use zonus_model::control_surface::{Action, BoolOp, Target, TargetKind};
use zonus_ui::WindowKey;
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use super::command_picker::PickTarget;
use crate::gui::{Host, ZonusApp};

/// Which name the field over the configuration picker is typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Naming {
    New,
    Duplicate,
    Rename,
}

#[derive(Default)]
pub(crate) struct SurfaceUi {
    pub host: SurfaceHost,
    loaded: bool,
    page: MidiControlPage,
    naming: Option<(Naming, String)>,
}

/// What the page shows, owned (the view borrows it).
pub(crate) struct MidiControlOwned {
    configs: Vec<String>,
    active: usize,
    naming: Option<String>,
    can_delete: bool,
    active_name: String,
    has_overrides: bool,
    fold_text: String,
    devices: Vec<String>,
    device: usize,
    monitor: String,
    learning: bool,
    strips: i32,
    bank: String,
    rows: Vec<MappingRow>,
    selected: Option<usize>,
    from_items: Vec<String>,
    editor: Option<MappingEditor>,
}

impl MidiControlOwned {
    pub(crate) fn shown(&self) -> MidiControlShown<'_> {
        MidiControlShown {
            configs: &self.configs,
            active: self.active,
            naming: self.naming.as_deref(),
            can_delete: self.can_delete,
            active_name: &self.active_name,
            has_overrides: self.has_overrides,
            fold_text: &self.fold_text,
            devices: &self.devices,
            device: self.device,
            monitor: &self.monitor,
            learning: self.learning,
            strips: self.strips,
            bank: &self.bank,
            rows: &self.rows,
            selected: self.selected,
            from_items: &self.from_items,
            editor: self.editor.as_ref(),
        }
    }
}

impl ZonusApp {
    /// The tracks the strips count through: every track but the master, in order.
    fn surface_tracks(&self) -> Vec<Uuid> {
        let master = self.session.project.master_track();
        self.session
            .project
            .tracks()
            .into_iter()
            .filter(|t| Some(*t) != master)
            .collect()
    }

    /// The library from the settings folder, once; its claims on the engine's sources.
    pub(crate) fn publish_surface_claims(&mut self) {
        let s = &mut self.settings_ui.surface;
        if !s.loaded {
            if let Some(dir) = &self.model.dir {
                s.host = SurfaceHost::load(dir);
            }
            s.loaded = true;
        }
        let sources = self.audio.handle.midi_source_names().to_vec();
        let claims = s.host.claims(&sources);
        let input = self.audio.handle.control_input();
        input.clear_claims();
        for (slot, key) in claims {
            input.claim(slot, key, true);
        }
    }

    /// The library changed: claims published again, saved.
    fn surface_changed(&mut self) {
        self.publish_surface_claims();
        if let Some(dir) = &self.model.dir
            && let Err(e) = self.settings_ui.surface.host.save(dir)
        {
            eprintln!("zonus: the MIDI control configurations were not saved: {e}");
        }
    }

    /// Who the MIDI thread wakes when it queues a message: the loop (`Shell::waker`).
    pub(crate) fn set_surface_waker(&mut self, wake: zonus_engine::control_input::ControlWaker) {
        self.audio.handle.control_input().set_waker(Some(wake));
    }

    /// The monitor on while Settings is open (C++: while its panel lives), off after.
    pub(crate) fn set_surface_monitoring(&mut self, on: bool) {
        self.audio.handle.control_input().set_monitoring(on);
    }

    fn surface_options(&self) -> Vec<zonus_app_core::control_surface_host::DeviceOption> {
        // The inputs the machine offers, as the app's I/O sees them (opened at start).
        let midi = self
            .settings_ui
            .audio
            .io
            .as_ref()
            .and_then(|io| io.midi.clone());
        let names = midi
            .and_then(|m| m.ports().ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.direction == zonus_io_api::MidiDirection::Input && !p.is_virtual)
            .map(|p| p.name)
            .collect::<Vec<_>>();
        let open = self.audio.handle.midi_source_names().to_vec();
        self.settings_ui
            .surface
            .host
            .device_options(&names, &|n| open.iter().any(|o| o == n))
    }

    fn describe_surface_target(&self, t: &Target) -> String {
        let tracks = self.surface_tracks();
        let host = &self.settings_ui.surface.host;
        describe_target(
            t,
            &|id| self.command_label()(CommandId(id as u32)),
            &|strip| {
                host.strip_track(&tracks, strip)
                    .map(|id| self.session.project.track_name(id))
            },
        )
    }

    pub(crate) fn midi_control_shown(&self) -> MidiControlOwned {
        let s = &self.settings_ui.surface;
        let map = s.host.map();
        let options = self.surface_options();
        let device = if map.device.is_empty() {
            0
        } else {
            options
                .iter()
                .position(|o| o.name == map.device)
                .map_or(0, |i| i + 1)
        };
        let selected = s.page.selected.filter(|i| *i < map.mappings.len());
        let editor = selected.map(|i| {
            editor_for(&map.mappings[i], &options, |t| {
                self.describe_surface_target(t)
            })
        });
        MidiControlOwned {
            configs: s.host.library().names(),
            active: s.host.library().active_index(),
            naming: s.naming.as_ref().map(|(_, t)| t.clone()),
            can_delete: s.host.library().len() > 1,
            active_name: map.name.clone(),
            has_overrides: map.has_device_overrides(),
            fold_text: if map.device.is_empty() {
                "Clear the device on every mapping".into()
            } else {
                format!("Bind every mapping to \"{}\"", map.device)
            },
            devices: device_items("Any device", &options),
            device,
            monitor: s.page.monitor.clone(),
            learning: s.page.learning,
            strips: map.strip_count,
            bank: bank_text(s.host.bank(), map.strip_count),
            rows: mapping_rows(map, &|t| self.describe_surface_target(t)),
            selected,
            from_items: device_items("(configuration)", &options),
            editor,
        }
    }

    fn show_midi_control(&mut self, ui: &mut zonus_ui::Ui) {
        self.close_picker(ui);
        let shown = self.midi_control_shown();
        if let Some(v) = self.settings_ui.view_mut() {
            v.midi_control.show(ui, &shown.shown());
        }
    }

    /// An edit of the active configuration's map through `f`; stored when it changed.
    fn edit_surface_map(
        &mut self,
        f: impl FnOnce(&mut zonus_model::control_surface::Map, &mut MidiControlPage) -> bool,
    ) {
        let s = &mut self.settings_ui.surface;
        let mut map = s.host.map().clone();
        if f(&mut map, &mut s.page) {
            s.host.set_map(map);
            self.surface_changed();
        }
    }

    pub(crate) fn midi_control_action(
        &mut self,
        host: &mut dyn Host,
        win: WindowKey,
        a: MidiControlAction,
    ) {
        match a {
            MidiControlAction::Config(i) => {
                self.flush_surface_commits(host.ui(), Instant::now(), true);
                let s = &mut self.settings_ui.surface;
                s.page.selected = None;
                if s.host.set_active(i) {
                    self.surface_changed();
                }
            }
            MidiControlAction::ConfigMenu(item) => {
                if !self.config_menu(host, win, item) {
                    return;
                }
            }
            MidiControlAction::Name(typed) => {
                let s = &mut self.settings_ui.surface;
                let naming = s.naming.take();
                if let (Some((n, _)), Some(name)) = (naming, typed.as_deref().and_then(accepted)) {
                    match n {
                        Naming::New => s.host.add_configuration(&name),
                        Naming::Duplicate => s.host.duplicate_active(&name),
                        Naming::Rename => s.host.rename_active(&name),
                    }
                    self.surface_changed();
                }
            }
            MidiControlAction::Device(i) => {
                let options = self.surface_options();
                let name = i
                    .checked_sub(1)
                    .and_then(|i| options.get(i))
                    .map_or("", |o| &o.name);
                if self.settings_ui.surface.host.set_surface_device(name) {
                    self.surface_changed();
                }
            }
            MidiControlAction::Learn => {
                let p = &mut self.settings_ui.surface.page;
                p.learning = !p.learning;
            }
            MidiControlAction::Add => self.edit_surface_map(|map, page| {
                page.add(map);
                true
            }),
            MidiControlAction::Remove => self.edit_surface_map(|map, page| page.remove(map)),
            MidiControlAction::Strips(n) => {
                self.settings_ui.surface.host.set_strip_count(n);
                self.surface_changed();
            }
            MidiControlAction::Row(r) => {
                self.settings_ui.surface.page.selected = r;
            }
            MidiControlAction::Edit(e) => {
                let options = self.surface_options();
                self.edit_surface_map(|map, page| {
                    page.selected
                        .is_some_and(|i| edit_mapping(map, i, &e, &options))
                });
            }
            MidiControlAction::PickCommand(anchor) => {
                self.open_picker(host, anchor, PickTarget::MidiControl, &|_| true);
                return;
            }
        }
        self.show_midi_control(host.ui());
    }

    /// An item of the configuration menu; false when nothing is to be shown again.
    fn config_menu(&mut self, host: &mut dyn Host, win: WindowKey, item: u32) -> bool {
        let s = &mut self.settings_ui.surface;
        s.page.selected = None;
        let name = s.host.map().name.clone();
        let lib = s.host.library();
        match item {
            config_menu::NEW => s.naming = Some((Naming::New, lib.unique_name("Untitled", None))),
            config_menu::DUPLICATE => {
                s.naming = Some((
                    Naming::Duplicate,
                    lib.unique_name(&format!("{name} copy"), None),
                ))
            }
            config_menu::RENAME => s.naming = Some((Naming::Rename, name)),
            config_menu::DELETE => {
                if s.host.remove_active() {
                    self.surface_changed();
                }
            }
            config_menu::FOLD => {
                s.host.fold_device_overrides_in();
                self.surface_changed();
            }
            config_menu::EXPORT => {
                let index = s.host.library().active_index();
                let Some(text) = s.host.export_configuration(index) else {
                    return false;
                };
                let dialog = FileDialog::new()
                    .title("Export MIDI control configuration")
                    .file_name(format!("{name}.midimap"))
                    .filter("MIDI control configuration", &["midimap"]);
                if let Some(path) = host.save_file(win, &dialog)
                    && let Err(e) = std::fs::write(&path, text)
                {
                    warn(
                        host,
                        win,
                        "Configuration not exported",
                        &format!("{}: {e}", path.display()),
                    );
                }
            }
            config_menu::IMPORT => {
                let dialog = FileDialog::new()
                    .title("Import MIDI control configuration")
                    .filter("MIDI control configuration", &["midimap", "json"]);
                let Some(path) = host.pick_files(win, &dialog).into_iter().next() else {
                    return false;
                };
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                if self.settings_ui.surface.host.import(&text).is_some() {
                    self.surface_changed();
                } else {
                    let why = format!("{}: not a MIDI control configuration", path.display());
                    warn(host, win, "Configuration not imported", &why);
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    /// The picker's command, as the selected mapping's target.
    pub(crate) fn surface_command_picked(&mut self, ui: &mut zonus_ui::Ui, id: CommandId) {
        let options = self.surface_options();
        self.edit_surface_map(|map, page| {
            page.selected
                .is_some_and(|i| edit_mapping(map, i, &MappingEdit::Command(id.0 as i32), &options))
        });
        self.close_picker(ui);
        self.show_midi_control(ui);
    }

    /// Everything the engine claimed or monitored since the last wake-up, carried out; then the
    /// fader moves whose pause is over. When the next pause ends.
    pub(crate) fn pump_control_surface(
        &mut self,
        host: &mut dyn Host,
        now: Instant,
    ) -> Option<Instant> {
        let mut arrived = Vec::new();
        {
            let input = self.audio.handle.control_input();
            while let Some(e) = input.pop() {
                arrived.push(e);
            }
        }
        let mut heard = None;
        for e in arrived {
            let device = self
                .audio
                .handle
                .midi_source_name(e.source)
                .unwrap_or_default()
                .to_string();
            let tracks = self.surface_tracks();
            let master = self.session.project.master_track();
            let handle = &self.audio.handle;
            let s = &mut self.settings_ui.surface;
            let bank = s.host.bank();
            let current = |t: &Target| -> f32 {
                let id = if t.kind == TargetKind::MasterGain {
                    master
                } else {
                    usize::try_from(t.strip)
                        .ok()
                        .and_then(|strip| tracks.get(bank + strip).copied())
                };
                let p = id.and_then(|id| handle.track_params(id));
                match (p, t.kind) {
                    (Some(p), TargetKind::TrackPan) => p.pan(),
                    (Some(p), _) => p.gain(),
                    (None, _) => 0.0,
                }
            };
            let got = s.host.receive(&device, &e.bytes, &current);
            if let Some(m) = got.monitored {
                heard = Some(m);
                let m = heard.as_ref().unwrap();
                let mut map = s.host.map().clone();
                if s.page.heard(&mut map, &m.device, &m.address, m.raw) {
                    s.host.set_map(map);
                    self.surface_changed();
                    self.show_midi_control(host.ui());
                }
            }
            if let Some(a) = got.action {
                self.surface_act(host, &a, now);
            }
        }
        if heard.is_some() {
            let text = self.settings_ui.surface.page.monitor.clone();
            if let Some(v) = self.settings_ui.view_mut() {
                v.midi_control.set_monitor(host.ui(), &text);
            }
        }
        self.flush_surface_commits(host.ui(), now, false);
        self.settings_ui.surface.host.next_commit_at()
    }

    /// An action carried out.
    fn surface_act(&mut self, host: &mut dyn Host, a: &Action, now: Instant) {
        let tracks = self.surface_tracks();
        match a.kind {
            TargetKind::None => {}
            TargetKind::Command => self.command(host, CommandId(a.command_id as u32)),
            TargetKind::BankLeft | TargetKind::BankRight => {
                let dir = if a.kind == TargetKind::BankLeft {
                    -1
                } else {
                    1
                };
                self.settings_ui.surface.host.bank_by(dir, tracks.len());
                self.show_midi_control(host.ui());
            }
            TargetKind::SendCc => {
                let Ok(slot) = self
                    .audio
                    .handle
                    .virtual_midi_source(zonus_engine::live_midi::CONTROL_SURFACE)
                else {
                    return;
                };
                let t = self.midi_now_ns();
                let value = (a.value * 127.0).round().clamp(0.0, 127.0) as u8;
                let status = 0xB0 | ((a.cc_channel.clamp(1, 16) - 1) as u8);
                self.audio.handle.inject_midi(
                    slot,
                    t,
                    &[status, a.cc_number.clamp(0, 127) as u8, value],
                );
            }
            TargetKind::MasterGain => {
                let Some(id) = self.session.project.master_track() else {
                    return;
                };
                if let Some(p) = self.audio.handle.track_params(id) {
                    p.set_gain(a.value);
                }
                let h = &mut self.settings_ui.surface.host;
                h.schedule_commit(TrackRef::Master, TargetKind::TrackGain, a.value, now);
                self.refresh_after_surface(host.ui());
            }
            kind => {
                let Some(id) = self.settings_ui.surface.host.strip_track(&tracks, a.strip) else {
                    return;
                };
                let params = self.audio.handle.track_params(id).cloned();
                let want = |now_on: bool| match a.bool_op {
                    BoolOp::Toggle => !now_on,
                    BoolOp::SetTrue => true,
                    BoolOp::SetFalse => false,
                };
                let p = &mut self.session.project;
                match kind {
                    TargetKind::TrackGain | TargetKind::TrackPan => {
                        if let Some(params) = &params {
                            if kind == TargetKind::TrackGain {
                                params.set_gain(a.value);
                            } else {
                                params.set_pan(a.value);
                            }
                        }
                        let h = &mut self.settings_ui.surface.host;
                        h.schedule_commit(TrackRef::Track(id), kind, a.value, now);
                    }
                    // A switch is its own undo step at once: there is no sweep to wait out.
                    TargetKind::TrackMute => {
                        p.set_track_muted(id, want(params.is_some_and(|q| q.is_muted())))
                    }
                    TargetKind::TrackSolo => {
                        p.set_track_soloed(id, want(params.is_some_and(|q| q.is_soloed())))
                    }
                    TargetKind::TrackArm => {
                        p.set_track_armed(id, want(params.is_some_and(|q| q.is_armed())))
                    }
                    TargetKind::TrackSelect => self.view.select_track(Some(id)),
                    _ => {}
                }
                if matches!(
                    kind,
                    TargetKind::TrackMute | TargetKind::TrackSolo | TargetKind::TrackArm
                ) {
                    self.after_track_edit(host.ui());
                } else {
                    self.refresh_after_surface(host.ui());
                }
            }
        }
    }

    /// A live write bypasses the model, so nothing else tells the views: they are shown again.
    fn refresh_after_surface(&mut self, ui: &mut zonus_ui::Ui) {
        self.refresh_arrangement(ui);
        self.refresh_mixer(ui);
    }

    /// Quit from the menu: a fader still on its pause written first (C++ flushes it as the host
    /// goes), unsaved changes asked about as closing the main window does, then the app ends.
    pub(crate) fn quit(&mut self, host: &mut dyn Host) {
        self.flush_surface_commits(host.ui(), Instant::now(), true);
        self.confirm_save_then(host, |app, host| app.exit_app(host));
    }

    /// The fader moves whose pause is over (every one with `force`) written as undo steps.
    pub(crate) fn flush_surface_commits(
        &mut self,
        ui: &mut zonus_ui::Ui,
        now: Instant,
        force: bool,
    ) {
        let due = self.settings_ui.surface.host.due_commits(now, force);
        if due.is_empty() {
            return;
        }
        let master = self.session.project.master_track();
        for Commit { track, kind, value } in due {
            let id = match track {
                TrackRef::Track(id) => Some(id),
                TrackRef::Master => master,
            };
            let Some(id) = id else { continue };
            let p = &mut self.session.project;
            let k = if kind == TargetKind::TrackPan {
                zonus_model::schema::key::PAN
            } else {
                zonus_model::schema::key::GAIN
            };
            // Not while an envelope reads the control: the engine takes the box's value back.
            if p.is_automation_reading_now(id, k) {
                continue;
            }
            if kind == TargetKind::TrackPan {
                p.set_track_pan(id, value);
            } else {
                p.set_track_gain(id, value);
            }
        }
        self.after_track_edit(ui);
    }
}

fn warn(host: &mut dyn Host, win: WindowKey, title: &str, text: &str) {
    host.alert(win, &Alert::new(AlertLevel::Warning, title, text));
}

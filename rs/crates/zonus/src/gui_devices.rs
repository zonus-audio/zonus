//! Device editor windows in the app (P6 step 5, lane G): Edit or a double click on an FX block
//! opens the device's window (`device_windows`), its header showing the device's presets and its
//! sidechain choice (`device_header`, `sidechain_picks`) read from the running device, and the
//! device's own editor open in a native container at the window's host (`zonus-ui`'s
//! `create_native_container`): closed before its container is given back, opened again when a
//! rebuild made the device anew, sized to its place.

use std::collections::BTreeMap;

use zonus_app_core::device_header::{
    self as dh, HeaderPreset, PresetPick, preset_label, preset_menu, preset_pick, sidechain_label,
};
use zonus_app_core::device_windows::{DeviceWindows, Fit, Opened, window_id_for};
use zonus_app_core::sidechain_picks::{self, SidechainInput};
use zonus_app_ui::device_window_view::{DeviceAction, DeviceHeaderScene, DevicePanel};
use zonus_box::Uuid;
use zonus_model::project::DeviceRuntime;
use zonus_plugin_api::ParentWindow;
use zonus_ui::{Size, Ui};
use zonus_ui_winit::raw_window_handle::RawWindowHandle;
use zonus_ui_winit::{Alert, AlertLevel};

use super::super::{Host, ZonusApp};

/// What the editor's place says when the device has no editor to show.
const NO_EDITOR_YET: &str = "This device has no editor to show here.";
/// What the window says when its editor will not shrink to it (C++ `DeviceEditor`'s
/// `tooSmallLabel`).
const TOO_SMALL: &str =
    "This plug-in's editor needs more room than this window has. Make the window bigger.";
/// The window's size before the editor says its own: the editor's place and the header.
const DEFAULT_SIZE: (i32, i32) = (480, 360);
const HEADER_H: i32 = 34;
/// The narrowest a device window opens: its header's buttons need the room (C++ `jmax (440, ..)`).
const MIN_W: i32 = 440;

/// The device windows, their widgets, and what the running devices answered for their headers.
#[derive(Default)]
pub struct DeviceWinState {
    pub windows: DeviceWindows,
    pub(super) views: BTreeMap<Uuid, DevicePanel>,
    /// The devices whose window shows a software view the app draws (JSFX `@gfx`).
    pub(super) software: BTreeMap<Uuid, super::software_views::SoftView>,
    /// The keys the open editors left alone, for the app's keymap (`set_key_forwarder`).
    pub(super) forwarded:
        std::sync::Arc<std::sync::Mutex<Vec<zonus_plugin_api::zonus::ForwardedKey>>>,
    /// The devices whose window shows their parameters (a plug-in with no editor).
    pub(super) generic: BTreeMap<Uuid, zonus_app_ui::generic_params_view::GenericParamsView>,
    /// A device asked to be opened; done after the batch, where the host is at hand.
    requested: Option<(Uuid, Option<(i32, i32)>)>,
    /// A user preset to delete once the person said yes (asked where the host is at hand).
    delete: Option<(Uuid, String)>,
    /// Each open device's presets, as its running instance listed them: (built-in, user).
    pub(crate) presets: BTreeMap<Uuid, (Vec<HeaderPreset>, Vec<HeaderPreset>)>,
    /// Each open device's sidechain inputs.
    sidechains: BTreeMap<Uuid, Vec<SidechainInput>>,
    /// What a stand-in's window says in place of its editor (missing-devices-design), read
    /// again with the device's other facts.
    missing: BTreeMap<Uuid, String>,
    /// What the editor's place says: empty while an editor, a software view or the parameters
    /// show, else why not (an editor too big for its place). Kept apart from `missing`, so
    /// reading the device again (a parameter its editor moved) leaves it alone.
    pub(super) notes: BTreeMap<Uuid, String>,
    /// The devices whose editors are open, in their windows.
    editors: BTreeMap<Uuid, OpenEditor>,
    /// Devices whose window just opened: their editor opens once the window is up.
    attach: Vec<Uuid>,
}

impl DeviceWinState {
    /// A key as a device's editor hands it back.
    #[cfg(test)]
    pub(crate) fn forward_for_tests(&self, key: zonus_plugin_api::zonus::ForwardedKey) {
        self.forwarded.lock().unwrap().push(key);
    }

    /// The software view's widget in `device`'s window.
    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn software_widget(&self, device: Uuid) -> Option<zonus_ui::WidgetId> {
        self.views.get(&device).map(DevicePanel::software)
    }

    /// The header button of `device`'s window drawn held, its menu open.
    /// Whether `device`'s window shows its parameters, and whether it holds its own editor.
    #[cfg(test)]
    pub(crate) fn shows_params_or_editor(&self, device: Uuid) -> (bool, bool) {
        (
            self.generic.contains_key(&device),
            self.editors.contains_key(&device),
        )
    }

    #[cfg(test)]
    pub(crate) fn held_button(&self, ui: &mut Ui, device: Uuid) -> Option<zonus_ui::WidgetId> {
        self.views.get(&device)?.held_button(ui)
    }
}

/// A device's own editor, open in its window's native container.
struct OpenEditor {
    host: zonus_ui::WidgetId,
    parent: ParentWindow,
    /// The instance it was opened in (`RuntimeDevice::made_in`): a rebuild that made the device
    /// anew needs it opened again.
    made_in: u64,
    /// Its window was fitted to it at its first placement (`DeviceWindows::fit_to_editor`).
    fitted: bool,
    /// The size the editor laid itself out at when it opened: its window's first size. CLAP
    /// answers sizes only once the editor exists, so the window opened at a guess.
    natural: (u32, u32),
}

/// What a running device is asked to do with its user presets.
enum UserPresetOp {
    Save(String),
    Delete(String),
}

impl ZonusApp {
    /// The playing devices' main-thread turn (lane A2's `pump_devices`: CLAP callbacks and timers,
    /// a plug-in editor's own parameter moves into the box) and what they said that the windows
    /// show: a resize the editor asked for, a parameter that moves the sidechain marks. While an
    /// editor is open, again soon: its timers are this turn (C++ ran them on the message loop).
    pub(crate) fn pump_device_turn(
        &mut self,
        host: &mut dyn Host,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        self.pump_device_turn_with(host, now, |app| {
            app.audio.handle.pump_devices(&mut app.session.project)
        })
    }

    pub(crate) fn pump_device_turn_with(
        &mut self,
        host: &mut dyn Host,
        now: std::time::Instant,
        pump: impl FnOnce(&mut Self) -> Vec<(Uuid, zonus_plugin_api::Notification)>,
    ) -> Option<std::time::Instant> {
        use zonus_plugin_api::Notification;
        let mark = self.session.project.graph().history_mark();
        let view_revision = self.session.project.graph().view_revision();
        let notes = pump(self);
        let mut moved = std::collections::BTreeSet::new();
        for (device, n) in notes {
            match n {
                Notification::EditorResized { width, height } => {
                    self.editor_asked_size(host, device, (width, height));
                }
                Notification::StateDirty => {
                    self.session.project.snapshot_published_device_state(device);
                }
                Notification::ParamValue { .. } | Notification::ParamGesture { .. }
                    if self.fx.devices.views.contains_key(&device) =>
                {
                    moved.insert(device);
                }
                _ => {}
            }
        }
        for device in moved {
            self.read_device(device);
        }
        if self.session.project.graph().history_mark() != mark {
            self.refresh_arrangement(host.ui());
            self.show_device_windows(host.ui());
        }
        if self.session.project.graph().view_revision() != view_revision {
            self.show_title(host);
        }
        let open = !self.fx.devices.editors.is_empty();
        open.then(|| now + std::time::Duration::from_millis(16))
    }

    /// A plug-in's editor asked for a size of its own (C++ `pluginRequestedSize`): its window
    /// fitted around it, as when it opened.
    fn editor_asked_size(&mut self, host: &mut dyn Host, device: Uuid, size: (u32, u32)) {
        let Some(e) = self.fx.devices.editors.get(&device) else {
            return;
        };
        let place = host
            .ui()
            .native_places()
            .into_iter()
            .find(|p| p.host == e.host)
            .map(|p| p.rect.size());
        let Some(place) = place else {
            return;
        };
        let resizable = self.audio.handle.devices_mut().is_some_and(|mut set| {
            set.get_mut(device)
                .and_then(|d| d.instance_mut())
                .and_then(|i| i.editor())
                .is_some_and(|ed| ed.can_resize())
        });
        let Some((w, h)) = self.fx.devices.windows.fit_to_editor(
            &mut self.model.layout,
            device,
            (place.w, place.h),
            size,
            Fit::Fixed,
        ) else {
            return;
        };
        let id = window_id_for(device);
        if let Some((win, _)) = self.views.iter().find(|(_, v)| v.window == id) {
            host.fit_window(*win, Size::new(w as f32, h as f32), resizable);
        }
    }

    /// The keys a device's editor handed back, taken as if typed into the app (its keymap). The
    /// forwarder is called inside the editor's own event handling, so they wait for the idle turn.
    pub(crate) fn take_forwarded_keys(&mut self, host: &mut dyn Host) {
        let keys = self
            .fx
            .devices
            .forwarded
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        for k in keys {
            let event = zonus_app_core::keys::key_press_of_forwarded(&k)
                .and_then(|p| zonus_app_ui::convert::shortcut(&p))
                .map(|s| s.press());
            if let Some(e) = event {
                self.key_event(host, &e);
            }
        }
    }

    /// Edit, or a double click on a block: the device's window, after the batch.
    pub(crate) fn request_device_window(&mut self, device: Uuid) {
        self.request_device_window_at(device, None);
    }

    /// The same, the window placed beside `anchor` (the click, in screen pixels), else centred.
    pub(crate) fn request_device_window_at(&mut self, device: Uuid, anchor: Option<(i32, i32)>) {
        self.fx.devices.requested = Some((device, anchor));
    }

    /// What the running device says of itself: its presets, its sidechain inputs, its editor's
    /// size.
    pub(crate) fn read_device(&mut self, device: Uuid) -> (i32, i32) {
        let facts = self
            .session
            .project
            .graph()
            .get_box(device)
            .and_then(|b| self.audio.handle.running_devices().processor(b));
        let inputs: Vec<SidechainInput> = facts
            .map(|f| {
                f.sidechain_inputs
                    .into_iter()
                    .map(|s| SidechainInput {
                        name: s.name,
                        in_use: s.in_use,
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.fx.devices.sidechains.insert(device, inputs);
        let missing = self
            .audio
            .handle
            .devices_mut()
            .and_then(|set| set.missing().into_iter().find(|m| m.device_box == device));
        match missing {
            Some(m) => {
                let what = if m.hosted {
                    "is not installed"
                } else {
                    "is not in this build's devices"
                };
                let note = format!("{} {what}; its settings are kept.", m.name);
                self.fx.devices.missing.insert(device, note);
            }
            None => {
                self.fx.devices.missing.remove(&device);
            }
        }
        let mut size = DEFAULT_SIZE;
        // None for a device that is not Zonus's own: only those have the preset row.
        let mut lists = None;
        if let Some(mut set) = self.audio.handle.devices_mut()
            && let Some(instance) = set.get_mut(device).and_then(|d| d.instance_mut())
        {
            if let Some(ed) = instance.editor() {
                let (w, h) = ed.preferred_size();
                size = (w as i32, h as i32 + HEADER_H);
            } else if let Some(v) = instance.software_view() {
                let (w, h) = super::software_views::view_size(v.size());
                size = (w, h + HEADER_H);
            }
            if let Some(z) = instance.zonus() {
                // The plug-in API's presets, named where they are read: the binary does not name
                // that crate.
                macro_rules! to_header {
                    ($list:expr) => {
                        $list
                            .into_iter()
                            .map(|p| HeaderPreset {
                                name: p.name,
                                values: p.values.into_iter().map(|(k, v)| (k, v as f32)).collect(),
                            })
                            .collect::<Vec<HeaderPreset>>()
                    };
                }
                lists = Some((
                    to_header!(z.factory_presets()),
                    to_header!(z.user_presets()),
                ));
            }
        }
        match lists {
            Some(l) => self.fx.devices.presets.insert(device, l),
            None => self.fx.devices.presets.remove(&device),
        };
        (size.0.max(MIN_W), size.1)
    }

    /// Opens the device window asked for, drops the ones whose device went, and deletes a user
    /// preset the person agreed to.
    pub(crate) fn open_requested_devices(&mut self, host: &mut dyn Host) -> bool {
        let gone = self
            .fx
            .devices
            .windows
            .prune(&mut self.model.layout, &self.session.project);
        let mut changed = !gone.is_empty();
        for d in gone {
            self.close_device_editor(host, d);
        }
        if let Some((device, name)) = self.fx.devices.delete.take() {
            self.delete_user_preset(host, device, &name);
        }
        let Some((device, anchor)) = self.fx.devices.requested.take() else {
            return changed;
        };
        // A stand-in has no editor: its notice says why (C++ `openDeviceEditor`).
        if self.show_missing_device(host, device) {
            return true;
        }
        let size = self.read_device(device);
        let screen = self.screen_guess(host.ui());
        let project = &self.session.project;
        let outcome = self.fx.devices.windows.open(
            &mut self.model.layout,
            project,
            device,
            anchor,
            size,
            screen,
        );
        match outcome {
            Opened::Opened { id, closed } => {
                for d in closed {
                    self.close_device_editor(host, d);
                }
                self.register_device_panel(host.ui(), device, &id);
                self.fx.devices.attach.push(device);
                changed = true;
            }
            // Already open: brought forward and left where it is (C++ `existing->toFront`) --
            // its tab shown when it was docked behind another panel's, its window raised (and
            // restored when minimized), wherever it was put.
            Opened::AlreadyOpen(id) => {
                if let Some((window, moved)) = self.model.layout.reveal_panel(&id) {
                    changed |= moved;
                    let win = (self.views.iter()).find(|(_, v)| v.window == window);
                    if let Some(&(w, _)) = win {
                        host.raise_window(w);
                    }
                }
            }
            Opened::Nothing => {}
        }
        changed
    }

    /// The editors of the windows that just opened, opened into their native containers; and the
    /// ones whose device was made anew by a rebuild, opened again in the new instance (the old one
    /// closed its editor as it went).
    pub(crate) fn attach_device_editors(&mut self, host: &mut dyn Host) {
        let mut todo = std::mem::take(&mut self.fx.devices.attach);
        if let Some(mut set) = self.audio.handle.devices_mut() {
            for (device, e) in &self.fx.devices.editors {
                if set
                    .get_mut(*device)
                    .is_some_and(|d| d.made_in() != e.made_in)
                {
                    todo.push(*device);
                }
            }
        }
        for device in todo {
            self.open_device_editor(host, device);
        }
    }

    fn open_device_editor(&mut self, host: &mut dyn Host, device: Uuid) {
        if self.open_software_view(host.ui(), device)
            || self.open_generic_params(host.ui(), device, false)
        {
            self.show_device_windows(host.ui());
            return;
        }
        let Some(host_id) = self.fx.devices.views.get(&device).map(DevicePanel::host) else {
            return;
        };
        let parent = match self.fx.devices.editors.get(&device) {
            Some(e) => Some(e.parent),
            None => match host.create_native_container(host_id) {
                Some(RawWindowHandle::AppKit(h)) => {
                    Some(ParentWindow::AppKit(h.ns_view.as_ptr() as usize))
                }
                // `window` is a `c_ulong`: u64 on 64-bit Unix, u32 on Windows, so the cast stays.
                #[allow(clippy::unnecessary_cast)]
                Some(RawWindowHandle::Xlib(h)) => Some(ParentWindow::X11(h.window as u64)),
                Some(RawWindowHandle::Xcb(h)) => Some(ParentWindow::X11(u64::from(h.window.get()))),
                Some(RawWindowHandle::Win32(h)) => Some(ParentWindow::Win32(h.hwnd.get() as usize)),
                Some(_) | None => None,
            },
        };
        let Some(parent) = parent else {
            // No native view for an editor here (Linux until its container): the
            // parameters instead, so the window is not empty.
            if self.open_generic_params(host.ui(), device, true) {
                self.show_device_windows(host.ui());
            }
            return;
        };
        let scale = self
            .main_window()
            .and_then(|w| host.ui().scale(w))
            .unwrap_or(1.0);
        let place = host
            .ui()
            .native_places()
            .into_iter()
            .find(|p| p.host == host_id)
            .map(|p| p.rect.size());
        let forwarded = std::sync::Arc::clone(&self.fx.devices.forwarded);
        let refitted = self
            .fx
            .devices
            .editors
            .get(&device)
            .is_some_and(|e| e.fitted);
        let opened = self.audio.handle.devices_mut().and_then(|mut set| {
            let d = set.get_mut(device)?;
            let made_in = d.made_in();
            let editor = d.instance_mut()?.editor()?;
            editor.open(parent, f64::from(scale)).ok()?;
            let natural = editor.preferred_size();
            // Opened again after a rebuild: it takes the place its window already has. A first
            // open keeps its own size, which the first placement fits the window to.
            if let Some(size) = place.filter(|_| refitted) {
                editor.set_size(size.w as u32, size.h as u32);
            }
            // The keys the editor leaves alone come back to the app, so the space bar still plays
            // with a device's window in front (C++ `NativeDeviceEditor`'s `setEditorKeyHandler`).
            if let Some(z) = d.instance_mut().and_then(|i| i.zonus()) {
                z.set_key_forwarder(Box::new(move |k| {
                    forwarded.lock().map(|mut q| q.push(k)).is_ok()
                }));
            }
            Some((made_in, natural))
        });
        match opened {
            Some((made_in, natural)) => {
                self.fx.devices.editors.insert(
                    device,
                    OpenEditor {
                        host: host_id,
                        parent,
                        made_in,
                        // Opened again after a rebuild: its window keeps the person's size.
                        fitted: refitted,
                        natural,
                    },
                );
                self.fx.devices.notes.insert(device, String::new());
            }
            None => {
                // No editor to show (a stand-in, or one that would not open): the place says why.
                if !self.fx.devices.editors.contains_key(&device) {
                    host.detach_native(host_id);
                }
                self.fx.devices.editors.remove(&device);
                self.fx.devices.notes.remove(&device);
                // An editor that would not open: its parameters, when the device is playing.
                self.open_generic_params(host.ui(), device, true);
            }
        }
        self.show_device_windows(host.ui());
    }

    /// A device's editor closed, then its container given back: the editor lives inside it.
    fn close_device_editor(&mut self, host: &mut dyn Host, device: Uuid) {
        self.close_software_view(host.ui(), device);
        self.close_generic_params(device);
        self.fx.devices.notes.remove(&device);
        let Some(e) = self.fx.devices.editors.remove(&device) else {
            return;
        };
        if let Some(mut set) = self.audio.handle.devices_mut()
            && let Some(editor) = set
                .get_mut(device)
                .filter(|d| d.made_in() == e.made_in)
                .and_then(|d| d.instance_mut())
                .and_then(|i| i.editor())
        {
            editor.close();
        }
        if let Some(mut set) = self.audio.handle.devices_mut()
            && let Some(z) = set
                .get_mut(device)
                .and_then(|d| d.instance_mut())
                .and_then(|i| i.zonus())
        {
            z.set_key_forwarder(Box::new(|_| false));
        }
        host.detach_native(e.host);
    }

    /// The toolkit placed an editor's container: the editor takes its size. One that keeps a size
    /// of its own (fixed, or rounded) gets a window that fits it, and a fixed one a window whose
    /// edges no longer resize it (C++ sized `DeviceWindow` from its editor).
    pub(crate) fn device_editor_placed(
        &mut self,
        host: &mut dyn Host,
        place: &zonus_ui::NativePlace,
    ) {
        let Some((device, editor)) = self
            .fx
            .devices
            .editors
            .iter_mut()
            .find(|(_, e)| e.host == place.host)
        else {
            return;
        };
        let device = *device;
        let first = !std::mem::replace(&mut editor.fitted, true);
        let natural = editor.natural;
        let trace = std::env::var_os("ZONUS_TRACE_EDITOR").is_some();
        let size = place.rect.size();
        let started = std::time::Instant::now();
        let answer = self.audio.handle.devices_mut().and_then(|mut set| {
            let editor = set.get_mut(device)?.instance_mut()?.editor()?;
            // The first placement asks for the editor's own size, and the window is fitted to
            // it (C++ sized `DeviceWindow` from its editor); after that the place is the person's.
            let took = if first {
                editor.set_size(natural.0, natural.1)
            } else {
                editor.set_size(size.w.max(1.0) as u32, size.h.max(1.0) as u32)
            };
            Some((took, editor.can_resize()))
        });
        if trace {
            eprintln!(
                "editor {device}: placed {:?} visible {:?}, took {answer:?} (size, resizable) \
                 in {} us",
                place.rect,
                place.visible,
                started.elapsed().as_micros()
            );
        }
        let Some((took, resizable)) = answer else {
            return;
        };
        // An editor that will not shrink to its place sticks out of it: said, as C++ did (a native
        // view is not clipped by the layout). Only after the first placement, which fits the window.
        let overflows = zonus_app_core::device_windows::editor_overflows(
            first,
            resizable,
            took,
            (size.w, size.h),
        );
        let says = self.fx.devices.notes.get(&device).map(String::as_str);
        if overflows && says != Some(TOO_SMALL) {
            self.fx.devices.notes.insert(device, TOO_SMALL.into());
            self.show_device_windows(host.ui());
        } else if !overflows && says == Some(TOO_SMALL) {
            self.fx.devices.notes.insert(device, String::new());
            self.show_device_windows(host.ui());
        }
        let fit = match (first, resizable) {
            (true, _) => Fit::First,
            (false, false) => Fit::Fixed,
            (false, true) => Fit::Resizable,
        };
        let Some((w, h)) = self.fx.devices.windows.fit_to_editor(
            &mut self.model.layout,
            device,
            (size.w, size.h),
            took,
            fit,
        ) else {
            return;
        };
        let id = window_id_for(device);
        if let Some((win, _)) = self.views.iter().find(|(_, v)| v.window == id) {
            host.fit_window(*win, Size::new(w as f32, h as f32), resizable);
        }
    }

    fn register_device_panel(&mut self, ui: &mut Ui, device: Uuid, id: &str) {
        if self.fx.devices.views.contains_key(&device) {
            return;
        }
        let Some(dock) = self.main_view().map(|i| self.views[i].1.dock) else {
            return;
        };
        let title =
            self.fx
                .devices
                .windows
                .title(&self.session.project, self.fx.panel.registry(), device);
        let info = zonus_ui::PanelInfo {
            title,
            closable: true,
            central: false,
            bar: false,
        };
        let ground = zonus_ui::Container::with_background(zonus_app_ui::fx_theme::tokens::GROUND);
        if let Some(parent) = ui.add_dock_panel(dock, id, ground, info)
            && let Some(view) = DevicePanel::build(ui, parent)
        {
            self.fx.devices.views.insert(device, view);
        }
    }

    /// Every open device window's header, as the project and the devices are now; and the tracks
    /// with one open kept live, so what is turned in it is heard at once.
    pub(crate) fn show_device_windows(&self, ui: &mut Ui) {
        self.publish_open_editors();
        for device in self.fx.devices.windows.devices() {
            let Some(view) = self.fx.devices.views.get(&device) else {
                continue;
            };
            view.show(ui, &self.device_header(device));
        }
    }

    /// The tracks with a device window open, told to the engine: each renders live while it is.
    pub(crate) fn publish_open_editors(&self) {
        let w = &self.fx.devices.windows;
        let owners: Vec<Uuid> = w.devices().into_iter().filter_map(|d| w.owner(d)).collect();
        self.audio.handle.set_open_editors(&owners);
    }

    pub(crate) fn device_header(&self, device: Uuid) -> DeviceHeaderScene {
        let p = &self.session.project;
        let owner = self.fx.devices.windows.owner(device).unwrap_or(Uuid::nil());
        let (factory, user) = self
            .fx
            .devices
            .presets
            .get(&device)
            .cloned()
            .unwrap_or_default();
        let inputs = self
            .fx
            .devices
            .sidechains
            .get(&device)
            .cloned()
            .unwrap_or_default();
        let current = p.device_preset_name(device);
        // Every Zonus device has the row, presets or not: its first user preset is saved there.
        let has_presets = self.fx.devices.presets.contains_key(&device);
        DeviceHeaderScene {
            preset_label: has_presets.then(|| preset_label(&current, &factory, &user)),
            preset_menu: preset_menu(&factory, &user, &current),
            sidechain_label: sidechain_label(p, device, &inputs),
            sidechain_warning: dh::sidechain_stranded(p, device, &inputs),
            sidechain_menu: sidechain_picks::menu(p, owner, device, &inputs),
            note: (self.fx.devices.missing.get(&device))
                .or_else(|| self.fx.devices.notes.get(&device))
                .cloned()
                .or_else(|| Some(NO_EDITOR_YET.into()))
                .filter(|n| !n.is_empty()),
        }
    }

    /// An action of a device window's, from whichever window holds it.
    pub(crate) fn device_window_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        if self.fx.devices.views.values().any(|v| v.follow(ui, action))
            || self.generic_param_action(ui, action)
        {
            return true;
        }
        let found = self
            .fx
            .devices
            .views
            .iter()
            .find_map(|(d, v)| v.on_action(action).map(|a| (*d, a)));
        let Some((device, a)) = found else {
            return false;
        };
        let owner = self.fx.devices.windows.owner(device).unwrap_or(Uuid::nil());
        match a {
            DeviceAction::Preset(id) => {
                let (factory, user) = self
                    .fx
                    .devices
                    .presets
                    .get(&device)
                    .cloned()
                    .unwrap_or_default();
                match preset_pick(id, &factory, &user) {
                    Some(PresetPick::Apply(preset)) => {
                        dh::apply_preset(&mut self.session.project, device, &preset);
                        // The running device takes the box's new values: a rebuild keeps it and
                        // applies what changed (`apply_live_params` moved only the tracks' own
                        // values, so a preset chosen here was not heard until the next rebuild).
                        self.fx_edited(ui);
                    }
                    Some(PresetPick::Save) => {
                        if let Some(v) = self.fx.devices.views.get(&device) {
                            v.open_save_field(ui);
                        }
                    }
                    Some(PresetPick::Delete(name)) => self.fx.devices.delete = Some((device, name)),
                    None => {}
                }
            }
            DeviceAction::Sidechain(id) => {
                let inputs = self
                    .fx
                    .devices
                    .sidechains
                    .get(&device)
                    .cloned()
                    .unwrap_or_default();
                sidechain_picks::perform(&mut self.session.project, owner, device, &inputs, id);
                if let Err(e) = self.adopt_engine() {
                    eprintln!("zonus: {e}");
                }
                self.refresh_arrangement(ui);
            }
            DeviceAction::Browse => {
                let id = self
                    .session
                    .project
                    .graph()
                    .get_box(device)
                    .map(|b| b.get(zonus_model::schema::key::DEVICE_ID).to_text())
                    .unwrap_or_default();
                self.request_preset_browser(owner, id);
            }
            DeviceAction::SavePreset(name) => {
                let name = name.trim().to_string();
                if !name.is_empty() && self.user_preset_op(device, UserPresetOp::Save(name.clone()))
                {
                    self.read_device(device);
                    // The saved preset is the current one now: its name on the box, one undo step.
                    let saved = self
                        .fx
                        .devices
                        .presets
                        .get(&device)
                        .and_then(|(_, user)| user.iter().find(|p| p.name == name).cloned());
                    if let Some(preset) = saved {
                        dh::apply_preset(&mut self.session.project, device, &preset);
                    }
                    self.presets_changed(ui);
                    self.refresh_arrangement(ui);
                }
            }
        }
        self.show_device_windows(ui);
        true
    }

    /// Saves or deletes a user preset through the running device, which owns them; whether it
    /// did.
    fn user_preset_op(&mut self, device: Uuid, op: UserPresetOp) -> bool {
        let Some(mut set) = self.audio.handle.devices_mut() else {
            return false;
        };
        let Some(z) = set
            .get_mut(device)
            .and_then(|d| d.instance_mut())
            .and_then(|i| i.zonus())
        else {
            return false;
        };
        match op {
            UserPresetOp::Save(name) => z.save_user_preset(&name),
            UserPresetOp::Delete(name) => z.delete_user_preset(&name),
        }
    }

    /// A user preset deleted, asked first in the app's own dialog: it does not come back with an
    /// undo.
    fn delete_user_preset(&mut self, host: &mut dyn Host, device: Uuid, name: &str) {
        let mut alert = Alert::new(
            AlertLevel::Warning,
            "Delete preset",
            format!("Delete the preset \"{name}\"? This cannot be undone."),
        );
        alert.buttons = vec!["Delete".into(), "Cancel".into()];
        let name = name.to_string();
        self.ask_then(host, alert, move |app, host, answer| {
            if answer != Some(0) {
                return;
            }
            app.user_preset_op(device, UserPresetOp::Delete(name));
            app.read_device(device);
            app.presets_changed(host.ui());
            app.show_device_windows(host.ui());
        });
    }
}

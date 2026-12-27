//! The FX chain panels in the app (P6 step 5, lane G): the docked one follows the selected track,
//! and each track's own (`fx_track_panels`, opened by the FX half of its header's FX pad) stays on
//! its track. Each carries its actions to `zonus-app-core`'s `FxChainPanel` and shows what it
//! answers; all follow the project. Opening an editor and picking a device to insert come with
//! the device windows and the plug-in browser; until then they say so in the status bar.

use std::collections::BTreeMap;

use zonus_app_core::fx_chain_panel::{FxChainPanel, FxOutcome, FxPress};
use zonus_app_core::fx_track_panels::{FxTrackPanels, Toggled};
use zonus_app_core::fx_tree_bar;
use zonus_app_core::geometry::Rect as CoreRect;
use zonus_app_core::gestures::Held;
use zonus_app_core::keymap_defaults::role;
use zonus_app_core::plugin_browser::{PluginBrowser, insert_choice};
use zonus_app_core::preset_catalog::DeviceInfo;
use zonus_app_ui::fx_panel::{FxAction, FxPanel};
use zonus_app_ui::menu_button::MenuButton;
use zonus_app_ui::plugin_browser_view::{PluginBrowserAction, PluginBrowserView};
use zonus_box::{HistoryMark, Uuid};
use zonus_model::project::FxPlacement;
use zonus_plugin_host::clap::ClapLibrary;
use zonus_ui::Ui;

use super::{Host, ZonusApp};

#[path = "gui_audition.rs"]
mod audition;
#[path = "gui_browser.rs"]
mod browser;
#[path = "gui_browser_presets.rs"]
mod browser_presets;
pub(super) use browser_presets::first_owner;
#[path = "gui_devices.rs"]
mod devices;
#[path = "gui_generic_params.rs"]
mod generic_params;
#[path = "gui_inspector.rs"]
mod inspector;
#[path = "gui_jsfx.rs"]
mod jsfx;
#[path = "gui_missing_devices.rs"]
mod missing_devices;
#[path = "gui_plugins.rs"]
pub(super) mod plugins;
#[path = "gui_fx_presets.rs"]
mod presets;
#[path = "gui_software_views.rs"]
mod software_views;

/// Which FX panel an action is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxTarget {
    /// The docked panel, following the selection.
    Docked,
    /// A track's own panel.
    Track(Uuid),
}

/// The panels' models, and what they were last shown for.
#[derive(Default)]
pub struct FxState {
    pub panel: FxChainPanel,
    /// The track and the project's history the docked panel last followed.
    shown: Option<(Uuid, HistoryMark)>,
    /// Each track's own panel, while it is open.
    pub tracks: FxTrackPanels,
    /// Their widgets, made once a session per track (the dock keeps a panel for the session).
    views: BTreeMap<Uuid, FxPanel>,
    /// The project's history the tracks' panels last followed.
    tracks_shown: Option<HistoryMark>,
    /// A header's FX pad asked for its track's panel, in the header column's pixels.
    requested: Option<(Uuid, CoreRect)>,
    /// The panel and tree whose menu is open.
    menu_tree: Option<(FxTarget, usize)>,
    /// The device names were read.
    named: bool,
    /// The device editor windows.
    pub devices: devices::DeviceWinState,
    /// Where the open plug-in browser's choice goes.
    inserting: Option<Inserting>,
    /// The Preset button's menu and the Save Chain dialog.
    pub presets: presets::ChainPresetsState,
    /// File > Export Audio's dialog and its render.
    pub export: super::export::ExportState,
    /// Freeze Track's render, while it runs.
    pub freeze: super::freeze::FreezeState,
    /// Save Track as Template's dialog and the inserts to report.
    pub templates: super::templates::TemplatesState,
    /// The Browser panel's models.
    pub browser: browser::BrowserState,
    /// Its Presets tab's.
    presets_tab: browser_presets::PresetsTabState,
    /// The plug-ins this machine has, and a scan under way.
    pub plugins: plugins::PluginsState,
    /// What the Inspector last showed.
    inspector: inspector::InspectorState,
    /// The Get JSFX Effects window.
    pub jsfx: jsfx::JsfxState,
    /// The Browser's audition.
    audition: audition::AuditionState,
    /// The project's history and the Browser's list the Browser was last shown with.
    browser_shown: Option<(HistoryMark, Option<zonus_ui::WidgetId>)>,
}

/// The insertion point captured when the plug-in browser opens.
struct Inserting {
    track: Uuid,
    anchor: Uuid,
    placement: FxPlacement,
    tree: Uuid,
}

/// The built-in devices' names, from the device bundles' descriptors -- the libraries the engine
/// opened (`Audio::devices`); none without a bundle, and the panel names a device by its id. A
/// device two bundles carry is listed once, from the first.
pub fn device_registry(libraries: &[&ClapLibrary]) -> Vec<DeviceInfo> {
    use zonus_plugin_host::devices::DEVICE_ID_PREFIX;
    let mut registry: Vec<DeviceInfo> = Vec::new();
    for library in libraries {
        for d in library.descriptors() {
            let Some(id) = d.id.strip_prefix(DEVICE_ID_PREFIX) else {
                continue;
            };
            if registry.iter().any(|r| r.id == id) {
                continue;
            }
            registry.push(DeviceInfo {
                id: id.to_string(),
                category: zonus_app_core::preset_catalog::category_of_description(&d.description),
                name: d.name,
            });
        }
    }
    registry
}

impl FxState {
    /// An audition being read from its file.
    #[cfg(test)]
    pub fn audition_loading(&self) -> bool {
        self.audition.is_loading()
    }

    /// The device the Presets tab is filtered to; empty for none.
    #[cfg(test)]
    pub fn preset_device(&self) -> String {
        self.presets_tab.device()
    }

    /// The Presets tab's rows: (title, header).
    #[cfg(test)]
    pub fn preset_rows(&self) -> Vec<(String, bool)> {
        self.presets_tab.rows()
    }

    /// Tests: the Presets tab's throwaway instances cannot be created.
    #[cfg(test)]
    pub fn refuse_preset_instances(&mut self, on: bool) {
        self.presets_tab.refuse_instances = on;
    }

    /// A track's own panel's widgets.
    #[cfg(test)]
    pub fn track_view(&self, track: Uuid) -> Option<&FxPanel> {
        self.views.get(&track)
    }
}

impl ZonusApp {
    /// The panel follows the selected track, and the project when it changed.
    pub(crate) fn follow_fx(&mut self, ui: &mut Ui) {
        // Named once the engine has its device library (it may come after the first refresh).
        if !self.fx.named && !self.audio.devices.is_empty() {
            self.fx.named = true;
            let libraries: Vec<&ClapLibrary> =
                self.audio.devices.iter().map(|(_, l)| l.as_ref()).collect();
            self.fx.panel.set_registry(device_registry(&libraries));
            self.refresh_plugin_menu();
            self.refresh_template_menu();
        }
        let mark = self.session.project.graph().history_mark();
        if self.fx.tracks_shown != Some(mark) || self.fx.shown.is_none_or(|(_, m)| m != mark) {
            // The devices this machine cannot make run as stand-ins: the panels say so.
            let stand_ins: Vec<Uuid> = self
                .audio
                .handle
                .devices_mut()
                .map(|set| set.missing().into_iter().map(|m| m.device_box).collect())
                .unwrap_or_default();
            // And the channels each device runs on, for a wide track's channel window.
            let widths: std::collections::HashMap<Uuid, i32> =
                self.audio.handle.device_widths().into_iter().collect();
            self.fx.panel.set_stand_ins(stand_ins.clone());
            self.fx.panel.set_run_widths(widths.clone());
            for t in self.fx.tracks.tracks() {
                if let Some(panel) = self.fx.tracks.panel_mut(t) {
                    panel.set_stand_ins(stand_ins.clone());
                    panel.set_run_widths(widths.clone());
                }
            }
        }
        if self.fx.tracks_shown != Some(mark) {
            self.fx.tracks_shown = Some(mark);
            for t in self.fx.tracks.tracks() {
                if let Some(panel) = self.fx.tracks.panel_mut(t) {
                    panel.show(&self.session.project, t);
                }
                self.show_fx_of(ui, FxTarget::Track(t));
            }
        }
        self.follow_inspector(ui);
        // Again when the project changed, or the panel was made (shown from the View menu).
        let browser = self.views[..]
            .get(self.main_view().unwrap_or(usize::MAX))
            .and_then(|(_, v)| v.browser.as_ref().map(|b| b.files_list()));
        if self.fx.browser_shown != Some((mark, browser)) {
            // The panel shown again (made anew): its Presets tab lists again what is on disk now
            // (C++ `visibilityChanged`), as presets may have come since.
            if self.fx.browser_shown.is_some_and(|(_, b)| b != browser) {
                self.fx.presets_tab.filled = false;
            }
            self.fx.browser_shown = Some((mark, browser));
            self.show_browser(ui);
        }
        let track = self.view.selected_track().unwrap_or(Uuid::nil());
        let key = (track, mark);
        if self.fx.shown == Some(key) {
            return;
        }
        self.fx.shown = Some(key);
        self.fx.panel.show(&self.session.project, track);
        self.show_fx(ui);
    }

    /// The docked panel as it is now.
    pub(crate) fn show_fx(&self, ui: &mut Ui) {
        self.show_fx_of(ui, FxTarget::Docked);
    }

    fn panel_view(&self, target: FxTarget) -> Option<&FxPanel> {
        match target {
            FxTarget::Docked => self.views[self.main_view()?].1.fx.as_ref(),
            FxTarget::Track(t) => self.fx.views.get(&t),
        }
    }

    /// The middle of `device`'s block on the screen: where its window stands beside (C++
    /// `positionNear`). None where the platform does not say where windows are.
    fn block_on_screen(&self, ui: &Ui, target: FxTarget, device: Uuid) -> Option<(i32, i32)> {
        let graph = self.panel_view(target)?.graph();
        let at = ui.window_position(ui.window_of(graph)?)?;
        let g = ui.rect(graph)?;
        let scene = self.panel_model(target)?.scene(&self.session.project);
        let b = scene
            .graph
            .blocks
            .iter()
            .find(|b| b.device == device)?
            .bounds;
        Some((
            (at.x + g.x) as i32 + b.x + b.w / 2,
            (at.y + g.y) as i32 + b.y + b.h / 2,
        ))
    }

    fn panel_model(&self, target: FxTarget) -> Option<&FxChainPanel> {
        match target {
            FxTarget::Docked => Some(&self.fx.panel),
            FxTarget::Track(t) => self.fx.tracks.panel(t),
        }
    }

    /// A panel as it is now.
    fn show_fx_of(&self, ui: &mut Ui, target: FxTarget) {
        if let (Some(view), Some(model)) = (self.panel_view(target), self.panel_model(target)) {
            view.show(ui, &model.scene(&self.session.project));
        }
    }

    /// An action of a track's own panel, from whichever window holds it: handled here.
    pub(crate) fn fx_track_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        if MenuButton::follow(ui, action)
            || self.save_chain_action(ui, action)
            || self.export_action(ui, action)
            || self.freeze_action(action)
            || self.import_action(action)
            || self.import_dialog_action(ui, action)
            || self.jsfx_progress_action(action)
            || self.save_template_action(ui, action)
            || self.inspector_prompt_action(ui, action)
            || self.inspector_action(ui, action)
            || self.jsfx_action(ui, action)
            || self.preset_rename_action(ui, action)
        {
            return true;
        }
        if let Some(a) = action.get::<PluginBrowserAction>() {
            self.plugin_browser_done(ui, a.clone());
            return true;
        }
        if self.device_window_action(ui, action) {
            return true;
        }
        let found = self
            .fx
            .views
            .iter()
            .find_map(|(t, v)| v.on_action(action).map(|a| (*t, a)));
        let Some((track, a)) = found else {
            return false;
        };
        if self.fx.tracks.panel(track).is_some() {
            self.fx_event_for(ui, FxTarget::Track(track), a);
        }
        true
    }

    /// The FX half of a header's FX pad was pressed (`pad` in the header column's pixels): its
    /// track's panel is opened or put away after the batch, where the host is at hand.
    pub(crate) fn request_track_fx(&mut self, track: Uuid, pad: zonus_app_core::track_slots::Rect) {
        self.fx.requested = Some((track, CoreRect::new(pad.x, pad.y, pad.w, pad.h)));
    }

    /// After a batch of actions: a track's panel a header asked for is opened (or put away), and
    /// the panels the dock closed are dropped.
    pub(crate) fn open_requested_fx(&mut self, host: &mut dyn Host) {
        let mut changed = !self
            .fx
            .tracks
            .prune(&mut self.model.layout, &self.session.project)
            .is_empty();
        changed |= self.open_requested_devices(host);
        // A window opened or put away: its track live or free to render ahead again.
        self.publish_open_editors();
        self.open_requested_chain_preset(host);
        self.open_requested_export(host);
        self.open_requested_import(host);
        self.open_requested_templates(host);
        self.open_requested_jsfx(host);
        self.open_requested_preset_browser(host);
        if let Some((track, pad)) = self.fx.requested.take() {
            let pad = self.header_pad_on_screen(host.ui(), pad);
            // The work area of the pad's monitor (C++ `boundsBeside` used the display's user
            // area); a guess where the host knows no monitors.
            let at = zonus_ui::Point::new(pad.x as f32, pad.y as f32);
            let screen = host.work_area_at(at).map_or_else(
                || self.screen_guess(host.ui()),
                |r| CoreRect::new(r.x as i32, r.y as i32, r.w as i32, r.h as i32),
            );
            let project = &self.session.project;
            match self
                .fx
                .tracks
                .toggle(&mut self.model.layout, project, track, pad, screen)
            {
                Toggled::Opened(id) => {
                    self.register_track_panel(host.ui(), track, &id);
                    changed = true;
                }
                Toggled::Closed(_) => changed = true,
                Toggled::Nothing => {}
            }
        }
        if changed {
            // The pads of the tracks whose panel is up read open.
            self.arrangement.fx_open = self.fx.tracks.tracks();
            self.refresh_arrangement(host.ui());
            self.sync_windows(host);
            for t in self.fx.tracks.tracks() {
                self.show_fx_of(host.ui(), FxTarget::Track(t));
            }
            self.show_device_windows(host.ui());
        }
        if !self.fx.devices.windows.devices().is_empty() {
            // The editors of windows just opened (now that their windows are up), and of devices
            // a rebuild made anew.
            self.attach_device_editors(host);
        }
    }

    /// The track's panel widgets, in the main window's dock, once a session.
    fn register_track_panel(&mut self, ui: &mut Ui, track: Uuid, id: &str) {
        if let Some(panel) = self.fx.tracks.panel_mut(track) {
            panel.set_registry(self.fx.panel.registry().to_vec());
        }
        if let Some(view) = self.fx.views.get(&track) {
            // Reopened: a new model behind the same widgets, which must hear their sizes.
            view.report_sizes_again(ui);
            return;
        }
        let Some(dock) = self.main_view().map(|i| self.views[i].1.dock) else {
            return;
        };
        let info = zonus_ui::PanelInfo {
            title: self.fx.tracks.title(&self.session.project, track),
            closable: true,
            central: false,
            bar: false,
        };
        let ground = zonus_ui::Container::with_background(zonus_app_ui::fx_theme::tokens::GROUND);
        if let Some(parent) = ui.add_dock_panel(dock, id, ground, info)
            && let Some(view) = FxPanel::build(ui, parent)
        {
            self.fx.views.insert(track, view);
        }
    }

    /// A header's pad in screen pixels: the main window's position, the header column's place in
    /// it, the pad's in the column.
    fn header_pad_on_screen(&self, ui: &Ui, pad: CoreRect) -> CoreRect {
        let main = self.main_view();
        let origin = main
            .and_then(|i| self.views[i].1.arrangement.as_ref())
            .and_then(|a| ui.rect(a.headers))
            .map_or((0.0, 0.0), |r| (r.x, r.y));
        let window = main
            .and_then(|i| ui.window_position(self.views[i].0))
            .map_or((0.0, 0.0), |p| (p.x, p.y));
        CoreRect::new(
            (window.0 + origin.0) as i32 + pad.x,
            (window.1 + origin.1) as i32 + pad.y,
            pad.w,
            pad.h,
        )
    }

    /// The screen the pad is on when the host knows no monitors: the main window's, as C++ fell
    /// back to when it found no display.
    fn screen_guess(&self, ui: &Ui) -> CoreRect {
        let main = self.main_view();
        let pos = main
            .and_then(|i| ui.window_position(self.views[i].0))
            .map_or((0, 0), |p| (p.x as i32, p.y as i32));
        let w = self.model.layout.windows.iter().find(|w| w.is_main);
        w.map_or(CoreRect::new(0, 0, 1280, 800), |w| {
            CoreRect::new(pos.0, pos.1, w.w.max(1280), w.h.max(800))
        })
    }

    /// The whole chain of `track` bypassed or not, from the power half of its FX pad in the header
    /// or the mixer, one undo step, and heard at once: a live parameter of the track, so nothing is
    /// built again (the chain crossfades over a block and keeps its latency).
    pub(crate) fn set_chain_bypass(&mut self, ui: &mut Ui, track: zonus_box::Uuid, on: bool) {
        self.session.project.set_fx_chain_bypassed(track, on);
        self.after_track_edit(ui);
    }

    /// After the panel edited the project: everything that shows it follows.
    pub(crate) fn fx_edited(&mut self, ui: &mut Ui) {
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        // The arrangement shown again follows the panel too (`show_arrangement`).
        self.refresh_arrangement(ui);
    }

    /// An action of the docked panel.
    pub(crate) fn fx_event(&mut self, ui: &mut Ui, a: FxAction) {
        self.fx_event_for(ui, FxTarget::Docked, a);
    }

    fn fx_event_for(&mut self, ui: &mut Ui, target: FxTarget, a: FxAction) {
        if matches!(a, FxAction::PresetMenu | FxAction::PresetPick(_)) {
            self.chain_preset_action(ui, target, a);
            return;
        }
        if a == FxAction::ScanPlugins {
            self.scan_plugins(ui);
            return;
        }
        let before = self.session.project.graph().history_mark();
        let mut said: Option<String> = None;
        let project = &mut self.session.project;
        let panel = match target {
            FxTarget::Docked => &mut self.fx.panel,
            FxTarget::Track(t) => match self.fx.tracks.panel_mut(t) {
                Some(p) => p,
                None => return,
            },
        };
        // The chain's bypass is a live parameter: heard without building the engine again.
        let live_only = matches!(a, FxAction::ChainBypass(_));
        let outcome = match a {
            FxAction::ScanPlugins => FxOutcome::None,
            FxAction::Window(i) => {
                panel.choose_window(project, i);
                FxOutcome::Changed
            }
            FxAction::GraphLaid { w, h } => {
                panel.set_size(w, h);
                panel.show(project, panel.track());
                FxOutcome::Changed
            }
            FxAction::TreeBarLaid { row, widths } => {
                panel.layout_tree_bar(row, &widths);
                FxOutcome::Changed
            }
            FxAction::Press {
                x,
                y,
                clicks,
                popup,
            } => {
                let press = FxPress {
                    clicks,
                    popup,
                    copy: false,
                };
                panel.press(project, x, y, press)
            }
            FxAction::Drag { x, y } => changed(panel.drag(x, y)),
            FxAction::Release { x, y, mods } => {
                let press = FxPress {
                    copy: Held::new(&self.model.keymap, mods).is(role::DRAG_COPY),
                    ..FxPress::default()
                };
                panel.release(project, x, y, press)
            }
            FxAction::Hover { x, y } => changed(panel.hover(x, y)),
            FxAction::Leave => changed(panel.leave()),
            FxAction::Scroll(dy) => changed(panel.scroll_by(project, dy)),
            FxAction::ScrollTo(y) => changed(panel.scroll_to(project, y)),
            FxAction::TreeBarPress { x, y, popup } => {
                let out = panel.press_tree_bar(project, x, y, popup);
                if let FxOutcome::TreeMenu(index) = out {
                    let rows = fx_tree_bar::tree_menu(project, panel.track(), index);
                    self.fx.menu_tree = Some((target, index));
                    if let Some(view) = self.panel_view(target) {
                        view.show_tree_menu(ui, &rows, x, y);
                    }
                    return;
                }
                out
            }
            FxAction::TreeMenu(id) => match self.fx.menu_tree.take() {
                Some((t, index)) if t == target => panel.perform_tree_menu(project, index, id),
                _ => FxOutcome::None,
            },
            FxAction::TreeLevel(v) => {
                panel.commit_tree_level(project, v);
                FxOutcome::Changed
            }
            FxAction::ChainBypass(on) => {
                panel.set_chain_bypassed(project, on);
                FxOutcome::Changed
            }
            FxAction::PresetDrop { x, y, entry, mods } => {
                use zonus_app_core::preset_actions::{
                    perform_preset_action, preset_action_for_drop,
                };
                let append = Held::new(&self.model.keymap, mods).is(role::PRESET_APPEND);
                let mut drop = panel.preset_drop_point(project, x, y, append);
                let editors = self.fx.devices.windows.devices();
                let action = preset_action_for_drop(project, &entry, &mut drop, &editors);
                let done =
                    perform_preset_action(project, &entry, &action, drop.track, drop.insert());
                if let Some(inserted) = done.inserted {
                    self.note_template_insert(&entry.name, inserted);
                }
                said = Some(done.said);
                FxOutcome::Changed
            }
            // Heard while dragged (C++ wrote the running device's mix live); committed on release.
            FxAction::MixLive(v) => {
                let d = panel.selected();
                // Frozen: not heard either, as the commit is refused.
                if !d.is_nil() && !panel.locked(project) {
                    self.audio.handle.set_effect_mix_live(d, v);
                }
                FxOutcome::None
            }
            FxAction::TreeLevelLive(v) => {
                let tree = panel.shown_tree(project);
                if !tree.is_nil() {
                    self.audio
                        .handle
                        .set_tree_return_live(panel.track(), tree, v);
                }
                FxOutcome::None
            }
            FxAction::Mix(v) => {
                panel.commit_mix(project, v);
                FxOutcome::Changed
            }
            FxAction::DryMuted(on) => {
                panel.set_dry_muted(project, on);
                FxOutcome::Changed
            }
            FxAction::Edit => panel.edit_selected(),
            // Handled above, before the panel is borrowed.
            FxAction::PresetMenu | FxAction::PresetPick(_) => FxOutcome::None,
            FxAction::Remove => panel.remove_selected(project),
        };
        let edited = self.session.project.graph().history_mark() != before;
        if let Some(text) = said.filter(|t| !t.is_empty()) {
            self.status(ui, &text);
        }
        match outcome {
            FxOutcome::None => return,
            FxOutcome::Edit(device) => {
                let anchor = self.block_on_screen(ui, target, device);
                self.request_device_window_at(device, anchor);
            }
            FxOutcome::Selected(device) => self.follow_device_in_presets(ui, device),
            FxOutcome::Insert {
                anchor,
                placement,
                tree,
                at,
            } => {
                let (Some(track), Some(owner)) = (
                    self.panel_model(target).map(FxChainPanel::track),
                    self.panel_view(target).map(FxPanel::graph),
                ) else {
                    return;
                };
                self.open_plugin_browser(
                    ui,
                    owner,
                    at,
                    Inserting {
                        track,
                        anchor,
                        placement,
                        tree,
                    },
                );
            }
            _ => {}
        }
        if edited && live_only {
            self.after_track_edit(ui);
            self.show_fx_of(ui, target);
        } else if edited {
            self.fx_edited(ui);
        } else {
            self.show_fx_of(ui, target);
        }
    }
}

fn changed(yes: bool) -> FxOutcome {
    if yes {
        FxOutcome::Changed
    } else {
        FxOutcome::None
    }
}

impl ZonusApp {
    /// Opens the browser at an empty mixer slot, which follows all devices in the strip.
    pub(crate) fn open_mixer_plugin_browser(&mut self, ui: &mut Ui, track: Uuid, at: CoreRect) {
        let Some(mixer) = self
            .main_view()
            .and_then(|i| self.views[i].1.mixer.as_ref())
        else {
            return;
        };
        let trees = self.session.project.fx_tree_ids(track);
        self.open_plugin_browser(
            ui,
            mixer.view,
            at,
            Inserting {
                track,
                anchor: Uuid::nil(),
                placement: FxPlacement::SerialAfter,
                tree: trees.last().copied().unwrap_or_default(),
            },
        );
    }

    fn open_plugin_browser(
        &mut self,
        ui: &mut Ui,
        owner: zonus_ui::WidgetId,
        at: CoreRect,
        inserting: Inserting,
    ) {
        let Some(bounds) = ui.rect(owner) else {
            return;
        };
        let anchor = zonus_ui::Rect::new(at.x as f32, at.y as f32, at.w as f32, at.h as f32)
            .translate(bounds.origin());
        let browser = PluginBrowser::new(self.fx.panel.registry(), &self.hosted_plugins());
        self.fx.inserting = ui
            .open_popup(
                owner,
                PluginBrowserView::new(browser),
                anchor,
                zonus_ui::Placement::Below,
            )
            .map(|_| inserting);
    }

    /// The plug-in browser closed: insert the choice in one undo step and open its editor.
    fn plugin_browser_done(&mut self, ui: &mut Ui, a: PluginBrowserAction) {
        let Some(at) = self.fx.inserting.take() else {
            return;
        };
        let PluginBrowserAction::Chose(choice) = a else {
            return;
        };
        let id = insert_choice(
            &mut self.session.project,
            at.track,
            &choice,
            at.anchor,
            at.placement,
            at.tree,
        );
        if id.is_nil() {
            return;
        }
        self.fx_edited(ui);
        self.request_device_window(id);
    }
}

impl ZonusApp {
    /// The FX panel whose graph has the focus.
    pub(crate) fn fx_focused(&self, ui: &Ui) -> Option<FxTarget> {
        let focused = |graph: zonus_ui::WidgetId| {
            ui.window_of(graph)
                .and_then(|w| ui.focused(w))
                .is_some_and(|f| f == graph)
        };
        if self
            .panel_view(FxTarget::Docked)
            .is_some_and(|v| focused(v.graph()))
        {
            return Some(FxTarget::Docked);
        }
        self.fx
            .views
            .iter()
            .find(|(_, v)| focused(v.graph()))
            .map(|(t, _)| FxTarget::Track(*t))
    }

    /// Plug-in > Copy FX Block and Paste FX Block, on the docked FX panel (C++ `fxPanel`'s
    /// `copySelectedBlock`, `pasteBlock`); false for any other command.
    pub(crate) fn fx_block_command(
        &mut self,
        ui: &mut Ui,
        id: zonus_app_core::commands::CommandId,
    ) -> bool {
        use zonus_app_core::commands;
        let project = &mut self.session.project;
        if id == commands::COPY_FX_BLOCK {
            if !self.fx.panel.copy_selected(project) {
                self.status(ui, "Only a built-in device's block is copied");
            }
            return true;
        }
        if id == commands::PASTE_FX_BLOCK {
            if self.fx.panel.paste(project) != FxOutcome::None {
                self.fx_edited(ui);
            }
            return true;
        }
        false
    }

    /// ⌘C / ⌘V in a focused FX panel: its block copied, or the copy pasted after the selection.
    pub(crate) fn fx_key_action(&mut self, ui: &mut Ui, id: &str) -> bool {
        use zonus_app_core::keymap_defaults::{FX_COPY, FX_PASTE};
        let Some(target) = self.fx_focused(ui) else {
            return false;
        };
        let project = &mut self.session.project;
        let panel = match target {
            FxTarget::Docked => &mut self.fx.panel,
            FxTarget::Track(t) => match self.fx.tracks.panel_mut(t) {
                Some(p) => p,
                None => return false,
            },
        };
        match id {
            FX_COPY => panel.copy_selected(project),
            FX_PASTE => {
                let out = panel.paste(project);
                if out == FxOutcome::None {
                    return false;
                }
                self.fx_edited(ui);
                true
            }
            _ => false,
        }
    }
}

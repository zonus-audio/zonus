//! The Browser's Presets tab, wired (C++ `PresetsBrowser` in `MainComponent`): its catalog filled
//! from the devices' presets (the bundle's CLAP preset discovery, no instance needed), the user's
//! chains and track templates; its actions done on the selected track. The model is
//! `zonus-app-core`'s `presets_browser`.

use std::collections::BTreeMap;

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::preset_catalog::{
    ListedPreset, PresetCatalog, chain_preset_entries, device_preset_entries,
    track_template_entries,
};
use zonus_app_core::presets_browser::{PresetsBrowser, RowMenuChoice};
use zonus_app_ui::browser_list::{BrowserListAction, ListRow, RowMark};
use zonus_app_ui::presets_tab_view::{PresetsAction, PresetsScene};
use zonus_box::Uuid;
use zonus_plugin_host::clap::presets::{PresetLocation, discover};
use zonus_plugin_host::devices::DEVICE_ID_PREFIX;
use zonus_ui::Ui;

use super::super::{Host, ZonusApp};

/// The Presets tab's model.
#[derive(Default)]
pub struct PresetsTabState {
    model: PresetsBrowser,
    /// The catalog was read.
    pub(super) filled: bool,
    /// The row whose menu is open.
    menu_row: Option<usize>,
    /// Browse asked for this track's device's presets (done where the host is at hand).
    browse: Option<(Uuid, String)>,
    /// The prompt renaming this row's chain or template.
    rename: Option<(zonus_ui::WidgetId, usize)>,
    /// A second click on a chain's or a template's name: its rename opens when the double-click
    /// time has passed without a double click (which uses the entry instead).
    rename_due: Option<(usize, std::time::Instant)>,
    /// Tests: the throwaway instance a deletion needs cannot be created.
    #[cfg(test)]
    pub(super) refuse_instances: bool,
}

impl PresetsTabState {
    #[cfg(test)]
    pub fn device(&self) -> String {
        self.model.query().device_id.clone()
    }

    #[cfg(test)]
    pub fn rows(&self) -> Vec<(String, bool)> {
        self.model
            .rows()
            .iter()
            .map(|r| (r.title.clone(), r.header))
            .collect()
    }
}

impl ZonusApp {
    /// What there is to list, read again: the devices' presets, the chains, the templates.
    pub(crate) fn refill_presets(&mut self) {
        let registry = self.fx.panel.registry().to_vec();
        let mut banks: BTreeMap<String, Vec<ListedPreset>> = BTreeMap::new();
        // A device two bundles carry is listed from the first bundle only.
        let mut owned: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (_, library) in &self.audio.devices {
            for p in discover(library) {
                let Some(id) = p
                    .plugin_ids
                    .iter()
                    .find_map(|(abi, id)| (abi == "clap").then_some(id.as_str()))
                    .and_then(|id| id.strip_prefix(DEVICE_ID_PREFIX))
                else {
                    continue;
                };
                if owned.contains(id) {
                    continue;
                }
                banks.entry(id.to_string()).or_default().push(ListedPreset {
                    name: p.name,
                    tags: p.features,
                    user: !matches!(p.location, PresetLocation::Plugin),
                });
            }
            owned.extend(
                library
                    .descriptors()
                    .into_iter()
                    .filter_map(|d| d.id.strip_prefix(DEVICE_ID_PREFIX).map(str::to_string)),
            );
        }
        let mut entries =
            device_preset_entries(&registry, |id| banks.get(id).cloned().unwrap_or_default());
        // The chains where Save Chain writes them (one folder for both).
        entries.extend(chain_preset_entries(
            &self.fx.presets.folder(),
            Some(&registry),
            None,
        ));
        entries.extend(track_template_entries(
            &self.fx.templates.folder(),
            Some(&registry),
            None,
        ));
        let mut catalog = PresetCatalog::default();
        catalog.set_vocabulary(self.tag_vocabulary());
        catalog.set_entries(entries);
        self.fx.presets_tab.model.refresh(catalog);
        self.fx.presets_tab.filled = true;
    }

    fn preset_target(&self) -> (Uuid, Vec<Uuid>) {
        let track = self.view.selected_track().unwrap_or(Uuid::nil());
        (track, self.fx.devices.windows.devices())
    }

    /// The Presets tab as its model says.
    pub(crate) fn show_presets_tab(&mut self, ui: &mut Ui) {
        if !self.fx.presets_tab.filled {
            self.refill_presets();
        }
        let (track, editors) = self.preset_target();
        let m = &self.fx.presets_tab.model;
        let q = m.query();
        let category = m
            .categories()
            .iter()
            .position(|c| *c == q.category)
            .map_or(0, |i| i + 1);
        let rows: Vec<ListRow> = m
            .rows()
            .iter()
            .map(|r| ListRow {
                // A heading says the device and its category, its count at the right (C++
                // `PresetsBrowserRows`); a chain that names a plug-in this machine lacks says so.
                text: if r.header && !r.detail.is_empty() {
                    format!("{}  \u{b7} {}", r.title, r.detail)
                } else {
                    r.title.clone()
                },
                badge: if r.header {
                    Some(r.count.to_string())
                } else if r.missing {
                    Some(
                        format!("{}   (a plug-in is missing)", r.detail)
                            .trim()
                            .to_string(),
                    )
                } else {
                    (!r.detail.is_empty()).then(|| r.detail.clone())
                },
                mark: if r.header {
                    RowMark::Header
                } else if r.user {
                    RowMark::File
                } else {
                    RowMark::None
                },
                dim: r.missing,
            })
            .collect();
        let scene = PresetsScene {
            kind: q.kind,
            scope: q.scope,
            categories: m.categories().to_vec(),
            category,
            device_chip: m.device_chip(),
            vocabulary: m.catalog().tag_groups().to_vec(),
            tags: q.tags.clone(),
            counts: m.facet_counts(),
            count_text: m.count_text(),
            rows,
            selected: m.selected_row().into_iter().collect(),
            empty: m.empty_hint(),
            detail: m.detail(&self.session.project, track, &editors),
            drag: m
                .selected_entry()
                .map(zonus_app_core::preset_drag::PresetDrag::new),
        };
        if let Some(v) = self.views[..]
            .get(self.main_view().unwrap_or(usize::MAX))
            .and_then(|(_, v)| v.browser.as_ref())
        {
            v.presets.show(ui, scene);
        }
    }

    pub(crate) fn presets_event(&mut self, host: &mut dyn Host, a: PresetsAction) {
        let (track, editors) = self.preset_target();
        let m = &mut self.fx.presets_tab.model;
        let mut said = None;
        match a {
            PresetsAction::Kind(k) => m.set_kind(k),
            PresetsAction::Search(t) => m.set_text(&t),
            PresetsAction::Scope(s) => m.set_scope(s),
            PresetsAction::Category(i) => {
                let c = i
                    .checked_sub(1)
                    .and_then(|i| m.categories().get(i).cloned());
                m.set_category(c);
            }
            PresetsAction::ClearDevice => m.show_device(""),
            PresetsAction::Tags(sel) => {
                for (group, chosen) in sel {
                    m.set_tags(&group, chosen);
                }
            }
            PresetsAction::ClearFilters => {
                m.clear_filters();
                if let Some(v) = self.views[..]
                    .get(self.main_view().unwrap_or(usize::MAX))
                    .and_then(|(_, v)| v.browser.as_ref())
                {
                    v.presets.clear_search(host.ui());
                }
            }
            PresetsAction::Do(i) => {
                said = Some(m.perform(&mut self.session.project, track, &editors, i));
            }
            PresetsAction::List(l) => match l {
                BrowserListAction::Press { row, .. } => {
                    m.select_row(row);
                }
                BrowserListAction::NameClicked(row) => {
                    let file = m.rows_entry(row).is_some_and(|e| {
                        e.file.is_some()
                            && e.kind != zonus_app_core::preset_catalog::PresetKind::Device
                    });
                    if file {
                        let due = std::time::Instant::now() + zonus_ui::MULTI_CLICK_INTERVAL;
                        self.fx.presets_tab.rename_due = Some((row, due));
                    }
                }
                BrowserListAction::Activate(row) => {
                    self.fx.presets_tab.rename_due = None;
                    if m.select_row(row) {
                        said = Some(m.perform(&mut self.session.project, track, &editors, 0));
                    }
                }
                BrowserListAction::Menu { row, at } => {
                    m.select_row(row);
                    let rows = m.row_menu(&self.session.project, track, &editors, row);
                    self.fx.presets_tab.menu_row = Some(row);
                    if let Some(v) = self.views[..]
                        .get(self.main_view().unwrap_or(usize::MAX))
                        .and_then(|(_, v)| v.browser.as_ref())
                    {
                        let list = v.presets.list();
                        zonus_app_ui::browser_list::show_menu(host.ui(), list, &rows, at);
                    }
                }
                BrowserListAction::Chosen(id) => {
                    let row = self.fx.presets_tab.menu_row.take();
                    let entry = row.and_then(|r| m.rows_entry(r));
                    match PresetsBrowser::row_menu_choice(id) {
                        RowMenuChoice::Action(i) => {
                            said = Some(m.perform(&mut self.session.project, track, &editors, i));
                        }
                        RowMenuChoice::Reveal => {
                            if let Some(f) = entry.and_then(|e| e.file)
                                && let Err(e) = host.reveal(&f)
                            {
                                said = Some(e);
                            }
                        }
                        RowMenuChoice::Rename => {
                            if let (Some(row), Some(e)) = (row, entry) {
                                self.ask_preset_rename(host.ui(), row, &e.name);
                            }
                        }
                        RowMenuChoice::DeleteFile | RowMenuChoice::DeleteUserPreset => {
                            if let Some(e) = entry {
                                self.delete_preset_entry(host, &e);
                            }
                        }
                        RowMenuChoice::None => {}
                    }
                }
            },
        }
        if let Some(text) = said {
            self.fx_edited(host.ui());
            if !text.is_empty() {
                self.status(host.ui(), &text);
            }
        }
        if let Some((name, inserted)) = self.fx.presets_tab.model.take_inserted() {
            self.note_template_insert(&name, inserted);
        }
        self.show_presets_tab(host.ui());
    }
}

impl ZonusApp {
    /// A second click's rename opened once its time came; when it is due, while one waits.
    pub(crate) fn poll_preset_rename(
        &mut self,
        ui: &mut Ui,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        let (row, due) = self.fx.presets_tab.rename_due?;
        if now < due {
            return Some(due);
        }
        self.fx.presets_tab.rename_due = None;
        if let Some(e) = self.fx.presets_tab.model.rows_entry(row) {
            self.ask_preset_rename(ui, row, &e.name);
        }
        None
    }

    /// A user preset saved or deleted elsewhere (a device's header): the tab lists it again now if
    /// it is in view, else when it is next shown (C++ `presetsChanged`).
    pub(crate) fn presets_changed(&mut self, ui: &mut Ui) {
        self.fx.presets_tab.filled = false;
        let shown = self
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::BROWSER)
            && self
                .browser_view()
                .is_some_and(|v| v.tab(ui) == zonus_app_ui::browser_view::PRESETS_TAB);
        if shown {
            self.show_presets_tab(ui);
        }
    }

    /// A block clicked while the Presets tab is in view: the tab follows its device (C++
    /// `followDeviceInPresetBrowser`). Only then: a click on a block is not a request to open it.
    pub(crate) fn follow_device_in_presets(&mut self, ui: &mut Ui, device: Uuid) {
        let shown = self
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::BROWSER)
            && self
                .browser_view()
                .is_some_and(|v| v.tab(ui) == zonus_app_ui::browser_view::PRESETS_TAB);
        let id = self
            .session
            .project
            .graph()
            .get_box(device)
            .map(|b| b.get(zonus_model::schema::key::DEVICE_ID).to_text())
            .unwrap_or_default();
        if !shown || id.is_empty() {
            return;
        }
        self.fx.presets_tab.model.show_device(&id);
        self.show_presets_tab(ui);
    }

    /// A device window's Browse (C++ `showPresetBrowserFor`): after the batch.
    pub(crate) fn request_preset_browser(&mut self, track: Uuid, device_id: String) {
        self.fx.presets_tab.browse = Some((track, device_id));
    }

    /// Browse Presets (C++ `C::browsePresets`: `showPresetBrowserFor (selected track, {})`): the
    /// Browser on its Presets tab for every device. True for that command only.
    pub(crate) fn browse_presets_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::BROWSE_PRESETS {
            return false;
        }
        let track = self.view.selected_track().unwrap_or(Uuid::nil());
        self.request_preset_browser(track, String::new());
        self.open_requested_preset_browser(host);
        true
    }

    /// The Browser shown on its Presets tab, filtered to the device; its track selected.
    pub(crate) fn open_requested_preset_browser(&mut self, host: &mut dyn Host) {
        let Some((track, device_id)) = self.fx.presets_tab.browse.take() else {
            return;
        };
        if !self
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::BROWSER)
            && self
                .model
                .layout
                .toggle_panel_shown(zonus_app_core::dock_layout::BROWSER)
        {
            self.sync_windows(host);
        }
        if !track.is_nil() && self.view.selected_track() != Some(track) {
            self.view.select_track(Some(track));
            self.refresh_arrangement(host.ui());
        }
        self.refill_presets();
        let m = &mut self.fx.presets_tab.model;
        m.show_device(&device_id);
        m.target_changed();
        if let Some(v) = self.views[..]
            .get(self.main_view().unwrap_or(usize::MAX))
            .and_then(|(_, v)| v.browser.as_ref())
        {
            v.select_tab(host.ui(), zonus_app_ui::browser_view::PRESETS_TAB);
        }
        self.show_browser(host.ui());
    }
}

impl ZonusApp {
    /// A row's chain or template named anew: a prompt holding its name (C++ typed it in place).
    fn ask_preset_rename(&mut self, ui: &mut Ui, row: usize, name: &str) {
        let Some(list) = self.views[..]
            .get(self.main_view().unwrap_or(usize::MAX))
            .and_then(|(_, v)| v.browser.as_ref())
            .map(|b| b.presets.list())
        else {
            return;
        };
        let at = ui.rect(list).unwrap_or_default();
        // Tab answers too, and goes on to the next chain's or template's name (C++ typed in place
        // and Tab moved down the list).
        let prompt = zonus_ui::Prompt::new("Rename", "The new name", name).tab_commits();
        let anchor = zonus_ui::Rect::new(at.x, at.y, at.w, 0.0);
        if let Some(id) = ui.open_popup(list, prompt, anchor, zonus_ui::Placement::Below) {
            self.fx.presets_tab.rename = Some((id, row));
        }
    }

    /// The rename prompt's answer; whether `action` was it.
    pub(crate) fn preset_rename_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        let Some((id, row)) = self.fx.presets_tab.rename else {
            return false;
        };
        if action.source != id {
            return false;
        }
        let Some(p) = action.get::<zonus_ui::PromptAction>() else {
            return false;
        };
        self.fx.presets_tab.rename = None;
        let m = &self.fx.presets_tab.model;
        let (typed, next) = match p {
            zonus_ui::PromptAction::Committed(typed) => (Some(typed.clone()), None),
            zonus_ui::PromptAction::Tabbed { text, backwards } => {
                // The next one by its file: a rename can move rows.
                let next = m
                    .rename_next_row(row, !*backwards)
                    .and_then(|r| m.rows_entry(r))
                    .and_then(|e| e.file);
                (Some(text.clone()), next)
            }
            _ => (None, None),
        };
        if let Some(typed) = typed
            && let Some(e) = m.rows_entry(row)
            && PresetsBrowser::rename_file(&e, &typed)
        {
            self.refill_presets();
        }
        self.show_presets_tab(ui);
        if let Some(file) = next {
            let m = &self.fx.presets_tab.model;
            let found = (0..m.rows().len()).find_map(|r| {
                m.rows_entry(r)
                    .filter(|e| e.file.as_ref() == Some(&file))
                    .map(|e| (r, e.name))
            });
            if let Some((r, name)) = found {
                self.ask_preset_rename(ui, r, &name);
            }
        }
        true
    }

    /// A chain's or a template's file to the Trash, or a device's user preset deleted through a
    /// running instance of it; asked first, in the app's own dialog. What went wrong is said.
    fn delete_preset_entry(
        &mut self,
        host: &mut dyn Host,
        e: &zonus_app_core::preset_catalog::PresetEntry,
    ) {
        let (title, question) = PresetsBrowser::delete_question(e);
        let mut alert =
            zonus_ui_winit::Alert::new(zonus_ui_winit::AlertLevel::Warning, title, question);
        alert.buttons = vec!["Delete".into(), "Cancel".into()];
        let e = e.clone();
        self.ask_then(host, alert, move |app, host, answer| {
            if answer != Some(0) {
                return;
            }
            let said = if let Some(file) = &e.file {
                move_to_trash(file).err()
            } else {
                app.delete_device_user_preset(&e.device_id, &e.name)
            };
            app.refill_presets();
            if let Some(text) = said
                && !text.is_empty()
            {
                app.status(host.ui(), &text);
            }
            app.show_presets_tab(host.ui());
        });
    }

    /// Delete through a throwaway instance from the first loaded bundle that owns the device,
    /// just as discovery and the Rust-first device factory choose it. Never touch the project or
    /// its running instances; the host destroys the initialised, inactive instance on return.
    fn delete_device_user_preset(&self, device_id: &str, name: &str) -> Option<String> {
        use zonus_plugin_api::PluginInstance;
        use zonus_plugin_host::clap::ClapInstance;

        let id = format!("{DEVICE_ID_PREFIX}{device_id}");
        let Some((_, library)) = first_owner(&self.audio.devices, &id) else {
            return Some(format!(
                "Could not delete \"{name}\": device \"{device_id}\" is unavailable"
            ));
        };
        // Tests cannot make a library refuse; the reply is the one a refusing library gives.
        #[cfg(test)]
        let refused = self.fx.presets_tab.refuse_instances;
        #[cfg(not(test))]
        let refused = false;
        let created = if refused {
            Err(zonus_plugin_api::PluginError::Refused(format!(
                "{id} refused to initialise"
            )))
        } else {
            ClapInstance::create(std::sync::Arc::clone(library), &id, None)
        };
        let mut instance = match created {
            Ok(instance) => instance,
            Err(error) => return Some(format!("Could not delete \"{name}\": {error}")),
        };
        let Some(device) = instance.zonus() else {
            return Some(format!(
                "Could not delete \"{name}\": device has no Zonus preset extension"
            ));
        };
        (!device.delete_user_preset(name)).then(|| format!("\"{name}\" was not deleted"))
    }
}

/// The first of the loaded bundles (in the order their devices win: the Rust bundle, then the C++
/// one) whose library carries the plug-in `id`.
pub(crate) fn first_owner<'a>(
    bundles: &'a [(
        std::path::PathBuf,
        std::sync::Arc<zonus_plugin_host::clap::ClapLibrary>,
    )],
    id: &str,
) -> Option<&'a (
    std::path::PathBuf,
    std::sync::Arc<zonus_plugin_host::clap::ClapLibrary>,
)> {
    bundles
        .iter()
        .find(|(_, library)| library.descriptors().iter().any(|d| d.id == id))
}

/// `file` moved to the user's Trash (C++ `File::moveToTrash`): the macOS and freedesktop Trash
/// folders; elsewhere it is deleted.
fn move_to_trash(file: &std::path::Path) -> Result<(), String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let trash = home.map(|h| {
        if cfg!(target_os = "macos") {
            h.join(".Trash")
        } else {
            h.join(".local/share/Trash/files")
        }
    });
    let name = file.file_name().ok_or("not a file")?;
    match trash.filter(|t| t.is_dir() || std::fs::create_dir_all(t).is_ok()) {
        Some(t) if !cfg!(windows) => {
            let mut dest = t.join(name);
            let mut n = 1;
            while dest.exists() {
                n += 1;
                let stem = file.file_stem().unwrap_or_default().to_string_lossy();
                let ext = file
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default();
                dest = t.join(format!("{stem} {n}{ext}"));
            }
            std::fs::rename(file, &dest).map_err(|e| e.to_string())
        }
        _ => std::fs::remove_file(file).map_err(|e| e.to_string()),
    }
}

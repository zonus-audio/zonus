//! Settings > Toolbar (lane I, P6 step 9). Every change goes into the shell model, the toolbars'
//! strips are made again from it in every window and the layout shown again (a new toolbar's slot,
//! one hidden or shown), and the set is stored over `ui.json` as it is now -- nothing when it is
//! the shipped set (C++ `setToolbars`, `persistToolbars`). An icon chosen is the app's for that
//! command everywhere (C++ `setIconKey`).

use zonus_app_core::command_list::ListEdit;
use zonus_app_core::command_surfaces::CommandItem;
use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::external_icons::{self, imported_keys};
use zonus_app_core::toolbar_page::{MODES, ToolbarPage, ToolbarView, toolbars_value};
use zonus_app_core::toolbar_strip_edit::{self as strip_edit, StripEdit};
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_ui::command_list_view::CommandListAction;
use zonus_app_ui::toolbar_settings_view::{IconChoice, ToolbarAction};
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use super::command_picker::PickTarget;
use crate::gui::{Host, ZonusApp};

#[derive(Default)]
pub(crate) struct ToolbarUi {
    page: Option<ToolbarPage>,
}

impl ZonusApp {
    fn toolbar_page(&mut self) -> &mut ToolbarPage {
        let model = &self.model;
        self.settings_ui
            .toolbar
            .page
            .get_or_insert_with(|| ToolbarPage::new(model))
    }

    pub(crate) fn toolbar_shown(&mut self) -> ToolbarView {
        let page = self.toolbar_page().clone();
        let mut v = page.view(&self.model, &self.command_label());
        v.imported_icons = self
            .model
            .dir
            .as_ref()
            .map(|d| imported_keys(&external_icons::folder(d)))
            .unwrap_or_default();
        v
    }

    fn show_toolbar_page(&mut self, ui: &mut zonus_ui::Ui) {
        self.close_picker(ui);
        let v = self.toolbar_shown();
        if let Some(view) = self.settings_ui.view_mut() {
            view.toolbar.show(ui, &v);
        }
    }

    fn show_toolbar_list(&mut self, ui: &mut zonus_ui::Ui) {
        let v = self.toolbar_shown();
        if let Some(view) = self.settings_ui.view_mut() {
            view.toolbar.show_list(ui, &v);
        }
    }

    pub(crate) fn toolbar_action(&mut self, host: &mut dyn Host, a: ToolbarAction) {
        let mut page = self.toolbar_page().clone();
        let model = &mut self.model;
        // (changed the model, the page made again)
        let (changed, redraw) = match a {
            ToolbarAction::Select(i) => {
                page.select(model, i);
                (false, true)
            }
            ToolbarAction::New => {
                page.start_new(model);
                (false, true)
            }
            ToolbarAction::StartRename => {
                page.start_rename(model);
                (false, true)
            }
            ToolbarAction::Name(typed) => (page.finish_name(model, typed), true),
            ToolbarAction::Delete => (page.delete(model), true),
            ToolbarAction::Shown(on) => (page.set_shown(model, on), false),
            ToolbarAction::Mode(i) => (
                MODES.get(i).is_some_and(|(_, m)| page.set_mode(model, *m)),
                false,
            ),
            ToolbarAction::Height(h) => (page.set_height(model, h), false),
            ToolbarAction::Widget(w) => {
                *self.toolbar_page() = page;
                return self.toolbar_edit(host, ListEdit::AddWidget(w));
            }
            ToolbarAction::Icon(choice) => {
                let Some(CommandItem::Command(id)) =
                    page.list.selected.and_then(|r| page.list.items.get(r))
                else {
                    return;
                };
                let id = *id;
                match choice {
                    IconChoice::Default => model.command_icons.reset(id),
                    IconChoice::None => model.command_icons.set(id, "none"),
                    IconChoice::Key(k) => model.command_icons.set(id, &k),
                    IconChoice::Import => {
                        let Some(key) = self.import_icon(host) else {
                            return;
                        };
                        self.model.command_icons.set(id, &key);
                    }
                }
                self.store_command_icons();
                self.toolbars_changed(host);
                // The list's gutter wears the new icon; Imported lists an import.
                self.show_toolbar_list(host.ui());
                return;
            }
            ToolbarAction::List(l) => {
                *self.toolbar_page() = page;
                return self.toolbar_list(host, l);
            }
        };
        *self.toolbar_page() = page;
        if changed {
            self.toolbars_changed(host);
        }
        if redraw {
            self.show_toolbar_page(host.ui());
        }
    }

    fn toolbar_list(&mut self, host: &mut dyn Host, a: CommandListAction) {
        let edit = match a {
            CommandListAction::Selected(r) => {
                // Not shown again: the row chosen stays chosen in the list on screen.
                self.toolbar_page().list.selected = r;
                return;
            }
            CommandListAction::AddCommand(anchor) => {
                self.open_picker(host, anchor, PickTarget::Toolbar, &|_| true);
                return;
            }
            // Their menus are the view's; what they choose arrives as its own action.
            CommandListAction::AddWidget(_) | CommandListAction::Icon(_) => return,
            CommandListAction::AddSeparator => ListEdit::AddSeparator,
            CommandListAction::AddSpacer => ListEdit::AddSpacer,
            CommandListAction::Remove => ListEdit::Remove,
            CommandListAction::Up => ListEdit::Up,
            CommandListAction::Down => ListEdit::Down,
            CommandListAction::Reset => ListEdit::Reset,
        };
        self.toolbar_edit(host, edit);
    }

    /// `edit` carried out on the toolbar edited; its list shown again (only the list, so an open
    /// picker stays open).
    pub(crate) fn toolbar_edit(&mut self, host: &mut dyn Host, edit: ListEdit) {
        let mut page = self.toolbar_page().clone();
        let changed = page.edit(&mut self.model, edit);
        *self.toolbar_page() = page;
        if changed {
            self.toolbars_changed(host);
        }
        self.show_toolbar_list(host.ui());
    }

    /// A toolbar edited on its strip (C++ `applyToolbarEdit`): the edit made, stored and shown
    /// on every strip, and the Toolbar tab's list read again. Customize Toolbar... opens Settings
    /// on the Toolbar tab, that toolbar chosen.
    pub(crate) fn toolbar_strip_edit(&mut self, host: &mut dyn Host, edit: StripEdit) {
        let toolbar = match &edit {
            StripEdit::Customize { toolbar } => toolbar.clone(),
            _ if strip_edit::apply(&mut self.model, &edit) => {
                self.toolbars_changed(host);
                // The page holds a copy of the items: read them again, or its next edit undoes
                // this one.
                let mut page = self.toolbar_page().clone();
                page.select(&self.model, page.selected);
                *self.toolbar_page() = page;
                self.show_toolbar_page(host.ui());
                return;
            }
            _ => return,
        };
        let i = (self.model.toolbars.iter())
            .position(|t| t.id == toolbar)
            .unwrap_or(0);
        let mut page = self.toolbar_page().clone();
        page.select(&self.model, i);
        *self.toolbar_page() = page;
        self.settings_command(host, commands::SETTINGS);
        self.show_toolbar_page(host.ui());
        if let Some(win) = self.settings_ui.window() {
            if let Some(v) = self.settings_ui.view_mut() {
                v.show_toolbar_tab(host.ui());
            }
            host.raise_window(win);
        }
    }

    /// The toolbars stored, their strips made again in every window, the layout shown again.
    fn toolbars_changed(&mut self, host: &mut dyn Host) {
        self.store_toolbars();
        for (_, v) in &mut self.views {
            v.rebuild_toolbars(host.ui(), &self.model, &self.ctx);
        }
        self.sync_windows(host);
    }

    /// View > Toolbar (C++ `toggleToolbar`): the command toolbar shown or hidden, and kept so.
    pub(crate) fn toolbar_toggle_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::TOGGLE_TOOLBAR {
            return false;
        }
        if self.model.toggle_main_toolbar().is_some() {
            self.store_toolbars();
            self.sync_windows(host);
        }
        true
    }

    pub(crate) fn store_toolbars(&mut self) {
        let v = toolbars_value(&self.model);
        let known = self.model.settings.known_toolbar_ids.clone();
        self.model.settings.toolbars = v.clone();
        if let Some(dir) = &self.model.dir
            && let Err(e) = UiSettings::update_file(dir, |d| {
                d.toolbars = v;
                d.known_toolbar_ids = known;
            })
        {
            eprintln!("zonus: the toolbars were not saved: {e}");
        }
    }

    /// Import...: an SVG or a PNG picked and copied into the settings folder's `icons/`; its key,
    /// or None (given up, or refused with an alert).
    fn import_icon(&mut self, host: &mut dyn Host) -> Option<String> {
        let folder = external_icons::folder(self.model.dir.as_ref()?);
        let win = self.settings_ui.window()?;
        let dialog = FileDialog::new()
            .title("Choose an icon image (SVG or PNG)")
            .filter("Icon", &external_icons::EXTENSIONS);
        let picked = host.pick_files(win, &dialog).into_iter().next()?;
        match external_icons::import_icon(&folder, &picked) {
            Ok(key) => Some(key),
            Err(e) => {
                let text = format!("{}: {e}", picked.display());
                host.alert(
                    win,
                    &Alert::new(AlertLevel::Warning, "Icon not imported", text),
                );
                None
            }
        }
    }

    fn store_command_icons(&mut self) {
        let v = self.model.command_icons.to_value();
        self.model.settings.command_icons = v.clone();
        if let Some(dir) = &self.model.dir
            && let Err(e) = UiSettings::update_file(dir, |d| d.command_icons = v)
        {
            eprintln!("zonus: the icons were not saved: {e}");
        }
    }
}

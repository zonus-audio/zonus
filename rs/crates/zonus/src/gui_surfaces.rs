//! Settings > Menus and Settings > Context Menus (lane I, P6 step 9). Every edit goes into the
//! shell model, where the menus are made from each time they open, and over `ui.json` as it is now
//! -- only when it differs from the shipped menus (C++ `persistMenuBar`, `persistContextMenus`).

use zonus_app_core::command_list::{ListEdit, ListRow};
use zonus_app_core::surface_page::{Surface, SurfacePage, context_menus_value, menu_bar_value};
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_ui::command_list_view::CommandListAction;
use zonus_app_ui::surface_view::{SurfaceAction, SurfacePageView, SurfaceShown};

use super::command_picker::PickTarget;
use crate::gui::{Host, ZonusApp};

#[derive(Default)]
pub(crate) struct SurfacesUi {
    context_menus: Option<SurfacePage>,
    menus: Option<SurfacePage>,
}

/// What a surface page shows, owned (the view takes it borrowed).
pub(crate) struct SurfaceOwned {
    choices: Vec<String>,
    page: SurfacePage,
    rows: Vec<ListRow>,
}

impl SurfaceOwned {
    pub(crate) fn shown(&self) -> SurfaceShown<'_> {
        SurfaceShown {
            choices: &self.choices,
            scope: self.page.scope,
            rows: &self.rows,
            selected: self.page.list.selected,
            options: self.page.options(),
            reset_live: self.page.reset_enabled(),
        }
    }
}

impl ZonusApp {
    fn surface_page(&mut self, s: Surface) -> &mut SurfacePage {
        let model = &self.model;
        let ui = &mut self.settings_ui.surfaces;
        let slot = match s {
            Surface::MenuBar => &mut ui.menus,
            Surface::ContextMenus => &mut ui.context_menus,
        };
        slot.get_or_insert_with(|| SurfacePage::new(s, model))
    }

    pub(crate) fn surface_shown(&mut self, s: Surface) -> SurfaceOwned {
        let page = self.surface_page(s).clone();
        let rows = page
            .list
            .rows(page.options(), &self.command_label(), &|_| String::new());
        SurfaceOwned {
            choices: page.choices(&self.model),
            page,
            rows,
        }
    }

    fn surface_view(&mut self, s: Surface) -> Option<&mut SurfacePageView> {
        let v = self.settings_ui.view_mut()?;
        Some(match s {
            Surface::MenuBar => &mut v.menus,
            Surface::ContextMenus => &mut v.context_menus,
        })
    }

    pub(crate) fn surface_action(&mut self, host: &mut dyn Host, s: Surface, a: SurfaceAction) {
        let edit = match a {
            SurfaceAction::Select(i) => {
                let model = &self.model;
                let ui = &mut self.settings_ui.surfaces;
                let slot = match s {
                    Surface::MenuBar => &mut ui.menus,
                    Surface::ContextMenus => &mut ui.context_menus,
                };
                slot.get_or_insert_with(|| SurfacePage::new(s, model))
                    .select(model, i);
                self.show_surface_page(host.ui(), s);
                return;
            }
            SurfaceAction::List(CommandListAction::Selected(r)) => {
                // Not shown again: the row chosen stays chosen in the list on screen.
                self.surface_page(s).list.selected = r;
                return;
            }
            SurfaceAction::List(CommandListAction::AddCommand(anchor)) => {
                self.open_picker(host, anchor, PickTarget::Surface(s), &|_| true);
                return;
            }
            SurfaceAction::List(CommandListAction::AddSeparator) => ListEdit::AddSeparator,
            SurfaceAction::List(CommandListAction::AddSpacer) => ListEdit::AddSpacer,
            // A menu holds neither (its options leave the buttons out).
            SurfaceAction::List(CommandListAction::AddWidget(_) | CommandListAction::Icon(_)) => {
                return;
            }
            SurfaceAction::List(CommandListAction::Remove) => ListEdit::Remove,
            SurfaceAction::List(CommandListAction::Up) => ListEdit::Up,
            SurfaceAction::List(CommandListAction::Down) => ListEdit::Down,
            SurfaceAction::List(CommandListAction::Reset) => ListEdit::Reset,
        };
        self.surface_edit(host.ui(), s, edit);
    }

    /// `edit` carried out on the menu chosen, stored when it changed anything, and the list shown
    /// again (only the list, so an open picker stays open).
    pub(crate) fn surface_edit(&mut self, ui: &mut zonus_ui::Ui, s: Surface, edit: ListEdit) {
        let mut page = self.surface_page(s).clone();
        if page.edit(&mut self.model, edit) {
            self.store_surface(s);
        }
        *self.surface_page(s) = page;
        let shown = self.surface_shown(s);
        if let Some(v) = self.surface_view(s) {
            v.show_list(ui, &shown.rows, shown.page.list.selected);
        }
    }

    fn show_surface_page(&mut self, ui: &mut zonus_ui::Ui, s: Surface) {
        self.close_picker(ui);
        let shown = self.surface_shown(s);
        if let Some(v) = self.surface_view(s) {
            v.show(ui, &shown.shown());
        }
    }

    /// The surface into the shell model's settings and over `ui.json` as it is now.
    fn store_surface(&mut self, s: Surface) {
        let v = match s {
            Surface::MenuBar => menu_bar_value(&self.model.menu_bar),
            Surface::ContextMenus => context_menus_value(&self.model.context_menus),
        };
        let st = &mut self.model.settings;
        match s {
            Surface::MenuBar => st.menubar = v.clone(),
            Surface::ContextMenus => st.context_menus = v.clone(),
        }
        if let Some(dir) = &self.model.dir {
            let saved = UiSettings::update_file(dir, |d| match s {
                Surface::MenuBar => d.menubar = v,
                Surface::ContextMenus => d.context_menus = v,
            });
            if let Err(e) = saved {
                eprintln!("zonus: the menus were not saved: {e}");
            }
        }
    }
}

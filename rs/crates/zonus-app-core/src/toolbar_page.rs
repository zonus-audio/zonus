//! Settings > Toolbar (the C++ `ToolbarTab`), without its widgets: which toolbar is edited, with
//! New, Rename and Delete beside it (a name typed in place of the picker, seeded with a free one);
//! whether it is shown (its dock slot), how its buttons show, its height; and its items in the
//! shared command-list editor, with spacers and the live controls a toolbar can hold. Reset hands
//! back THIS toolbar's defaults, and a toolbar the user made has none. Every change goes into the
//! shell model at once; the main toolbar is never deleted (new commands are merged into it).

use zonus_box::{Uuid, Value};

use crate::command_icons::{NO_ICON, effective_icon_key};
use crate::command_list::{CommandList, ListEdit, ListOptions, ListRow};
use crate::command_surface_defaults::{
    default_toolbar, default_toolbar_items_for, default_transport_toolbar,
};
use crate::command_surface_merge::toolbars_to_value;
use crate::command_surfaces::{CommandItem, DisplayMode, MAIN_TOOLBAR_ID, ToolbarSpec};
use crate::commands::CommandId;
use crate::dock_layout::toolbar_panel_id;
use crate::name_edit::{accepted, first_free};
use crate::shell_model::ShellModel;

/// The live controls a toolbar can hold, by id, with what the settings call them (C++
/// `MainComponent::registerToolbarWidgets`).
pub const TOOLBAR_WIDGETS: [(&str, &str); 7] = [
    ("transport.position", "Position"),
    ("transport.tempo", "Tempo"),
    ("transport.beat", "Beat indicator"),
    ("transport.cpu", "CPU"),
    ("transport.latency", "Latency"),
    ("transport.meterIn", "Input meter"),
    ("transport.meterOut", "Output meter"),
];

/// The command a click on a toolbar widget runs, if any (C++ `ReadoutWidget`'s click action): the
/// latency read-out opens Audio Settings, where the latency comes from.
pub fn widget_command(id: &str) -> Option<crate::commands::CommandId> {
    match id {
        "transport.latency" => Some(crate::commands::AUDIO_SETTINGS),
        // The load read-out opens what explains it.
        "transport.cpu" => Some(crate::commands::SHOW_PERFORMANCE),
        _ => None,
    }
}

/// A widget's title; its id for one this build does not know.
pub fn widget_title(id: &str) -> String {
    TOOLBAR_WIDGETS
        .iter()
        .find(|(w, _)| *w == id)
        .map_or_else(|| id.to_string(), |(_, t)| t.to_string())
}

/// The button modes in the order the picker lists them.
pub const MODES: [(&str, DisplayMode); 3] = [
    ("Icon + Text", DisplayMode::IconAndText),
    ("Icon", DisplayMode::Icon),
    ("Text", DisplayMode::Text),
];

/// A toolbar's height, as `ToolbarSpec::from_value` holds it.
pub const HEIGHT_RANGE: (i32, i32) = (16, 96);

/// The list's options: a toolbar's layout, with spacers and Reset.
pub const OPTIONS: ListOptions = ListOptions {
    separators: true,
    spacers: true,
    reset: true,
    numbered: false,
    widgets: true,
    icons: true,
};

/// Which name the field over the picker is typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    New,
    Rename,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarView {
    pub names: Vec<String>,
    pub selected: usize,
    pub delete_live: bool,
    pub shown: bool,
    /// An index into `MODES`.
    pub mode: usize,
    pub height: i32,
    pub rows: Vec<ListRow>,
    /// The row chosen.
    pub list_selected: Option<usize>,
    pub reset_live: bool,
    /// The name field's text while one is typed.
    pub naming: Option<String>,
    /// The icons the user imported, by key (the app reads the folder: Icon...'s "Imported").
    pub imported_icons: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolbarPage {
    /// An index into the model's toolbars.
    pub selected: usize,
    pub list: CommandList,
    pub naming: Option<(Naming, String)>,
}

impl ToolbarPage {
    /// The page on the first toolbar, as the model holds it.
    pub fn new(model: &ShellModel) -> Self {
        let mut p = Self::default();
        p.select(model, 0);
        p
    }

    fn spec<'a>(&self, model: &'a ShellModel) -> Option<&'a ToolbarSpec> {
        model.toolbars.get(self.selected)
    }

    /// Toolbar `i` chosen: its items as the model holds them, nothing selected.
    pub fn select(&mut self, model: &ShellModel, i: usize) {
        self.selected = i.min(model.toolbars.len().saturating_sub(1));
        self.list = CommandList::new(
            self.spec(model)
                .map(|t| t.items.clone())
                .unwrap_or_default(),
        );
        self.naming = None;
    }

    pub fn view(
        &self,
        model: &ShellModel,
        name: &dyn Fn(CommandId) -> Option<String>,
    ) -> ToolbarView {
        let spec = self.spec(model);
        let names = model
            .toolbars
            .iter()
            .map(|t| {
                if t.name.is_empty() {
                    t.id.clone()
                } else {
                    t.name.clone()
                }
            })
            .collect();
        let mode = spec.map_or(DisplayMode::IconAndText, |t| t.display_mode);
        ToolbarView {
            names,
            selected: self.selected,
            delete_live: spec.is_some_and(|t| t.id != MAIN_TOOLBAR_ID) && model.toolbars.len() > 1,
            shown: spec.is_some_and(|t| model.layout.is_shown(&toolbar_panel_id(&t.id))),
            mode: MODES.iter().position(|(_, m)| *m == mode).unwrap_or(0),
            height: spec.map_or(HEIGHT_RANGE.0, |t| t.height),
            rows: self.rows(model, name),
            list_selected: self.list.selected,
            reset_live: spec.is_some_and(|t| default_toolbar_items_for(&t.id).is_some()),
            naming: self.naming.as_ref().map(|(_, t)| t.clone()),
            imported_icons: Vec::new(),
        }
    }

    /// The list's rows, each command with the icon its button shows (C++'s gutter).
    fn rows(&self, model: &ShellModel, name: &dyn Fn(CommandId) -> Option<String>) -> Vec<ListRow> {
        let mut rows = self.list.rows(OPTIONS, name, &|_| String::new());
        for (row, it) in rows.iter_mut().zip(&self.list.items) {
            if let CommandItem::Command(raw) = it {
                row.icon = effective_icon_key(&model.command_icons, CommandId(*raw as u32))
                    .filter(|k| k != NO_ICON);
            }
        }
        rows
    }

    /// New pressed: the name field opens with a free name, which is returned.
    pub fn start_new(&mut self, model: &ShellModel) -> String {
        let taken: Vec<String> = model.toolbars.iter().map(|t| t.name.clone()).collect();
        let seed = first_free("Toolbar", &taken);
        self.naming = Some((Naming::New, seed.clone()));
        seed
    }

    /// Rename pressed: the name field opens with the toolbar's name.
    pub fn start_rename(&mut self, model: &ShellModel) {
        if let Some(t) = self.spec(model) {
            self.naming = Some((Naming::Rename, t.name.clone()));
        }
    }

    /// The name typed (None: Escape). New makes the toolbar, never empty, with a slot at the top of
    /// the main window, and edits it; Rename renames the toolbar edited. True when the model changed.
    pub fn finish_name(&mut self, model: &mut ShellModel, typed: Option<String>) -> bool {
        let Some((naming, _)) = self.naming.take() else {
            return false;
        };
        let Some(name) = typed.as_deref().and_then(accepted) else {
            return false;
        };
        match naming {
            Naming::New => {
                let t = ToolbarSpec {
                    id: Uuid::new_v4().simple().to_string(),
                    name,
                    // An empty bar is a hole nothing can be dropped on.
                    items: vec![CommandItem::Spacer],
                    ..ToolbarSpec::default()
                };
                let panel = toolbar_panel_id(&t.id);
                model.toolbars.push(t);
                model.layout.insert_panel_at_top_of_main(&panel);
                model.layout.normalize();
                let last = model.toolbars.len() - 1;
                self.select(model, last);
            }
            Naming::Rename => {
                let Some(t) = model.toolbars.get_mut(self.selected) else {
                    return false;
                };
                t.name = name;
            }
        }
        true
    }

    /// The toolbar edited deleted, and its slot with it; never the main one.
    pub fn delete(&mut self, model: &mut ShellModel) -> bool {
        let Some(t) = self.spec(model) else {
            return false;
        };
        if t.id == MAIN_TOOLBAR_ID || model.toolbars.len() < 2 {
            return false;
        }
        let gone = model.toolbars.remove(self.selected);
        let keep: Vec<String> = model
            .toolbars
            .iter()
            .map(|t| toolbar_panel_id(&t.id))
            .collect();
        model.layout.prune_toolbar_panels(&keep);
        debug_assert!(!keep.contains(&toolbar_panel_id(&gone.id)));
        let i = self.selected.saturating_sub(1);
        self.select(model, i);
        true
    }

    /// Shown in its slot, or hidden (C++ keeps `visible` and the dock in step).
    pub fn set_shown(&mut self, model: &mut ShellModel, shown: bool) -> bool {
        model.set_toolbar_shown(self.selected, shown)
    }

    pub fn set_mode(&mut self, model: &mut ShellModel, mode: DisplayMode) -> bool {
        match model.toolbars.get_mut(self.selected) {
            Some(t) if t.display_mode != mode => {
                t.display_mode = mode;
                true
            }
            _ => false,
        }
    }

    /// Its height, held to `HEIGHT_RANGE`.
    pub fn set_height(&mut self, model: &mut ShellModel, height: i32) -> bool {
        let h = height.clamp(HEIGHT_RANGE.0, HEIGHT_RANGE.1);
        match model.toolbars.get_mut(self.selected) {
            Some(t) if t.height != h => {
                t.height = h;
                true
            }
            _ => false,
        }
    }

    /// `edit` carried out on the items and written into the model.
    pub fn edit(&mut self, model: &mut ShellModel, edit: ListEdit) -> bool {
        let Some(id) = self.spec(model).map(|t| t.id.clone()) else {
            return false;
        };
        if !self.list.apply(edit, default_toolbar_items_for(&id)) {
            return false;
        }
        model.toolbars[self.selected].items = self.list.items.clone();
        true
    }
}

/// The toolbars as `ui.json` keeps them: nothing when they are the shipped set, so a later build's
/// new commands still reach the main one (C++ `persistToolbars`).
pub fn toolbars_value(model: &ShellModel) -> Value {
    if model.toolbars == [default_transport_toolbar(), default_toolbar()] {
        Value::Void
    } else {
        toolbars_to_value(&model.toolbars)
    }
}

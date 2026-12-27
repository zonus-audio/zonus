//! Settings > Toolbar (the C++ `ToolbarTab`): which toolbar is edited, with New, Rename and Delete
//! beside it (a name typed in place of the picker); "Show toolbar"; the button mode and the height;
//! its items in the shared command-list editor with Widget (the live controls' menu) and Icon...
//! (the selected command's icon: Default, None, Import..., one from the library or one imported).
//! It shows
//! `toolbar_page`'s view and reports [`ToolbarAction`]s; the page is made again on `show`.

use zonus_app_core::toolbar_page::{HEIGHT_RANGE, MODES, OPTIONS, TOOLBAR_WIDGETS, ToolbarView};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, CheckAction, CheckState, Checkbox, Combo, ComboAction, Container,
    FieldAction, Label, Menu, MenuAction, MenuCommand, MenuPopup, NumberAction, NumberEntry,
    Placement, TextField, Ui, WidgetId,
};

use crate::arrangement::{fixed, grow_row};
use crate::command_list_view::{CommandListAction, CommandListView};
use crate::icons::{IconStore, bundled_keys};
use crate::settings_theme::tokens as t;

/// A command's icon as chosen from Icon...'s menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconChoice {
    /// Back to the built-in one.
    Default,
    /// No icon: the label shows.
    None,
    /// Import...: a file picked, copied in, and used.
    Import,
    /// An icon key ("svg:<name>").
    Key(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    /// The picker chose toolbar `index`.
    Select(usize),
    New,
    StartRename,
    /// The name typed (Return or a click away); None: Escape.
    Name(Option<String>),
    Delete,
    Shown(bool),
    /// An index into `MODES`.
    Mode(usize),
    Height(i32),
    List(CommandListAction),
    /// A live control chosen from Widget's menu, by id.
    Widget(String),
    Icon(IconChoice),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Picker,
    Name,
    New,
    Rename,
    Delete,
    Shown,
    Mode,
    Height,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenMenu {
    Widgets,
    Icons,
}

const ROW: f32 = 26.0;
const DEFAULT_ICON: u32 = 1;
const NO_ICON: u32 = 2;
const IMPORT: u32 = 3;
const LIBRARY: u32 = 100;
const IMPORTED: u32 = 10_000;

pub struct ToolbarPageView {
    page: WidgetId,
    parts: Vec<(WidgetId, Part)>,
    pub list: Option<CommandListView>,
    menu: Option<OpenMenu>,
    icons: IconStore,
    library: Vec<String>,
    /// The imported icons' keys, as the last `show` had them.
    imported: Vec<String>,
}

impl ToolbarPageView {
    pub fn build(ui: &mut Ui, page: WidgetId, v: &ToolbarView) -> Option<Self> {
        ui.set_style(
            page,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(12.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(8.0),
                },
                ..Style::DEFAULT
            },
        );
        let mut me = Self {
            page,
            parts: Vec::new(),
            list: None,
            menu: None,
            icons: IconStore::default(),
            library: bundled_keys(),
            imported: Vec::new(),
        };
        me.show(ui, v);
        Some(me)
    }

    /// The page made again.
    pub fn show(&mut self, ui: &mut Ui, v: &ToolbarView) {
        for id in ui.children(self.page).to_vec() {
            ui.remove(id);
        }
        self.parts.clear();
        self.list = None;
        self.imported = v.imported_icons.clone();
        let _ = self.fill(ui, v);
    }

    fn row(&self, ui: &mut Ui, gap: f32) -> Option<WidgetId> {
        ui.add_child_styled(
            self.page,
            Container::new(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(gap),
                    height: length(0.0),
                },
                ..grow_row(Some(ROW))
            },
        )
    }

    fn fill(&mut self, ui: &mut Ui, v: &ToolbarView) -> Option<()> {
        let row = self.row(ui, 4.0)?;
        let label = |text: &str| Label::new(text).with_token(t::LABEL);
        ui.add_child_styled(row, label("Toolbar"), fixed(length(64.0), auto()))?;
        let field = fixed(length(200.0), length(ROW));
        match &v.naming {
            Some(text) => {
                let f = ui.add_child_styled(row, TextField::new(text.as_str()), field)?;
                ui.with_widget::<TextField, _>(f, |_, ctx| ctx.request_focus());
                self.parts.push((f, Part::Name));
            }
            None => {
                let names: Vec<&str> = v.names.iter().map(String::as_str).collect();
                let id = ui.add_child_styled(
                    row,
                    Combo::new(&names, v.selected).with_label("Toolbar"),
                    field,
                )?;
                self.parts.push((id, Part::Picker));
            }
        }
        ui.add_child_styled(row, Container::new(), fixed(length(4.0), auto()))?;
        for (text, w, part, live) in [
            ("New", 70.0, Part::New, true),
            ("Rename", 80.0, Part::Rename, true),
            ("Delete", 80.0, Part::Delete, v.delete_live),
        ] {
            let mut b = Button::new(text).compact();
            if !live {
                b = b.disabled();
            }
            let id = ui.add_child_styled(row, b, fixed(length(w), length(ROW)))?;
            self.parts.push((id, part));
        }

        let state = if v.shown {
            CheckState::On
        } else {
            CheckState::Off
        };
        let id = ui.add_child(self.page, Checkbox::new("Show toolbar", state))?;
        self.parts.push((id, Part::Shown));

        let row = self.row(ui, 8.0)?;
        ui.add_child_styled(row, label("Buttons"), fixed(length(60.0), auto()))?;
        let modes: Vec<&str> = MODES.iter().map(|(n, _)| *n).collect();
        let id = ui.add_child_styled(
            row,
            Combo::new(&modes, v.mode).with_label("Buttons"),
            fixed(length(160.0), length(ROW)),
        )?;
        self.parts.push((id, Part::Mode));
        ui.add_child_styled(row, Container::new(), fixed(length(8.0), auto()))?;
        ui.add_child_styled(row, label("Height"), fixed(length(50.0), auto()))?;
        let (lo, hi) = HEIGHT_RANGE;
        let height = NumberEntry::new(f64::from(v.height), f64::from(lo), f64::from(hi))
            .with_key_step(1.0)
            .with_drag_step(1.0)
            .with_format(|h| format!("{}", h.round() as i64))
            .with_label("Height");
        let id = ui.add_child_styled(row, height, fixed(length(64.0), length(ROW)))?;
        self.parts.push((id, Part::Height));

        self.list = CommandListView::build(
            ui,
            self.page,
            &v.rows,
            v.list_selected,
            OPTIONS,
            v.reset_live,
        );
        Some(())
    }

    /// Only the list again (and the icons Icon... offers as imported).
    pub fn show_list(&mut self, ui: &mut Ui, v: &ToolbarView) {
        self.imported = v.imported_icons.clone();
        if let Some(l) = self.list.as_mut() {
            l.show(ui, &v.rows, v.list_selected);
        }
    }

    /// Whether `action` is this page's: its widgets', or an open menu's choice (which arrives after
    /// the menu has left the window).
    pub fn owns(&self, action: &Action) -> bool {
        self.parts.iter().any(|(id, _)| *id == action.source)
            || self.list.as_ref().is_some_and(|l| l.owns(action))
            || (self.menu.is_some() && action.get::<MenuAction>().is_some())
    }

    pub fn on_action(&mut self, ui: &mut Ui, action: &Action) -> Option<ToolbarAction> {
        if let Some(MenuAction::Chosen(id)) = action.get::<MenuAction>()
            && let Some(menu) = self.menu.take()
        {
            return self.chosen(menu, *id);
        }
        if let Some(a) = self.list.as_ref().and_then(|l| l.on_action(action)) {
            return match a {
                CommandListAction::AddWidget(anchor) => {
                    self.open_widgets(ui, anchor);
                    None
                }
                CommandListAction::Icon(anchor) => {
                    self.open_icons(ui, anchor);
                    None
                }
                a => Some(ToolbarAction::List(a)),
            };
        }
        let part = self
            .parts
            .iter()
            .find(|(id, _)| *id == action.source)
            .map(|(_, p)| *p)?;
        match part {
            Part::Picker => match action.get::<ComboAction>()? {
                ComboAction::Selected(i) => Some(ToolbarAction::Select(*i)),
            },
            Part::Mode => match action.get::<ComboAction>()? {
                ComboAction::Selected(i) => Some(ToolbarAction::Mode(*i)),
            },
            Part::Name => match action.get::<FieldAction>()? {
                FieldAction::Committed { text, .. } => {
                    Some(ToolbarAction::Name(Some(text.clone())))
                }
                FieldAction::Cancelled => Some(ToolbarAction::Name(None)),
                FieldAction::Edited(_) | FieldAction::Navigate(_) => None,
            },
            Part::Shown => match action.get::<CheckAction>()? {
                CheckAction::Changed(s) => Some(ToolbarAction::Shown(*s == CheckState::On)),
            },
            Part::Height => match action.get::<NumberAction>()? {
                NumberAction::Committed(h) => Some(ToolbarAction::Height(h.round() as i32)),
                NumberAction::Changed(_) => None,
            },
            Part::New | Part::Rename | Part::Delete => {
                action.get::<ButtonAction>()?;
                Some(match part {
                    Part::New => ToolbarAction::New,
                    Part::Rename => ToolbarAction::StartRename,
                    _ => ToolbarAction::Delete,
                })
            }
        }
    }

    fn chosen(&self, menu: OpenMenu, id: u32) -> Option<ToolbarAction> {
        match menu {
            OpenMenu::Widgets => {
                let (w, _) = TOOLBAR_WIDGETS.get((id as usize).checked_sub(1)?)?;
                Some(ToolbarAction::Widget(w.to_string()))
            }
            OpenMenu::Icons => Some(ToolbarAction::Icon(match id {
                DEFAULT_ICON => IconChoice::Default,
                NO_ICON => IconChoice::None,
                IMPORT => IconChoice::Import,
                i if i >= IMPORTED => {
                    IconChoice::Key(self.imported.get((i - IMPORTED) as usize)?.clone())
                }
                _ => IconChoice::Key(
                    self.library
                        .get((id as usize).checked_sub(LIBRARY as usize)?)?
                        .clone(),
                ),
            })),
        }
    }

    /// Widget's menu: the live controls, by title.
    fn open_widgets(&mut self, ui: &mut Ui, anchor: WidgetId) {
        let mut menu = Menu::new();
        for (i, (_, title)) in TOOLBAR_WIDGETS.iter().enumerate() {
            menu = menu.command(MenuCommand::new(i as u32 + 1, *title));
        }
        self.popup(ui, anchor, menu, OpenMenu::Widgets);
    }

    /// Icon...'s menu: Default, None, Import..., the library and the imported icons, each beside
    /// its name.
    fn open_icons(&mut self, ui: &mut Ui, anchor: WidgetId) {
        let mut library = Menu::new();
        for (i, key) in self.library.iter().enumerate() {
            let name = key.strip_prefix("svg:").unwrap_or(key);
            let mut c = MenuCommand::new(LIBRARY + i as u32, name);
            if let Some(img) = self.icons.image(ui, key) {
                c = c.icon(img);
            }
            library = library.command(c);
        }
        let mut menu = Menu::new()
            .command(MenuCommand::new(DEFAULT_ICON, "Default"))
            .command(MenuCommand::new(NO_ICON, "None"))
            .command(MenuCommand::new(IMPORT, "Import..."))
            .separator()
            .submenu("Icon Library", library);
        if !self.imported.is_empty() {
            let mut imported = Menu::new();
            for (i, key) in self.imported.iter().enumerate() {
                let name = key.strip_prefix("ext:").unwrap_or(key);
                let mut c = MenuCommand::new(IMPORTED + i as u32, name);
                if let Some(img) = self.icons.image(ui, key) {
                    c = c.icon(img);
                }
                imported = imported.command(c);
            }
            menu = menu.submenu("Imported", imported);
        }
        self.popup(ui, anchor, menu, OpenMenu::Icons);
    }

    fn popup(&mut self, ui: &mut Ui, anchor: WidgetId, menu: Menu, which: OpenMenu) {
        let rect = ui.rect(anchor).unwrap_or_default();
        if ui
            .open_popup(anchor, MenuPopup::new(menu), rect, Placement::Below)
            .is_some()
        {
            self.menu = Some(which);
        }
    }
}

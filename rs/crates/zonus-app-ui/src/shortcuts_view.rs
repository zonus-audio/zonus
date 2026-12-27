//! Settings > Shortcuts: every command by category, the actions by context, the gesture
//! roles and the entries this version does not know, filtered as the box is typed and by context;
//! each row with its context and what it shadows or is shadowed by. Under the list, the chosen
//! row's own controls: a command's or an action's keys -- a key's menu changes or removes it, Add
//! Key... takes the next combination pressed (`key_capture`) --, a role's modifiers (Change...:
//! the ones held when a key is pressed), an unknown entry's Remove; then Import..., Export... and
//! Reset to Defaults. The toolkit's list draws text, so the keys are edited under it. It shows `shortcuts_page`'s rows and reports [`ShortcutsAction`]s.

use zonus_app_core::keys::{KeyPress, Mods};
use zonus_app_core::shortcuts_page::{Item, ShortcutRow};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, FieldAction, FieldOptions, Label,
    List, ListAction, Menu, MenuAction, MenuCommand, MenuPopup, Placement, TextField, Ui, WidgetId,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::convert::{key_text, mods_symbols};
use crate::key_capture::{CaptureAction, KeyCapture};
use crate::settings_theme::tokens as t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutsAction {
    /// The search box's text.
    Query(String),
    /// Row `index` chosen (None: none).
    Select(Option<usize>),
    /// A key pressed for the chosen command, in place of `replacing` (Change) or added.
    Captured {
        key: KeyPress,
        replacing: Option<KeyPress>,
    },
    Remove(KeyPress),
    /// The context filter's choice `index`.
    Context(usize),
    /// The modifiers held when a key was pressed, for the chosen role.
    Modifiers(Mods),
    /// The chosen unknown entry forgotten.
    RemoveUnknown,
    ResetAll,
    Import,
    Export,
}

/// What the page shows: the search, the rows found, the row chosen.
pub struct ShortcutsShown<'a> {
    pub query: &'a str,
    /// The context filter's choices, and the one chosen.
    pub contexts: &'a [String],
    pub context: usize,
    pub rows: &'a [ShortcutRow],
    pub selected: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Search,
    Context,
    Key(usize),
    ChangeModifiers,
    RemoveUnknown,
    AddKey,
    ResetAll,
    Import,
    Export,
}

const ROW: f32 = 26.0;
const CHANGE: u32 = 1;
const REMOVE: u32 = 2;
pub const CAPTURE_TEXT: &str = "Press the keys now. Esc gives up.";
pub const CAPTURE_MODIFIERS_TEXT: &str = "Hold the modifiers and press any key. Esc gives up.";

/// A row as one line: a section as it is; an item indented, then its keys or modifiers, an
/// action's context in brackets, and what it shadows or is shadowed by.
fn line(r: &ShortcutRow) -> String {
    let Some(item) = &r.item else {
        return r.name.clone();
    };
    let mut s = format!("      {}", r.name);
    if let Item::Action { .. } = item {
        s += &format!("  [{}]", r.context);
    }
    let keys: Vec<String> = match r.mods {
        Some(m) => vec![mods_symbols(m)],
        None => r.keys.iter().map(key_text).collect(),
    };
    if !keys.is_empty() {
        s += &format!("    {}", keys.join(", "));
    }
    if !r.notes.is_empty() {
        let notes: Vec<String> = r
            .notes
            .iter()
            .map(|n| format!("{}: {}", key_text(&n.key), n.text))
            .collect();
        s += &format!("    \u{2014} {}", notes.join("; "));
    }
    if let Item::Gesture(_) = item {
        s += &format!("    \u{2014} {}", read_by(r));
    }
    s
}

/// The gestures that read a role, as one line.
fn read_by(r: &ShortcutRow) -> String {
    if r.scopes.is_empty() {
        "read by nothing yet".into()
    } else {
        format!("read by: {}", r.scopes.join("; "))
    }
}

pub struct ShortcutsPageView {
    page: WidgetId,
    /// What holds the search field, which is made anew once it has ended (a click away ends it,
    /// and an ended field takes no more input).
    search_holder: Option<WidgetId>,
    parts: Vec<(WidgetId, Part)>,
    holder: Option<WidgetId>,
    list: Option<WidgetId>,
    detail: Option<WidgetId>,
    /// The chosen command's keys, by chip.
    keys: Vec<KeyPress>,
    /// A key's menu: the key.
    menu: Option<KeyPress>,
    /// The capture open: its popup and the key it replaces (a key capture), or a role's.
    capture: Option<(WidgetId, Option<KeyPress>)>,
}

impl ShortcutsPageView {
    pub fn build(ui: &mut Ui, page: WidgetId, v: &ShortcutsShown) -> Option<Self> {
        ui.set_style(
            page,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(8.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(8.0),
                },
                ..Style::DEFAULT
            },
        );
        let mut me = Self {
            page,
            search_holder: None,
            parts: Vec::new(),
            holder: None,
            list: None,
            detail: None,
            keys: Vec::new(),
            menu: None,
            capture: None,
        };
        me.fill(ui, v);
        Some(me)
    }

    fn row(ui: &mut Ui, parent: WidgetId) -> Option<WidgetId> {
        ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(6.0),
                    height: length(0.0),
                },
                ..grow_row(Some(ROW))
            },
        )
    }

    fn fill(&mut self, ui: &mut Ui, v: &ShortcutsShown) -> Option<()> {
        let top = Self::row(ui, self.page)?;
        let holder = ui.add_child_styled(
            top,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_grow: 1.0,
                size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(ROW),
                },
                ..Style::DEFAULT
            },
        )?;
        self.search_holder = Some(holder);
        self.fresh_search(ui, v.query, false);
        let contexts: Vec<&str> = v.contexts.iter().map(String::as_str).collect();
        let context = ui.add_child_styled(
            top,
            Combo::new(&contexts, v.context).with_label("Context"),
            fixed(length(170.0), length(ROW)),
        )?;
        self.parts.push((context, Part::Context));
        self.holder = ui.add_child_styled(
            self.page,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..grow()
            },
        );
        self.show_list(ui, v);
        self.detail = Self::row(ui, self.page);
        self.show_detail(ui, v);
        let bar = Self::row(ui, self.page)?;
        for (text, w, part) in [
            ("Import...", 80.0, Part::Import),
            ("Export...", 80.0, Part::Export),
        ] {
            let id = ui.add_child_styled(
                bar,
                Button::new(text).compact(),
                fixed(length(w), length(24.0)),
            )?;
            self.parts.push((id, part));
        }
        ui.add_child_styled(bar, Container::new(), grow())?;
        let id = ui.add_child_styled(
            bar,
            Button::new("Reset to Defaults").compact(),
            fixed(length(130.0), length(24.0)),
        )?;
        self.parts.push((id, Part::ResetAll));
        Some(())
    }

    /// The search field made anew holding `text`, focused when `focus` (one that ended takes no
    /// more input).
    fn fresh_search(&mut self, ui: &mut Ui, text: &str, focus: bool) {
        let Some(holder) = self.search_holder else {
            return;
        };
        for id in ui.children(holder).to_vec() {
            self.parts.retain(|(w, _)| *w != id);
            ui.remove(id);
        }
        let options = FieldOptions {
            caption: Some("Filter".into()),
            ..FieldOptions::default()
        };
        if let Some(f) =
            ui.add_child_styled(holder, TextField::new(text).with_options(options), grow())
        {
            self.parts.push((f, Part::Search));
            if focus {
                ui.with_widget::<TextField, _>(f, |_, ctx| ctx.request_focus());
            }
        }
    }

    /// The rows given to the list in place, the chosen one in view.
    pub fn show_list(&mut self, ui: &mut Ui, v: &ShortcutsShown) {
        let lines: Vec<String> = v.rows.iter().map(line).collect();
        let count = lines.len();
        let label = move |i: usize| lines.get(i).cloned().unwrap_or_default();
        let chosen: Vec<usize> = v.selected.into_iter().collect();
        match (self.list, self.holder) {
            (Some(l), _) => {
                ui.with_widget::<List, _>(l, |list, ctx| {
                    list.set_labels(ctx, count, label);
                    list.set_selected(ctx, &chosen);
                });
            }
            (None, Some(h)) => {
                self.list = ui.add_child_styled(h, List::new(count, label), grow());
                if let Some(l) = self.list {
                    ui.with_widget::<List, _>(l, |list, ctx| list.set_selected(ctx, &chosen));
                }
            }
            (None, None) => {}
        }
    }

    /// The chosen command's keys under the list, made again.
    pub fn show_detail(&mut self, ui: &mut Ui, v: &ShortcutsShown) {
        let Some(row) = self.detail else {
            return;
        };
        for id in ui.children(row).to_vec() {
            self.parts.retain(|(w, _)| *w != id);
            ui.remove(id);
        }
        self.keys.clear();
        let chosen = v.selected.and_then(|i| v.rows.get(i));
        let Some((r, item)) = chosen.and_then(|r| r.item.as_ref().map(|i| (r, i))) else {
            ui.add_child(
                row,
                Label::new("Choose a row to see and change its keys.").with_token(t::HINT),
            );
            return;
        };
        match item {
            Item::Gesture(_) => {
                let text = format!("{}:  {}", r.name, mods_symbols(r.mods.unwrap_or_default()));
                ui.add_child(row, Label::new(text).with_token(t::LABEL));
                if let Some(id) = ui.add_child_styled(
                    row,
                    Button::new("Change...").compact(),
                    fixed(length(90.0), length(24.0)),
                ) {
                    self.parts.push((id, Part::ChangeModifiers));
                }
                ui.add_child(row, Label::new(read_by(r)).with_token(t::HINT));
                return;
            }
            Item::Unknown(_) => {
                ui.add_child(
                    row,
                    Label::new("Unknown in this version: kept as it is.").with_token(t::LABEL),
                );
                if let Some(id) = ui.add_child_styled(
                    row,
                    Button::new("Remove").compact(),
                    fixed(length(80.0), length(24.0)),
                ) {
                    self.parts.push((id, Part::RemoveUnknown));
                }
                return;
            }
            Item::Command(_) | Item::Action { .. } => {}
        }
        ui.add_child(row, Label::new(format!("{}:", r.name)).with_token(t::LABEL));
        for (i, k) in r.keys.iter().enumerate() {
            let chip = Button::new(key_text(k))
                .compact()
                .with_tooltip("Change or remove this key");
            if let Some(id) = ui.add_child_styled(row, chip, fixed(auto(), length(24.0))) {
                self.parts.push((id, Part::Key(i)));
            }
        }
        self.keys = r.keys.clone();
        if let Some(id) = ui.add_child_styled(
            row,
            Button::new("Add Key...").compact(),
            fixed(length(90.0), length(24.0)),
        ) {
            self.parts.push((id, Part::AddKey));
        }
    }

    /// Whether `action` is this page's: its widgets', a key's menu or the capture.
    pub fn owns(&self, action: &Action) -> bool {
        self.parts.iter().any(|(id, _)| *id == action.source)
            || self.list == Some(action.source)
            || (self.menu.is_some() && action.get::<MenuAction>().is_some())
            || (self.capture.is_some() && action.get::<CaptureAction>().is_some())
    }

    pub fn on_action(&mut self, ui: &mut Ui, action: &Action) -> Option<ShortcutsAction> {
        if let Some(c) = action.get::<CaptureAction>()
            && let Some((popup, replacing)) = self.capture.take()
        {
            ui.close_popup(popup);
            return match c {
                CaptureAction::Pressed(key) => Some(ShortcutsAction::Captured {
                    key: *key,
                    replacing,
                }),
                CaptureAction::Modifiers(m) => Some(ShortcutsAction::Modifiers(*m)),
                CaptureAction::Cancelled => None,
            };
        }
        if let Some(MenuAction::Chosen(id)) = action.get::<MenuAction>()
            && let Some(key) = self.menu.take()
        {
            return match *id {
                REMOVE => Some(ShortcutsAction::Remove(key)),
                CHANGE => {
                    self.open_capture(ui, action.source, Some(key));
                    None
                }
                _ => None,
            };
        }
        if self.list == Some(action.source) {
            return match action.get::<ListAction>()? {
                ListAction::Selected(rows) => Some(ShortcutsAction::Select(rows.first().copied())),
                ListAction::Activated(r) => Some(ShortcutsAction::Select(Some(*r))),
            };
        }
        let part = self
            .parts
            .iter()
            .find(|(id, _)| *id == action.source)
            .map(|(_, p)| *p)?;
        match part {
            Part::Search => match action.get::<FieldAction>()? {
                FieldAction::Edited(text) => Some(ShortcutsAction::Query(text.clone())),
                // Ended: a field that takes the next click and typing again.
                FieldAction::Committed { text, .. } => {
                    let text = text.clone();
                    self.fresh_search(ui, &text, false);
                    Some(ShortcutsAction::Query(text))
                }
                FieldAction::Cancelled => {
                    self.fresh_search(ui, "", true);
                    Some(ShortcutsAction::Query(String::new()))
                }
                FieldAction::Navigate(_) => None,
            },
            Part::Context => match action.get::<ComboAction>()? {
                ComboAction::Selected(i) => Some(ShortcutsAction::Context(*i)),
            },
            _ if action.get::<ButtonAction>().is_none() => None,
            Part::Key(i) => {
                let key = *self.keys.get(i)?;
                let menu = Menu::new()
                    .command(MenuCommand::new(CHANGE, "Change this key..."))
                    .command(MenuCommand::new(REMOVE, "Remove this key"));
                let rect = ui.rect(action.source).unwrap_or_default();
                if ui
                    .open_popup(action.source, MenuPopup::new(menu), rect, Placement::Below)
                    .is_some()
                {
                    self.menu = Some(key);
                }
                None
            }
            Part::AddKey => {
                self.open_capture(ui, action.source, None);
                None
            }
            Part::ChangeModifiers => {
                self.open_capture_with(ui, action.source, None, true);
                None
            }
            Part::RemoveUnknown => Some(ShortcutsAction::RemoveUnknown),
            Part::ResetAll => Some(ShortcutsAction::ResetAll),
            Part::Import => Some(ShortcutsAction::Import),
            Part::Export => Some(ShortcutsAction::Export),
        }
    }

    /// The capture under `anchor`, focused: the next combination pressed replaces `replacing` or
    /// is added.
    fn open_capture(&mut self, ui: &mut Ui, anchor: WidgetId, replacing: Option<KeyPress>) {
        self.open_capture_with(ui, anchor, replacing, false);
    }

    /// The capture: of a key, or (`modifiers`) of the modifiers held when a key is pressed.
    fn open_capture_with(
        &mut self,
        ui: &mut Ui,
        anchor: WidgetId,
        replacing: Option<KeyPress>,
        modifiers: bool,
    ) {
        let rect = ui.rect(anchor).unwrap_or_default();
        let (capture, text) = if modifiers {
            (KeyCapture::modifiers(), CAPTURE_MODIFIERS_TEXT)
        } else {
            (KeyCapture::default(), CAPTURE_TEXT)
        };
        let Some(popup) = ui.open_popup(anchor, capture, rect, Placement::Below) else {
            return;
        };
        ui.set_style(
            popup,
            Style {
                display: Display::Flex,
                ..Style::DEFAULT
            },
        );
        let ground = Style {
            display: Display::Flex,
            padding: zonus_ui::taffy::Rect::length(12.0),
            ..Style::DEFAULT
        };
        if let Some(g) = ui.add_child_styled(popup, Container::with_background(t::GROUND), ground) {
            ui.add_child(g, Label::new(text).with_token(t::LABEL));
        }
        ui.with_widget::<KeyCapture, _>(popup, |_, ctx| ctx.request_focus());
        self.capture = Some((popup, replacing));
    }
}

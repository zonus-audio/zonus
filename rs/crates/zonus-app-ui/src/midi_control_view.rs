//! Settings > MIDI Control (the C++ `ControlSurfacePanel`): which configuration is live (its menu:
//! new, duplicate, rename, delete, the device fold, export, import; a name typed over the picker)
//! and which controller it is for; the monitor's line with Learn, Add and Remove, the strips and
//! the bank; the mappings; and the selected one's editor. The toolkit's combo has no disabled
//! state, so a control that means nothing for the target is left out rather than greyed (C++: "a
//! control that does nothing is worse than one that is not there"). It shows
//! `midi_control_page`'s view and reports [`MidiControlAction`]s.

use zonus_app_core::midi_control_page::{
    BUTTON_MODES, MappingEdit, MappingEditor, MappingRow, TAKEOVERS, TARGETS, VALUE_MODES,
    is_send_cc,
};
use zonus_app_core::midi_lane::controller_name;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, FieldAction, Label, List,
    ListAction, Menu, MenuAction, MenuCommand, MenuPopup, NumberAction, NumberEntry, Placement,
    TextField, Ui, WidgetId,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::settings_theme::tokens as t;

/// The configuration menu's items.
pub mod config_menu {
    pub const NEW: u32 = 1;
    pub const DUPLICATE: u32 = 2;
    pub const RENAME: u32 = 3;
    pub const DELETE: u32 = 4;
    pub const FOLD: u32 = 5;
    pub const EXPORT: u32 = 6;
    pub const IMPORT: u32 = 7;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MidiControlAction {
    /// Configuration `index` made live.
    Config(usize),
    /// An item of the configuration menu (`config_menu`).
    ConfigMenu(u32),
    /// The name typed over the picker; None: Escape.
    Name(Option<String>),
    /// The configuration's device: 0 any, 1.. the options.
    Device(usize),
    Learn,
    Add,
    Remove,
    Strips(i32),
    /// Row `index` chosen.
    Row(Option<usize>),
    Edit(MappingEdit),
    /// The command target's picker, under this button.
    PickCommand(WidgetId),
}

/// What the page shows.
pub struct MidiControlShown<'a> {
    pub configs: &'a [String],
    pub active: usize,
    /// The name field's text while one is typed over the picker.
    pub naming: Option<&'a str>,
    pub can_delete: bool,
    pub active_name: &'a str,
    pub has_overrides: bool,
    /// The fold item's text: "Bind every mapping to ..." or "Clear the device on every mapping".
    pub fold_text: &'a str,
    pub devices: &'a [String],
    pub device: usize,
    pub monitor: &'a str,
    pub learning: bool,
    pub strips: i32,
    pub bank: &'a str,
    pub rows: &'a [MappingRow],
    pub selected: Option<usize>,
    /// The mapping devices' items ("(configuration)" first).
    pub from_items: &'a [String],
    pub editor: Option<&'a MappingEditor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Config,
    Name,
    ConfigMenu,
    Device,
    Learn,
    Add,
    Remove,
    Strips,
    From,
    Target,
    Detail,
    Strip,
    Value,
    ButtonMode,
    Takeover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenMenu {
    Config,
    SendCc,
}

const ROW: f32 = 26.0;

pub struct MidiControlPageView {
    page: WidgetId,
    parts: Vec<(WidgetId, Part)>,
    list: Option<WidgetId>,
    monitor: Option<WidgetId>,
    menu: Option<OpenMenu>,
    /// What the configuration menu says, kept from the last `show`.
    menu_state: (bool, bool, String, String),
    /// Whether the selected target is Send MIDI CC (its detail opens the CC menu).
    send_cc: bool,
}

/// A row as one line: where, from which device, what.
fn line(r: &MappingRow) -> String {
    let device = if r.own_device {
        format!("{} (own)", r.device)
    } else {
        r.device.clone()
    };
    format!("{}      {}      {}", r.address, device, r.target)
}

impl MidiControlPageView {
    pub fn build(ui: &mut Ui, page: WidgetId, v: &MidiControlShown) -> Option<Self> {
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
            monitor: None,
            menu: None,
            menu_state: (false, false, String::new(), String::new()),
            send_cc: false,
        };
        me.show(ui, v);
        Some(me)
    }

    /// The page made again.
    pub fn show(&mut self, ui: &mut Ui, v: &MidiControlShown) {
        for id in ui.children(self.page).to_vec() {
            ui.remove(id);
        }
        self.parts.clear();
        self.list = None;
        self.monitor = None;
        self.menu_state = (
            v.can_delete,
            v.has_overrides,
            v.active_name.to_string(),
            v.fold_text.to_string(),
        );
        let _ = self.fill(ui, v);
    }

    fn row(&self, ui: &mut Ui) -> Option<WidgetId> {
        ui.add_child_styled(
            self.page,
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

    fn add(
        &mut self,
        ui: &mut Ui,
        row: WidgetId,
        w: impl zonus_ui::Widget,
        width: f32,
        part: Part,
    ) -> Option<WidgetId> {
        let id = ui.add_child_styled(row, w, fixed(length(width), length(ROW)))?;
        self.parts.push((id, part));
        Some(id)
    }

    fn label(ui: &mut Ui, row: WidgetId, text: &str, width: f32) -> Option<WidgetId> {
        ui.add_child_styled(
            row,
            Label::new(text).with_token(t::LABEL),
            fixed(length(width), auto()),
        )
    }

    fn fill(&mut self, ui: &mut Ui, v: &MidiControlShown) -> Option<()> {
        let row = self.row(ui)?;
        Self::label(ui, row, "Configuration", 92.0)?;
        match v.naming {
            Some(text) => {
                let f = self.add(ui, row, TextField::new(text), 200.0, Part::Name)?;
                ui.with_widget::<TextField, _>(f, |_, ctx| ctx.request_focus());
            }
            None => {
                let names: Vec<&str> = v.configs.iter().map(String::as_str).collect();
                let combo = Combo::new(&names, v.active).with_label("Configuration");
                self.add(ui, row, combo, 200.0, Part::Config)?;
            }
        }
        let more = Button::new("...")
            .compact()
            .with_tooltip("New, duplicate, rename, delete, export, import");
        self.add(ui, row, more, 32.0, Part::ConfigMenu)?;
        ui.add_child_styled(row, Container::new(), fixed(length(10.0), auto()))?;
        Self::label(ui, row, "Device", 48.0)?;
        let devices: Vec<&str> = v.devices.iter().map(String::as_str).collect();
        let device = Combo::new(&devices, v.device).with_label("Device");
        let id = ui.add_child_styled(row, device, grow())?;
        self.parts.push((id, Part::Device));

        let row = self.row(ui)?;
        self.monitor = ui.add_child_styled(row, Label::new(v.monitor).with_token(t::NAME), grow());
        let learn = Button::new(if v.learning {
            "Listening\u{2026}"
        } else {
            "Learn"
        })
        .compact()
        .with_tooltip("Listen for the next control moved, and bind it to the selected row.");
        self.add(ui, row, learn, 84.0, Part::Learn)?;
        self.add(ui, row, Button::new("Add").compact(), 52.0, Part::Add)?;
        let mut remove = Button::new("Remove").compact();
        if v.selected.is_none() {
            remove = remove.disabled();
        }
        self.add(ui, row, remove, 70.0, Part::Remove)?;

        let row = self.row(ui)?;
        Self::label(ui, row, "Strips", 44.0)?;
        let strips = NumberEntry::new(f64::from(v.strips), 1.0, 32.0)
            .with_key_step(1.0)
            .with_drag_step(1.0)
            .with_format(|s| format!("{}", s.round() as i64))
            .with_label("Strips");
        self.add(ui, row, strips, 56.0, Part::Strips)?;
        ui.add_child(row, Label::new(v.bank).with_token(t::HINT))?;

        let holder = ui.add_child_styled(
            self.page,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                min_size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(120.0),
                },
                ..grow()
            },
        )?;
        let lines: Vec<String> = v.rows.iter().map(line).collect();
        let count = lines.len();
        self.list = ui.add_child_styled(
            holder,
            List::new(count, move |i| lines.get(i).cloned().unwrap_or_default()),
            grow(),
        );
        if let Some(l) = self.list {
            let chosen: Vec<usize> = v.selected.into_iter().collect();
            ui.with_widget::<List, _>(l, |list, ctx| list.set_selected(ctx, &chosen));
        }
        self.fill_editor(ui, v)
    }

    fn fill_editor(&mut self, ui: &mut Ui, v: &MidiControlShown) -> Option<()> {
        let Some(e) = v.editor else {
            ui.add_child(
                self.page,
                Label::new("Add a mapping, or choose one to change what it does.")
                    .with_token(t::HINT),
            )?;
            return Some(());
        };
        let row = self.row(ui)?;
        Self::label(ui, row, "From", 40.0)?;
        let from: Vec<&str> = v.from_items.iter().map(String::as_str).collect();
        self.add(
            ui,
            row,
            Combo::new(&from, e.from).with_label("From"),
            190.0,
            Part::From,
        )?;
        Self::label(ui, row, "Target", 46.0)?;
        let targets: Vec<&str> = TARGETS.iter().map(|(_, n)| *n).collect();
        self.add(
            ui,
            row,
            Combo::new(&targets, e.target).with_label("Target"),
            150.0,
            Part::Target,
        )?;
        if e.detail_live {
            let id = ui.add_child_styled(row, Button::new(e.detail.as_str()).compact(), grow())?;
            self.parts.push((id, Part::Detail));
        }
        self.send_cc = is_send_cc(e.target);

        let row = self.row(ui)?;
        if e.strip_live {
            Self::label(ui, row, "Strip", 40.0)?;
            let strip = NumberEntry::new(f64::from(e.strip), 1.0, 32.0)
                .with_key_step(1.0)
                .with_drag_step(1.0)
                .with_format(|s| format!("{}", s.round() as i64))
                .with_label("Strip");
            self.add(ui, row, strip, 56.0, Part::Strip)?;
        }
        if e.value_live {
            Self::label(ui, row, "Value", 40.0)?;
            let modes: Vec<&str> = VALUE_MODES.iter().map(|(_, n)| *n).collect();
            self.add(
                ui,
                row,
                Combo::new(&modes, e.value_mode).with_label("Value"),
                190.0,
                Part::Value,
            )?;
        }
        if e.button_live {
            Self::label(ui, row, "Button", 48.0)?;
            let modes: Vec<&str> = BUTTON_MODES.iter().map(|(_, n)| *n).collect();
            let combo = Combo::new(&modes, e.button_mode).with_label("Button");
            self.add(ui, row, combo, 100.0, Part::ButtonMode)?;
        }
        if e.takeover_live {
            Self::label(ui, row, "Takeover", 62.0)?;
            let modes: Vec<&str> = TAKEOVERS.iter().map(|(_, n)| *n).collect();
            self.add(
                ui,
                row,
                Combo::new(&modes, e.takeover).with_label("Takeover"),
                100.0,
                Part::Takeover,
            )?;
        }
        Some(())
    }

    /// The monitor's line, in place.
    pub fn set_monitor(&self, ui: &mut Ui, text: &str) {
        if let Some(l) = self.monitor {
            ui.with_widget::<Label, _>(l, |l, ctx| l.set_text(ctx, text));
        }
    }

    pub fn owns(&self, action: &Action) -> bool {
        self.parts.iter().any(|(id, _)| *id == action.source)
            || self.list == Some(action.source)
            || (self.menu.is_some() && action.get::<MenuAction>().is_some())
    }

    pub fn on_action(&mut self, ui: &mut Ui, action: &Action) -> Option<MidiControlAction> {
        if let Some(MenuAction::Chosen(id)) = action.get::<MenuAction>()
            && let Some(menu) = self.menu.take()
        {
            return match menu {
                OpenMenu::Config => Some(MidiControlAction::ConfigMenu(*id)),
                OpenMenu::SendCc => {
                    Some(MidiControlAction::Edit(MappingEdit::SendCc(*id as i32 - 1)))
                }
            };
        }
        if self.list == Some(action.source) {
            return match action.get::<ListAction>()? {
                ListAction::Selected(rows) => Some(MidiControlAction::Row(rows.first().copied())),
                ListAction::Activated(r) => Some(MidiControlAction::Row(Some(*r))),
            };
        }
        let part = self
            .parts
            .iter()
            .find(|(id, _)| *id == action.source)
            .map(|(_, p)| *p)?;
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return Some(match part {
                Part::Config => MidiControlAction::Config(i),
                Part::Device => MidiControlAction::Device(i),
                Part::From => MidiControlAction::Edit(MappingEdit::From(i)),
                Part::Target => MidiControlAction::Edit(MappingEdit::Target(i)),
                Part::Value => MidiControlAction::Edit(MappingEdit::ValueMode(i)),
                Part::ButtonMode => MidiControlAction::Edit(MappingEdit::ButtonMode(i)),
                Part::Takeover => MidiControlAction::Edit(MappingEdit::Takeover(i)),
                _ => return None,
            });
        }
        if let Some(&NumberAction::Committed(n)) = action.get::<NumberAction>() {
            let n = n.round() as i32;
            return match part {
                Part::Strips => Some(MidiControlAction::Strips(n)),
                Part::Strip => Some(MidiControlAction::Edit(MappingEdit::Strip(n))),
                _ => None,
            };
        }
        if part == Part::Name {
            return match action.get::<FieldAction>()? {
                FieldAction::Committed { text, .. } => {
                    Some(MidiControlAction::Name(Some(text.clone())))
                }
                FieldAction::Cancelled => Some(MidiControlAction::Name(None)),
                FieldAction::Edited(_) | FieldAction::Navigate(_) => None,
            };
        }
        action.get::<ButtonAction>()?;
        match part {
            Part::Learn => Some(MidiControlAction::Learn),
            Part::Add => Some(MidiControlAction::Add),
            Part::Remove => Some(MidiControlAction::Remove),
            Part::ConfigMenu => {
                self.open_config_menu(ui, action.source);
                None
            }
            Part::Detail if self.send_cc => {
                self.open_send_cc_menu(ui, action.source);
                None
            }
            Part::Detail => Some(MidiControlAction::PickCommand(action.source)),
            _ => None,
        }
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

    /// The configuration's menu (no ellipses where a name is typed over the picker).
    fn open_config_menu(&mut self, ui: &mut Ui, anchor: WidgetId) {
        use config_menu::*;
        let (can_delete, has_overrides, name, fold) = self.menu_state.clone();
        let menu = Menu::new()
            .command(MenuCommand::new(NEW, "New Configuration"))
            .command(MenuCommand::new(DUPLICATE, format!("Duplicate \"{name}\"")))
            .command(MenuCommand::new(RENAME, "Rename"))
            .command(MenuCommand::new(DELETE, format!("Delete \"{name}\"")).enabled(can_delete))
            .separator()
            .command(MenuCommand::new(FOLD, fold).enabled(has_overrides))
            .separator()
            .command(MenuCommand::new(EXPORT, format!("Export \"{name}\"...")))
            .command(MenuCommand::new(IMPORT, "Import..."));
        self.popup(ui, anchor, menu, OpenMenu::Config);
    }

    /// Every controller, in sixteens, named as the MIDI editor names them.
    fn open_send_cc_menu(&mut self, ui: &mut Ui, anchor: WidgetId) {
        let mut menu = Menu::new();
        for base in (0..128).step_by(16) {
            let mut group = Menu::new();
            for cc in base..base + 16 {
                group = group.command(MenuCommand::new(cc as u32 + 1, controller_name(cc)));
            }
            menu = menu.submenu(format!("CC {base}\u{2013}{}", base + 15), group);
        }
        self.popup(ui, anchor, menu, OpenMenu::SendCc);
    }
}

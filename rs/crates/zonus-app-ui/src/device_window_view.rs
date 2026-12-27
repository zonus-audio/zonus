//! A device's editor window (C++ `DeviceWindow` with its `DeviceEditor`): the header -- the preset
//! button and its menu (`HostPresetBar`), the sidechain button and its menu -- above the place the
//! device's own editor goes, a native view the toolkit only marks (`NativeHost`). The window's pin
//! is its floating dock header's. The menus' rows and labels are `zonus-app-core`'s
//! (`device_header`, `sidechain_picks`); this draws them and reports the choices.

use zonus_app_core::menu_rows::MenuRow;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, Container, EventCtx, FieldAction, Label, LayoutCtx, NativeHost, Rect, Size,
    TextField, Ui, Widget, WidgetCtx, WidgetId,
};

use crate::arrangement::grow;
use crate::fx_theme::tokens as t;
use crate::menu_button::{MenuButton, MenuButtonAction};

/// What the person did in a device window's header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceAction {
    /// A preset menu item (`device_header::preset_pick`).
    Preset(u32),
    /// A sidechain menu item (`sidechain_picks::perform`).
    Sidechain(u32),
    /// A user preset's name, typed after Save current settings.
    SavePreset(String),
    /// Browse: every preset of this device in the Browser's Presets tab.
    Browse,
}

/// What the header shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceHeaderScene {
    /// None: no preset row (a hosted plug-in shows its own).
    pub preset_label: Option<String>,
    pub preset_menu: Vec<MenuRow>,
    /// None: the device takes no sidechain feed.
    pub sidechain_label: Option<String>,
    /// An input listens to nothing routed in: the button in the warning colour.
    pub sidechain_warning: bool,
    pub sidechain_menu: Vec<MenuRow>,
    /// Said where the editor goes when there is none to show (a stand-in, no view).
    pub note: Option<String>,
}

/// One of the header's menus asked to open: `DevicePanel::follow` opens it with the scene's rows
/// (a menu button's menu is the app's to give, `MenuButton::open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenMenu {
    Preset,
    Sidechain,
}

const H: f32 = 22.0;
const GAP: f32 = 6.0;
const FIELD_W: f32 = 160.0;

/// The header row: its menu buttons (and the name field), placed side by side.
struct HeaderBar {
    scene: DeviceHeaderScene,
    preset: Option<WidgetId>,
    browse: Option<WidgetId>,
    sidechain: Option<WidgetId>,
    field: Option<WidgetId>,
}

impl HeaderBar {
    fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: DeviceHeaderScene) {
        if scene == self.scene {
            return;
        }
        self.scene = scene;
        ctx.request_layout();
    }

    /// The name of a new user preset, typed where the preset button is.
    fn open_field(&mut self, ctx: &mut WidgetCtx) {
        if self.field.is_some() {
            return;
        }
        let id = ctx.add_child(TextField::new(""));
        ctx.focus_widget(id);
        self.field = Some(id);
        ctx.request_layout();
    }

    fn close_field(&mut self, ctx: &mut WidgetCtx) {
        if let Some(id) = self.field.take() {
            ctx.remove_child(id);
            ctx.request_layout();
        }
    }
}

impl Widget for HeaderBar {
    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        if let Some(a) = action.get::<MenuButtonAction>() {
            let which = if Some(action.source) == self.preset {
                OpenMenu::Preset
            } else if Some(action.source) == self.sidechain {
                OpenMenu::Sidechain
            } else {
                return false;
            };
            match (a, which) {
                (MenuButtonAction::Open, w) => ctx.submit(w),
                (MenuButtonAction::Chosen(id), OpenMenu::Preset) => {
                    ctx.submit(DeviceAction::Preset(*id))
                }
                (MenuButtonAction::Chosen(id), OpenMenu::Sidechain) => {
                    ctx.submit(DeviceAction::Sidechain(*id))
                }
            }
            return true;
        }
        if Some(action.source) == self.browse && action.get::<zonus_ui::ButtonAction>().is_some() {
            ctx.submit(DeviceAction::Browse);
            return true;
        }
        if Some(action.source) == self.field {
            match action.get::<FieldAction>() {
                Some(FieldAction::Committed { text, .. }) => {
                    let name = text.clone();
                    self.close_field(ctx);
                    ctx.submit(DeviceAction::SavePreset(name));
                }
                Some(FieldAction::Cancelled) => self.close_field(ctx),
                _ => {}
            }
            return true;
        }
        false
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        let mut x = 0.0;
        let avail = zonus_ui::taffy::Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::Definite(H),
        };
        let shown = [
            (
                self.field.or(self.preset),
                self.scene.preset_label.is_some(),
            ),
            // Browse beside the presets, where there are presets to browse.
            (self.browse, self.scene.preset_label.is_some()),
            (self.sidechain, self.scene.sidechain_label.is_some()),
        ];
        // A button with nothing to show, and the preset button while its name is being typed,
        // take no room.
        let hidden = [
            (
                self.preset,
                self.field.is_some() || self.scene.preset_label.is_none(),
            ),
            (self.browse, self.scene.preset_label.is_none()),
            (self.sidechain, self.scene.sidechain_label.is_none()),
        ];
        // Hidden, not only given no room: placed at nothing, a button still painted its label over
        // the others (a plug-in with no presets and no sidechain).
        for (id, hide) in hidden {
            if let Some(id) = id {
                ctx.hide_child(id, hide);
                if hide {
                    ctx.place_child(id, Rect::default());
                }
            }
        }
        for (id, on) in shown {
            let (Some(id), true) = (id, on) else { continue };
            let w = if Some(id) == self.field {
                FIELD_W
            } else {
                ctx.measure_child(id, avail).w.min(size.w - x)
            };
            let r = Rect::new(x, ((size.h - H) / 2.0).max(0.0), w.max(0.0), H);
            ctx.place_child(id, r);
            x += w + GAP;
        }
    }
}

/// A device window's widgets.
pub struct DevicePanel {
    header: WidgetId,
    preset: WidgetId,
    sidechain: WidgetId,
    host: WidgetId,
    /// In the host's place for a plug-in the app draws itself (JSFX `@gfx`).
    software: WidgetId,
    /// In the host's place for a plug-in with no editor: its parameters as rows.
    generic: WidgetId,
    note: WidgetId,
}

impl DevicePanel {
    /// The panel inside `parent`, which becomes a column: the header, then the editor's place.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(4.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(4.0),
                },
                ..Style::DEFAULT
            },
        );
        let bar = HeaderBar {
            scene: DeviceHeaderScene::default(),
            preset: None,
            browse: None,
            sidechain: None,
            field: None,
        };
        let row = Style {
            size: zonus_ui::taffy::Size {
                width: percent(1.0),
                height: length(H + 4.0),
            },
            flex_shrink: 0.0,
            ..Style::DEFAULT
        };
        let header = ui.add_child_styled(parent, bar, row)?;
        let preset = MenuButton::add(ui, header, "- Presets -", Style::DEFAULT)?;
        let browse = ui.add_child(header, Button::new("Browse").compact())?;
        let sidechain = MenuButton::add(ui, header, "Sidechain", Style::DEFAULT)?;
        ui.with_widget::<HeaderBar, _>(header, |b, _| {
            b.preset = Some(preset);
            b.sidechain = Some(sidechain);
            b.browse = Some(browse);
        });
        // Shown only while it says something: an empty line was a band of nothing under the
        // header (C++ showed `tooSmallLabel` only when needed).
        let note = ui.add_child_styled(
            parent,
            Label::new("").with_token(t::SMALL),
            Style {
                display: Display::None,
                ..Style::DEFAULT
            },
        )?;
        let place = ui.add_child_styled(parent, Container::new(), grow())?;
        let whole = Style {
            size: zonus_ui::taffy::Size {
                width: percent(1.0),
                height: percent(1.0),
            },
            ..Style::DEFAULT
        };
        let host = ui.add_child_styled(place, NativeHost::new(), whole.clone())?;
        let software = ui.add_child_styled(
            place,
            crate::software_view::SoftwareViewWidget::default(),
            Style {
                display: Display::None,
                ..whole.clone()
            },
        )?;
        let generic = ui.add_child_styled(
            place,
            Container::new(),
            Style {
                display: Display::None,
                ..whole
            },
        )?;
        Some(Self {
            header,
            preset,
            sidechain,
            host,
            software,
            generic,
            note,
        })
    }

    /// The place drawn by the app (a plug-in's software view) rather than holding a native one.
    pub fn use_software_view(&self, ui: &mut Ui, on: bool) {
        crate::presets_tab_view::set_hidden(ui, self.host, on);
        crate::presets_tab_view::set_hidden(ui, self.software, !on);
    }

    /// The place shows a plug-in's parameters (`GenericParamsView` in `generic()`) rather than
    /// holding a native editor.
    pub fn use_generic_params(&self, ui: &mut Ui, on: bool) {
        crate::presets_tab_view::set_hidden(ui, self.host, on);
        crate::presets_tab_view::set_hidden(ui, self.generic, !on);
    }

    /// Where the parameter rows go.
    pub fn generic(&self) -> WidgetId {
        self.generic
    }

    /// The software view's widget (`SoftwareViewWidget`).
    pub fn software(&self) -> WidgetId {
        self.software
    }

    /// Where the device's own editor goes.
    pub fn host(&self) -> WidgetId {
        self.host
    }

    /// The header's widget (the menus and the name field are its children).
    pub fn header(&self) -> WidgetId {
        self.header
    }

    pub fn show(&self, ui: &mut Ui, scene: &DeviceHeaderScene) {
        let note = scene.note.clone().unwrap_or_default();
        for (id, label) in [
            (self.preset, &scene.preset_label),
            (self.sidechain, &scene.sidechain_label),
        ] {
            if let (Some(l), Some(button)) = (label.clone(), MenuButton::button(ui, id)) {
                ui.with_widget::<Button, _>(button, |b, ctx| b.set_label(ctx, l));
            }
        }
        crate::presets_tab_view::set_hidden(ui, self.note, note.is_empty());
        ui.with_widget::<Label, _>(self.note, |l, ctx| l.set_text(ctx, note));
        if let Some(button) = MenuButton::button(ui, self.sidechain) {
            let face = scene.sidechain_warning.then(|| t::WARNING.to_string());
            ui.with_widget::<Button, _>(button, |b, ctx| b.set_face_token(ctx, face));
        }
        let scene = scene.clone();
        ui.with_widget::<HeaderBar, _>(self.header, |b, ctx| b.set_scene(ctx, scene));
    }

    /// Opens the field a new user preset's name is typed into.
    pub fn open_save_field(&self, ui: &mut Ui) {
        ui.with_widget::<HeaderBar, _>(self.header, |b, ctx| b.open_field(ctx));
    }

    /// Applies what the header reports about its own buttons: a menu asked for is opened with the
    /// scene's rows, a closed one lets its button go. Whether `action` was that.
    pub fn follow(&self, ui: &mut Ui, action: &Action) -> bool {
        if MenuButton::follow(ui, action) {
            return true;
        }
        if action.source != self.header {
            return false;
        }
        let Some(&which) = action.get::<OpenMenu>() else {
            return false;
        };
        let button = match which {
            OpenMenu::Preset => self.preset,
            OpenMenu::Sidechain => self.sidechain,
        };
        let rows = ui
            .with_widget::<HeaderBar, _>(self.header, |b, _| match which {
                OpenMenu::Preset => b.scene.preset_menu.clone(),
                OpenMenu::Sidechain => b.scene.sidechain_menu.clone(),
            })
            .unwrap_or_default();
        MenuButton::open(ui, button, &rows);
        true
    }

    /// The header's menu button whose menu is open.
    pub fn held_button(&self, ui: &mut Ui) -> Option<WidgetId> {
        [self.preset, self.sidechain]
            .into_iter()
            .find(|b| MenuButton::is_open(ui, *b))
    }

    /// An action of this panel's, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<DeviceAction> {
        (action.source == self.header)
            .then(|| action.get::<DeviceAction>().cloned())
            .flatten()
    }
}

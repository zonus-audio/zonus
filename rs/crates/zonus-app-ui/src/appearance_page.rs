//! The Settings window's Appearance tab (the C++ `AppearanceTab`): the UI scale, then the theme
//! rows of P6 step 8: the theme worn, following the OS with the theme for each of its appearances, loading a theme
//! file and showing the themes folder, and what the theme worn got wrong when it was loaded. It
//! shows `theme_settings::ThemePage` and reports [`AppearanceAction`]s.

use zonus_app_core::general_settings::{UI_SCALE_HINT, ui_scale_labels};
use zonus_app_core::theme_settings::{ThemeAction, ThemePage};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, Label, Toggle, ToggleAction, Ui,
    WidgetId,
};

use crate::arrangement::{fixed, grow_row};
use crate::settings_theme::tokens as t;

/// What the user did on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceAction {
    Theme(ThemeAction),
    /// "Load Theme...": pick a theme file.
    LoadTheme,
    /// "Show Themes Folder".
    RevealThemes,
    /// The UI scale's preset `index`.
    UiScale(usize),
}

/// As the C++ tab lays out its rows: 16 px in from the edge, rows 26 high, a 160 px label, 8 px.
const PAD: f32 = 16.0;
const ROW: f32 = 26.0;
const LABEL: f32 = 160.0;
const GAP: f32 = 8.0;
const FIELD: f32 = 220.0;

pub struct AppearancePage {
    scale: WidgetId,
    theme: WidgetId,
    follow: WidgetId,
    dark: WidgetId,
    light: WidgetId,
    load: WidgetId,
    reveal: WidgetId,
    warnings: WidgetId,
    names: Vec<String>,
}

fn column() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        padding: zonus_ui::taffy::Rect::length(PAD),
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(GAP),
        },
        ..Style::DEFAULT
    }
}

fn row() -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(GAP),
            height: length(0.0),
        },
        ..grow_row(Some(ROW))
    }
}

/// A row: its label (empty for a row under the one before), then its controls.
fn labelled(ui: &mut Ui, parent: WidgetId, label: &str) -> Option<WidgetId> {
    let r = ui.add_child_styled(parent, Container::new(), row())?;
    ui.add_child_styled(
        r,
        Label::new(label).with_token(t::LABEL),
        fixed(length(LABEL), auto()),
    )?;
    Some(r)
}

fn names(page: &ThemePage) -> Vec<&str> {
    page.names.iter().map(String::as_str).collect()
}

impl AppearancePage {
    /// The page inside `parent`, which becomes a column, showing `page` and UI scale preset
    /// `scale`.
    pub fn build(ui: &mut Ui, parent: WidgetId, page: &ThemePage, scale: usize) -> Option<Self> {
        ui.set_style(parent, column());
        let items = names(page);
        let field = || fixed(length(FIELD), length(ROW));
        let hint = Style {
            margin: zonus_ui::taffy::Rect {
                left: length(LABEL + GAP),
                right: length(0.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..Style::DEFAULT
        };

        let r = labelled(ui, parent, "UI scale")?;
        let scales = ui_scale_labels();
        let scales: Vec<&str> = scales.iter().map(String::as_str).collect();
        let scale = ui.add_child_styled(
            r,
            Combo::new(&scales, scale).with_label("UI scale"),
            fixed(length(160.0), length(ROW)),
        )?;
        ui.add_child_styled(
            parent,
            Label::new(UI_SCALE_HINT).with_token(t::HINT),
            hint.clone(),
        )?;

        let r = labelled(ui, parent, "Theme")?;
        let theme = ui.add_child_styled(
            r,
            Combo::new(&items, page.theme).with_label("Theme"),
            field(),
        )?;
        let r = labelled(ui, parent, "")?;
        let follow = ui.add_child(
            r,
            Toggle::new("Follow the system's appearance", page.follow_system),
        )?;
        let r = labelled(ui, parent, "When the system is dark")?;
        let dark = ui.add_child_styled(
            r,
            Combo::new(&items, page.dark).with_label("Theme when the system is dark"),
            field(),
        )?;
        let r = labelled(ui, parent, "When the system is light")?;
        let light = ui.add_child_styled(
            r,
            Combo::new(&items, page.light).with_label("Theme when the system is light"),
            field(),
        )?;
        let r = labelled(ui, parent, "")?;
        let load = ui.add_child(r, Button::new("Load Theme..."))?;
        let reveal = ui.add_child(r, Button::new("Show Themes Folder"))?;
        ui.add_child_styled(
            parent,
            Label::new(
                "A theme file is loaded into the themes folder and loads at every start. \
                 It builds on a theme it names as its base.",
            )
            .with_token(t::HINT),
            hint.clone(),
        )?;
        let warnings = ui.add_child_styled(parent, Label::new("").with_token(t::WARNING), hint)?;
        let mut me = Self {
            scale,
            theme,
            follow,
            dark,
            light,
            load,
            reveal,
            warnings,
            names: Vec::new(),
        };
        me.show(ui, page);
        Some(me)
    }

    /// The page as `page` says, the lists remade only when the themes on offer changed.
    pub fn show(&mut self, ui: &mut Ui, page: &ThemePage) {
        let items = names(page);
        let new_names = self.names != page.names;
        for (id, index) in [
            (self.theme, page.theme),
            (self.dark, page.dark),
            (self.light, page.light),
        ] {
            ui.with_widget::<Combo, _>(id, |c, ctx| {
                if new_names {
                    c.set_items(ctx, &items, index);
                } else {
                    c.set_selected(ctx, index);
                }
            });
        }
        self.names = page.names.clone();
        ui.with_widget::<Toggle, _>(self.follow, |t, ctx| t.set_on(ctx, page.follow_system));
        let text = if page.warnings.is_empty() {
            String::new()
        } else {
            let name = page.names.get(page.theme).map_or("", String::as_str);
            format!(
                "Problems in \u{201c}{name}\u{201d}:\n{}",
                page.warnings.join("\n")
            )
        };
        ui.with_widget::<Label, _>(self.warnings, |l, ctx| l.set_text(ctx, text));
    }

    /// The page's own actions, as what the user did.
    pub fn on_action(&self, action: &Action) -> Option<AppearanceAction> {
        let s = action.source;
        if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            if s == self.scale {
                return Some(AppearanceAction::UiScale(i));
            }
            let a = match s {
                s if s == self.theme => ThemeAction::Choose(i),
                s if s == self.dark => ThemeAction::DarkPick(i),
                s if s == self.light => ThemeAction::LightPick(i),
                _ => return None,
            };
            return Some(AppearanceAction::Theme(a));
        }
        if let Some(&ToggleAction::Changed(on)) = action.get::<ToggleAction>() {
            return (s == self.follow)
                .then_some(AppearanceAction::Theme(ThemeAction::FollowSystem(on)));
        }
        if action.get::<ButtonAction>().is_some() {
            return match s {
                s if s == self.load => Some(AppearanceAction::LoadTheme),
                s if s == self.reveal => Some(AppearanceAction::RevealThemes),
                _ => None,
            };
        }
        None
    }
}

//! The Settings window (the C++ `SettingsComponent`): its tabs, each a page of its own module.
//! The tabs, in C++'s order: Shortcuts, MIDI Control, Appearance (with step 8's theme rows),
//! Playback, Metronome, Editing, Toolbar, Context Menus, Menus, Macros.

use zonus_app_core::general_settings::Row;
use zonus_app_core::macros_page::MacrosView;
use zonus_app_core::metronome_page::MetronomeView;
use zonus_app_core::pattern_editor::PatternRow;
use zonus_app_core::theme_settings::ThemePage;
use zonus_app_core::toolbar_page::ToolbarView;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Tabs, Ui, WidgetId};

use crate::appearance_page::{AppearanceAction, AppearancePage};
use crate::arrangement::grow;
use crate::macros_view::{MacrosAction, MacrosPageView};
use crate::metronome_view::{MetronomeAction, MetronomePage};
use crate::midi_control_view::{MidiControlAction, MidiControlPageView, MidiControlShown};
use crate::settings_rows_view::{RowAction, SettingsRowsView};
use crate::settings_theme::page_ground;
use crate::shortcuts_view::{ShortcutsAction, ShortcutsPageView, ShortcutsShown};
use crate::surface_view::{SurfaceAction, SurfacePageView, SurfaceShown};
use crate::toolbar_settings_view::{ToolbarAction, ToolbarPageView};

/// The window's size, as C++ opens it; the tabs that do not fit wait behind the strip's "»".
pub const SIZE: (f32, f32) = (660.0, 520.0);
pub const TITLE: &str = "Settings";
/// The Toolbar tab's index.
const TOOLBAR_TAB: usize = 6;
const MACROS_TAB: usize = 9;

/// What the user did in the window.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsAction {
    Shortcuts(ShortcutsAction),
    MidiControl(MidiControlAction),
    Appearance(AppearanceAction),
    Playback(RowAction),
    Metronome(MetronomeAction),
    Editing(RowAction),
    Toolbar(ToolbarAction),
    ContextMenus(SurfaceAction),
    Menus(SurfaceAction),
    Macros(MacrosAction),
    Agent(RowAction),
}

/// What the Metronome tab shows: the page, the pattern rows, the signature "Add" adds.
pub struct MetronomeShown<'a> {
    pub view: &'a MetronomeView,
    pub patterns: &'a [PatternRow],
    pub add: (i32, i32),
}

/// What every tab shows when the window opens.
pub struct SettingsShown<'a> {
    pub shortcuts: ShortcutsShown<'a>,
    pub midi_control: MidiControlShown<'a>,
    pub theme: &'a ThemePage,
    /// The UI scale's preset.
    pub ui_scale: usize,
    pub playback: &'a [Row],
    pub editing: &'a [Row],
    pub metronome: MetronomeShown<'a>,
    pub toolbar: &'a ToolbarView,
    pub context_menus: SurfaceShown<'a>,
    pub menus: SurfaceShown<'a>,
    pub macros: (&'a MacrosView, bool),
    pub agent: &'a [Row],
}

pub struct SettingsView {
    tabs: WidgetId,
    pub shortcuts: ShortcutsPageView,
    pub midi_control: MidiControlPageView,
    pub appearance: AppearancePage,
    pub playback: SettingsRowsView,
    pub metronome: MetronomePage,
    pub editing: SettingsRowsView,
    pub toolbar: ToolbarPageView,
    pub context_menus: SurfacePageView,
    pub menus: SurfacePageView,
    pub macros: MacrosPageView,
    pub agent: SettingsRowsView,
}

impl SettingsView {
    /// The window's content in `root`, its pages as `shown` says.
    pub fn build(ui: &mut Ui, root: WidgetId, shown: SettingsShown) -> Option<Self> {
        ui.set_style(
            root,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..Style::DEFAULT
            },
        );
        let tabs = ui.add_child_styled(
            root,
            Tabs::new(
                &[
                    "Shortcuts",
                    "MIDI Control",
                    "Appearance",
                    "Playback",
                    "Metronome",
                    "Editing",
                    "Toolbar",
                    "Context Menus",
                    "Menus",
                    "Macros",
                    "AI Assistance",
                ],
                0,
            ),
            grow(),
        )?;
        let page = ui.add_child(tabs, page_ground())?;
        let shortcuts = ShortcutsPageView::build(ui, page, &shown.shortcuts)?;
        let page = ui.add_child(tabs, page_ground())?;
        let midi_control = MidiControlPageView::build(ui, page, &shown.midi_control)?;
        let page = ui.add_child(tabs, page_ground())?;
        let appearance = AppearancePage::build(ui, page, shown.theme, shown.ui_scale)?;
        let page = ui.add_child(tabs, page_ground())?;
        let playback = SettingsRowsView::build(ui, page, shown.playback)?;
        let page = ui.add_child(tabs, page_ground())?;
        let m = shown.metronome;
        let metronome = MetronomePage::build(ui, page, m.view, m.patterns, m.add)?;
        let page = ui.add_child(tabs, page_ground())?;
        let editing = SettingsRowsView::build(ui, page, shown.editing)?;
        let page = ui.add_child(tabs, page_ground())?;
        let toolbar = ToolbarPageView::build(ui, page, shown.toolbar)?;
        let page = ui.add_child(tabs, page_ground())?;
        let context_menus = SurfacePageView::build(ui, page, &shown.context_menus)?;
        let page = ui.add_child(tabs, page_ground())?;
        let menus = SurfacePageView::build(ui, page, &shown.menus)?;
        let page = ui.add_child(tabs, page_ground())?;
        let macros = MacrosPageView::build(ui, page, shown.macros.0, shown.macros.1)?;
        let page = ui.add_child(tabs, page_ground())?;
        let agent = SettingsRowsView::build(ui, page, shown.agent)?;
        Some(Self {
            tabs,
            shortcuts,
            midi_control,
            appearance,
            playback,
            metronome,
            editing,
            toolbar,
            context_menus,
            menus,
            macros,
            agent,
        })
    }

    /// The Toolbar tab brought to the front (Customize Toolbar... on a strip).
    pub fn show_toolbar_tab(&self, ui: &mut Ui) {
        ui.with_widget::<Tabs, _>(self.tabs, |t, ctx| t.set_selected(ctx, TOOLBAR_TAB));
    }

    /// Whether the Macros tab is in front.
    pub fn macros_tab_selected(&self, ui: &mut Ui) -> bool {
        ui.with_widget::<Tabs, _>(self.tabs, |t, _| t.selected() == MACROS_TAB)
            .unwrap_or(false)
    }

    /// The Macros tab brought to the front (a macro just recorded, shown to be named).
    pub fn show_macros_tab(&self, ui: &mut Ui) {
        ui.with_widget::<Tabs, _>(self.tabs, |t, ctx| t.set_selected(ctx, MACROS_TAB));
    }

    /// Whether `action` belongs to the window though it no longer comes from inside it (a menu's
    /// choice arrives after the menu closed).
    pub fn owns(&self, action: &Action) -> bool {
        self.shortcuts.owns(action)
            || self.midi_control.owns(action)
            || self.metronome.owns(action)
            || self.toolbar.owns(action)
            || self.context_menus.owns(action)
            || self.menus.owns(action)
            || self.macros.owns(action)
            || self.agent.owns(action)
    }

    pub fn on_action(&mut self, ui: &mut Ui, action: &Action) -> Option<SettingsAction> {
        if let Some(a) = self.agent.on_action(action) {
            return Some(SettingsAction::Agent(a));
        }
        if let Some(a) = self.playback.on_action(action) {
            return Some(SettingsAction::Playback(a));
        }
        if let Some(a) = self.editing.on_action(action) {
            return Some(SettingsAction::Editing(a));
        }
        if let Some(a) = self.appearance.on_action(action) {
            return Some(SettingsAction::Appearance(a));
        }
        if self.shortcuts.owns(action) {
            return self
                .shortcuts
                .on_action(ui, action)
                .map(SettingsAction::Shortcuts);
        }
        if self.midi_control.owns(action) {
            return self
                .midi_control
                .on_action(ui, action)
                .map(SettingsAction::MidiControl);
        }
        if self.toolbar.owns(action) {
            return self
                .toolbar
                .on_action(ui, action)
                .map(SettingsAction::Toolbar);
        }
        if let Some(a) = self.context_menus.on_action(action) {
            return Some(SettingsAction::ContextMenus(a));
        }
        if let Some(a) = self.menus.on_action(action) {
            return Some(SettingsAction::Menus(a));
        }
        if let Some(a) = self.macros.on_action(action) {
            return Some(SettingsAction::Macros(a));
        }
        self.metronome
            .on_action(ui, action)
            .map(SettingsAction::Metronome)
    }
}

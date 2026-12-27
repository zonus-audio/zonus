//! A window of the shell: the menu bar, the toolbar rows, the dock with the app's panels, and the
//! status bar (the main window's chrome; another window is its dock alone). The panels are
//! stand-ins until the step that ports each of them.

use zonus_app_core::commands::{CommandId, NameContext};
use zonus_app_core::dock_layout as dl;
use zonus_app_core::dock_manager::node_at;
use zonus_app_core::gestures::Held;
use zonus_app_core::keymap_defaults::role;
use zonus_app_core::shell_model::{MenuEntry, ShellModel};
use zonus_app_core::toolbar_strip_edit as strip_edit;
use zonus_ui::taffy::{self, prelude::*};
use zonus_ui::{
    Action, ButtonAction, Container, Dock, DockAction, DropPlace, Label, Menu, MenuAction, MenuBar,
    MenuBarAction, MenuCommand, PanelInfo, Ui, WidgetId, tokens,
};

use crate::arrangement::{ArrangementEvent, ArrangementPanel, TimelineStrips};
use crate::convert::{drop_zone, shortcut, ui_tree};
use crate::toolbar::{build_items, row_style};
use crate::toolbar_strip::{StripAction, ToolbarStrip};

/// The menu id of Quit: the menu bar's Quit is a placeholder (on macOS it lives in the app menu).
pub const QUIT_MENU_ID: u32 = 0xFFFF_0001;
const MENU_BAR_HEIGHT: f32 = 26.0;
const STATUS_HEIGHT: f32 = 22.0;

/// What the user asked the shell for.
#[derive(Clone, Debug, PartialEq)]
pub enum ShellEvent {
    Command(CommandId),
    Quit,
    Dock(DockAction),
    /// An item of a tab's menu chosen (`show_tab_menu`).
    TabMenu(zonus_app_core::dock_manager::TabMenuItem),
    Arrangement(ArrangementEvent),
    Mixer(crate::mixer::MixerAction),
    /// The mixer's read-out field committed or cancelled.
    MixerField(crate::name_field::NameAction),
    /// The routing matrix's.
    Matrix(crate::send_matrix_view::MatrixEvent),
    /// The piano roll's.
    PianoRoll(crate::piano_roll_view::RollAction),
    /// The Routing panel's.
    Routing(crate::routing_panel_view::RoutingAction),
    /// A text prompt (`open_prompt`) answered: which one, and what.
    Prompt(WidgetId, zonus_ui::PromptAction),
    /// The FX chain panel's.
    Fx(crate::fx_panel::FxAction),
    /// The Browser's.
    Browser(crate::browser_view::BrowserAction),
    /// The colour picker's, wherever it was opened.
    Colour(zonus_ui::ColourAction),
    /// A tempo point's editor applied.
    TempoPoint(crate::tempo_point_popup::TempoPointAction),
    /// Fill with Click's dialog confirmed.
    ClickFill(crate::fill_click_popup::ClickAction),
    /// The Tempo Map panel's.
    TempoTable(crate::tempo_table_view::TempoTableEvent),
    MidiKeyboard(crate::midi_keyboard_view::KeyboardAction),
    /// The MIDI event list's.
    EventList(crate::event_list_view::EventListEvent),
    /// File > Open Recent's.
    Recent(zonus_app_core::recent_projects::RecentChoice),
    /// File > Recover Unsaved's.
    Recovery(zonus_app_core::recovery::RecoveryChoice),
    /// View > Workspaces'.
    Workspace(zonus_app_core::workspaces::WorkspaceChoice),

    /// The waveform colours editor's (`waveform_colours_popup`), and which one.
    WaveformColours(WidgetId, crate::waveform_colours_popup::ColoursAction),
    /// A toolbar edited on its strip (lane I's `toolbar_strip_edit`).
    ToolbarEdit(zonus_app_core::toolbar_strip_edit::StripEdit),
}

fn column(grow: bool) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        flex_grow: if grow { 1.0 } else { 0.0 },
        flex_shrink: if grow { 1.0 } else { 0.0 },
        flex_basis: if grow { length(0.0) } else { auto() },
        ..Style::DEFAULT
    }
}

/// The step of P6 that ports a panel, for its stand-in.
fn coming_in(_id: &str) -> &'static str {
    "P6 step 7, the editors"
}

fn menu_of(entries: &[MenuEntry], model: &ShellModel, icons: &crate::icons::MenuIcons) -> Menu {
    let mut m = Menu::new();
    for e in entries {
        m = match e {
            MenuEntry::Command {
                id,
                label,
                keys,
                checked,
                enabled,
                decor,
            } => {
                let mut c = MenuCommand::new(id.0, label.clone()).enabled(*enabled);
                if let Some(on) = checked {
                    c = c.checked(*on);
                }
                if let Some(s) = keys.first().and_then(shortcut) {
                    c = c.shortcut(s);
                }
                // A colour shows itself; a command, the icon its toolbar button shows, as in the
                // context menus.
                c = match (decor, icons.get(id.0)) {
                    (Some(zonus_app_core::menu_rows::RowDecor::Swatch(argb)), _) => {
                        c.swatch(crate::colours::from_argb(*argb))
                    }
                    (Some(zonus_app_core::menu_rows::RowDecor::Curve { shape, rising }), _) => {
                        match icons.curve(*shape, *rising) {
                            Some(icon) => c.icon(icon),
                            None => c,
                        }
                    }
                    (None, Some(icon)) => c.icon(icon),
                    (None, None) => c,
                };
                m.command(c)
            }
            MenuEntry::Separator => m.separator(),
            MenuEntry::Submenu { title, entries } => {
                m.submenu(title.clone(), menu_of(entries, model, icons))
            }
            MenuEntry::Placeholder(key) => match key.as_str() {
                "quit" => m.command(MenuCommand::new(QUIT_MENU_ID, "Quit Zonus")),
                // Not offered until something was opened: a permanently empty submenu is noise.
                "recentProjects" if model.settings.recent_projects.is_empty() => {
                    recovery_menu(m, model)
                }
                "recentProjects" => {
                    use zonus_app_core::recent_projects::{RECENT_BASE, RECENT_CLEAR, label};
                    let mut sub = Menu::new();
                    for (i, p) in model.settings.recent_projects.iter().enumerate() {
                        sub = sub.command(MenuCommand::new(RECENT_BASE + i as u32, label(p)));
                    }
                    sub = sub
                        .separator()
                        .command(MenuCommand::new(RECENT_CLEAR, "Clear Recent Projects"));
                    recovery_menu(m.submenu("Open Recent", sub), model)
                }
                zonus_app_core::command_surfaces::PH_WORKSPACES => {
                    let rows = zonus_app_core::workspaces::rows(&model.settings);
                    m.submenu(
                        "Workspaces",
                        crate::context_menu::append_rows(Menu::new(), &rows, icons),
                    )
                }
                zonus_app_core::command_surfaces::PH_TRACK_FROM_TEMPLATE => {
                    let rows = zonus_app_core::track_template_commands::template_rows(
                        &model.template_names,
                        false,
                    );
                    crate::context_menu::append_rows(m, &rows, icons)
                }
                other => {
                    match zonus_app_core::plugin_menu::placeholder_rows(other, &model.plugin_menu) {
                        // The Plug-in menu's lists (lane G).
                        Some(rows) => crate::context_menu::append_rows(m, &rows, icons),
                        None => m.command(
                            MenuCommand::new(0xFFFD_0000, format!("[{other}]")).disabled(),
                        ),
                    }
                }
            },
        };
    }
    m
}

/// Recover Unsaved after Open Recent, while a crash left something. Not a placeholder of its own: a
/// menu bar the person has customised would never get it.
fn recovery_menu(m: Menu, model: &ShellModel) -> Menu {
    use zonus_app_core::recovery::{MAX_LISTED, RECOVER_BASE, RECOVER_DISCARD, label, now_ms};
    if model.recoverable.is_empty() {
        return m;
    }
    let now = now_ms();
    let mut sub = Menu::new();
    for (i, s) in model.recoverable.iter().take(MAX_LISTED).enumerate() {
        sub = sub.command(MenuCommand::new(RECOVER_BASE + i as u32, label(s, now)));
    }
    let sub = sub.separator().command(MenuCommand::new(
        RECOVER_DISCARD,
        "Discard All Unsaved\u{2026}",
    ));
    m.submenu("Recover Unsaved", sub)
}

pub struct ShellView {
    /// The layout window this view shows.
    pub window: String,
    pub dock: WidgetId,
    /// The main window's menu bar.
    menu_bar: Option<WidgetId>,
    icons: crate::icons::IconStore,
    /// Each command's icon, for the menus (the bar's and the context menus) beside its name.
    menu_icons: crate::icons::MenuIcons,
    /// Toolbar buttons, in the rows and in the dock's toolbar panels.
    buttons: Vec<(WidgetId, CommandId)>,
    /// The toolbar buttons drawn with the Play icon: drawn as Pause while the transport rolls.
    plays: Vec<WidgetId>,
    /// The toolbars' live controls: the label, its widget id, the text it shows.
    readouts: Vec<(WidgetId, String, String)>,
    /// The main window's arrangement panel.
    pub arrangement: Option<ArrangementPanel>,
    /// The main window's mixer.
    pub mixer: Option<crate::mixer::MixerPanel>,
    /// The main window's routing matrix.
    pub matrix: Option<crate::send_matrix_view::MatrixPanel>,
    /// The main window's piano roll.
    pub piano_roll: Option<crate::piano_roll_view::PianoRollPanel>,
    /// The main window's Routing panel.
    pub routing: Option<crate::routing_panel_view::RoutingPanelView>,
    /// The Tempo Map panel, when the layout has it.
    pub tempo_table: Option<crate::tempo_table_view::TempoTablePanel>,
    pub midi_keyboard: Option<crate::midi_keyboard_view::MidiKeyboardPanel>,
    /// The main window's MIDI event list.
    pub event_list: Option<crate::event_list_view::EventListPanel>,
    pub performance: Option<crate::performance_view::PerformancePanel>,
    /// The main window's FX chain panel.
    pub fx: Option<crate::fx_panel::FxPanel>,
    /// The main window's Browser.
    pub browser: Option<crate::browser_view::BrowserPanel>,
    /// The main window's Inspector.
    pub inspector: Option<crate::inspector_view::InspectorView>,
    status: Option<WidgetId>,
    /// The toolbars standing in the layout: their strips are columns of icons.
    standing: Vec<String>,
}

impl ShellView {
    /// A bundled icon ("svg:<name>"), registered once, for a popup the app opens.
    pub fn icon(&mut self, ui: &mut Ui, key: &str) -> Option<zonus_ui::ImageId> {
        self.icons.image(ui, key)
    }

    /// The window `window` of the layout under `root`; the main window gets the menu bar and the
    /// status bar.
    pub fn build(
        ui: &mut Ui,
        root: WidgetId,
        model: &ShellModel,
        ctx: &NameContext,
        window: &str,
    ) -> Option<Self> {
        let is_main = model
            .layout
            .windows
            .iter()
            .any(|w| w.id == window && w.is_main);
        ui.set_style(root, column(true));
        let menu_bar = if is_main {
            let bar = ui.add_child_styled(
                root,
                Container::with_background(tokens::DOCK_HEADER),
                row_style(MENU_BAR_HEIGHT),
            )?;
            let titles: Vec<String> = model.menus(ctx).into_iter().map(|(t, _)| t).collect();
            let h = Style {
                size: taffy::Size {
                    width: auto(),
                    height: length(MENU_BAR_HEIGHT - 4.0),
                },
                ..Style::DEFAULT
            };
            ui.add_child_styled(bar, MenuBar::new(&titles), h)
        } else {
            None
        };
        // A floating window has no frame: its dock's header moves it and carries the pin.
        let dock = if is_main {
            Dock::new(window)
        } else {
            Dock::new(window).floating()
        };
        let dock = ui.add_child_styled(root, dock, column(true))?;
        let pinned = model
            .layout
            .windows
            .iter()
            .any(|w| w.id == window && !w.is_main && w.always_on_top);
        if pinned {
            ui.set_dock_pinned(dock, true);
        }
        let status = if is_main {
            ui.add_child_styled(
                root,
                crate::status_bar_view::StatusBarView::default(),
                row_style(STATUS_HEIGHT),
            )
        } else {
            None
        };
        let mut v = Self {
            window: window.into(),
            dock,
            menu_bar,
            icons: Default::default(),
            menu_icons: Default::default(),
            buttons: Vec::new(),
            plays: Vec::new(),
            readouts: Vec::new(),
            arrangement: None,
            mixer: None,
            matrix: None,
            piano_roll: None,
            routing: None,
            tempo_table: None,
            midi_keyboard: None,
            event_list: None,
            performance: None,
            fx: None,
            browser: None,
            inspector: None,
            status,
            standing: crate::toolbar::standing_toolbars(model),
        };
        v.menu_icons = crate::icons::MenuIcons::build(ui, &mut v.icons, &model.command_icons);
        if is_main {
            v.register_panels(ui, model, ctx);
        }
        v.refresh(ui, model, ctx);
        Some(v)
    }

    /// Toolbar `tb`'s strip made from the model: its height, its items, its buttons and readouts.
    fn fill_toolbar(
        &mut self,
        ui: &mut Ui,
        strip: WidgetId,
        model: &ShellModel,
        ctx: &NameContext,
        tb: &str,
    ) {
        let Some(spec) = model.toolbar(tb) else {
            return;
        };
        let height = spec.height as f32;
        let vertical = self.standing.contains(&dl::toolbar_panel_id(tb));
        ui.set_style(
            strip,
            if vertical {
                crate::toolbar::column_style(height)
            } else {
                row_style(height)
            },
        );
        let (items, entries): (Vec<usize>, Vec<_>) =
            model.toolbar_entries_at(spec, ctx).into_iter().unzip();
        let count = spec.items.len();
        let edit = model.keymap.gesture(role::TOOLBAR_EDIT);
        ui.with_widget::<ToolbarStrip, _>(strip, |s, _| {
            s.set_items(items, count);
            s.set_edit_mods(edit);
        });
        let mut readouts = Vec::new();
        build_items(
            ui,
            &mut self.icons,
            strip,
            &entries,
            height,
            vertical,
            &mut self.buttons,
            &mut readouts,
            &mut self.plays,
        );
        self.readouts.extend(readouts.into_iter().map(|(l, w)| {
            let shown = crate::toolbar::widget_stand_in(&w).to_string();
            (l, w, shown)
        }));
    }

    /// The toolbars changed (Settings > Toolbar): every strip made again from the model, and a new
    /// toolbar's panel made; the caller shows the layout again for their slots.
    pub fn rebuild_toolbars(&mut self, ui: &mut Ui, model: &ShellModel, ctx: &NameContext) {
        if self.menu_bar.is_none() {
            return;
        }
        for t in &model.toolbars {
            let id = dl::toolbar_panel_id(&t.id);
            let strip = match ui.dock_panel(&id) {
                Some(strip) => {
                    let old = ui.children(strip).to_vec();
                    self.buttons.retain(|(w, _)| !old.contains(w));
                    self.plays.retain(|w| !old.contains(w));
                    self.readouts.retain(|(w, _, _)| !old.contains(w));
                    for w in old {
                        ui.remove(w);
                    }
                    strip
                }
                None => {
                    let Some(info) = model.panel_info(&id) else {
                        continue;
                    };
                    let ui_info = PanelInfo {
                        title: info.title.clone(),
                        closable: info.closable,
                        central: info.central,
                        bar: info.bar,
                    };
                    let Some(strip) =
                        ui.add_dock_panel(self.dock, &id, ToolbarStrip::new(&t.id), ui_info)
                    else {
                        continue;
                    };
                    strip
                }
            };
            self.fill_toolbar(ui, strip, model, ctx, &t.id);
        }
    }

    /// The layout changed: the dock shown again. The toolbars are in it, as bars; one that now
    /// stands, or no longer does, is made again for its new shape (the main window holds them).
    pub fn refresh(&mut self, ui: &mut Ui, model: &ShellModel, ctx: &NameContext) {
        if let Some(w) = model.layout.windows.iter().find(|w| w.id == self.window) {
            ui.set_dock_tree(self.dock, ui_tree(&w.root));
        }
        let standing = crate::toolbar::standing_toolbars(model);
        if self.menu_bar.is_some() && standing != self.standing {
            self.standing = standing;
            self.rebuild_toolbars(ui, model, ctx);
        }
    }

    /// What `action` asks of the shell, if it is the shell's; a menu bar press opens its menu here,
    /// ticked as `ticked` answers and greyed where `enabled` says a command cannot run.
    pub fn on_action(
        &mut self,
        ui: &mut Ui,
        model: &ShellModel,
        ctx: &NameContext,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
        enabled: &dyn Fn(CommandId) -> bool,
        action: &Action,
    ) -> Option<ShellEvent> {
        if let Some(c) = action.get::<zonus_ui::ColourAction>() {
            return Some(ShellEvent::Colour(*c));
        }
        if let Some(p) = action.get::<zonus_ui::PromptAction>() {
            return Some(ShellEvent::Prompt(action.source, p.clone()));
        }
        if let Some(a) = action.get::<crate::tempo_point_popup::TempoPointAction>() {
            return Some(ShellEvent::TempoPoint(a.clone()));
        }
        if let Some(c) = action.get::<crate::fill_click_popup::ClickAction>() {
            return Some(ShellEvent::ClickFill(*c));
        }
        if let Some(c) = action.get::<crate::waveform_colours_popup::ColoursAction>() {
            return Some(ShellEvent::WaveformColours(action.source, *c));
        }
        // The mixer's field first: the arrangement takes any name field's action as its own.
        if let Some(m) = &self.mixer {
            if m.view == action.source
                && let Some(n) = action.get::<crate::name_field::NameAction>()
            {
                return Some(ShellEvent::MixerField(n.clone()));
            }
            if let Some(a) = m.on_action(action) {
                return Some(ShellEvent::Mixer(a));
            }
        }
        if let Some(e) = self
            .midi_keyboard
            .as_ref()
            .and_then(|k| k.on_action(action))
        {
            return Some(ShellEvent::MidiKeyboard(e));
        }
        if let Some(e) = self.event_list.as_ref().and_then(|l| l.on_action(action)) {
            return Some(ShellEvent::EventList(e));
        }
        if let Some(e) = self.tempo_table.as_ref().and_then(|t| t.on_action(action)) {
            return Some(ShellEvent::TempoTable(e));
        }
        if let Some(a) = self.piano_roll.as_ref().and_then(|r| r.on_action(action)) {
            return Some(ShellEvent::PianoRoll(a));
        }
        if let Some(e) = self.matrix.as_ref().and_then(|m| m.on_action(action)) {
            return Some(ShellEvent::Matrix(e));
        }
        if let Some(e) = self.routing.as_ref().and_then(|r| r.on_action(action)) {
            return Some(ShellEvent::Routing(e));
        }
        if let Some(a) = self.fx.as_ref().and_then(|f| f.on_action(action)) {
            return Some(ShellEvent::Fx(a));
        }
        if let Some(a) = self.browser.as_ref().and_then(|b| b.on_action(action)) {
            return Some(ShellEvent::Browser(a));
        }
        if let Some(e) = self.arrangement.as_ref().and_then(|a| a.on_action(action)) {
            return Some(ShellEvent::Arrangement(e));
        }
        if let Some(a) = action.get::<StripAction>() {
            return self.strip_action(ui, model, ctx, action.source, a);
        }
        if let Some(MenuAction::Chosen(id)) = action.get::<MenuAction>() {
            if let Some(item) = zonus_app_core::dock_manager::TabMenuItem::from_id(*id) {
                return Some(ShellEvent::TabMenu(item));
            }
            if let Some(r) = zonus_app_core::recent_projects::choice_of(*id) {
                return Some(ShellEvent::Recent(r));
            }
            if let Some(r) = zonus_app_core::recovery::choice_of(*id) {
                return Some(ShellEvent::Recovery(r));
            }
            if let Some(w) = zonus_app_core::workspaces::choice_of(*id) {
                return Some(ShellEvent::Workspace(w));
            }

            return Some(if *id == QUIT_MENU_ID {
                ShellEvent::Quit
            } else {
                ShellEvent::Command(CommandId(*id))
            });
        }
        if let Some(d) = action.get::<DockAction>() {
            return Some(ShellEvent::Dock(d.clone()));
        }
        if let Some(&MenuBarAction::Opening(i)) = action.get::<MenuBarAction>() {
            self.open_menu(ui, model, ctx, ticked, enabled, i);
            return None;
        }
        if action.get::<ButtonAction>().is_some()
            && let Some(&(_, id)) = self.buttons.iter().find(|(b, _)| *b == action.source)
        {
            return Some(ShellEvent::Command(id));
        }
        None
    }

    /// A toolbar strip's: its item menu opened, or the edit its menu or a drop makes.
    fn strip_action(
        &self,
        ui: &mut Ui,
        model: &ShellModel,
        ctx: &NameContext,
        strip: WidgetId,
        a: &StripAction,
    ) -> Option<ShellEvent> {
        let toolbar = ui.with_widget::<ToolbarStrip, _>(strip, |s, _| s.toolbar().to_string())?;
        match a {
            StripAction::MenuAsked { on, at, pos } => {
                let rows = strip_edit::item_menu(model, ctx, &toolbar, on.is_some());
                ui.with_widget::<ToolbarStrip, _>(strip, |s, c| {
                    s.show_menu(c, &rows, *pos, *on, *at, &self.menu_icons)
                });
                None
            }
            StripAction::Chosen { on, at, id } => {
                strip_edit::menu_choice(&toolbar, *on, *at, *id).map(ShellEvent::ToolbarEdit)
            }
            StripAction::Dropped { from, to, mods } => {
                let copy = Held::new(&model.keymap, *mods).is(role::DRAG_COPY);
                Some(ShellEvent::ToolbarEdit(strip_edit::StripEdit::Move {
                    from: from.clone(),
                    to_toolbar: toolbar,
                    to: *to,
                    copy,
                }))
            }
        }
    }

    /// Opens the menu bar's menu `i` under its title, made as it opens so its names and ticks
    /// are the app's state now.
    pub fn open_menu(
        &self,
        ui: &mut Ui,
        model: &ShellModel,
        ctx: &NameContext,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
        enabled: &dyn Fn(CommandId) -> bool,
        i: usize,
    ) {
        let Some(bar) = self.menu_bar else {
            return;
        };
        let Some((_, entries)) = model.menus_with(ctx, ticked, enabled).into_iter().nth(i) else {
            return;
        };
        let menu = menu_of(&entries, model, &self.menu_icons);
        ui.with_widget::<MenuBar, _>(bar, |b, c| b.open(c, i, menu));
    }

    /// A dock's gesture carried out on the layout (the dock shows the window's whole tree, so its
    /// paths are the model's). True when the layout changed.
    pub fn apply_dock(&self, model: &mut ShellModel, action: &DockAction) -> bool {
        let root = match model.layout.windows.iter().find(|w| w.id == self.window) {
            Some(w) => w.root.clone(),
            None => return false,
        };
        let l = &mut model.layout;
        match action {
            DockAction::Activate { path, index, .. } => {
                l.set_active_tab(&self.window, path, *index)
            }
            DockAction::Resized { path, ratios, .. } => {
                let r: Vec<f64> = ratios.iter().map(|r| f64::from(*r)).collect();
                l.set_split_ratios(&self.window, path, &r)
            }
            DockAction::Drop { panel, place, .. } => match place {
                DropPlace::Leaf { path, zone } => {
                    let anchor = match node_at(&root, path) {
                        Some(dl::DockNode::Tabs { panels, .. }) => panels.first().cloned(),
                        _ => None,
                    };
                    anchor.is_some_and(|a| l.perform_drop(panel, &a, drop_zone(*zone)))
                }
                DropPlace::Wall(zone) => {
                    l.dock_to_window_edge(&self.window, panel, drop_zone(*zone))
                }
            },
            DockAction::Close { panel } => l.remove_panel(panel),
            // The app's: a window of its own, or back; the pin acts on the live window too; the
            // tab menu opens at the app's (`show_tab_menu`).
            DockAction::Float { .. } | DockAction::Pin { .. } | DockAction::TabMenu { .. } => false,
        }
    }
}

#[path = "shell_view_live.rs"]
mod live;
#[path = "shell_view_panels.rs"]
mod panels;

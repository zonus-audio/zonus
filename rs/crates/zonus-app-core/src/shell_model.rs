//! What the shell shows, as data (the model side of the C++ `MainComponent`'s chrome): the
//! settings, the dock layout with every toolbar given a slot, the toolbars and the menu bar brought
//! up to date with this build's defaults, the keymap and the macros; and the entries a menu or a
//! toolbar is drawn from, named as the app's state names them.

use std::path::{Path, PathBuf};

use crate::command_icons::{CommandIconMap, NO_ICON, effective_icon_key};
use crate::command_surface_defaults::{
    default_menu_bar, default_toolbar, default_transport_toolbar,
};
use crate::command_surface_merge::{
    merge_menu_bar_defaults, merge_toolbar_list_defaults, toolbars_from_value,
};
use crate::command_surfaces::{
    CommandItem, ContextMenus, DisplayMode, MAIN_TOOLBAR_ID, MenuBarSpec, ToolbarSpec,
};
use crate::commands::{self, CommandId, NameContext};
use crate::dock_layout::{self as dl, DockLayout, MAIN_TOOLBAR, TOOLBAR_PREFIX, toolbar_panel_id};
use crate::keymap::KeyMap;
use crate::keys::KeyPress;
use crate::macros::MacroSet;
use crate::ui_settings::UiSettings;

/// One row of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuEntry {
    Command {
        id: CommandId,
        label: String,
        /// The first is shown beside the label.
        keys: Vec<KeyPress>,
        /// Some for a command that ticks (its panel shown or not); None for one that does not.
        checked: Option<bool>,
        /// Whether it can run now (lane I's `command_state`); a disabled one shows greyed.
        enabled: bool,
        /// A colour it sets, shown as a swatch (a command's icon is the view's to add).
        decor: Option<crate::menu_rows::RowDecor>,
    },
    Separator,
    Submenu {
        title: String,
        entries: Vec<MenuEntry>,
    },
    /// A section made at render time (recent projects, the plug-in list, the macros...).
    Placeholder(String),
}

/// One item of a toolbar.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolbarEntry {
    Command {
        id: CommandId,
        label: String,
        /// Its name when it has a key, else its description (or its name).
        tooltip: String,
        /// Its first key: the toolbar names it after the tooltip, as the platform writes keys
        /// ("Undo (Ctrl+Z)", "Undo (⌘Z)"), not as `keymap.json` stores them.
        key: Option<KeyPress>,
        /// Its icon key ("svg:<name>" bundled, "ext:<file>" imported), None for none.
        icon: Option<String>,
        /// How its toolbar shows commands; one without an icon shows its label whatever this says.
        display: DisplayMode,
    },
    /// A live control (a readout, a meter), by widget id.
    Widget(String),
    Separator,
    Spacer,
}

/// The panel a View command shows and hides (C++ `MainComponent::showMixer` and its siblings,
/// each `togglePanelShown`).
pub fn panel_for_command(id: CommandId) -> Option<&'static str> {
    Some(match id {
        commands::SHOW_MIXER => dl::MIXER,
        commands::SHOW_FX_PANEL => dl::FX,
        commands::SHOW_INSPECTOR => dl::INSPECTOR,
        commands::SHOW_BROWSER => dl::BROWSER,
        commands::SHOW_PIANO_ROLL => dl::PIANO_ROLL,
        commands::SHOW_EVENT_LIST => dl::EVENT_LIST,
        commands::SHOW_MIDI_KEYBOARD => dl::MIDI_KEYBOARD,
        commands::SHOW_TEMPO_MAP => dl::TEMPO_TABLE,
        commands::SHOW_SEND_MATRIX => dl::SEND_MATRIX,
        commands::SHOW_PERFORMANCE => dl::PERFORMANCE,
        _ => return None,
    })
}

/// What the dock shows of a panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelInfo {
    pub title: String,
    pub closable: bool,
    /// The Arrangement: no header, never moved or closed.
    pub central: bool,
    /// A toolbar: a bar with a natural size and a grip.
    pub bar: bool,
}

/// "No macros yet": an item that is never chosen.
pub const NO_MACROS: CommandId = CommandId(0xFFFD_0002);

#[derive(Clone, Debug)]
pub struct ShellModel {
    /// Where the settings were read from; None runs on the defaults.
    pub dir: Option<PathBuf>,
    pub settings: UiSettings,
    pub layout: DockLayout,
    pub toolbars: Vec<ToolbarSpec>,
    pub menu_bar: MenuBarSpec,
    pub keymap: KeyMap,
    pub macros: MacroSet,
    /// The user's icon choices; the built-in ones fill the rest.
    pub command_icons: CommandIconMap,
    /// The user's command sections of the context menus (`ui.json`'s `contextMenus`).
    pub context_menus: ContextMenus,
    /// The Plug-in menu's lists, as the device library and the scan give them (lane G).
    pub plugin_menu: crate::plugin_menu::PluginMenu,
    /// The saved track templates' names, for Insert Track from Template (lane G).
    pub template_names: Vec<String>,
    /// What a crash left unsaved, for File > Recover Unsaved, newest first.
    pub recoverable: Vec<zonus_model::recovery::State>,
}

/// Which context menu a user's command section goes at the end of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextScope {
    /// An audio or MIDI clip's menu.
    Clip,
    /// A comp result's menu.
    Comp,
    /// A track's header menu and its empty lane's.
    Track,
    /// The mixer's own menu.
    Mixer,
}

/// Every toolbar given a slot in `layout`, and no slot outliving its toolbar (C++
/// `rebuildToolbarPanels`): one `layout` never mentioned goes at the top of the main window.
pub(crate) fn slot_toolbars(layout: &mut DockLayout, toolbars: &[ToolbarSpec]) {
    let keep: Vec<String> = toolbars.iter().map(|t| toolbar_panel_id(&t.id)).collect();
    layout.prune_toolbar_panels(&keep);
    for id in keep.iter().rev() {
        if !layout.mentions_panel(id) {
            layout.insert_panel_at_top_of_main(id);
        }
    }
}

impl ShellModel {
    /// Everything from the settings folder `dir` (C++ `ui.json`, `keymap.json` or
    /// `keymap.json`), each piece brought up to date; the defaults where a piece is missing.
    pub fn load(dir: Option<&Path>) -> Self {
        let settings = dir.map(|d| UiSettings::load(d).0).unwrap_or_default();
        let macros = MacroSet::from_value(&settings.macros);
        let mut ids: Vec<CommandId> = commands::ALL.to_vec();
        ids.extend(macros.all().iter().map(|m| m.id));
        let keymap = match dir {
            Some(d) => KeyMap::load(d, &ids),
            None => KeyMap::with_defaults(&ids),
        };
        Self::from_parts(dir.map(Path::to_path_buf), settings, keymap, macros)
    }

    pub fn from_parts(
        dir: Option<PathBuf>,
        settings: UiSettings,
        keymap: KeyMap,
        macros: MacroSet,
    ) -> Self {
        let mut known = settings.known_toolbar_ids.clone();
        let toolbars = merge_toolbar_list_defaults(
            toolbars_from_value(&settings.toolbars),
            &[default_transport_toolbar(), default_toolbar()],
            &mut known,
        );
        let menu_bar = match MenuBarSpec::from_value(&settings.menubar) {
            Some(saved) => merge_menu_bar_defaults(saved, &default_menu_bar()),
            None => default_menu_bar(),
        };
        // A panel opened on a track or a device names a box of the project it was opened in: it
        // has no owner here, so it never comes back (an older ui.json may still hold one).
        let mut layout = crate::fx_track_panels::FxTrackPanels::layout_for_saving(
            &DockLayout::from_value(&settings.dock_layout),
        );
        if layout.windows.is_empty() {
            layout = DockLayout::default_layout();
        }
        slot_toolbars(&mut layout, &toolbars);
        // A toolbar stored hidden is not shown (C++ keeps `visible` and the dock in step).
        for t in toolbars.iter().filter(|t| !t.visible) {
            layout.remove_panel(&toolbar_panel_id(&t.id));
        }
        layout.normalize();
        let mut settings = settings;
        settings.known_toolbar_ids = known;
        let command_icons = CommandIconMap::from_value(&settings.command_icons).unwrap_or_default();
        let context_menus = ContextMenus::from_value(&settings.context_menus).unwrap_or_default();
        Self {
            dir,
            settings,
            layout,
            toolbars,
            menu_bar,
            keymap,
            macros,
            command_icons,
            context_menus,
            plugin_menu: Default::default(),
            template_names: Vec::new(),
            recoverable: Vec::new(),
        }
    }

    /// The user's command section for `scope` (C++ `appendCommandSection`): a separator, a
    /// "Commands" header and the commands and separators configured there, each named as the app
    /// names it and ticked as `ticked` says; nothing at all when no command there is known, so an
    /// unconfigured scope leaves its menu as it was. A chosen row's id is its command's.
    pub fn context_section(
        &self,
        scope: ContextScope,
        ctx: &NameContext,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
    ) -> Vec<crate::menu_rows::MenuRow> {
        self.context_section_with(scope, ctx, ticked, &|_| true)
    }

    /// The section with which commands can run now (`enabled`): a disabled one shows greyed.
    pub fn context_section_with(
        &self,
        scope: ContextScope,
        ctx: &NameContext,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
        enabled: &dyn Fn(CommandId) -> bool,
    ) -> Vec<crate::menu_rows::MenuRow> {
        use crate::menu_rows::MenuRow;
        let items = match scope {
            ContextScope::Clip => &self.context_menus.clip,
            ContextScope::Comp => &self.context_menus.comp,
            ContextScope::Track => &self.context_menus.track,
            ContextScope::Mixer => &self.context_menus.mixer,
        };
        let name = |id: i32| {
            let id = CommandId(u32::try_from(id).ok()?);
            Some((id, self.command_name(id, ctx)?.0))
        };
        if !items
            .iter()
            .any(|i| matches!(i, CommandItem::Command(c) if name(*c).is_some()))
        {
            return Vec::new();
        }
        let mut rows = vec![MenuRow::Separator, MenuRow::Header("Commands".into())];
        for it in items {
            match it {
                CommandItem::Command(c) => {
                    if let Some((id, label)) = name(*c) {
                        rows.push(MenuRow::Item {
                            id: id.0,
                            label,
                            enabled: enabled(id),
                            checked: ticked(id),
                            decor: None,
                        });
                    }
                }
                CommandItem::Separator => rows.push(MenuRow::Separator),
                // Spacers, submenus, placeholders and live controls mean nothing in a section.
                _ => {}
            }
        }
        rows
    }

    /// A panel's title, whether its header offers to close it, and whether it is the central one
    /// (C++ `PanelRegistry::add` in `MainComponent`); None for an id the app has no panel for.
    pub fn panel_info(&self, id: &str) -> Option<PanelInfo> {
        if let Some(tb) = id.strip_prefix(TOOLBAR_PREFIX) {
            let spec = self.toolbar(tb)?;
            return Some(PanelInfo {
                title: if spec.name.is_empty() {
                    "Toolbar".into()
                } else {
                    spec.name.clone()
                },
                closable: tb != MAIN_TOOLBAR,
                central: false,
                bar: true,
            });
        }
        let title = match id {
            dl::ARRANGEMENT => "Arrangement",
            dl::MIXER => "Mixer",
            dl::FX => "FX",
            dl::ROUTING => "Routing",
            dl::TEMPO_TABLE => "Tempo Map",
            dl::SEND_MATRIX => "Routing Matrix",
            dl::INSPECTOR => "Inspector",
            dl::BROWSER => "Browser",
            dl::PIANO_ROLL => "MIDI Editor",
            dl::EVENT_LIST => "MIDI Events",
            dl::MIDI_KEYBOARD => "MIDI Keyboard",
            dl::PERFORMANCE => "Performance",
            _ => return None,
        };
        let central = id == dl::ARRANGEMENT;
        Some(PanelInfo {
            title: title.into(),
            closable: !central,
            central,
            bar: false,
        })
    }

    /// Every panel the app makes: the fixed ones and a strip per toolbar.
    pub fn panel_ids(&self) -> Vec<String> {
        let fixed = [
            dl::ARRANGEMENT,
            dl::MIXER,
            dl::FX,
            dl::ROUTING,
            dl::TEMPO_TABLE,
            dl::SEND_MATRIX,
            dl::INSPECTOR,
            dl::BROWSER,
            dl::PIANO_ROLL,
            dl::EVENT_LIST,
            dl::MIDI_KEYBOARD,
            dl::PERFORMANCE,
        ];
        fixed
            .iter()
            .map(|s| s.to_string())
            .chain(self.toolbars.iter().map(|t| toolbar_panel_id(&t.id)))
            .collect()
    }

    pub fn toolbar(&self, id: &str) -> Option<&ToolbarSpec> {
        self.toolbars.iter().find(|t| t.id == id)
    }

    /// Toolbar `index` shown in its slot, or hidden (C++ keeps `visible` and the dock in step).
    /// False when there is no such toolbar or the dock could not take the change.
    pub fn set_toolbar_shown(&mut self, index: usize, shown: bool) -> bool {
        let Some(t) = self.toolbars.get_mut(index) else {
            return false;
        };
        t.visible = shown;
        let panel = toolbar_panel_id(&t.id);
        if self.layout.is_shown(&panel) == shown {
            return true;
        }
        if shown {
            self.layout.show_panel(&panel)
        } else {
            self.layout.remove_panel(&panel)
        }
    }

    /// View > Toolbar (C++ `toggleToolbar`): the command toolbar shown or hidden; whether it is
    /// shown now, None when there is none.
    pub fn toggle_main_toolbar(&mut self) -> Option<bool> {
        let i = (self.toolbars.iter()).position(|t| t.id == MAIN_TOOLBAR_ID)?;
        let shown = !self.toolbars[i].visible;
        self.set_toolbar_shown(i, shown).then_some(shown)
    }

    /// Whether the command toolbar is shown: View > Toolbar's tick.
    pub fn main_toolbar_shown(&self) -> Option<bool> {
        self.toolbar(MAIN_TOOLBAR_ID).map(|t| t.visible)
    }

    /// Whether command `id` can run, `enabled` answering for the built-in ones: a macro exactly when
    /// its first step can (C++ `macroCommandInfo`).
    pub fn command_enabled(&self, id: CommandId, enabled: &dyn Fn(CommandId) -> bool) -> bool {
        if crate::macros::is_macro_id(id) {
            return self.macros.first_step(id).is_some_and(enabled);
        }
        enabled(id)
    }

    /// The name a command shows now; a macro's is its own.
    pub fn command_name(&self, id: CommandId, ctx: &NameContext) -> Option<(String, String)> {
        if let Some(m) = self.macros.find(id) {
            return Some((m.name.clone(), format!("Run the macro \"{}\"", m.name)));
        }
        commands::display(id, ctx)
    }

    fn entries(
        &self,
        items: &[CommandItem],
        ctx: &NameContext,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
        enabled: &dyn Fn(CommandId) -> bool,
    ) -> Vec<MenuEntry> {
        let command = |id: CommandId, label: String| MenuEntry::Command {
            id,
            label,
            keys: self.keymap.keys_for(id).to_vec(),
            checked: panel_for_command(id)
                .map(|p| self.layout.is_shown(p))
                .or_else(|| ticked(id)),
            enabled: self.command_enabled(id, enabled),
            decor: None,
        };
        items
            .iter()
            .flat_map(|it| -> Vec<MenuEntry> {
                match it {
                    CommandItem::Command(raw) => {
                        let id = CommandId(*raw as u32);
                        (self.command_name(id, ctx).into_iter())
                            .map(|(label, _)| command(id, label))
                            .collect()
                    }
                    CommandItem::Separator | CommandItem::Spacer => vec![MenuEntry::Separator],
                    CommandItem::Submenu { title, items } => vec![MenuEntry::Submenu {
                        title: title.clone(),
                        entries: self.entries(items, ctx, ticked, enabled),
                    }],
                    // The Macros menu's list (C++ `kPhMacros`): command items, so each shows its
                    // keys and greys out when its first step cannot run; none yet says so.
                    CommandItem::Placeholder(key) if key == crate::command_surfaces::PH_MACROS => {
                        let list: Vec<MenuEntry> = (self.macros.all().iter())
                            .map(|m| command(m.id, m.name.clone()))
                            .collect();
                        if list.is_empty() {
                            vec![MenuEntry::Command {
                                id: NO_MACROS,
                                label: "No macros yet".into(),
                                keys: Vec::new(),
                                checked: None,
                                enabled: false,
                                decor: None,
                            }]
                        } else {
                            list
                        }
                    }
                    CommandItem::Placeholder(key) => vec![MenuEntry::Placeholder(key.clone())],
                    // A live control has no place in a menu.
                    CommandItem::Widget(_) => Vec::new(),
                }
            })
            .collect()
    }

    /// The menu bar's menus: (title, entries), commands this build does not know left out.
    pub fn menus(&self, ctx: &NameContext) -> Vec<(String, Vec<MenuEntry>)> {
        self.menus_ticked(ctx, &|_| None)
    }

    /// The menus, with the ticks `ticked` answers for the commands that are not panels (the
    /// transport's toggles; C++ `getCommandInfo`'s `setTicked`).
    pub fn menus_ticked(
        &self,
        ctx: &NameContext,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
    ) -> Vec<(String, Vec<MenuEntry>)> {
        self.menus_with(ctx, ticked, &|_| true)
    }

    /// The menus with their ticks and which commands can run now (`enabled`; C++
    /// `getCommandInfo`'s `setActive`).
    pub fn menus_with(
        &self,
        ctx: &NameContext,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
        enabled: &dyn Fn(CommandId) -> bool,
    ) -> Vec<(String, Vec<MenuEntry>)> {
        self.menu_bar
            .menus
            .iter()
            .map(|m| {
                (
                    m.title.clone(),
                    self.entries(&m.items, ctx, ticked, enabled),
                )
            })
            .collect()
    }

    /// A toolbar's items.
    pub fn toolbar_entries(&self, toolbar: &ToolbarSpec, ctx: &NameContext) -> Vec<ToolbarEntry> {
        (self.toolbar_entries_at(toolbar, ctx).into_iter())
            .map(|(_, e)| e)
            .collect()
    }

    /// A toolbar's items, each with its index among the toolbar's items: a command this build
    /// does not know, a submenu and a placeholder are not shown, so the two differ.
    pub fn toolbar_entries_at(
        &self,
        toolbar: &ToolbarSpec,
        ctx: &NameContext,
    ) -> Vec<(usize, ToolbarEntry)> {
        toolbar
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| match it {
                CommandItem::Command(raw) => {
                    let id = CommandId(*raw as u32);
                    let (name, desc) = self.command_name(id, ctx)?;
                    let key = self.keymap.keys_for(id).first().copied();
                    let tooltip = match key {
                        Some(_) => name.clone(),
                        None if desc.is_empty() => name.clone(),
                        None => desc,
                    };
                    Some((
                        i,
                        ToolbarEntry::Command {
                            id,
                            label: name,
                            tooltip,
                            key,
                            icon: effective_icon_key(&self.command_icons, id)
                                .filter(|k| k != NO_ICON),
                            display: toolbar.display_mode,
                        },
                    ))
                }
                CommandItem::Separator => Some((i, ToolbarEntry::Separator)),
                CommandItem::Spacer => Some((i, ToolbarEntry::Spacer)),
                CommandItem::Widget(w) => Some((i, ToolbarEntry::Widget(w.clone()))),
                CommandItem::Submenu { .. } | CommandItem::Placeholder(_) => None,
            })
            .collect()
    }
}

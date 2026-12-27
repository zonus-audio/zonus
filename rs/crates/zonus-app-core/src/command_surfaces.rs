//! What the user composes out of commands (the C++ `model/CommandSurfaces`): the toolbars, the
//! menu bar, and the command sections of the context menus. Stored in `ui.json` with the command
//! ids as numbers (the ids are append-only, as for the keymap).

use zonus_box::{Object, Value};

/// Placeholders for the menu sections made at render time.
pub const PH_QUIT: &str = "quit";
pub const PH_DEVICE_LIST: &str = "deviceList";
pub const PH_PLUGIN_LIST: &str = "pluginList";
/// The scanned instruments, each creating a track for itself.
pub const PH_INSTRUMENT_ON_NEW_TRACK: &str = "instrumentOnNewTrack";
pub const PH_TRACK_FROM_TEMPLATE: &str = "trackFromTemplate";
pub const PH_WORKSPACES: &str = "workspaces";
pub const PH_RECENT: &str = "recentProjects";
/// The user's macros, each a command item: a new one appears without anybody editing the menu.
pub const PH_MACROS: &str = "macros";

/// The toolbar a fresh installation gets, and the only one new default commands are merged into.
pub const MAIN_TOOLBAR_ID: &str = "main";

/// One entry of a toolbar, a menu or a context-menu section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandItem {
    Command(i32),
    Separator,
    Spacer,
    Submenu {
        title: String,
        items: Vec<CommandItem>,
    },
    /// A section made at render time, by key.
    Placeholder(String),
    /// A live control (a readout, a meter) by widget id, resolved by the app.
    Widget(String),
}

impl CommandItem {
    pub fn to_value(&self) -> Value {
        let o = Object::new();
        match self {
            Self::Command(id) => o.with("k", "cmd").with("id", *id),
            Self::Separator => o.with("k", "sep"),
            Self::Spacer => o.with("k", "spacer"),
            Self::Submenu { title, items } => o
                .with("k", "menu")
                .with("text", title.as_str())
                .with("items", items_to_value(items)),
            Self::Placeholder(k) => o.with("k", "ph").with("ph", k.as_str()),
            Self::Widget(w) => o.with("k", "widget").with("w", w.as_str()),
        }
        .into()
    }

    /// None for an entry that cannot be used (an unknown kind, a missing id): a newer build's entry is
    /// skipped, not fatal.
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        Some(match v.get("k").to_text().as_str() {
            "cmd" => {
                let id = v.get("id").to_int();
                if id == 0 {
                    return None;
                }
                Self::Command(id)
            }
            "sep" => Self::Separator,
            "spacer" => Self::Spacer,
            "ph" => Self::Placeholder(Some(v.get("ph").to_text()).filter(|t| !t.is_empty())?),
            "widget" => Self::Widget(Some(v.get("w").to_text()).filter(|t| !t.is_empty())?),
            "menu" => Self::Submenu {
                title: v.get("text").to_text(),
                items: items_from_value(v.get("items")),
            },
            _ => return None,
        })
    }

    /// The entry's stable identity, empty for the punctuation that has none; the kind prefix keeps
    /// a command id from colliding with a placeholder key.
    pub fn key(&self) -> String {
        match self {
            Self::Command(id) => format!("c:{id}"),
            Self::Placeholder(k) => format!("p:{k}"),
            Self::Widget(w) => format!("w:{w}"),
            Self::Submenu { title, .. } => format!("m:{title}"),
            Self::Separator | Self::Spacer => String::new(),
        }
    }
}

pub fn items_to_value(items: &[CommandItem]) -> Value {
    items
        .iter()
        .map(CommandItem::to_value)
        .collect::<Vec<_>>()
        .into()
}

pub fn items_from_value(v: &Value) -> Vec<CommandItem> {
    v.as_array()
        .map(|a| a.iter().filter_map(CommandItem::from_value).collect())
        .unwrap_or_default()
}

/// How a toolbar's command buttons render.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayMode {
    #[default]
    IconAndText = 0,
    Icon = 1,
    Text = 2,
}

/// One toolbar. There can be any number, each a dock panel: where it sits and which way it runs
/// are the dock's, so no orientation is stored here.
#[derive(Clone, Debug)]
pub struct ToolbarSpec {
    /// Stable: the dock layout names it.
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub height: i32,
    pub display_mode: DisplayMode,
    pub items: Vec<CommandItem>,
    /// The default entries this layout was saved knowing about: what tells "removed" from "new".
    pub known_defaults: Vec<String>,
}

impl Default for ToolbarSpec {
    fn default() -> Self {
        Self {
            id: MAIN_TOOLBAR_ID.into(),
            name: String::new(),
            visible: true,
            height: 28,
            display_mode: DisplayMode::IconAndText,
            items: Vec::new(),
            known_defaults: Vec::new(),
        }
    }
}

/// The layout, not its baseline: the "has the user customised anything" test.
impl PartialEq for ToolbarSpec {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
            && self.name == o.name
            && self.visible == o.visible
            && self.height == o.height
            && self.display_mode == o.display_mode
            && self.items == o.items
    }
}

impl ToolbarSpec {
    pub fn to_value(&self) -> Value {
        let mut o = Object::new()
            .with("id", self.id.as_str())
            .with("name", self.name.as_str())
            .with("visible", self.visible)
            .with("height", self.height)
            .with("displayMode", self.display_mode as i32)
            .with("items", items_to_value(&self.items));
        if !self.known_defaults.is_empty() {
            o = o.with("knownDefaults", strings(&self.known_defaults));
        }
        o.into()
    }

    /// A toolbar saved before there could be more than one has no id, and IS the main one.
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let mut t = Self::default();
        let has = |k: &str| v.has_property(k);
        if has("id") {
            t.id = v.get("id").to_text();
        }
        if has("name") {
            t.name = v.get("name").to_text();
        }
        if has("visible") {
            t.visible = v.get("visible").to_bool();
        }
        if has("height") {
            t.height = v.get("height").to_int().clamp(16, 96);
        }
        if has("displayMode") {
            t.display_mode = match v.get("displayMode").to_int().clamp(0, 2) {
                1 => DisplayMode::Icon,
                2 => DisplayMode::Text,
                _ => DisplayMode::IconAndText,
            };
        }
        t.items = items_from_value(v.get("items"));
        t.known_defaults = read_strings(v.get("knownDefaults"));
        Some(t)
    }
}

/// One top-level menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuSpec {
    pub title: String,
    pub items: Vec<CommandItem>,
}

impl MenuSpec {
    pub fn new(title: &str, items: Vec<CommandItem>) -> Self {
        Self {
            title: title.into(),
            items,
        }
    }
    pub fn to_value(&self) -> Value {
        Object::new()
            .with("title", self.title.as_str())
            .with("items", items_to_value(&self.items))
            .into()
    }
    /// None without a title.
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let title = v.get("title").to_text();
        (!title.is_empty()).then(|| Self {
            title,
            items: items_from_value(v.get("items")),
        })
    }
}

/// The menu bar.
#[derive(Clone, Debug, Default)]
pub struct MenuBarSpec {
    pub menus: Vec<MenuSpec>,
    /// The default entries that existed when it was saved (path-qualified); metadata, so not part
    /// of `==`.
    pub known_defaults: Vec<String>,
}

impl PartialEq for MenuBarSpec {
    fn eq(&self, o: &Self) -> bool {
        self.menus == o.menus
    }
}

impl MenuBarSpec {
    pub fn to_value(&self) -> Value {
        let mut o = Object::new().with(
            "menus",
            self.menus
                .iter()
                .map(MenuSpec::to_value)
                .collect::<Vec<_>>(),
        );
        if !self.known_defaults.is_empty() {
            o = o.with("known", strings(&self.known_defaults));
        }
        o.into()
    }
    /// None when it holds no menu.
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let menus: Vec<MenuSpec> = v
            .get("menus")
            .as_array()
            .map(|a| a.iter().filter_map(MenuSpec::from_value).collect())
            .unwrap_or_default();
        (!menus.is_empty()).then(|| Self {
            menus,
            known_defaults: read_strings(v.get("known")),
        })
    }
}

/// The user's command sections appended to each context menu; empty by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextMenus {
    pub clip: Vec<CommandItem>,
    pub comp: Vec<CommandItem>,
    pub track: Vec<CommandItem>,
    pub mixer: Vec<CommandItem>,
}

impl ContextMenus {
    pub fn to_value(&self) -> Value {
        Object::new()
            .with("clip", items_to_value(&self.clip))
            .with("comp", items_to_value(&self.comp))
            .with("track", items_to_value(&self.track))
            .with("mixer", items_to_value(&self.mixer))
            .into()
    }
    pub fn from_value(v: &Value) -> Option<Self> {
        v.is_object().then(|| Self {
            clip: items_from_value(v.get("clip")),
            comp: items_from_value(v.get("comp")),
            track: items_from_value(v.get("track")),
            mixer: items_from_value(v.get("mixer")),
        })
    }
}

fn strings(v: &[String]) -> Value {
    v.iter()
        .map(|s| Value::from(s.as_str()))
        .collect::<Vec<_>>()
        .into()
}

fn read_strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(Value::to_text).collect())
        .unwrap_or_default()
}

// --- the list edits the settings editors make -----------------------------------------------------

/// Drop the commands `valid` refuses, recursing into submenus and dropping one left empty; the
/// punctuation and the placeholders always stay.
pub fn sanitize_items(items: &mut Vec<CommandItem>, valid: &dyn Fn(i32) -> bool) {
    items.retain_mut(|it| match it {
        CommandItem::Command(id) => valid(*id),
        CommandItem::Submenu { items, .. } => {
            sanitize_items(items, valid);
            !items.is_empty()
        }
        _ => true,
    });
}

/// Item `index` moved by `delta`; false (nothing changed) when either end is out of range.
pub fn move_item(items: &mut Vec<CommandItem>, index: usize, delta: i64) -> bool {
    if index >= items.len() {
        return false;
    }
    let target = index as i64 + delta;
    if target < 0 || target >= items.len() as i64 {
        return false;
    }
    let it = items.remove(index);
    items.insert(target as usize, it);
    true
}

pub fn remove_item(items: &mut Vec<CommandItem>, index: usize) {
    if index < items.len() {
        items.remove(index);
    }
}

/// At `index`, or at the end past it.
pub fn insert_item(items: &mut Vec<CommandItem>, index: usize, it: CommandItem) {
    let at = index.min(items.len());
    items.insert(at, it);
}

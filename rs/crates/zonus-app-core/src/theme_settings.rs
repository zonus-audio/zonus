//! The theme settings (P6 step 8): which theme the app wears, or whether it follows the OS's
//! appearance with a theme picked for dark and one for light; the user's theme files in the
//! settings folder's `themes/`, and what a loaded one fails of the contrast checks.
//!
//! New behaviour: the C++ app had one theme and only wrote its name, `"theme": "dark"`, to
//! `ui.json`. That key keeps C++'s form for the built-in themes (`dark`, `light`,
//! `high-contrast`) and holds a user theme by its name; the follow switch and the two picks are
//! keys of their own, written right after it once the theme page sets them. Global, never per project.
//!
//! The toolkit owns the themes themselves (parsing, the base a file builds on, the contrast
//! check); this module sees them by name only, so it stays free of the toolkit.

use std::path::{Path, PathBuf};

use crate::ui_settings::{ThemeFollow, UiSettings};

/// The user's theme files: `<settings folder>/themes`.
pub fn themes_dir(settings_dir: &Path) -> PathBuf {
    settings_dir.join("themes")
}

/// The OS's appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}

/// The themes on offer: the built-in ones (the first is the default) and the user's, each user
/// theme with what it got wrong when it was loaded.
#[derive(Clone, Debug, Default)]
pub struct ThemeCatalog {
    built_in: Vec<String>,
    user: Vec<(String, Vec<String>)>,
}

impl ThemeCatalog {
    pub fn new<S: Into<String>>(built_in: impl IntoIterator<Item = S>) -> Self {
        Self {
            built_in: built_in.into_iter().map(Into::into).collect(),
            user: Vec::new(),
        }
    }

    /// A user theme loaded (again): its name and its issues, contrast failures among them.
    pub fn add_user(&mut self, name: &str, issues: Vec<String>) {
        match self.user.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 = issues,
            None => self.user.push((name.to_owned(), issues)),
        }
    }

    /// Every theme's name, the built-in ones first.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.built_in
            .iter()
            .map(String::as_str)
            .chain(self.user.iter().map(|(n, _)| n.as_str()))
    }

    pub fn default_name(&self) -> &str {
        self.built_in.first().map_or("Dark", String::as_str)
    }

    /// What a user theme got wrong when it was loaded; nothing for a built-in one.
    pub fn issues(&self, name: &str) -> &[String] {
        self.user
            .iter()
            .find(|(n, _)| n == name)
            .map_or(&[], |(_, i)| i.as_slice())
    }

    /// The id `ui.json` holds: C++'s `dark` for a built-in theme, the name for a user's.
    pub fn id_of(&self, name: &str) -> String {
        if self.built_in.iter().any(|n| n == name) {
            built_in_id(name)
        } else {
            name.to_owned()
        }
    }

    /// The theme an id names, if it is on offer.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.built_in
            .iter()
            .find(|n| built_in_id(n) == id)
            .or_else(|| self.user.iter().map(|(n, _)| n).find(|n| *n == id))
            .map(String::as_str)
    }

    fn name_at(&self, index: usize) -> Option<&str> {
        self.names().nth(index)
    }

    fn index_of(&self, name: &str) -> usize {
        self.names().position(|n| n == name).unwrap_or(0)
    }
}

fn built_in_id(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// What `ui.json` says about the theme. Ids, not names: see [`ThemeCatalog::id_of`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeSettings {
    pub theme: String,
    pub follow_system: bool,
    pub dark: String,
    pub light: String,
}

impl Default for ThemeSettings {
    /// C++'s theme, not following: a first start looks as the C++ app did.
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            follow_system: false,
            dark: "dark".into(),
            light: "light".into(),
        }
    }
}

impl ThemeSettings {
    /// From the loaded `ui.json`; absent keys keep their defaults. An id whose theme is gone stays
    /// as it is, so the choice comes back with the file.
    pub fn read(ui: &UiSettings) -> Self {
        let f = ui.theme_follow.clone().unwrap_or_default();
        Self {
            theme: ui.theme.clone(),
            follow_system: f.follows_system,
            dark: f.dark,
            light: f.light,
        }
    }

    /// Into `ui`, the follow keys written from now on.
    pub fn write(&self, ui: &mut UiSettings) {
        ui.theme = self.theme.clone();
        ui.theme_follow = Some(ThemeFollow {
            follows_system: self.follow_system,
            dark: self.dark.clone(),
            light: self.light.clone(),
        });
    }

    /// The theme to wear: the OS's pick while following and the OS has said, else the chosen
    /// one; the default when that theme is not on offer (its file was removed).
    pub fn active<'a>(&self, catalog: &'a ThemeCatalog, os: Option<Appearance>) -> &'a str {
        let id = match (self.follow_system, os) {
            (true, Some(Appearance::Dark)) => &self.dark,
            (true, Some(Appearance::Light)) => &self.light,
            _ => &self.theme,
        };
        catalog
            .name_of(id)
            .unwrap_or_else(|| catalog.default_name())
    }

    /// The theme chosen by hand, which ends following the OS.
    pub fn choose(&mut self, catalog: &ThemeCatalog, name: &str) {
        self.theme = catalog.id_of(name);
        self.follow_system = false;
    }

    pub fn set_follow_system(&mut self, on: bool) {
        self.follow_system = on;
    }

    /// The theme worn while following and the OS is `appearance`.
    pub fn set_pick(&mut self, catalog: &ThemeCatalog, appearance: Appearance, name: &str) {
        let id = catalog.id_of(name);
        match appearance {
            Appearance::Dark => self.dark = id,
            Appearance::Light => self.light = id,
        }
    }

    /// A page's action; false when it names no theme on offer.
    pub fn apply(&mut self, catalog: &ThemeCatalog, action: ThemeAction) -> bool {
        let named = |i: usize| catalog.name_at(i).map(str::to_owned);
        match action {
            ThemeAction::Choose(i) => named(i).map(|n| self.choose(catalog, &n)).is_some(),
            ThemeAction::FollowSystem(on) => {
                self.set_follow_system(on);
                true
            }
            ThemeAction::DarkPick(i) => named(i)
                .map(|n| self.set_pick(catalog, Appearance::Dark, &n))
                .is_some(),
            ThemeAction::LightPick(i) => named(i)
                .map(|n| self.set_pick(catalog, Appearance::Light, &n))
                .is_some(),
        }
    }
}

/// What the theme page reports; indices into [`ThemePage::names`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeAction {
    Choose(usize),
    FollowSystem(bool),
    DarkPick(usize),
    LightPick(usize),
}

/// What the theme page shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemePage {
    pub names: Vec<String>,
    /// The theme worn, shown in the theme combo whether chosen or followed; choosing one there
    /// ends following. The picks can be set at any time and apply while following.
    pub theme: usize,
    pub follow_system: bool,
    pub dark: usize,
    pub light: usize,
    /// What the theme worn failed when its file was loaded, contrast pairs among it.
    pub warnings: Vec<String>,
}

impl ThemePage {
    pub fn new(catalog: &ThemeCatalog, s: &ThemeSettings, os: Option<Appearance>) -> Self {
        let active = s.active(catalog, os);
        let pick =
            |id: &str| catalog.index_of(catalog.name_of(id).unwrap_or(catalog.default_name()));
        Self {
            names: catalog.names().map(str::to_owned).collect(),
            theme: catalog.index_of(active),
            follow_system: s.follow_system,
            dark: pick(&s.dark),
            light: pick(&s.light),
            warnings: catalog.issues(active).to_vec(),
        }
    }
}

/// `s` written to `dir/ui.json`, everything else there as it is now.
pub fn store(dir: &Path, s: &ThemeSettings) -> std::io::Result<()> {
    UiSettings::update_file(dir, |on_disk| s.write(on_disk))
}

/// Puts a theme file the user picked into the themes folder, so it loads at every start, and
/// says where it now is. A file already there stays; one of the same name is replaced.
pub fn import_theme_file(dir: &Path, picked: &Path) -> std::io::Result<PathBuf> {
    let name = picked
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file name"))?;
    let dest = dir.join(name);
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !same(picked, &dest) {
        std::fs::create_dir_all(dir)?;
        std::fs::copy(picked, &dest)?;
    }
    Ok(dest)
}

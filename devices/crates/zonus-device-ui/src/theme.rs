//! What a device editor (and its mini view) wears: inside Zonus the app's theme, which the host
//! gives through `theme/1` and changes with the app's; in any other host the person's own choice
//! for device editors, saved beside their presets, and Dark when they made none.
//! The built-in themes come from `zonus-theme`, the app's own
//! themes as data.

use std::path::PathBuf;

use zonus_device_sdk::EditorContext;
use zonus_ui::{Theme, ThemeSet, Ui};

/// A theme file (resolved, every token) as a theme; `None` when it does not read.
pub fn theme_from_json(json: &str, name: &str) -> Option<Theme> {
    ThemeSet::new(Theme::neutral())
        .parse(json, name)
        .ok()
        .map(|(t, _)| t)
}

/// The built-in theme `name` (`zonus-theme`'s); Dark for a name it does not have.
pub fn built_in(name: &str) -> Theme {
    let (name, json) = zonus_theme::built_in(name)
        .map(|j| (name, j))
        .unwrap_or((zonus_theme::DEFAULT, zonus_theme::BUILT_IN[0].json));
    theme_from_json(json, name).unwrap_or_else(Theme::neutral)
}

/// Where the device editors' own settings live: `ZONUS_DEVICE_SETTINGS` when it names an absolute
/// folder (a test points it at its own), else `Devices` beside the user's `Presets` folder.
fn settings_file() -> PathBuf {
    let dir = std::env::var_os("ZONUS_DEVICE_SETTINGS")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            let presets = zonus_device_sdk::presets::user::root();
            presets
                .parent()
                .map_or(presets.clone(), |z| z.join("Devices"))
        });
    dir.join("editor.json")
}

/// The theme the person chose for device editors outside Zonus; Dark when none is saved or the
/// saved one is not a built-in.
pub fn own_choice() -> String {
    std::fs::read_to_string(settings_file())
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["theme"].as_str().map(str::to_owned))
        .filter(|n| zonus_theme::built_in(n).is_some())
        .unwrap_or_else(|| zonus_theme::DEFAULT.to_owned())
}

/// Saves `name` as the device editors' own choice; false when it is not a built-in theme or the
/// file could not be written. Other settings in the file are kept.
pub fn set_own_choice(name: &str) -> bool {
    if zonus_theme::built_in(name).is_none() {
        return false;
    }
    let path = settings_file();
    let mut v = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    v["theme"] = serde_json::json!(name);
    path.parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok()
}

/// Keeps a `Ui` in the theme it should wear: call [`ThemeFollower::apply`] when the editor is built
/// and on every update; it reads the host's theme only when its revision moved.
#[derive(Debug, Default)]
pub struct ThemeFollower {
    /// What is worn: the host's revision, or the own choice's name.
    worn: Option<Worn>,
}

#[derive(Debug, PartialEq)]
enum Worn {
    Host(u64),
    Own(String),
}

impl ThemeFollower {
    pub fn new() -> Self {
        Self::default()
    }

    /// What should be worn now. The own choice is read from its file once, and again only after
    /// [`choose`](Self::choose): outside Zonus nothing else changes it.
    fn wanted(&self, device: &EditorContext) -> Worn {
        match (device.host_theme_revision(), &self.worn) {
            (Some(r), _) => Worn::Host(r),
            (None, Some(Worn::Own(name))) => Worn::Own(name.clone()),
            (None, _) => Worn::Own(own_choice()),
        }
    }

    /// Whether [`apply`](Self::apply) would change the theme: cheap enough for an editor's poll
    /// (the host's revision; no file is read once a theme is worn).
    pub fn due(&self, device: &EditorContext) -> bool {
        self.worn.is_none() || self.worn.as_ref() != Some(&self.wanted(device))
    }

    /// The person chose `name` for device editors outside Zonus: saved, and worn at the next
    /// `apply` (inside Zonus the host's theme still wins). False when it is not a built-in.
    pub fn choose(&mut self, name: &str) -> bool {
        let saved = set_own_choice(name);
        if saved && matches!(self.worn, Some(Worn::Own(_))) {
            self.worn = None;
        }
        saved
    }

    /// Sets `ui`'s theme when what it should wear changed; whether it did.
    pub fn apply(&mut self, ui: &mut Ui, device: &EditorContext) -> bool {
        let want = self.wanted(device);
        if self.worn.as_ref() == Some(&want) {
            return false;
        }
        let theme = match &want {
            Worn::Host(_) => device
                .host_theme()
                .and_then(|j| theme_from_json(&j, "Zonus"))
                .unwrap_or_else(|| built_in(zonus_theme::DEFAULT)),
            Worn::Own(name) => built_in(name),
        };
        ui.set_theme(theme);
        self.worn = Some(want);
        true
    }
}

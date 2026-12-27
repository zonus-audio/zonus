//! The preset browser's logic, apart from any widget: what the categories are, which presets a
//! category, a search and the favourites leave, and the favourites themselves, kept in a small file
//! beside the user's presets.

use std::path::PathBuf;

use zonus_device_sdk::presets::{PresetInfo, user};

/// A preset family, the values of the `type` tag group in `devices/resources/presets/tags.json`.
pub const TYPES: [(&str, &str); 12] = [
    ("piano", "Piano / Keys"),
    ("bell", "Bell / Mallet"),
    ("pluck", "Pluck"),
    ("bass", "Bass"),
    ("pad", "Pad"),
    ("strings", "Strings / Brass"),
    ("lead", "Lead"),
    ("organ", "Organ"),
    ("percussion", "Percussion"),
    ("fx", "FX"),
    ("vocal", "Vocal / Choir"),
    ("arp", "Arp / Sequence"),
];

/// Where a preset lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Factory,
    User,
    /// Read from a bank file the person loaded; not kept.
    Imported,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub info: PresetInfo,
    pub source: Source,
}

impl Entry {
    /// The family the preset is filed under, if it names one.
    pub fn family(&self) -> Option<&'static str> {
        TYPES
            .iter()
            .find(|(id, _)| self.info.tags.iter().any(|t| t == id))
            .map(|(id, _)| *id)
    }
}

/// What the list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    All,
    Favourites,
    User,
    Imported,
    Family(&'static str),
}

impl Category {
    pub fn title(&self) -> String {
        match self {
            Category::All => "All".into(),
            Category::Favourites => "Favourites".into(),
            Category::User => "User".into(),
            Category::Imported => "Imported".into(),
            Category::Family(id) => TYPES
                .iter()
                .find(|(i, _)| i == id)
                .map_or(id.to_string(), |(_, n)| (*n).to_string()),
        }
    }
}

pub struct Browser {
    device_id: String,
    pub entries: Vec<Entry>,
    favourites: Vec<String>,
}

impl Browser {
    /// The factory presets, then the user's own, and the favourites read from their file.
    pub fn new(device_id: &str, factory: Vec<PresetInfo>, user_presets: Vec<PresetInfo>) -> Self {
        let mut entries: Vec<Entry> = factory
            .into_iter()
            .map(|info| Entry {
                info,
                source: Source::Factory,
            })
            .collect();
        entries.extend(user_presets.into_iter().map(|info| Entry {
            info,
            source: Source::User,
        }));
        Self {
            device_id: device_id.to_string(),
            entries,
            favourites: read_favourites(device_id),
        }
    }

    /// The categories there is something to show in, in the order a person looks for them.
    pub fn categories(&self) -> Vec<Category> {
        let mut out = vec![Category::All, Category::Favourites];
        for (id, _) in TYPES {
            if self.entries.iter().any(|e| e.family() == Some(id)) {
                out.push(Category::Family(id));
            }
        }
        if self.entries.iter().any(|e| e.source == Source::User) {
            out.push(Category::User);
        }
        if self.entries.iter().any(|e| e.source == Source::Imported) {
            out.push(Category::Imported);
        }
        out
    }

    /// Replaces the user's presets (after one was saved or deleted).
    pub fn set_user(&mut self, user_presets: Vec<PresetInfo>) {
        self.entries.retain(|e| e.source != Source::User);
        self.entries
            .extend(user_presets.into_iter().map(|info| Entry {
                info,
                source: Source::User,
            }));
    }

    /// Replaces the voices of a loaded bank file.
    pub fn set_imported(&mut self, voices: Vec<PresetInfo>) {
        self.entries.retain(|e| e.source != Source::Imported);
        self.entries.extend(voices.into_iter().map(|info| Entry {
            info,
            source: Source::Imported,
        }));
    }

    pub fn is_favourite(&self, entry: &Entry) -> bool {
        self.favourites.iter().any(|f| f == &entry.info.name)
    }

    pub fn toggle_favourite(&mut self, name: &str) {
        match self.favourites.iter().position(|f| f == name) {
            Some(i) => {
                self.favourites.remove(i);
            }
            None => self.favourites.push(name.to_string()),
        }
        write_favourites(&self.device_id, &self.favourites);
    }

    /// The indices into `entries` that `category` and `search` (words, any case, all of which must
    /// be in the name or a tag) leave, in the entries' order.
    pub fn filter(&self, category: &Category, search: &str) -> Vec<usize> {
        let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| match category {
                Category::All => true,
                Category::Favourites => self.is_favourite(e),
                Category::User => e.source == Source::User,
                Category::Imported => e.source == Source::Imported,
                Category::Family(id) => e.family() == Some(*id),
            })
            .filter(|(_, e)| {
                let hay = format!("{} {}", e.info.name, e.info.tags.join(" ")).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// The preset after (or before) `current` within `shown`, wrapping round.
    pub fn step(shown: &[usize], current: Option<usize>, forward: bool) -> Option<usize> {
        if shown.is_empty() {
            return None;
        }
        let at = current.and_then(|c| shown.iter().position(|i| *i == c));
        let next = match (at, forward) {
            (Some(i), true) => (i + 1) % shown.len(),
            (Some(i), false) => (i + shown.len() - 1) % shown.len(),
            (None, true) => 0,
            (None, false) => shown.len() - 1,
        };
        Some(shown[next])
    }
}

fn favourites_file(device_id: &str) -> PathBuf {
    user::root().join(device_id).join("favourites.json")
}

fn read_favourites(device_id: &str) -> Vec<String> {
    std::fs::read_to_string(favourites_file(device_id))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

fn write_favourites(device_id: &str, names: &[String]) {
    let file = favourites_file(device_id);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        file,
        serde_json::to_string_pretty(names).unwrap_or_default(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(name: &str, tags: &[&str]) -> PresetInfo {
        PresetInfo {
            name: name.into(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            values: vec![("algo".into(), 1.0)],
        }
    }

    fn browser() -> Browser {
        // Favourites are read from the user's folder: pointed at one of these tests' own. Emptied once,
        // since the tests run side by side; only one of them keeps favourites there.
        static ROOT: std::sync::Once = std::sync::Once::new();
        ROOT.call_once(|| {
            let root =
                std::env::temp_dir().join(format!("zonus-browser-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            unsafe { std::env::set_var("ZONUS_USER_PRESET_ROOT", &root) };
        });
        Browser::new(
            "fmsix",
            vec![
                preset("Tine Piano", &["piano", "warm"]),
                preset("Glass Bell", &["bell", "bright"]),
                preset("Slap Bass", &["bass", "tight"]),
                preset("Mystery", &[]),
            ],
            vec![preset("My Bass", &["bass"])],
        )
    }

    #[test]
    fn categories_are_the_families_there_are_presets_in() {
        let b = browser();
        let titles: Vec<String> = b.categories().iter().map(Category::title).collect();
        assert_eq!(
            titles,
            [
                "All",
                "Favourites",
                "Piano / Keys",
                "Bell / Mallet",
                "Bass",
                "User"
            ]
        );
    }

    #[test]
    fn a_category_and_a_search_narrow_the_list_together() {
        let b = browser();
        let names = |c: &Category, s: &str| {
            b.filter(c, s)
                .into_iter()
                .map(|i| b.entries[i].info.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&Category::All, "").len(), 5);
        assert_eq!(
            names(&Category::Family("bass"), ""),
            ["Slap Bass", "My Bass"]
        );
        assert_eq!(names(&Category::Family("bass"), "my"), ["My Bass"]);
        assert_eq!(
            names(&Category::All, "WARM piano"),
            ["Tine Piano"],
            "any case, every word, names and tags"
        );
        assert_eq!(names(&Category::User, ""), ["My Bass"]);
        assert!(names(&Category::All, "nothing like this").is_empty());
    }

    #[test]
    fn favourites_are_kept_in_a_file_and_found_again() {
        let mut b = browser();
        b.toggle_favourite("Glass Bell");
        let names: Vec<String> = b
            .filter(&Category::Favourites, "")
            .into_iter()
            .map(|i| b.entries[i].info.name.clone())
            .collect();
        assert_eq!(names, ["Glass Bell"]);
        assert_eq!(
            read_favourites("fmsix"),
            ["Glass Bell"],
            "written to its file"
        );
        b.toggle_favourite("Glass Bell");
        assert!(
            b.filter(&Category::Favourites, "").is_empty() && read_favourites("fmsix").is_empty()
        );
    }

    #[test]
    fn previous_and_next_wrap_within_what_is_shown() {
        let shown = [2usize, 5, 7];
        assert_eq!(Browser::step(&shown, Some(5), true), Some(7));
        assert_eq!(
            Browser::step(&shown, Some(7), true),
            Some(2),
            "past the end it wraps"
        );
        assert_eq!(Browser::step(&shown, Some(2), false), Some(7));
        assert_eq!(
            Browser::step(&shown, Some(99), true),
            Some(2),
            "a preset not shown starts from the first"
        );
        assert_eq!(Browser::step(&[], Some(1), true), None);
    }
}

//! The Browser's Files tab (C++ `FilesBrowser`): navigate the disk, list a folder's audio and MIDI
//! files under its folders, pin favourite folders to the places bar, reopen where it was left, and
//! bring audio in by a drag or a double click. The last folder and the favourites are `ui.json`'s
//! (`browser_last_folder`, `browser_favorites`); this hands them back for the caller to keep.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::import_flow::is_importable_file;

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
}

/// A button of the places bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub label: String,
    pub path: PathBuf,
    /// A pinned folder, which a right click unpins.
    pub favourite: bool,
}

impl Place {
    pub fn new(label: &str, path: &Path, favourite: bool) -> Self {
        Self {
            label: label.to_string(),
            path: path.to_path_buf(),
            favourite,
        }
    }
}

pub struct FilesBrowser {
    folder: PathBuf,
    entries: Vec<FileEntry>,
    selected: BTreeSet<usize>,
    /// Where a shift-click's range starts.
    anchor: Option<usize>,
    /// The folder is being read elsewhere (`begin_folder`): its rows come with `apply_listing`.
    loading: bool,
}

impl FilesBrowser {
    /// At `last` if it is still a folder, else at `home`.
    pub fn new(home: &Path, last: &Path) -> Self {
        let start = if last.is_dir() { last } else { home };
        let mut b = Self {
            folder: start.to_path_buf(),
            entries: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            loading: false,
        };
        b.rescan();
        b
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }

    /// `folder` shown; false when it is not one.
    pub fn set_folder(&mut self, folder: &Path) -> bool {
        if !folder.is_dir() {
            return false;
        }
        self.folder = folder.to_path_buf();
        self.rescan();
        true
    }

    pub fn can_go_up(&self) -> bool {
        self.folder.parent().is_some_and(Path::is_dir)
    }

    pub fn go_up(&mut self) -> bool {
        match self.folder.parent().map(Path::to_path_buf) {
            Some(p) => self.set_folder(&p),
            None => false,
        }
    }

    /// The folder read again: its folders first, then the files the app imports, A to Z ignoring
    /// case; hidden ones left out.
    pub fn rescan(&mut self) {
        let entries = read_folder(&self.folder);
        let folder = self.folder.clone();
        self.apply_listing(&folder, entries);
    }

    /// `folder` shown, its rows to come from a read off the UI thread (C++ read it on a thread of
    /// its own, so a large or a network folder fills in rather than freezing the app); false when
    /// it is not a folder.
    pub fn begin_folder(&mut self, folder: &Path) -> bool {
        if !folder.is_dir() {
            return false;
        }
        self.folder = folder.to_path_buf();
        self.entries.clear();
        self.selected.clear();
        self.anchor = None;
        self.loading = true;
        true
    }

    /// The folder is waiting for its rows.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// The rows read of `folder`; ignored when the browser has moved on since.
    pub fn apply_listing(&mut self, folder: &Path, entries: Vec<FileEntry>) {
        if folder != self.folder {
            return;
        }
        self.selected.clear();
        self.anchor = None;
        self.entries = entries;
        self.loading = false;
    }

    /// A click on `row`: alone, added or taken away (`toggle`, ⌘), or the range from the last
    /// click (`range`, ⇧).
    pub fn select(&mut self, row: usize, toggle: bool, range: bool) {
        if row >= self.entries.len() {
            return;
        }
        match (range, self.anchor) {
            (true, Some(a)) => {
                self.selected = (a.min(row)..=a.max(row)).collect();
                return;
            }
            _ if toggle => {
                if !self.selected.remove(&row) {
                    self.selected.insert(row);
                }
            }
            _ => self.selected = BTreeSet::from([row]),
        }
        self.anchor = Some(row);
    }

    pub fn is_selected(&self, row: usize) -> bool {
        self.selected.contains(&row)
    }

    /// The selected files, folders left out: what a drag carries and a double click imports.
    pub fn selected_files(&self) -> Vec<PathBuf> {
        self.selected
            .iter()
            .filter_map(|r| self.entries.get(*r))
            .filter(|e| !e.is_dir)
            .map(|e| e.path.clone())
            .collect()
    }

    /// A double click on `row`: a folder is entered, a file imports the selection (returned).
    pub fn activate(&mut self, row: usize) -> Vec<PathBuf> {
        let Some(e) = self.entries.get(row).cloned() else {
            return Vec::new();
        };
        if e.is_dir {
            self.begin_folder(&e.path);
            return Vec::new();
        }
        if !self.selected.contains(&row) {
            self.select(row, false, false);
        }
        self.selected_files()
    }

    /// The file the selection's first row is, to audition.
    pub fn audition_path(&self) -> Option<PathBuf> {
        let e = self.entries.get(*self.selected.first()?)?;
        (!e.is_dir).then(|| e.path.clone())
    }

    /// The favourites with the current folder pinned, once.
    pub fn pin_current(&self, favourites: &[String]) -> Vec<String> {
        let current = self.folder.to_string_lossy().to_string();
        let mut out = favourites.to_vec();
        if !current.is_empty() && !out.contains(&current) {
            out.push(current);
        }
        out
    }

    /// The favourites without `folder`.
    pub fn unpin(favourites: &[String], folder: &Path) -> Vec<String> {
        let gone = folder.to_string_lossy();
        favourites
            .iter()
            .filter(|f| f.as_str() != gone)
            .cloned()
            .collect()
    }

    /// The places bar: Home, Desktop, Downloads and Music where they exist, then the favourites,
    /// each named by its folder.
    pub fn places(home: &Path, favourites: &[String]) -> Vec<Place> {
        let mut out: Vec<Place> = [
            ("Home", home.to_path_buf()),
            ("Desktop", home.join("Desktop")),
            ("Downloads", home.join("Downloads")),
            ("Music", home.join("Music")),
        ]
        .into_iter()
        .filter(|(_, p)| p.is_dir())
        .map(|(l, p)| Place::new(l, &p, false))
        .collect();
        for f in favourites {
            let p = PathBuf::from(f);
            let label = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| f.clone());
            out.push(Place::new(&label, &p, true));
        }
        out
    }
}

/// A folder's rows: its folders first, then the files the app imports, A to Z ignoring case;
/// hidden ones left out. Any thread.
pub fn read_folder(folder: &Path) -> Vec<FileEntry> {
    let mut entries: Vec<FileEntry> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                return None;
            }
            let is_dir = path.is_dir();
            (is_dir || is_importable_file(&path)).then_some(FileEntry { path, name, is_dir })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries
}

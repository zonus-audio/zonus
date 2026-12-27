//! The Browser panel, wired (C++ `BrowserPanel` in `MainComponent`): the Files tab over the disk,
//! the Project Media tab over the project's pool, their double clicks importing at the playhead
//! (`import_paths`, File > Import's way), their drags carrying files as Finder's do. The models are
//! `zonus-app-core`'s `files_browser` and `media_browser`; the last folder and the favourites are
//! `ui.json`'s.

use std::path::PathBuf;

use zonus_app_core::files_browser::FilesBrowser;
use zonus_app_core::keymap_defaults::role;
use zonus_app_core::media_browser::{MediaBrowser, MediaChoice};
use zonus_app_ui::browser_list::{BrowserListAction, ListRow, RowMark};
use zonus_app_ui::browser_view::{BrowserAction, BrowserPanel, FilesScene, MEDIA_TAB, PRESETS_TAB};
use zonus_app_ui::convert;
use zonus_box::HistoryMark;
use zonus_ui::Ui;

use super::super::{Host, ZonusApp};

/// The Browser's models, made when it is first shown.
#[derive(Default)]
pub struct BrowserState {
    files: Option<FilesBrowser>,
    media: MediaBrowser,
    /// The media row whose menu is open.
    menu_row: Option<usize>,
    /// The project's history the media pool was last read at.
    media_mark: Option<HistoryMark>,
    /// The Files tab's folder being read on a thread: which folder, and its rows when done.
    listing: Option<(
        PathBuf,
        std::sync::mpsc::Receiver<Vec<zonus_app_core::files_browser::FileEntry>>,
    )>,
}

impl BrowserState {
    /// The Files tab's selected files.
    #[cfg(test)]
    pub fn files_selected(&self) -> Vec<PathBuf> {
        self.files
            .as_ref()
            .map(FilesBrowser::selected_files)
            .unwrap_or_default()
    }

    /// The Files tab's folder and the names it lists, while it is not waiting for them.
    #[cfg(test)]
    pub fn files_listed(&self) -> Option<(PathBuf, Vec<String>)> {
        let f = self.files.as_ref().filter(|f| !f.loading())?;
        let names = f.entries().iter().map(|e| e.name.clone()).collect();
        Some((f.folder().to_path_buf(), names))
    }

    /// The Files tab's selected file, to hear.
    pub fn files_audition_path(&self) -> Option<PathBuf> {
        self.files.as_ref()?.audition_path()
    }

    /// The Project Media tab's selected source, to hear.
    pub fn media_audition_path(&self) -> Option<PathBuf> {
        self.media.audition_path()
    }

    /// The Files tab at `folder`.
    #[cfg(test)]
    pub fn open_folder(&mut self, folder: &std::path::Path) {
        match &mut self.files {
            Some(f) => {
                f.set_folder(folder);
            }
            None => self.files = Some(FilesBrowser::new(&home(), folder)),
        }
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

impl ZonusApp {
    pub(super) fn browser_view(&self) -> Option<&BrowserPanel> {
        self.views[self.main_view()?].1.browser.as_ref()
    }

    /// The Browser shows its models: made on first sight, the pool read again when the project
    /// changed.
    pub(crate) fn show_browser(&mut self, ui: &mut Ui) {
        if self.browser_view().is_none() {
            return;
        }
        let last = PathBuf::from(&self.model.settings.browser_last_folder);
        let files = self
            .fx
            .browser
            .files
            .get_or_insert_with(|| FilesBrowser::new(&home(), &last));
        let file_rows: Vec<ListRow> = files
            .entries()
            .iter()
            .map(|e| ListRow {
                text: e.name.clone(),
                badge: None,
                mark: if e.is_dir {
                    RowMark::Folder
                } else {
                    RowMark::File
                },
                dim: false,
            })
            .collect();
        let chosen: Vec<usize> = (0..files.entries().len())
            .filter(|r| files.is_selected(*r))
            .collect();
        let drag = Some(files.selected_files());
        let folder = files.folder().to_string_lossy().to_string();
        let up = files.can_go_up();
        let places = FilesBrowser::places(&home(), &self.model.settings.browser_favorites);
        let mark = self.session.project.graph().history_mark();
        let media = &mut self.fx.browser.media;
        if self.fx.browser.media_mark != Some(mark) {
            self.fx.browser.media_mark = Some(mark);
            media.refresh(&self.session.project);
        }
        let media_rows: Vec<ListRow> = media
            .rows()
            .iter()
            .map(|r| ListRow {
                text: r.name.clone(),
                badge: Some(MediaBrowser::badge(r)),
                mark: RowMark::None,
                dim: r.missing || r.usage_count == 0,
            })
            .collect();
        let media_chosen: Vec<usize> = media.selected().into_iter().collect();
        let media_empty = media.empty_hint();
        let media_drag = media.drag_path().map(|p| vec![p]);
        let Some(view) = self.browser_view() else {
            return;
        };
        view.show_files(
            ui,
            FilesScene {
                places,
                folder,
                can_go_up: up,
                rows: file_rows,
                selected: chosen,
                drag,
            },
        );
        view.show_media(ui, media_rows, media_chosen, media_empty, media_drag);
        self.show_presets_tab(ui);
    }

    /// The last folder and the favourites kept in `ui.json`.
    fn keep_browser_settings(&mut self) {
        if let Some(f) = &self.fx.browser.files {
            self.model.settings.browser_last_folder = f.folder().to_string_lossy().to_string();
        }
        if let Some(dir) = self.model.dir.clone()
            && let Err(e) = self.model.settings.save(&dir)
        {
            eprintln!("zonus: the Browser's folders were not saved: {e}");
        }
    }

    pub(crate) fn browser_event(&mut self, host: &mut dyn Host, a: BrowserAction) {
        let home = home();
        let Some(files) = self.fx.browser.files.as_mut() else {
            return;
        };
        let mut import = Vec::new();
        let mut moved = false;
        let mut media_chosen = false;
        let mut files_chosen = false;
        match a {
            BrowserAction::Presets(p) => {
                self.presets_event(host, p);
                return;
            }
            BrowserAction::Audition(a) => {
                self.audition_event(host.ui(), a);
                return;
            }
            BrowserAction::Tab(t) => {
                if let Some(v) = self.browser_view() {
                    v.tab_shown(host.ui(), t);
                }
                if t == MEDIA_TAB {
                    self.fx.browser.media_mark = None;
                }
                if t == PRESETS_TAB {
                    self.refill_presets();
                }
            }
            BrowserAction::Place(i) => {
                let places = FilesBrowser::places(&home, &self.model.settings.browser_favorites);
                if let Some(p) = places.get(i) {
                    moved = files.begin_folder(&p.path);
                }
            }
            BrowserAction::Unpin(i) => {
                let places = FilesBrowser::places(&home, &self.model.settings.browser_favorites);
                if let Some(p) = places.get(i) {
                    self.model.settings.browser_favorites =
                        FilesBrowser::unpin(&self.model.settings.browser_favorites, &p.path);
                    moved = true;
                }
            }
            BrowserAction::Pin => {
                self.model.settings.browser_favorites =
                    files.pin_current(&self.model.settings.browser_favorites);
                moved = true;
            }
            BrowserAction::Up => {
                let up = files.folder().parent().map(std::path::Path::to_path_buf);
                moved = up.is_some_and(|p| files.begin_folder(&p));
            }
            BrowserAction::Refresh => {
                let here = files.folder().to_path_buf();
                files.begin_folder(&here);
            }
            BrowserAction::Files(l) => match l {
                BrowserListAction::Press { row, mods } => {
                    files_chosen = true;
                    let held = zonus_app_core::gestures::Held::new(
                        &self.model.keymap,
                        convert::mods(&mods),
                    );
                    files.select(
                        row,
                        held.is(role::SELECT_TOGGLE),
                        held.is(role::SELECT_RANGE),
                    );
                }
                BrowserListAction::Activate(row) => {
                    let before = files.folder().to_path_buf();
                    import = files.activate(row);
                    moved = files.folder() != before;
                }
                _ => {}
            },
            BrowserAction::Media(l) => {
                media_chosen = matches!(
                    l,
                    BrowserListAction::Press { .. } | BrowserListAction::Menu { .. }
                );
                let media = &mut self.fx.browser.media;
                match l {
                    BrowserListAction::Press { row, .. } => media.select(row),
                    BrowserListAction::Activate(row) => {
                        import = media.activate(row).into_iter().collect();
                    }
                    BrowserListAction::Menu { row, at } => {
                        media.select(row);
                        let rows = media.row_menu(row);
                        self.fx.browser.menu_row = Some(row);
                        if let Some(v) = self.browser_view() {
                            let list = v.media_list();
                            v.show_row_menu(host.ui(), list, &rows, at);
                        }
                    }
                    BrowserListAction::Chosen(id) => self.media_choice(host, id),
                    BrowserListAction::NameClicked(_) => {}
                }
            }
        }
        if moved {
            self.keep_browser_settings();
        }
        // A file chosen in either tab shows its waveform at once.
        if media_chosen {
            let source = self.fx.browser.media_audition_path();
            self.show_chosen_file(host.ui(), source);
        } else if files_chosen {
            let source = self.fx.browser.files_audition_path();
            self.show_chosen_file(host.ui(), source);
        }
        self.read_folder_if_asked();
        if !import.is_empty() {
            self.import_paths(host, &import);
        }
        self.show_browser(host.ui());
    }

    /// The Files tab's folder read on a thread when it waits for its rows.
    fn read_folder_if_asked(&mut self) {
        let Some(files) = self.fx.browser.files.as_ref().filter(|f| f.loading()) else {
            return;
        };
        let folder = files.folder().to_path_buf();
        if self
            .fx
            .browser
            .listing
            .as_ref()
            .is_some_and(|(f, _)| *f == folder)
        {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let read = folder.clone();
        std::thread::spawn(move || {
            let _ = tx.send(zonus_app_core::files_browser::read_folder(&read));
        });
        self.fx.browser.listing = Some((folder, rx));
    }

    /// A folder read: its rows shown. When to ask again, while it reads.
    pub(crate) fn poll_folder_listing(
        &mut self,
        ui: &mut Ui,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        let (folder, rx) = self.fx.browser.listing.as_ref()?;
        let entries = match rx.try_recv() {
            Ok(e) => e,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                return Some(now + std::time::Duration::from_millis(30));
            }
            Err(_) => Vec::new(),
        };
        let folder = folder.clone();
        self.fx.browser.listing = None;
        if let Some(f) = self.fx.browser.files.as_mut() {
            f.apply_listing(&folder, entries);
        }
        self.show_browser(ui);
        None
    }

    fn media_choice(&mut self, host: &mut dyn Host, id: u32) {
        let Some(row) = self.fx.browser.menu_row.take() else {
            return;
        };
        let p = &mut self.session.project;
        match self.fx.browser.media.row_choice(p, row, id) {
            Some(MediaChoice::Reveal(path)) => {
                if let Err(e) = host.reveal(&path) {
                    self.status(host.ui(), &e);
                }
            }
            Some(MediaChoice::SelectClips(ids)) => {
                self.view.select_clips(ids);
                self.refresh_arrangement(host.ui());
            }
            Some(MediaChoice::Remove) => {
                if self.fx.browser.media.remove(p, row) {
                    self.fx_edited(host.ui());
                }
            }
            None => {}
        }
    }
}

impl ZonusApp {
    /// The Browser list that has the keyboard, in any window (Files, Project Media, Presets, Get
    /// JSFX Effects).
    pub(crate) fn focused_list(&self, ui: &Ui) -> Option<zonus_ui::WidgetId> {
        ui.windows().filter_map(|w| ui.focused(w)).find(|id| {
            ui.widget::<zonus_app_ui::browser_list::BrowserList>(*id)
                .is_some()
        })
    }

    /// A `browserList` action on the focused list: its selection moved or used.
    pub(crate) fn list_key_action(&mut self, ui: &mut Ui, id: &str) -> bool {
        use zonus_app_core::keymap_defaults as k;
        use zonus_app_ui::browser_list::{BrowserList, ListNav};
        let nav = match id {
            k::LIST_UP => ListNav::Up,
            k::LIST_DOWN => ListNav::Down,
            k::LIST_PAGE_UP => ListNav::PageUp,
            k::LIST_PAGE_DOWN => ListNav::PageDown,
            k::LIST_FIRST => ListNav::First,
            k::LIST_LAST => ListNav::Last,
            k::LIST_OPEN => ListNav::Activate,
            _ => return false,
        };
        let Some(list) = self.focused_list(ui) else {
            return false;
        };
        ui.with_widget::<BrowserList, _>(list, |l, ctx| l.navigate(ctx, nav));
        true
    }
}

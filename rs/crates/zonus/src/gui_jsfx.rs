//! Plug-in > Get JSFX Effects..., wired (C++ `MainComponent::openJsfxBrowser` and
//! `JsfxBrowserComponent`'s fetch and install): its window, a repository's index fetched and an
//! effect installed on a thread of their own, then a scan of what is new so it can be inserted.
//! Both run behind a progress window that shows only when they are slow (C++
//! `runWithDeferredProgress`): "Fetching <repository>..." without Cancel, "Installing ..." with
//! one, heard between packages so none is left half written.
//! Downloads go through the system's `curl`: the workspace has no HTTP client,
//! and every platform the app runs on ships one.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use zonus_app_core::jsfx_repository::{
    self as repo, BatchResult, Index, Repository, batch_text, install_all, parse_index,
};
use zonus_app_core::keymap_defaults::role;
use zonus_app_ui::browser_list::{BrowserListAction, ListRow, RowMark};
use zonus_app_ui::jsfx_browser_view::{self as view, JsfxAction, JsfxBrowserView};
use zonus_ui::{Size, Ui, WindowKey};
use zonus_ui_winit::WindowSpec;

use super::super::export::ThreadProgress;
use super::super::{Host, ZonusApp};

const POLL: Duration = Duration::from_millis(150);

enum Job {
    Fetch(Receiver<Result<String, String>>, String, ThreadProgress),
    Install(Receiver<Installing>, usize, PathBuf, ThreadProgress),
}

/// What an install's thread says.
enum Installing {
    Progress(f64),
    Done(BatchResult),
}

type FetchText = fn(&str) -> Result<String, String>;
type Download = fn(&str, &Path) -> Result<(), String>;

pub struct JsfxState {
    window: Option<(WindowKey, JsfxBrowserView)>,
    repos: Vec<Repository>,
    chosen: usize,
    index: Index,
    filter: String,
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    job: Option<Job>,
    /// The prompt asking for a repository's address.
    prompt: Option<zonus_ui::WidgetId>,
    open_asked: bool,
    /// The network: `curl`, or a test's stand-ins.
    fetch: FetchText,
    download: Download,
    /// Where effects install: the Zonus folder the JSFX format searches, or a test's.
    folder: Option<PathBuf>,
}

impl Default for JsfxState {
    fn default() -> Self {
        Self {
            window: None,
            repos: Vec::new(),
            chosen: 0,
            index: Index::default(),
            filter: String::new(),
            visible: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            job: None,
            prompt: None,
            open_asked: false,
            fetch: fetch_text,
            download,
            folder: None,
        }
    }
}

impl JsfxState {
    /// The network replaced, and effects installed into `folder`.
    #[cfg(test)]
    pub fn offline(&mut self, fetch: FetchText, download: Download, folder: PathBuf) {
        (self.fetch, self.download, self.folder) = (fetch, download, Some(folder));
    }

    #[cfg(test)]
    pub fn window(&self) -> Option<WindowKey> {
        self.window.as_ref().map(|(w, _)| *w)
    }

    #[cfg(test)]
    pub fn list(&self) -> Option<zonus_ui::WidgetId> {
        self.window.as_ref().map(|(_, v)| v.list())
    }
}

/// `url` downloaded into `dest` (folders made), through a temporary file renamed into place.
fn download(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("download");
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "60", "-o"])
        .arg(&tmp)
        .arg(url)
        .output()
        .map_err(|e| format!("curl did not run: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Could not reach {url}"));
    }
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

/// An index's text.
fn fetch_text(url: &str) -> Result<String, String> {
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "30", url])
        .output()
        .map_err(|e| format!("curl did not run: {e}"))?;
    if !out.status.success() {
        return Err(format!("Could not reach {url}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Where installed effects go: the Zonus folder the JSFX format already searches.
fn effects_folder() -> PathBuf {
    zonus_plugin_host::jsfx::default_search_paths()
        .into_iter()
        .find(|p| p.components().any(|c| c.as_os_str() == "Zonus"))
        .unwrap_or_else(|| std::env::temp_dir().join("Zonus/Effects"))
}

impl ZonusApp {
    /// Plug-in > Get JSFX Effects...: its window, opened once (after the batch, with the host).
    pub(crate) fn request_jsfx_browser(&mut self) {
        self.fx.jsfx.open_asked = true;
    }

    pub(crate) fn open_requested_jsfx(&mut self, host: &mut dyn Host) {
        if !std::mem::take(&mut self.fx.jsfx.open_asked) {
            return;
        }
        // A window its own close button put away is forgotten here.
        if let Some((w, _)) = &self.fx.jsfx.window
            && host.ui().root(*w).is_none()
        {
            self.fx.jsfx.window = None;
        }
        if self.fx.jsfx.window.is_some() {
            return;
        }
        let (w, h) = view::SIZE;
        let Some(win) = host.open_window(WindowSpec::new(view::TITLE, Size::new(w, h))) else {
            return;
        };
        let Some(root) = host.ui().root(win) else {
            return;
        };
        let Some(v) = JsfxBrowserView::build(host.ui(), root) else {
            host.close_window(win);
            return;
        };
        self.fx.jsfx.window = Some((win, v));
        self.jsfx_repositories(host.ui());
        self.jsfx_fetch();
    }

    fn jsfx_repositories(&mut self, ui: &mut Ui) {
        let s = &mut self.fx.jsfx;
        s.repos = repo::repositories(&self.model.settings.jsfx_repositories);
        s.chosen = s.chosen.min(s.repos.len().saturating_sub(1));
        let names: Vec<String> = s.repos.iter().map(|r| r.name.clone()).collect();
        let removable = s.repos.get(s.chosen).is_some_and(|r| !r.built_in);
        if let Some((_, v)) = &s.window {
            v.show_repositories(ui, &names, s.chosen, removable);
        }
    }

    fn jsfx_fetch(&mut self) {
        let s = &mut self.fx.jsfx;
        let Some(r) = s.repos.get(s.chosen).cloned() else {
            return;
        };
        s.index = Index::default();
        s.selected.clear();
        let (tx, rx) = channel();
        let url = r.url.clone();
        let fetch = s.fetch;
        std::thread::spawn(move || {
            let _ = tx.send(fetch(&url));
        });
        let mut run = ThreadProgress::with_cancel(&format!("Fetching {}\u{2026}", r.name), false);
        run.progress.set_progress(0.2);
        s.job = Some(Job::Fetch(rx, r.name, run));
    }

    fn jsfx_show(&mut self, ui: &mut Ui, status: Option<&str>) {
        let s = &mut self.fx.jsfx;
        s.visible = repo::filter(&s.index, &s.filter);
        let rows: Vec<ListRow> = s
            .visible
            .iter()
            .map(|&i| {
                let p = &s.index.packages[i];
                ListRow {
                    text: p.title().to_string(),
                    badge: Some(format!(
                        "{} \u{b7} {} \u{b7} {}",
                        p.category, p.author, p.version
                    )),
                    mark: RowMark::None,
                    dim: false,
                }
            })
            .collect();
        let selected: Vec<usize> = s
            .visible
            .iter()
            .enumerate()
            .filter(|(_, i)| s.selected.contains(i))
            .map(|(r, _)| r)
            .collect();
        if let Some((_, v)) = &s.window {
            v.show_rows(ui, rows, selected);
            if let Some(t) = status {
                v.set_status(ui, t);
            }
        }
    }

    /// An action of the window's, or of its prompt; whether `action` was one.
    pub(crate) fn jsfx_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        if self.fx.jsfx.prompt == Some(action.source)
            && let Some(p) = action.get::<zonus_ui::PromptAction>()
        {
            self.fx.jsfx.prompt = None;
            if let zonus_ui::PromptAction::Committed(url) = p {
                self.model.settings.jsfx_repositories =
                    repo::add_repository(&self.model.settings.jsfx_repositories, "", url);
                self.keep_jsfx_settings();
                self.jsfx_repositories(ui);
                self.fx.jsfx.chosen = self.fx.jsfx.repos.len().saturating_sub(1);
                self.jsfx_repositories(ui);
                self.jsfx_fetch();
            }
            return true;
        }
        let Some(a) = self
            .fx
            .jsfx
            .window
            .as_ref()
            .and_then(|(_, v)| v.on_action(action))
        else {
            return false;
        };
        match a {
            JsfxAction::Repository(i) => {
                self.fx.jsfx.chosen = i;
                self.jsfx_repositories(ui);
                self.jsfx_fetch();
            }
            JsfxAction::Fetch => self.jsfx_fetch(),
            JsfxAction::Add => {
                let Some(owner) = self.fx.jsfx.window.as_ref().map(|(_, v)| v.add_button()) else {
                    return true;
                };
                let prompt = zonus_ui::Prompt::new(
                    "Add a JSFX repository",
                    "The address of a ReaPack index.xml",
                    "",
                );
                let at = ui.rect(owner).unwrap_or_default();
                self.fx.jsfx.prompt = ui.open_popup(owner, prompt, at, zonus_ui::Placement::Below);
            }
            JsfxAction::Remove => {
                let s = &self.fx.jsfx;
                if let Some(r) = s.repos.get(s.chosen).filter(|r| !r.built_in) {
                    self.model.settings.jsfx_repositories =
                        repo::remove_repository(&self.model.settings.jsfx_repositories, &r.url);
                    self.keep_jsfx_settings();
                    self.fx.jsfx.chosen = 0;
                    self.jsfx_repositories(ui);
                    self.jsfx_fetch();
                }
            }
            JsfxAction::Filter(t) => {
                self.fx.jsfx.filter = t;
                self.jsfx_show(ui, None);
            }
            JsfxAction::List(BrowserListAction::Press { row, mods }) => {
                let held = self.held(zonus_app_ui::convert::mods(&mods));
                let (range, toggle) = (held.is(role::SELECT_RANGE), held.is(role::SELECT_TOGGLE));
                let s = &mut self.fx.jsfx;
                let Some(&i) = s.visible.get(row) else {
                    return true;
                };
                if range && let Some(a) = s.anchor {
                    let (lo, hi) = (a.min(row), a.max(row));
                    s.selected = s.visible[lo..=hi.min(s.visible.len() - 1)]
                        .iter()
                        .copied()
                        .collect();
                } else if toggle {
                    if !s.selected.remove(&i) {
                        s.selected.insert(i);
                    }
                    s.anchor = Some(row);
                } else {
                    s.selected = BTreeSet::from([i]);
                    s.anchor = Some(row);
                }
                self.jsfx_show(ui, None);
            }
            JsfxAction::List(BrowserListAction::Activate(_)) | JsfxAction::Install => {
                self.jsfx_install(ui);
            }
            JsfxAction::List(_) => {}
            JsfxAction::SelectAll => {
                // What the filter left, not the whole index.
                let s = &mut self.fx.jsfx;
                s.selected = s.visible.iter().copied().collect();
                let n = s.selected.len();
                self.jsfx_show(ui, Some(&format!("{n} selected")));
            }
        }
        true
    }

    fn jsfx_install(&mut self, ui: &mut Ui) {
        let s = &mut self.fx.jsfx;
        let chosen: Vec<_> = s
            .selected
            .iter()
            .filter_map(|&i| s.index.packages.get(i).cloned())
            .collect();
        if chosen.is_empty() {
            self.jsfx_show(ui, Some("Select one or more effects first."));
            return;
        }
        let dest = s.folder.clone().unwrap_or_else(effects_folder);
        let (tx, rx) = channel();
        let n = chosen.len();
        let to = dest.clone();
        let download = s.download;
        let title = match chosen.as_slice() {
            [one] => format!("Installing {}\u{2026}", one.name),
            _ => format!("Installing {n} effects\u{2026}"),
        };
        let run = ThreadProgress::new(&title);
        let stop = run.flag();
        std::thread::spawn(move || {
            let said = tx.clone();
            let r = install_all(
                &chosen,
                &to,
                &download,
                &|| stop.load(std::sync::atomic::Ordering::Relaxed),
                &|f| {
                    let _ = said.send(Installing::Progress(f));
                },
            );
            let _ = tx.send(Installing::Done(r));
        });
        s.job = Some(Job::Install(rx, n, dest, run));
        let text = format!("Installing {n} effect(s)\u{2026}");
        self.jsfx_show(ui, Some(&text));
    }

    fn keep_jsfx_settings(&self) {
        if let Some(dir) = self.model.dir.clone()
            && let Err(e) = self.model.settings.save(&dir)
        {
            eprintln!("zonus: the JSFX repositories were not saved: {e}");
        }
    }

    /// The running fetch's or install's progress window up now, as a slow one's comes up; which.
    #[cfg(test)]
    pub(crate) fn show_jsfx_progress(&mut self, host: &mut dyn Host) -> Option<WindowKey> {
        let run = match self.fx.jsfx.job.as_mut()? {
            Job::Fetch(.., run) | Job::Install(.., run) => run,
        };
        run.show_now(host);
        run.window()
    }

    /// Cancel in an install's progress window; whether `action` was it.
    pub(crate) fn jsfx_progress_action(&mut self, action: &zonus_ui::Action) -> bool {
        match &mut self.fx.jsfx.job {
            Some(Job::Install(.., run)) => run.cancel_pressed(action),
            _ => false,
        }
    }

    /// A fetch or an install that finished; their windows kept while they run.
    pub(crate) fn poll_jsfx(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        let job = self.fx.jsfx.job.take()?;
        match job {
            Job::Fetch(rx, name, mut run) => match rx.try_recv() {
                Ok(done) => {
                    run.close(host);
                    self.jsfx_fetched(host.ui(), done, name);
                    None
                }
                Err(_) => {
                    run.keep(host);
                    self.fx.jsfx.job = Some(Job::Fetch(rx, name, run));
                    Some(now + POLL)
                }
            },
            Job::Install(rx, n, dest, mut run) => {
                let mut done = None;
                while let Ok(m) = rx.try_recv() {
                    match m {
                        Installing::Progress(f) => run.progress.set_progress(f),
                        Installing::Done(r) => done = Some(r),
                    }
                }
                let Some(result) = done else {
                    run.keep(host);
                    self.fx.jsfx.job = Some(Job::Install(rx, n, dest, run));
                    return Some(now + POLL);
                };
                run.close(host);
                let mut text = batch_text(&result, n, &dest);
                if run.cancelled() {
                    text.push_str(" (cancelled)");
                }
                self.jsfx_show(host.ui(), Some(&text));
                if result.installed > 0 {
                    // What landed is a plug-in: scanned, so the browser offers it.
                    self.scan_new_plugins();
                }
                None
            }
        }
    }

    /// A repository's index arrived, or did not.
    fn jsfx_fetched(&mut self, ui: &mut Ui, done: Result<String, String>, name: String) {
        let said = match done {
            Ok(text) => match parse_index(&text) {
                Some(index) => {
                    let n = index.packages.len();
                    let shown = if index.name.is_empty() {
                        name
                    } else {
                        index.name.clone()
                    };
                    self.fx.jsfx.index = index;
                    format!("{n} effect(s) in {shown}")
                }
                None => format!("{name} did not answer with a ReaPack index."),
            },
            Err(e) => e,
        };
        self.jsfx_show(ui, Some(&said));
    }
}

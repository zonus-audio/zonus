//! Recovery after a crash (docs/crash-recovery-design.md): while the open project has unsaved
//! changes its state is written beside the settings a moment after each edit, and thrown away once
//! the project is saved or let go. What a run of the app that ended without doing either left
//! behind is listed in File > Recover Unsaved.
//!
//! The message thread only takes the snapshot (shared values, no text); a thread of its own turns it
//! into JSON and writes it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use zonus_box::{GraphSnapshot, Uuid};
use zonus_model::recovery::{self as store, Entry, State, StateInfo};

use crate::session::{ChangeMark, Session};

/// A state is written this long after the last edit...
pub const QUIET: Duration = Duration::from_secs(2);
/// ...or this long after the first one not yet written, while the edits keep coming.
pub const AT_MOST: Duration = Duration::from_secs(10);
/// When to look again while the state before is still being written.
const BUSY_POLL: Duration = Duration::from_millis(250);

/// The menu ids: a state at `RECOVER_BASE + index`, and Discard All.
pub const RECOVER_BASE: u32 = 0xFFFE_8000;
pub const RECOVER_DISCARD: u32 = 0xFFFE_8FF0;
/// How many states the menu lists.
pub const MAX_LISTED: usize = 20;

/// The item a menu id chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryChoice {
    Open(usize),
    DiscardAll,
}

pub fn choice_of(id: u32) -> Option<RecoveryChoice> {
    if id == RECOVER_DISCARD {
        return Some(RecoveryChoice::DiscardAll);
    }
    let i = id.checked_sub(RECOVER_BASE)? as usize;
    (i < MAX_LISTED).then_some(RecoveryChoice::Open(i))
}

/// How long before `now_ms` a state was written, in words.
pub fn age(written_ms: i64, now_ms: i64) -> String {
    let count = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match (now_ms - written_ms).max(0) / 60_000 {
        0 => "less than a minute ago".into(),
        m @ 1..60 => count(m, "minute"),
        m @ 60..1440 => count(m / 60, "hour"),
        m => count(m / 1440, "day"),
    }
}

/// A state's row: the project's name, the folder it is in (as Open Recent tells two of one name
/// apart), and its age.
pub fn label(state: &State, now_ms: i64) -> String {
    let folder = (state.info.path.as_deref())
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .map_or_else(
            || "never saved".into(),
            |f| f.to_string_lossy().into_owned(),
        );
    format!(
        "{}   \u{2014}  {folder}  \u{2014}  {}",
        state.info.name,
        age(state.written_ms, now_ms)
    )
}

pub fn now_ms() -> i64 {
    store::unix_ms(SystemTime::now())
}

/// The newest state of each entry, newest first: one per project that was open.
pub fn newest_of_each(states: &[State]) -> Vec<&State> {
    let mut out: Vec<&State> = Vec::new();
    for s in states {
        if !out.iter().any(|o| o.entry() == s.entry()) {
            out.push(s);
        }
    }
    out
}

enum Job {
    Write {
        entry: PathBuf,
        info: Box<StateInfo>,
        snapshot: GraphSnapshot,
        sample_rate: f64,
    },
    /// The entry's project was saved or let go.
    Remove(PathBuf),
}

/// The unsaved edit waiting to be written.
struct Pending {
    mark: ChangeMark,
    first: Instant,
    last: Instant,
}

/// The states of the open project, and of those before it that were lost.
pub struct Recovery {
    root: PathBuf,
    jobs: Option<Sender<Job>>,
    writer: Option<JoinHandle<()>>,
    writing: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
    /// The open project's entry, once a state of it was handed to the writer.
    entry: Option<PathBuf>,
    written: Option<ChangeMark>,
    pending: Option<Pending>,
    /// The state the open project was recovered from: it stays until that project is saved.
    recovered: Option<State>,
}

impl Recovery {
    /// On the settings folder `settings`; an error when the writer does not start.
    pub fn start(settings: &Path) -> std::io::Result<Self> {
        let root = store::root_in(settings);
        store::remove_empty_entries(&root);
        let (jobs, rx) = channel();
        let writing = Arc::new(AtomicBool::new(false));
        let failure = Arc::new(Mutex::new(None));
        let (busy, failed) = (writing.clone(), failure.clone());
        let writer = std::thread::Builder::new()
            .name("zonus recovery".into())
            .spawn(move || write_jobs(&rx, &busy, &failed))?;
        Ok(Self {
            root,
            jobs: Some(jobs),
            writer: Some(writer),
            writing,
            failure,
            entry: None,
            written: None,
            pending: None,
            recovered: None,
        })
    }

    /// Once an idle turn: hands the open project's state to the writer when it is due; when to look
    /// again while one is waiting.
    pub fn pump(&mut self, session: &Session, now: Instant) -> Option<Instant> {
        let mark = session.change_mark();
        if !session.is_dirty() || self.written == Some(mark) {
            self.pending = None;
            return None;
        }
        let p = self.pending.get_or_insert(Pending {
            mark,
            first: now,
            last: now,
        });
        if p.mark != mark {
            (p.mark, p.last) = (mark, now);
        }
        let due = (p.last + QUIET).min(p.first + AT_MOST);
        if now < due {
            return Some(due);
        }
        if self.writing.load(Ordering::Acquire) {
            return Some(now + BUSY_POLL);
        }
        let entry = self
            .entry
            .get_or_insert_with(|| self.root.join(Uuid::new_v4().simple().to_string()))
            .clone();
        self.writing.store(true, Ordering::Release);
        self.send(Job::Write {
            entry,
            info: Box::new(session.recovery_info()),
            snapshot: session.project.graph().snapshot(),
            sample_rate: session.project.sample_rate(),
        });
        self.written = Some(mark);
        self.pending = None;
        None
    }

    /// Why the last state was not written, once.
    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().ok()?.take()
    }

    /// The open project is on disk: its states go, and the ones it was recovered from.
    pub fn saved(&mut self) {
        self.drop_entry();
        if let Some(state) = self.recovered.take() {
            store::remove_up_to(&state);
        }
    }

    /// Another project is open now, or none: the person saved the last one or chose not to. A state
    /// it was recovered from stays: only a save or a discard takes that away.
    pub fn closed(&mut self) {
        self.drop_entry();
        self.recovered = None;
    }

    /// `session`, just opened, came from `state`, which already holds it as it is.
    pub fn opened_from(&mut self, state: State, session: &Session) {
        self.written = Some(session.change_mark());
        self.recovered = Some(state);
    }

    fn drop_entry(&mut self) {
        (self.written, self.pending) = (None, None);
        if let Some(entry) = self.entry.take() {
            self.send(Job::Remove(entry));
        }
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    /// The app ends as asked: the open project's states gone, and the writer done.
    pub fn finish(&mut self) {
        self.closed();
        self.jobs = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }

    /// What can be recovered, newest first.
    pub fn list(&self) -> Vec<State> {
        let mut states = store::recoverable(&self.root);
        states.retain(|s| Some(s.entry()) != self.entry.as_deref());
        states
    }

    /// The entries of `states` the person has not been told of yet; they have now.
    pub fn offer<'a>(&self, states: &'a [State]) -> Vec<&'a State> {
        let mut new = newest_of_each(states);
        new.retain(|s| !store::was_offered(s.entry()));
        for s in &new {
            store::set_offered(s.entry());
        }
        new
    }

    /// Whether a state other than the open project's own names `folder` as where its media or its
    /// unpacked archive is.
    pub fn needs(&self, folder: &Path) -> bool {
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let folder = real(folder);
        store::folders_in_use(&self.root, self.entry.as_deref())
            .iter()
            .any(|f| real(f) == folder)
    }

    /// Waits until everything handed to the writer is on disk.
    #[doc(hidden)]
    pub fn wait_written(&self) {
        while self.writing.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn write_jobs(jobs: &Receiver<Job>, writing: &AtomicBool, failure: &Mutex<Option<String>>) {
    let mut open: Option<(PathBuf, Entry)> = None;
    for job in jobs {
        match job {
            Job::Write {
                entry,
                info,
                snapshot,
                sample_rate,
            } => {
                let result = match open.take().filter(|(dir, _)| *dir == entry) {
                    Some(o) => Ok(o),
                    None => Entry::create(&entry).map(|e| (entry, e)),
                }
                .and_then(|o| {
                    let written = o.1.write(&info, &snapshot, sample_rate, now_ms());
                    open = Some(o);
                    written
                });
                if let (Err(e), Ok(mut f)) = (result, failure.lock()) {
                    *f = Some(e.to_string());
                }
                writing.store(false, Ordering::Release);
            }
            Job::Remove(entry) => match open.take() {
                Some((dir, held)) if dir == entry => held.remove(),
                other => {
                    open = other;
                    store::remove_entry(&entry);
                }
            },
        }
    }
}

//! What the project and its undo log (`project.history.json`) hold of a large device state.
//!
//! A device that publishes a new state without a parameter edit (an editor import or selection)
//! reaches the box through `snapshot_published_device_state`, a view property that records no undo
//! step. A create or a delete in the log carries the whole box, its state included, as the box is
//! when the log is written. These tests hold both facts and report the sizes they give for a
//! multi-megabyte state: `cargo test -p zonus-model --test model device_state_history:: -- --nocapture`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use zonus_model::plugin::{DeviceState, PluginRef};

use zonus_box::Uuid;
use zonus_model::bundle;
use zonus_model::project::{DeviceRuntime, Project, RunningState};
use zonus_model::schema::key;

const RATE: f64 = 48_000.0;

/// The state a cabinet with four selected 6 × 6 grids of 4,096 float frames would publish, once
/// encoded for the box: the responses base64 inside the XML blob, the blob base64 again.
const GRID_STATE_CHARS: usize = 4 * 36 * 4096 * 4 * 4 / 3 * 4 / 3;

#[derive(Debug, Clone, Default)]
struct Published(Rc<RefCell<DeviceState>>);

impl DeviceRuntime for Published {
    fn running_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        Some(RunningState {
            state: self.0.borrow().clone(),
            stand_in: false,
        })
    }

    fn whole_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        None
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("zonus-state-history-{tag}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A state that takes `chars` characters of base64.
fn state(n: usize, chars: usize) -> DeviceState {
    // Distinct per selection, so no write is skipped as unchanged.
    let mut bytes = (n as u64).to_le_bytes().to_vec();
    bytes.resize(chars / 4 * 3, 0);
    DeviceState::of_data(bytes)
}

fn sizes(folder: &Path) -> (u64, u64) {
    let len = |name: &str| std::fs::metadata(folder.join(name)).map_or(0, |m| m.len());
    (len("project.json"), len("project.history.json"))
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}

struct Session {
    project: Project,
    published: Published,
    track: Uuid,
    device: Uuid,
}

fn session(chars: usize) -> Session {
    let published = Published::default();
    *published.0.borrow_mut() = state(0, chars);
    let mut project = Project::new();
    project.prepare_for_engine(RATE);
    project.set_device_runtime(Some(Box::new(published.clone())));
    let track = project.add_track("Guitar", Uuid::nil());
    let device = project.add_plugin_effect(track, &PluginRef::new("zonus", "cab-like", "Cab"));
    Session {
        project,
        published,
        track,
        device,
    }
}

impl Session {
    /// An editor selection: a new published state, then the host's state-dirty snapshot.
    fn select(&mut self, n: usize, chars: usize) {
        *self.published.0.borrow_mut() = state(n, chars);
        self.project.snapshot_published_device_state(self.device);
    }

    fn knob(&mut self, n: usize) {
        let key = format!("{}level", key::PARAM_PREFIX);
        self.project
            .graph_mut()
            .set(self.device, &key, n as f64 / 1000.0);
    }

    fn save(&mut self, folder: &Path) -> (u64, u64) {
        bundle::save_folder(&mut self.project, RATE, folder).expect("the project saves");
        sizes(folder)
    }
}

#[test]
fn a_published_state_is_view_state_and_records_no_undo_step() {
    let chars = 64 * 1024;
    let mut s = session(chars);
    let before = s.project.graph().history_mark();
    for n in 1..=20 {
        s.select(n, chars);
    }
    assert_eq!(s.project.graph().history_mark(), before, "no undo step");
    assert_eq!(
        DeviceState::of(s.project.graph().get_box(s.device).unwrap()),
        Some(state(20, chars)),
        "the box holds the latest state",
    );
}

#[test]
fn the_log_carries_one_copy_of_the_state_per_create_or_delete_of_the_device() {
    let chars = GRID_STATE_CHARS;
    let dir = TempDir::new("copies");
    let folder = dir.0.join("p.zproj");
    let mut s = session(chars);

    // One create in the log, 100 selections, 100 knob edits.
    for n in 1..=100 {
        s.select(n, chars);
        s.knob(n);
    }
    let (project, history) = s.save(&folder);
    println!(
        "state {:.2} MB; after 100 selections and 100 edits: project {:.2} MB, log {:.2} MB",
        mb(chars as u64),
        mb(project),
        mb(history)
    );
    let copies = |history: u64| (history as f64 / chars as f64).round() as u64;
    assert_eq!(copies(project), 1, "the project holds the state once");
    assert_eq!(
        copies(history),
        1,
        "the create of the device carries it once"
    );

    // Removed and brought back three times: the undone delete waits on the redo stack with its
    // copy, and the next edit drops it, so only the last one stays.
    for n in 0..3 {
        s.project.remove_effect(s.track, s.device);
        s.project.undo();
        s.select(200 + n, chars);
    }
    let (_, history) = s.save(&folder);
    println!(
        "after three removes and undos: log {:.2} MB, {} copies",
        mb(history),
        copies(history)
    );
    assert_eq!(
        copies(history),
        2,
        "the create plus the undone remove on the redo stack"
    );

    // Removed for good: the delete takes the redo stack's place.
    s.project.remove_effect(s.track, s.device);
    let (project, history) = s.save(&folder);
    println!(
        "after a remove: project {:.2} MB, log {:.2} MB, {} copies",
        mb(project),
        mb(history),
        copies(history)
    );
    assert_eq!(copies(history), 2, "the create and the delete");
    s.project.undo();

    // Reopened and saved again, the log keeps the same copies.
    let mut reopened = Project::new();
    bundle::load_folder(&mut reopened, &folder).expect("the project loads");
    assert!(reopened.graph().can_undo(), "with its history");
    bundle::save_folder(&mut reopened, RATE, &folder).unwrap();
    let (project, history) = sizes(&folder);
    println!(
        "reopened and saved: project {:.2} MB, log {:.2} MB",
        mb(project),
        mb(history)
    );
}

#[test]
fn a_duplicated_track_adds_one_copy_for_its_device() {
    let chars = GRID_STATE_CHARS;
    let dir = TempDir::new("duplicate");
    let folder = dir.0.join("p.zproj");
    let mut s = session(chars);
    s.select(1, chars);
    let (_, before) = s.save(&folder);
    s.project.duplicate_track(s.track);
    let (project, history) = s.save(&folder);
    println!(
        "after duplicating the track: project {:.2} MB, log {:.2} MB (was {:.2} MB)",
        mb(project),
        mb(history),
        mb(before)
    );
    assert!(
        history > before + chars as u64 / 2,
        "the copy's create carries its state"
    );
}

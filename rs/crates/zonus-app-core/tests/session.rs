//! The open project: opened, named, saved where it was opened or to another path, and its loop and
//! punch regions
//! carried to and from the transport; the transport's commands and readouts.

use std::path::PathBuf;
use zonus_model::plugin::{DeviceState, PluginRef};

use zonus_app_core::commands;
use zonus_app_core::session::{ProjectKind, Session};
use zonus_app_core::transport_commands::{self as tc, Outcome};
use zonus_engine::metronome::MetronomeSettings;
use zonus_engine::transport::Transport;
use zonus_model::timeline::TimeSignature;

const SR: f64 = 48000.0;

fn corpus(name: &str) -> Option<PathBuf> {
    let dir = match std::env::var_os("ZONUS_ORACLE_CORPUS") {
        Some(d) => PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|d| d.join("zonus-oracle-corpus-4/2026-10-19"))
            .find(|d| d.is_dir())?,
    };
    let p = dir.join(name);
    p.is_dir().then_some(p)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-session-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn transport_for(s: &Session) -> Transport {
    let t = Transport::new();
    t.prepare(SR);
    t.set_tempo_map(s.project.tempo_map());
    t.set_meter_map(s.project.meter_map());
    t
}

#[test]
fn a_new_project_is_untitled_and_clean() {
    let s = Session::untitled(SR, 24);
    assert_eq!(s.title(), "Untitled  \u{2014}  Zonus");
    assert!(!s.is_dirty() && s.save_path().is_none() && s.opened_from().is_none());
    assert!(s.project.master_track().is_some(), "with its master");
    assert!(
        !s.project.graph().can_undo(),
        "nothing to undo in a new project"
    );
}

#[test]
fn an_opened_project_is_saved_where_it_was_opened_or_to_another_path() {
    let Some(src) = corpus("audio-plain.zproj") else {
        println!("SKIPPED: no oracle corpus");
        return;
    };
    // A copy, so the corpus itself is never at risk whatever this test does.
    let dir = scratch("save");
    let copy = dir.join("song.zproj");
    copy_dir(&src, &copy);
    let mut s = Session::open(&copy).unwrap();
    assert_eq!(s.title(), "song  \u{2014}  Zonus");
    assert_eq!(
        s.save_path(),
        Some(&(copy.clone(), ProjectKind::Folder)),
        "Save writes where it was opened, as C++"
    );
    s.project.add_track("Added", zonus_box::Uuid::nil());
    s.save(&copy, ProjectKind::Folder, SR).unwrap();
    assert!(!s.is_dirty());
    let reopened = Session::open(&copy).unwrap();
    assert!(
        (reopened.project.tracks().into_iter()).any(|t| reopened.project.track_name(t) == "Added"),
        "written in place"
    );

    let new = dir.join("song-rust.zproj");
    s.mark_dirty();
    assert!(s.title().starts_with("\u{2022} "), "{}", s.title());
    s.save(&new, ProjectKind::Folder, SR).unwrap();
    assert_eq!(s.save_path(), Some(&(new.clone(), ProjectKind::Folder)));
    assert_eq!(
        s.title(),
        "song-rust  \u{2014}  Zonus",
        "clean, and named after it"
    );
    let again = Session::open(&new).unwrap();
    assert_eq!(
        again.project.tracks().len(),
        s.project.tracks().len(),
        "what was saved opens again"
    );

    // An archive, through a working folder of its own.
    let zipped = dir.join("song.zonus");
    s.save(&zipped, ProjectKind::Archive, SR).unwrap();
    assert!(zipped.is_file());
    assert_eq!(ProjectKind::of(&zipped), ProjectKind::Archive);
    assert_eq!(ProjectKind::of(&new), ProjectKind::Folder);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_missing_project_says_which() {
    let err = Session::open(std::path::Path::new("/nonexistent/x.zproj"))
        .err()
        .unwrap();
    assert!(err.contains("/nonexistent/x.zproj"), "{err}");
}

#[test]
fn loop_and_punch_go_between_the_project_and_the_transport() {
    let mut s = Session::untitled(SR, 24);
    s.project.set_view_punch_region(48000, 96000, false);
    let t = transport_for(&s);
    s.restore_regions(&t);
    assert_eq!((t.punch_in(), t.punch_out()), (48000, 96000));
    let click = MetronomeSettings::default();

    // No loop region yet: Loop takes the punch span, and the project keeps it.
    assert_eq!(
        tc::perform(commands::TOGGLE_LOOP, &mut s, &t, &click),
        Some(Outcome::Regions)
    );
    assert!(t.is_loop_enabled());
    assert_eq!((t.loop_start(), t.loop_end()), (48000, 96000));
    assert_eq!(s.project.view_loop_region(), (48000, 96000, true));
    assert_eq!(tc::ticked(commands::TOGGLE_LOOP, &t, &click), Some(true));

    t.set_position(24000);
    tc::perform(commands::SET_PUNCH_IN, &mut s, &t, &click);
    tc::perform(commands::TOGGLE_PUNCH, &mut s, &t, &click);
    assert_eq!(s.project.view_punch_region(), (24000, 96000, true));

    let was = click.is_enabled();
    assert_eq!(
        tc::perform(commands::TOGGLE_METRONOME, &mut s, &t, &click),
        Some(Outcome::Click)
    );
    assert_eq!(
        tc::ticked(commands::TOGGLE_METRONOME, &t, &click),
        Some(!was)
    );
    assert_eq!(tc::ticked(commands::UNDO, &t, &click), None);
    assert_eq!(tc::perform(commands::UNDO, &mut s, &t, &click), None);
}

#[test]
fn the_playhead_steps_by_bars_and_markers_and_to_the_ends() {
    let mut s = Session::untitled(SR, 24);
    s.project.set_tempo(120.0); // a beat is half a second
    s.project.add_meter_point(
        2,
        TimeSignature {
            numerator: 3,
            denominator: 4,
        },
    ); // bar 3 on is 3/4
    s.project.add_marker(5 * 48000, "Verse", 0, 0);
    s.project.add_marker(9 * 48000, "Chorus", 0, 0);
    s.content_end = 20 * 48000;
    let t = transport_for(&s);
    let click = MetronomeSettings::default();
    let mut step = |id| {
        tc::perform(id, &mut s, &t, &click);
        t.position()
    };
    assert_eq!(step(commands::NEXT_BAR), 96000, "bar 2 at 2 s");
    assert_eq!(step(commands::NEXT_BAR), 192000, "bar 3 at 4 s");
    assert_eq!(step(commands::NEXT_BAR), 264000, "then 3/4: 1.5 s on");
    assert_eq!(step(commands::PREVIOUS_BAR), 192000);
    assert_eq!(step(commands::NEXT_MARKER), 5 * 48000);
    assert_eq!(step(commands::NEXT_MARKER), 9 * 48000);
    assert_eq!(
        step(commands::NEXT_MARKER),
        9 * 48000,
        "none after the last"
    );
    assert_eq!(step(commands::PREVIOUS_MARKER), 5 * 48000);
    assert_eq!(step(commands::GO_TO_END), 20 * 48000);
    assert_eq!(step(commands::RETURN_TO_START), 0);
}

#[test]
fn the_readouts_read_as_the_cpp_ones() {
    let mut s = Session::untitled(SR, 24);
    s.project.set_tempo(120.0);
    let t = transport_for(&s);
    t.set_position(48000 * 61 + 24000 + 12); // 61.50025 s: beat 123.0005
    assert_eq!(tc::position_text(&t), "031:4:000  |  01:01.500");
    t.set_position(48000 + 12000); // 1.25 s: beat 2.5
    assert_eq!(tc::position_text(&t), "001:3:480  |  00:01.250");
    assert_eq!(tc::tempo_text(&t), "120.0 BPM");
    assert_eq!(
        tc::latency_text(256, 512, 48000.0),
        "Lat in 5.3 / out 10.7 ms"
    );
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().filter_map(Result::ok) {
        let p = e.path();
        let dest = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            std::fs::copy(&p, &dest).unwrap();
        }
    }
}

/// A runtime whose one plug-in's state changes as a person's editor would change it: inside the
/// processor, with no parameter edit and so nothing written to its box.
#[derive(Debug)]
struct LiveState(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl zonus_model::project::DeviceRuntime for LiveState {
    fn running_state(&self, _: &zonus_box::BoxData) -> Option<zonus_model::project::RunningState> {
        Some(zonus_model::project::RunningState {
            state: DeviceState::of_data(self.0.lock().unwrap().clone()),
            stand_in: false,
        })
    }
    fn whole_state(&self, b: &zonus_box::BoxData) -> Option<zonus_model::project::RunningState> {
        self.running_state(b)
    }
    fn running(&self, _: &zonus_box::BoxData) -> Option<bool> {
        Some(false)
    }
}

#[test]
fn a_plug_ins_state_changed_with_no_parameter_edit_is_saved_as_it_is_now() {
    let dir = scratch("plugin-state");
    let mut s = Session::untitled(SR, 24);
    let track = s.project.add_track("Synth", zonus_box::Uuid::nil());
    let fx = s
        .project
        .add_plugin_effect(track, &PluginRef::new("vst3", "0011", "Synth"));
    let live = std::sync::Arc::new(std::sync::Mutex::new(vec![0, 1, 2]));
    s.project
        .set_device_runtime(Some(Box::new(LiveState(live.clone()))));

    // A preset switched inside the plug-in: its processor holds the new state, its box the old.
    *live.lock().unwrap() = vec![4, 5, 6];
    let folder = dir.join("song.zproj");
    s.save(&folder, ProjectKind::Folder, SR).expect("saved");
    // The snapshot is a view write made by the save itself: what was saved, not a change since.
    assert!(
        !s.is_dirty(),
        "clean after the save that wrote the new state"
    );

    let back = Session::open(&folder).expect("reopened");
    let state = back.project.graph().get_box(fx).and_then(DeviceState::of);
    assert_eq!(
        state,
        Some(DeviceState::of_data([4, 5, 6])),
        "the state the plug-in held when it was saved"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_view_change_is_unsaved_until_the_next_save() {
    let dir = scratch("view-dirty");
    let mut s = Session::untitled(SR, 24);
    let track = s.project.add_track("A", zonus_box::Uuid::nil());
    s.save(&dir.join("a.zproj"), ProjectKind::Folder, SR)
        .expect("saved");
    assert!(!s.is_dirty(), "clean after the save");

    // No undo step, but what a save writes changed (C++ `viewChangeWatch`).
    s.project.set_view_loop_region(0, 48_000, true);
    assert!(s.is_dirty(), "the loop region is unsaved");
    s.save(&dir.join("a.zproj"), ProjectKind::Folder, SR)
        .expect("saved");
    assert!(!s.is_dirty(), "and saved");

    s.project.set_track_height(track, 200);
    assert!(s.is_dirty(), "a lane's height is unsaved");

    let mut back = Session::open(&dir.join("a.zproj")).expect("reopened");
    assert!(!back.is_dirty(), "a project just opened is clean");
    // A repair made while opening (here: any view write before it is adopted) is part of it.
    back.project.set_view_loop_region(0, 96_000, true);
    back.settle_opened();
    assert!(!back.is_dirty(), "settled with what was opened");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_bundles_own_manifest_opens_the_bundle_and_anything_else_opens_as_picked() {
    use std::path::Path;
    use zonus_app_core::session::project_to_open;
    let song = Path::new("/music/Song.zproj");
    assert_eq!(
        project_to_open(&song.join("project.json")),
        song,
        "the bundle"
    );
    assert_eq!(project_to_open(song), song, "a folder picked as itself");
    for picked in ["/music/Song.zonus", "/music/notes/project.json"] {
        assert_eq!(
            project_to_open(Path::new(picked)),
            Path::new(picked),
            "{picked}"
        );
    }
}

//! File > Import Logic Pro Project... in the app: a package becomes a new, unsaved project with its
//! audio read in. The package is written here by the model's own test fixture.

use super::import::tone;
use super::*;
use std::time::{Duration, Instant};
use zonus_model::schema::{self, key};

#[allow(dead_code)]
#[path = "../../zonus-model/tests/logic_fixture.rs"]
mod logic_fixture;

use logic_fixture::{Project, Region, Strip, audio_region, sequence_region};

fn run(f: &mut Fixture, limit: Duration) {
    let until = Instant::now() + limit;
    while f
        .with(|a, h| a.poll_session_import(h, Instant::now()))
        .is_some()
    {
        assert!(Instant::now() < until, "the import never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The binary property list `{SampleRate: rate}`.
fn sample_rate_plist(rate: f64) -> Vec<u8> {
    let mut b = b"bplist00\xd1\x01\x02\x5aSampleRate\x23".to_vec();
    b.extend(rate.to_be_bytes());
    let table = b.len() as u64;
    b.extend([8, 11, 22]);
    b.extend([0, 0, 0, 0, 0, 0, 1, 1]);
    for n in [3u64, 0, table] {
        b.extend(n.to_be_bytes());
    }
    b
}

#[test]
fn import_logic_project_makes_a_new_unsaved_project_with_its_clips_takes_and_media() {
    let dir = std::env::temp_dir().join(format!("zonus-logic-gui-{}", std::process::id()));
    let package = dir.join("Song.logicx");
    let open = package.join("Alternatives/000");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::create_dir_all(dir.join("Audio Files")).unwrap();
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    tone(&dir.join("Audio Files/vox.wav"), rate);

    // A clip at 2 s, a take folder at 4 s whose comp is of both takes, and a lost file.
    let (quarter, whole) = (rate / 4, rate);
    let mut p = Project::default();
    p.tempo(&[(0.0, 60.0)]);
    p.sequence(
        4,
        "Song",
        60.0,
        0,
        &[
            audio_region(Region::new(2.0, 8, 12, 0)),
            sequence_region(4.0, 8, 20, false),
            audio_region(Region::new(8.0, 8, 16, 0)),
        ],
    );
    let in_folder = |beat, lane, window, idle| {
        let mut r = Region::new(beat, 0, 12, window);
        (r.lane, r.idle) = (lane, idle);
        audio_region(r)
    };
    p.sequence(
        20,
        "Vox",
        1.0,
        2,
        &[
            in_folder(0.0, 1, 0, true),
            in_folder(0.0, 2, 0, true),
            in_folder(0.5, 3, 1, false),
        ],
    );
    p.row(8, 0, false);
    p.object(8, "Vox", 40, 0);
    p.strip(0, Strip::new(0x40));
    p.plug_in(0, 3, 1, "Channel EQ", 236, false);
    p.audio_file(
        12,
        "vox.wav",
        rate,
        &[
            ("Vox", quarter, 3 * quarter),
            ("Vox.1", 3 * quarter, quarter),
        ],
    );
    p.audio_file(16, "gone.wav", rate, &[("Gone", 0, whole)]);
    std::fs::write(open.join("ProjectData"), p.bytes()).unwrap();
    // It declares another rate than the engine runs at.
    let declared = if rate == 44100 { 48000.0 } else { 44100.0 };
    std::fs::write(open.join("MetaData.plist"), sample_rate_plist(declared)).unwrap();

    let before = f.app.session.project.root();
    f.s.folders.push_back(package);
    f.command(commands::IMPORT_LOGIC_PROJECT);
    run(&mut f, Duration::from_secs(20));

    let p = &f.app.session.project;
    assert_ne!(p.root(), before, "a new project");
    assert!(f.app.session.is_dirty() && f.app.session.save_path().is_none());
    let vox = (p.tracks().into_iter())
        .find(|t| p.track_name(*t) == "Vox")
        .expect("the Vox track");
    let b = |id| p.graph().get_box(id).unwrap();
    let folder = p.media_dir().expect("its scratch media").to_path_buf();
    assert_eq!(p.sample_rate(), declared);
    let read_in = |id| folder.join(b(id).get(key::MEDIA).to_text()).is_file();
    let clips = p.clip_ids(vox);
    assert_eq!(clips.len(), 2);
    assert!(read_in(clips[0]), "the clip's audio read in");
    assert_eq!(
        p.missing_media(),
        ["gone.wav"],
        "the lost file is missing media"
    );
    let groups = schema::child_ids(p.track_box(vox).unwrap(), key::COMP_GROUPS);
    assert_eq!(groups.len(), 1);
    let takes = schema::child_ids(b(groups[0]), key::TAKES);
    assert_eq!(takes.len(), 2);
    assert!(takes.iter().all(|t| read_in(*t)));
    // In seconds, whatever the rate: a quarter of a second into the file, at the folder's start.
    for take in &takes {
        let at = |k| b(*take).get(k).to_double();
        assert!(
            (at(key::TAKE_SLIDE_SEC) + 0.25).abs() < 1.0e-4,
            "{:?}",
            b(*take)
        );
        assert!((at(key::TAKE_TRIM_L_SEC) - 0.25).abs() < 1.0e-4);
    }
    let fx = p.effect_ids(vox);
    assert_eq!(
        zonus_model::plugin::PluginRef::of(b(fx[0])).unwrap().key(),
        "logic:EMAG:236"
    );
    let said = f.s.alerts.last().expect("the report");
    assert!(said.text.contains("Channel EQ"), "{}", said.text);
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_folder_that_is_no_logic_project_is_said_and_changes_nothing() {
    let mut f = Fixture::new();
    let before = f.app.session.project.root();
    let dir = std::env::temp_dir().join(format!("zonus-logic-not-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    f.s.folders.push_back(dir.clone());
    f.command(commands::IMPORT_LOGIC_PROJECT);
    assert_eq!(f.app.session.project.root(), before);
    let said = f.s.alerts.last().expect("why it failed");
    assert!(
        said.text.contains("Not a Logic Pro project"),
        "{}",
        said.text
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A real project through the app and into a bundle, for rendering and listening:
/// `ZONUS_TEST_LOGIC_PROJECT=<a .logicx> ZONUS_TEST_LOGIC_OUT=<a new .zproj>`.
#[test]
#[ignore = "needs ZONUS_TEST_LOGIC_PROJECT and ZONUS_TEST_LOGIC_OUT"]
fn a_real_logic_project_imports_and_saves() {
    let (Some(package), Some(out)) = (
        std::env::var_os("ZONUS_TEST_LOGIC_PROJECT").map(PathBuf::from),
        std::env::var_os("ZONUS_TEST_LOGIC_OUT").map(PathBuf::from),
    ) else {
        return;
    };
    assert!(!out.exists(), "{} is new", out.display());
    let mut f = Fixture::new();
    f.s.folders.push_back(package);
    f.command(commands::IMPORT_LOGIC_PROJECT);
    run(&mut f, Duration::from_secs(1800));
    for a in &f.s.alerts {
        println!("{}\n{}", a.title, a.text);
    }
    assert_eq!(f.app.session.project.missing_media(), [""; 0]);
    f.with(|a, h| a.write_ahead(h, out.clone(), zonus_app_core::session::ProjectKind::Folder));
    let until = Instant::now() + Duration::from_secs(1800);
    while f.app.saving_ahead.is_some() {
        assert!(Instant::now() < until, "the save never finished");
        f.with(|a, h| a.poll_save_ahead(h, Instant::now()));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(out.join("project.json").is_file());
}

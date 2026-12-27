//! The Logic reader: what each thing in a `ProjectData` becomes in the session, and in the graph.

use std::path::Path;

use super::logic_fixture::{
    Project, Region, Strip, audio_region, automation, automation_region, note, sequence_region,
};
use zonus_model::import::logic::{self, Details};
use zonus_model::import::session::{ImportedSession, Track};
use zonus_model::import::session_import::{Build, to_graph, to_graph_importing_fx};
use zonus_model::project::Project as Zonus;
use zonus_model::schema::{self, key};

const PACKAGE: &str = "/m/Song.logicx";

fn read_as(p: &Project, saved_by: &str) -> ImportedSession {
    let details = Details {
        sample_rate: 44100.0,
        saved_by: saved_by.into(),
    };
    logic::read(p.bytes(), Path::new(PACKAGE), &details).unwrap()
}

fn read(p: &Project) -> ImportedSession {
    read_as(p, "Logic Pro X 10.4.1 (4905.31)")
}

fn track<'a>(s: &'a ImportedSession, name: &str) -> &'a Track {
    s.tracks
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("{name} among {:?}", names(s)))
}

fn index(s: &ImportedSession, name: &str) -> i32 {
    s.tracks.iter().position(|t| t.name == name).unwrap() as i32
}

fn names(s: &ImportedSession) -> Vec<&str> {
    s.tracks.iter().map(|t| t.name.as_str()).collect()
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1.0e-6, "{a} is not {b}");
}

/// One audio track "Vox" (object 8, strip 0) at 60 beats a minute, its file 10 s at 1 kHz, with
/// `events` on it.
fn vox(windows: &[(&str, u32, u32)], events: &[Vec<u8>]) -> Project {
    let mut p = Project::default();
    p.tempo(&[(0.0, 60.0)]);
    p.sequence(4, "Song", 100.0, 0, events);
    p.row(8, 0, false);
    p.object(8, "Vox", 40, 0);
    p.strip(0, Strip::new(0x40));
    p.audio_file(12, "vox.wav", 1000, windows);
    p
}

#[test]
fn a_file_that_is_no_logic_project_is_refused() {
    let read = |b: &[u8]| logic::read(b, Path::new(PACKAGE), &Details::default());
    assert!(read(b"RIFF....WAVE").is_err());
    assert!(read(b"").is_err());
    // A header and nothing in it: no arrangement.
    let e = read(Project::default().bytes()).unwrap_err();
    assert!(e.contains("arrangement"), "{e}");
    let whole = vox(&[], &[]);
    let e = read(&whole.bytes()[..whole.bytes().len() - 1]).unwrap_err();
    assert!(e.contains("damaged"), "{e}");
}

/// A damaged file may read wrong but never panics: every byte of a project in turn set to 0xff.
#[test]
fn no_byte_of_a_project_can_crash_the_reader() {
    let p = full_project();
    let mut bytes = p.bytes().to_vec();
    for i in 0..bytes.len() {
        let was = std::mem::replace(&mut bytes[i], 0xff);
        if let Ok(s) = logic::read(&bytes, Path::new(PACKAGE), &Details::default()) {
            // Every seventh into a graph too, which costs far more than the read.
            if i % 7 == 0 {
                let _ = to_graph(&s, 48000.0);
            }
        }
        bytes[i] = was;
    }
}

#[test]
fn tempo_signatures_and_markers_start_at_bar_one() {
    let mut p = vox(&[], &[]);
    // A second tempo list would be ignored; the first is the project's.
    p.signatures(&[(-10, 4, 2), (1, 1, 2), (2, 7, 3)]);
    p.markers(&[
        (0.0, "Intro"),
        (6.0, "{\\rtf1\\ansi{\\fonttbl\\f0 X;}\\f0 Verse}"),
    ]);
    let s = read(&p);
    assert_eq!((s.name.as_str(), s.sample_rate), ("Song", 44100.0));
    let meter: Vec<_> = (s.meter_points.iter())
        .map(|m| (m.bar, m.sig.numerator, m.sig.denominator))
        .collect();
    assert_eq!(meter, [(0, 4, 4), (1, 1, 4), (2, 7, 8)]);
    let markers: Vec<_> = (s.markers.iter())
        .map(|m| (m.start, m.name.as_str()))
        .collect();
    assert_eq!(markers, [(0.0, "Intro"), (6.0, "Verse")]);
}

#[test]
fn an_audio_region_lands_where_the_tempo_puts_it() {
    let mut p = Project::default();
    p.tempo(&[(0.0, 60.0), (4.0, 120.0)]);
    let mut region = Region::new(6.0, 8, 12, 1);
    (region.fade_in_ms, region.fade_out_ms, region.muted) = (10, 250, true);
    p.sequence(4, "Song", 100.0, 0, &[audio_region(region)]);
    p.row(8, 0, false);
    p.object(8, "Vox", 40, 0);
    let mut strip = Strip::new(0x40);
    (strip.fader, strip.pan) = (45.0, 1);
    p.strip(0, strip);
    p.audio_file(
        12,
        "vox \u{10d}.wav",
        1000,
        &[("a", 0, 9), ("Vox.1", 500, 2000)],
    );
    let s = read(&p);
    let t = track(&s, "Vox");
    // Half the fader's travel is a quarter of the level.
    near(t.gain, 0.25);
    near(t.pan, -1.0);
    assert_eq!(t.colour, 0xff3b_5681);
    let c = &t.clips[0];
    assert_eq!(c.name, "Vox.1");
    // Four beats at 60, two at 120.
    near(c.position, 5.0);
    near(c.offset, 0.5);
    near(c.length, 2.0);
    near(c.fade_in, 0.01);
    near(c.fade_out, 0.25);
    assert!(c.muted);
    // Found nowhere: named where Logic keeps it, beside the package.
    assert_eq!(
        Path::new(&c.source_file),
        Path::new("/m/Audio Files/vox \u{10d}.wav")
    );
}

#[test]
fn a_crossfade_becomes_two_overlapping_fades() {
    let mut first = Region::new(0.0, 8, 12, 0);
    (first.crossfade, first.fade_out_ms) = (true, 100);
    let p = vox(
        &[("a", 0, 2000), ("b", 3000, 1000)],
        &[
            audio_region(first),
            audio_region(Region::new(2.0, 8, 12, 1)),
        ],
    );
    let s = read(&p);
    let c = &track(&s, "Vox").clips;
    near(c[0].length, 2.05);
    near(c[1].position, 1.95);
    near(c[1].offset, 2.95);
    near(c[1].length, 1.05);
    near(c[0].fade_out, 0.1);
    near(c[1].fade_in, 0.1);
}

#[test]
fn a_region_before_bar_one_is_cut_there() {
    let p = vox(
        &[("a", 1000, 3000), ("gone", 0, 500)],
        &[
            audio_region(Region::new(-1.0, 8, 12, 0)),
            audio_region(Region::new(-2.0, 8, 12, 1)),
        ],
    );
    let s = read(&p);
    let clips = &track(&s, "Vox").clips;
    assert_eq!(clips.len(), 1, "one was over before bar 1");
    near(clips[0].position, 0.0);
    near(clips[0].offset, 2.0);
    near(clips[0].length, 2.0);
    assert!(
        s.report.iter().any(|l| l.contains("before bar 1")),
        "{:?}",
        s.report
    );
}

/// Two takes of 4 s and a comp of them: 2 s of the first, then 2 s of the second.
fn comped(comp_plays: bool) -> Project {
    let at = |beat, lane, window, idle| {
        let mut r = Region::new(beat, 0, 12, window);
        (r.lane, r.idle) = (lane, idle);
        r
    };
    let mut first = at(0.0, 3, 2, !comp_plays);
    (first.fade_out_ms, first.crossfade) = (20, true);
    let mut p = vox(
        &[
            ("take 1", 0, 4000),
            ("take 2", 5000, 4000),
            ("take 1.1", 0, 2000),
            ("take 2.1", 7000, 2000),
        ],
        &[
            sequence_region(8.0, 8, 20, false),
            sequence_region(20.0, 8, 24, true),
        ],
    );
    let takes = [
        audio_region(at(0.0, 1, 0, true)),
        audio_region(at(0.0, 2, 1, comp_plays)),
        audio_region(first),
        audio_region(at(2.0, 3, 3, !comp_plays)),
    ];
    p.sequence(20, "Vox", 4.0, 2, &takes);
    p.sequence(24, "Vox again", 4.0, 2, &takes);
    p
}

#[test]
fn a_track_holds_every_take_folder_with_its_takes_and_comps() {
    let s = read(&comped(true));
    let folders = &track(&s, "Vox").take_folders;
    assert_eq!(folders.len(), 2);
    let f = &folders[0];
    near(f.start, 8.0);
    near(f.length, 4.0);
    let takes: Vec<_> = (f.takes.iter())
        .map(|t| (t.name.as_str(), t.lane, t.position, t.offset))
        .collect();
    assert_eq!(takes, [("take 1", 0, 8.0, 0.0), ("take 2", 1, 8.0, 5.0)]);
    assert_eq!((f.comp.variants.len(), f.comp.active), (1, 0));
    let pieces: Vec<_> = (f.comp.variants[0].segments.iter())
        .map(|s| (s.start, s.end, s.lane))
        .collect();
    assert_eq!(pieces, [(8.0, 10.0, 0), (10.0, 12.0, 1)]);
    assert!(!f.muted && folders[1].muted);

    // In the graph: a comp group each, their takes windowed into the file.
    let build = to_graph(&s, 1000.0);
    let mut z = Zonus::new();
    assert!(z.load_graph_from_value(&build.graph));
    let vox = z.tracks()[0];
    let groups = schema::child_ids(z.track_box(vox).unwrap(), key::COMP_GROUPS);
    assert_eq!(groups.len(), 2);
    let segments: Vec<_> = (z.comp_segments(groups[0]).iter())
        .map(|s| (s.from, s.to, s.lane))
        .collect();
    let at = |seconds: f64| (seconds * z.sample_rate()).round() as i64;
    assert_eq!(segments, [(at(8.0), at(10.0), 0), (at(10.0), at(12.0), 1)]);
    let muted = |g| z.graph().get_box(g).unwrap().get(key::MUTED).to_bool();
    assert!(!muted(groups[0]) && muted(groups[1]));
    assert_eq!(build.media.len(), 1, "one file, read once");
    assert_eq!(build.takes.len(), 4);
}

#[test]
fn a_take_that_plays_beside_its_comps_shows_through_an_empty_one() {
    let s = read(&comped(false));
    let f = &track(&s, "Vox").take_folders[0];
    assert_eq!(f.active_lane, 1, "the second take");
    assert_eq!(f.comp.variants.len(), 2);
    assert!(f.comp.variants[f.comp.active as usize].segments.is_empty());
    assert_eq!(f.comp.variants[1].segments.len(), 2, "the comp is kept");
}

#[test]
fn a_gap_in_a_comp_stays_silent_and_a_piece_of_no_take_keeps_its_audio() {
    let mut p = vox(
        &[
            ("take", 0, 4000),
            ("piece", 3000, 1000),
            ("alien", 9000, 1000),
        ],
        &[sequence_region(0.0, 8, 20, false)],
    );
    let at = |beat, lane, window, idle| {
        let mut r = Region::new(beat, 0, 12, window);
        (r.lane, r.idle) = (lane, idle);
        audio_region(r)
    };
    p.sequence(
        20,
        "Vox",
        4.0,
        1,
        &[
            at(0.0, 1, 0, true),
            at(0.0, 2, 2, false),
            at(3.0, 2, 1, false),
        ],
    );
    let s = read(&p);
    let f = &track(&s, "Vox").take_folders[0];
    let pieces: Vec<_> = (f.comp.variants[0].segments.iter())
        .map(|s| (s.start, s.end, s.lane))
        .collect();
    assert_eq!(pieces, [(0.0, 1.0, 1), (1.0, 3.0, -1), (3.0, 4.0, 0)]);
    assert_eq!((f.takes[1].name.as_str(), f.takes[1].lane), ("alien", 1));
    assert!(
        s.report.iter().any(|l| l.contains("no take in its folder")),
        "{:?}",
        s.report
    );
}

#[test]
fn a_midi_region_brings_its_notes_and_an_empty_one_nothing() {
    let mut p = vox(
        &[],
        &[
            sequence_region(4.0, 8, 20, true),
            sequence_region(9.0, 8, 24, false),
            sequence_region(12.0, 8, 28, false),
        ],
    );
    p.sequence(
        20,
        "Riff",
        4.0,
        0,
        &[note(-0.01, 0.5, 36, 101), note(1.5, 0.25, 38, 90)],
    );
    p.sequence(24, "Empty", 4.0, 0, &[]);
    // A pick-up a beat ahead of its region: kept, out of the window.
    p.sequence(
        28,
        "Pick-up",
        4.0,
        0,
        &[note(-1.0, 0.5, 40, 80), note(0.0, 1.0, 41, 80)],
    );
    let s = read(&p);
    let clips = &track(&s, "Vox").midi_clips;
    assert_eq!(clips.len(), 2);
    let c = &clips[0];
    assert_eq!((c.name.as_str(), c.muted), ("Riff", true));
    near(c.start_beat, 4.0);
    near(c.length_beats, 4.0);
    let notes: Vec<_> = (c.notes.iter())
        .map(|n| (n.start_beat, n.note, n.velocity, n.channel))
        .collect();
    assert_eq!(notes, [(0.0, 36, 101, 1), (1.5, 38, 90, 1)]);
    near(clips[1].window_offset_beats, 1.0);
    near(clips[1].notes[1].start_beat, 1.0);
}

#[test]
fn volume_automation_of_a_track_and_of_its_regions_is_one_envelope() {
    let mut p = vox(&[], &[sequence_region(4.0, 8, 20, false)]);
    p.sequence(
        20,
        "Ride",
        4.0,
        0,
        &[automation(1.0, 7, 45.0), automation(2.0, 3, 1.0)],
    );
    p.sequence(8, "Automation", 100.0, 0, &[automation_region(0.0, 8, 24)]);
    p.sequence(
        24,
        "",
        100.0,
        0,
        &[automation(2.0, 7, 90.0), automation(2.0, 10, 127.0)],
    );
    let s = read(&p);
    let t = track(&s, "Vox");
    let points = |key: &str| -> Vec<(f64, f64)> {
        let e = t.envelopes.iter().find(|e| e.key == key).unwrap();
        e.points.iter().map(|p| (p.time, p.value)).collect()
    };
    // Before the first point the fader stands where the strip has it.
    assert_eq!(points("gain"), [(0.0, 1.0), (2.0, 1.0), (5.0, 0.25)]);
    assert_eq!(points("pan"), [(0.0, 0.0), (2.0, 1.0)]);
    assert!(
        s.report
            .iter()
            .any(|l| l.contains("other than volume or pan")),
        "{:?}",
        s.report
    );
}

/// Drums (a summing stack: its aux on bus 1) with a kick inside, a folder stack with a guitar, a
/// reverb no row shows on bus 2, a leftover aux on bus 1 that no object plays through, a track to
/// outputs 3-4, and Logic's own rows.
fn full_project() -> Project {
    let mut p = Project::default();
    p.tempo(&[(0.0, 120.0)]);
    p.signatures(&[(-10, 4, 2)]);
    p.markers(&[(0.0, "Start")]);
    p.sequence(
        4,
        "Song",
        100.0,
        0,
        &[
            audio_region(Region::new(0.0, 12, 4, 0)),
            sequence_region(4.0, 16, 20, false),
        ],
    );
    p.sequence(20, "Riff", 4.0, 0, &[note(0.0, 1.0, 60, 100)]);
    for (object, depth) in [(8, 0), (12, 1), (20, 0), (16, 1), (24, 0), (4, 0)] {
        p.row(object, depth, object == 24);
    }
    // Each names its strip by the place among all of them by kind, not by where it is stored: the
    // hall was added last.
    p.object(4, "Output 1-2", 0, 13);
    p.object(8, "Drums", 4, 3);
    p.object(12, "Kick", 0, 0);
    p.object(16, "Guitar", 0, 1);
    p.object(20, "Guitars", 44, 11);
    p.object(24, "Cue", 0, 2);
    p.object(28, "Hall", 0, 5);
    // Two output pairs and three buses, so a bus as an output is 2 onwards; one mono output, so as
    // a send 1 onwards; one stereo input, so as an aux's input 1 onwards.
    let audio = |output| Strip {
        output,
        ..Strip::new(0x40)
    };
    p.strip(0, audio(3));
    p.strip(1, audio(0));
    p.strip(2, audio(1));
    let aux = |input, fader| Strip {
        input,
        fader,
        ..Strip::new(0x42)
    };
    p.strip(10, aux(2, 90.0));
    p.strip(50, aux(3, 45.0));
    p.strip(12, aux(2, 90.0));
    for bus in 20..23 {
        p.unused_strip(bus, 0x45);
    }
    p.strip(
        30,
        Strip {
            fader: 45.0,
            ..Strip::new(0x46)
        },
    );
    p.strip(
        31,
        Strip {
            number: 1,
            ..Strip::new(0x46)
        },
    );
    p.strip(40, Strip::new(0x4c));
    p.unused_strip(41, 0x4c);
    p.unused_strip(42, 0x44);
    p.unused_strip(43, 0x49);
    p.send(0, 0, 3, 45.0, true);
    p.send(1, 0, 3, 90.0, false);
    p.plug_in(1, 3, 1, "Channel EQ", 236, true);
    p.plug_in(1, 8, 2, "Arpeggiator", 300, false);
    p.plug_in(40, 3, 1, "Limiter", 200, false);
    p.audio_file(4, "kick.wav", 1000, &[("Kick", 0, 1000)]);
    p
}

#[test]
fn stacks_buses_and_sends_are_folders_and_sends() {
    let s = read(&full_project());
    assert_eq!(
        names(&s),
        ["Drums", "Kick", "Guitars", "Guitar", "Cue", "Hall"]
    );
    let (drums, guitars, hall) = (index(&s, "Drums"), index(&s, "Guitars"), index(&s, "Hall"));
    let kick = track(&s, "Kick");
    // It plays into its stack's bus: through the folder, not by a send as well.
    assert_eq!((kick.parent, kick.master_send), (drums, true));
    let sends: Vec<_> = (kick.sends.iter())
        .map(|x| (x.target_track, x.gain, x.tap))
        .collect();
    assert_eq!(sends, [(hall, 0.25, 1)]);
    let guitar = track(&s, "Guitar");
    assert_eq!((guitar.parent, guitar.master_send), (guitars, true));
    let sends: Vec<_> = (guitar.sends.iter())
        .map(|x| (x.target_track, x.gain, x.tap))
        .collect();
    assert_eq!(sends, [(hall, 1.0, 0)]);
    near(track(&s, "Hall").gain, 0.25);
    let cue = track(&s, "Cue");
    assert!(!cue.master_send);
    assert_eq!(cue.hw_sends[0].bus, "Out 3/4");
    assert_eq!(s.output_buses[0].name, "Out 3/4");
    near(s.master_gain, 0.25);
    assert!(
        s.report.iter().any(|l| l.contains("hidden")),
        "{:?}",
        s.report
    );
}

#[test]
fn plug_ins_are_placeholders_in_the_order_the_signal_takes() {
    let s = read(&full_project());
    let Build { graph, report, .. } = to_graph_importing_fx(&s, 48000.0, &|_| None);
    let mut z = Zonus::new();
    assert!(z.load_graph_from_value(&graph));
    let tracks = z.tracks();
    let fx = |t: usize| -> Vec<(String, String, bool)> {
        (z.effect_ids(tracks[t]).iter())
            .map(|id| {
                let b = z.graph().get_box(*id).unwrap();
                assert!(!b.has(key::REAPER_STATE));
                (
                    zonus_model::plugin::PluginRef::of(b).unwrap().key(),
                    b.get(key::NAME).to_text(),
                    b.get(key::BYPASS).to_bool(),
                )
            })
            .collect()
    };
    let is = |id: &str, name: &str, off| (id.to_string(), name.to_string(), off);
    assert_eq!(
        fx(index(&s, "Guitar") as usize),
        [
            is("logic:EMAG:300", "Arpeggiator", false),
            is("logic:EMAG:236", "Channel EQ", true)
        ]
    );
    assert_eq!(
        fx(tracks.len() - 1),
        [is("logic:EMAG:200", "Limiter", false)],
        "the master"
    );
    let named = "3 not on this machine (placeholders): Arpeggiator, Channel EQ, Limiter";
    assert!(report.iter().any(|l| l == named), "{report:?}");
}

#[test]
fn routing_of_a_version_that_names_it_otherwise_is_left_out_and_said() {
    let s = read_as(&full_project(), "Logic Pro 12.0 (6000)");
    assert!(s.tracks.iter().all(|t| t.master_send && t.sends.is_empty()));
    assert!(
        s.report.iter().any(|l| l.contains("Logic Pro 12")),
        "{:?}",
        s.report
    );
}

/// The package on disk: the alternative the property list names, the audio beside it.
#[test]
fn a_package_is_read_at_its_open_alternative() {
    let dir = std::env::temp_dir().join(format!("zonus-logic-{}", std::process::id()));
    let package = dir.join("Song.logicx");
    let open = package.join("Alternatives/000");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::create_dir_all(dir.join("Audio Files")).unwrap();
    std::fs::write(open.join("ProjectData"), full_project().bytes()).unwrap();
    std::fs::write(dir.join("Audio Files/kick.wav"), b"x").unwrap();
    // The package itself, or anything picked inside it.
    for picked in [package.clone(), open.join("ProjectData")] {
        let s = logic::read_file(&picked).unwrap();
        assert_eq!(s.name, "Song");
        let file = &track(&s, "Kick").clips[0].source_file;
        assert_eq!(Path::new(file), dir.join("Audio Files/kick.wav"));
    }
    // Audio inside the package is taken first.
    std::fs::create_dir_all(package.join("Media/Audio Files")).unwrap();
    std::fs::write(package.join("Media/Audio Files/kick.wav"), b"x").unwrap();
    let s = logic::read_file(&package).unwrap();
    assert!(track(&s, "Kick").clips[0].source_file.contains("Media"));
    assert!(logic::read_file(&dir).is_err(), "no package");
    let _ = std::fs::remove_dir_all(dir);
}

//! REAPER semantics (`Tests_ReaperImport.cpp`'s sample session, the same text): what each
//! attribute MEANS. The oracle compares the whole session with C++'s on real projects and on the
//! fixtures in `tools/oracle/rpp/`; this pins the rules that are easy to get wrong.

use std::path::Path;

use zonus_model::import::{reaper, rpp};

const SESSION: &str = include_str!("../../../tools/oracle/rpp/reaper-import-session.RPP");

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1.0e-9
}

fn read(text: &str) -> zonus_model::import::session::ImportedSession {
    reaper::read(
        &rpp::parse(text).unwrap(),
        "/tmp/zonus-import-test/Song.RPP",
    )
    .unwrap()
}

#[test]
fn the_sample_session_means_what_reaper_meant() {
    let s = read(SESSION);
    assert_eq!(s.name, "Song");
    assert!(near(s.sample_rate, 44100.0) && near(s.master_gain, 0.5) && near(s.master_pan, -0.25));
    let parents: Vec<i32> = s.tracks.iter().map(|t| t.parent).collect();
    assert_eq!(parents, [-1, 0, 0, -1], "ISBUS is a running sum");
    let folder = &s.tracks[0];
    assert!(near(folder.gain, 0.5) && near(folder.pan, -0.5));
    assert_eq!((folder.height_px, folder.folder_collapse), (96, 1));
    assert_eq!(
        folder.colour, 0xff00_00dd,
        "a macOS file: blue in the low byte"
    );
    let (kick, snare) = (&s.tracks[1], &s.tracks[2]);
    assert!(kick.muted && !kick.soloed && kick.phase_invert && kick.master_send);
    assert!(snare.soloed && snare.solo_safe && !snare.master_send);

    // A receive on the snare is a send on the kick.
    assert_eq!(kick.sends.len(), 1);
    assert!(snare.sends.is_empty());
    let send = &kick.sends[0];
    assert_eq!((send.target_track, send.tap), (2, 1));
    assert!(near(send.gain, 0.75) && near(send.pan, 0.2) && send.muted && send.phase_invert);

    assert_eq!(snare.hw_sends.len(), 1, "the loopback output is no bus");
    let hw = &snare.hw_sends[0];
    assert_eq!((hw.bus.as_str(), hw.tap), ("Out 3/4", 0));
    assert!(near(hw.gain, 0.8) && near(hw.pan, -0.5) && hw.phase_invert && !hw.muted);
    let buses: Vec<_> = s.output_buses.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(buses, ["Out 3/4", "Out 5/6"]);
    assert_eq!(s.master_output_bus, "Out 5/6");

    let clip = &kick.clips[0];
    assert!(near(clip.position, 2.5) && near(clip.length, 4.0) && near(clip.offset, 0.25));
    assert!(near(clip.gain, 1.0) && clip.phase_invert && clip.loop_enabled);
    assert!(near(clip.stretch_ratio, 0.5) && near(clip.transpose, 3.0));
    assert_eq!(
        Path::new(&clip.source_file),
        Path::new("/tmp/zonus-import-test/audio/kick.wav")
    );
    let rev = &snare.clips[0];
    assert!(rev.reversed && near(rev.offset, 0.5));

    let bass = &s.tracks[3];
    assert_eq!(
        bass.midi_clips.len(),
        1,
        "the MIDI item becomes a MIDI clip"
    );
    assert_eq!(
        bass.midi_clips[0].notes.len(),
        1,
        "a note never closed is cut at the end"
    );
    assert_eq!(bass.clips.len(), 1, "only the first take");

    assert_eq!(s.tempo_points.len(), 2);
    assert!(near(s.tempo_points[1].beat, 8.0) && near(s.tempo_points[1].bpm, 140.0));
    let m = &s.meter_points[1];
    assert_eq!((m.bar, m.sig.numerator, m.sig.denominator), (2, 3, 4));
    assert_eq!(s.markers.len(), 2);
    assert!(near(s.markers[1].start, 4.0) && near(s.markers[1].length, 4.0));
    assert_eq!(s.metronome.tone_ms, Some(10));
    assert!(s.report.iter().any(|l| l.contains("more than one take")));
}

#[test]
fn a_ramp_lands_its_point_on_reapers_second() {
    let s = read(
        "<REAPER_PROJECT 0.1\n  TEMPO 120 4 4\n  <TEMPOENVEX\n    PT 0 120 0\n    PT 10 240 0\n  >\n>\n",
    );
    assert_eq!(s.tempo_points.len(), 2);
    let map = zonus_model::tempo_map::TempoMap::new(s.tempo_points.clone());
    assert!((map.beat_to_time(s.tempo_points[1].beat) - 10.0).abs() < 1.0e-9);
}

#[test]
fn only_a_reaper_project_is_refused() {
    let e = reaper::read(&rpp::parse("<TRACK\n>\n").unwrap(), "/x/y.RPP").unwrap_err();
    assert!(e.contains("Not a REAPER project"));
    let s = read("<REAPER_PROJECT 0.1\n>\n");
    assert!(s.tracks.is_empty() && s.report.is_empty());
    assert_eq!(s.tempo_points.len(), 1, "the default tempo");
}

#[test]
fn colours_follow_the_platform_that_wrote_them() {
    use zonus_model::import::reaper::decode_colour;
    assert_eq!(decode_colour(16576, true), 0, "no custom colour");
    assert_eq!(decode_colour(0x10000dd, false), 0xff00_00dd);
    assert_eq!(decode_colour(0x10000dd, true), 0xffdd_0000);
}

/// A track's FX chain and the master's, in the forms REAPER writes them (lines taken from real
/// sessions); a frozen chain inside `<FREEZE>` is not the track's.
const FX_SESSION: &str = r#"<REAPER_PROJECT 0.1 "7.09/macOS-arm64" 1700000000
  SAMPLERATE 48000 0 0
  <MASTERFXLIST
    SHOW 0
    BYPASS 0 0 0
    <JS analysis/loudness_meter ""
      0.000000 - - -
    >
  >
  <TRACK {11111111-1111-1111-1111-111111111111}
    NAME Keys
    <FXCHAIN
      SHOW 0
      BYPASS 0 0 0
      <VST "VST3: Dragonfly Hall Reverb (Michael Willis and Rob vd Berg)" DragonflyHallReverb.vst3 0 "" 285855749{2046504473616C633172666400000000} ""
        BXgKEe5e7f4CAAAAAQAAAAAAAAACAAAAAAAAAAIAAAABAAAAAAAAAAIAAAAAAAAA
        AFByb2dyYW0gMQAQAAAA
      >
      FXID {0B86EDB9-5E3C-0F4E-B0DD-291641A00C65}
      BYPASS 1 0 0
      <AU "AUi: SynthMaster 2 Player (KV331 Audio)" "KV331 Audio: SynthMaster 2 Player" "" 1635085685 1399681129 1798517553
        6QMAAAAAAAA=
      >
      BYPASS 0 1 0
      <VST "VST: ReaEQ (Cockos)" reaeq.vst.dylib 0 "" 1919247729<56535472656571726561657100000000> ""
        cWVlcu5e7f4CAAAAAQAAAAAAAAA=
      >
    >
    <FREEZE 0
      <FXCHAIN
        BYPASS 0 0 0
        <JS utility/volume ""
        >
      >
    >
  >
>
"#;

#[test]
fn an_fx_chain_is_read_entry_by_entry_and_a_frozen_one_is_not_the_tracks() {
    use zonus_model::import::session::FxFormat;
    let s = read(FX_SESSION);
    let fx = &s.tracks[0].fx;
    let got: Vec<(FxFormat, &str, &str, bool)> = fx
        .iter()
        .map(|f| {
            (
                f.format,
                f.display_name.as_str(),
                f.key.as_str(),
                f.bypassed,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                FxFormat::Vst3,
                "Dragonfly Hall Reverb (Michael Willis and Rob vd Berg)",
                "2046504473616C633172666400000000",
                false
            ),
            (
                FxFormat::Au,
                "SynthMaster 2 Player (KV331 Audio)",
                "aumu,Smpi,k331",
                true
            ),
            (FxFormat::Vst2, "ReaEQ (Cockos)", "reaeq.vst.dylib", true),
        ],
        "in order; BYPASS before each, an offline one bypassed; the frozen chain left out"
    );
    assert_eq!(
        fx[0].chunk,
        "<VST \"VST3: Dragonfly Hall Reverb (Michael Willis and Rob vd Berg)\" DragonflyHallReverb.vst3 0 \"\" 285855749{2046504473616C633172666400000000} \"\"\n  BXgKEe5e7f4CAAAAAQAAAAAAAAACAAAAAAAAAAIAAAABAAAAAAAAAAIAAAAAAAAA\n  AFByb2dyYW0gMQAQAAAA\n>",
        "the chunk whole, header to `>`"
    );
    let master: Vec<(FxFormat, &str)> = s
        .master_fx
        .iter()
        .map(|f| (f.format, f.key.as_str()))
        .collect();
    assert_eq!(master, [(FxFormat::Js, "analysis/loudness_meter")]);
}

#[test]
fn chains_are_brought_in_as_plug_ins_and_placeholders_or_left_out_as_cpp_does() {
    use zonus_model::fx_tree;
    use zonus_model::import::session::{FxFormat, ImportedFx};
    use zonus_model::import::session_import::{to_graph, to_graph_importing_fx};
    use zonus_model::plugin::PluginRef;
    use zonus_model::project::Project;
    use zonus_model::schema::key;
    let s = read(FX_SESSION);

    // As C++: no device, and the report says the chains were not imported.
    let plain = to_graph(&s, 48000.0);
    let mut p = Project::new();
    assert!(p.load_graph_from_value(&plain.graph));
    assert!(p.effect_ids(p.tracks()[0]).is_empty());
    assert!(
        plain.report.iter().any(|l| l.contains("not imported")),
        "{:?}",
        plain.report
    );

    // Importing them: the VST3 is on this machine, the rest is not.
    let resolve = |f: &ImportedFx| {
        (f.format == FxFormat::Vst3)
            .then(|| PluginRef::new("vst3", "2046504473616C63", "Dragonfly Hall Reverb"))
    };
    let build = to_graph_importing_fx(&s, 48000.0, &resolve);
    let mut p = Project::new();
    assert!(p.load_graph_from_value(&build.graph));
    let track = p.tracks()[0];
    let devices = p.effect_ids(track);
    let read_box = |d| {
        let b = p.graph().get_box(d).unwrap();
        (
            PluginRef::of(b).unwrap().key(),
            b.get(key::NAME).to_text(),
            b.get(key::BYPASS).to_bool(),
            b.get(key::REAPER_STATE).to_text().starts_with('<'),
        )
    };
    let got: Vec<_> = devices.iter().map(|d| read_box(*d)).collect();
    assert_eq!(
        got,
        [
            (
                "vst3:2046504473616C63".to_string(),
                "Dragonfly Hall Reverb".to_string(),
                false,
                true
            ),
            (
                "reaper:au:aumu,Smpi,k331".into(),
                "SynthMaster 2 Player (KV331 Audio)".into(),
                true,
                true
            ),
            (
                "reaper:vst2:reaeq.vst.dylib".into(),
                "ReaEQ (Cockos)".into(),
                true,
                true
            ),
        ],
        "found, then placeholders the runtime stands in for; bypass and chunk kept"
    );
    let tree = p.fx_tree_ids(track)[0];
    let layout = fx_tree::value_to_index_tree(
        &p.graph().get_box(tree).unwrap().get(key::FX_TREE),
        &devices,
    );
    let mut order = Vec::new();
    fx_tree::collect_devices(&layout, &mut order);
    assert_eq!(order, [0, 1, 2], "a serial chain in REAPER's order");
    let master = p.master_track().unwrap();
    assert_eq!(p.effect_ids(master).len(), 1, "the master's chain too");

    assert!(
        !build.report.iter().any(|l| l.contains("not imported")),
        "C++'s line is replaced: {:?}",
        build.report
    );
    assert!(
        build.report.contains(&"1 plug-in imported without its settings".to_string())
            && build.report.contains(
                &"3 not on this machine (placeholders): SynthMaster 2 Player (KV331 Audio), ReaEQ (Cockos), analysis/loudness_meter"
                    .to_string()
            ),
        "{:?}",
        build.report
    );
}

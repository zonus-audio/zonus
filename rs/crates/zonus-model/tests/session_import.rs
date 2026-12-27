//! A session into a project graph (`Tests_SessionImport.cpp`'s session, the same text): what the
//! graph holds, the media it asks for, and the graph half of binding that media and trimming takes.
//! The oracle compares the whole graph with C++'s on real projects and every fixture.

use std::path::Path;

use zonus_model::boxtime;
use zonus_model::import::session_import::{
    LoadedMedia, TakeWindow, apply_take_windows, attach_media, to_graph,
};
use zonus_model::import::{reaper, rpp};
use zonus_model::project::Project;
use zonus_model::schema::{self, key};
use zonus_model::time::TimeConv;

const SESSION: &str = include_str!("../../../tools/oracle/rpp/session-import.RPP");
const COMPS: &str = include_str!("../../../tools/oracle/rpp/comps-envelopes.RPP");

fn import(text: &str) -> (Project, zonus_model::import::session_import::Build) {
    let s = reaper::read(&rpp::parse(text).unwrap(), "/m/Song.RPP").unwrap();
    let build = to_graph(&s, 48000.0);
    let mut p = Project::new();
    assert!(p.load_graph_from_value(&build.graph));
    (p, build)
}

#[test]
fn the_graph_holds_the_session() {
    let (p, build) = import(SESSION);
    let tracks = p.tracks();
    let names: Vec<String> = tracks.iter().map(|t| p.track_name(*t)).collect();
    assert_eq!(names, ["Drums", "Kick", "Snare", "Master"]);
    let (drums, kick, snare, master) = (tracks[0], tracks[1], tracks[2], tracks[3]);
    assert_eq!((p.parent_of(kick), p.parent_of(snare)), (drums, drums));
    assert!(p.parent_of(drums).is_nil());
    assert!(p.caps(master).unwrap().is_master());
    assert_eq!(p.track_box(master).unwrap().get(key::GAIN).to_double(), 0.5);
    assert_eq!(p.track_box(drums).unwrap().get(key::GAIN).to_double(), 0.75);

    let sends = p.sends(kick);
    assert_eq!(sends.len(), 1);
    assert_eq!(
        (sends[0].target, sends[0].gain, sends[0].tap),
        (snare, 0.5, 0)
    );
    assert!(p.sends(snare).is_empty());

    // The kick file is read once for its two clips; the click item asks for nothing.
    let files: Vec<&Path> = build.media.iter().map(|m| Path::new(&m.file)).collect();
    assert_eq!(
        files,
        [
            Path::new("/m/media/kick.wav"),
            Path::new("/m/media/snare.wav"),
            Path::new("/m/media/gone.wav")
        ]
    );
    assert_eq!(build.media[0].clip_boxes.len(), 2);

    let tc = TimeConv::new(48000.0);
    let first = p.graph().get_box(p.clip_ids(kick)[0]).unwrap();
    assert_eq!(boxtime::start(first, &tc), 96000);
    assert_eq!(boxtime::length(first, &tc), 24000);
    assert_eq!(boxtime::offset(first, &tc), 12000);
    assert_eq!(
        (boxtime::fade_in(first, &tc), boxtime::fade_out(first, &tc)),
        (4800, 2400)
    );
    assert_eq!(first.get(key::NAME).to_text(), "kick 1");
    assert_eq!(first.get(key::GAIN).to_double(), 0.5);

    let click = p.midi_clip(p.midi_clip_ids(drums)[0]).unwrap();
    assert_eq!(click.timeline_start_tick, 0);
    assert_eq!(click.notes().len(), 4, "two seconds of 100 BPM click");
    assert_eq!(
        (click.notes()[0].note_number, click.notes()[1].note_number),
        (76, 77)
    );

    assert_eq!(
        p.view_property(key::METRONOME_DOWNBEAT_HZ).to_double(),
        800.0
    );
    assert_eq!(p.view_property(key::METRONOME_TONE_MS).to_int(), 10);
    assert_eq!(p.view_property(key::SAMPLE_RATE).to_double(), 44100.0);
    let layout = p.view_property(key::OUTPUT_BUS_LAYOUT);
    assert_eq!(
        layout.as_array().unwrap()[0].get("name").to_text(),
        "Out 3/4"
    );
}

#[test]
fn binding_media_names_it_and_a_missing_file_is_noted() {
    let (mut p, build) = import(SESSION);
    let loaded = [
        Some(LoadedMedia {
            media: "kick.wav".into(),
            source_rate: 44100.0,
            channels: 1,
        }),
        Some(LoadedMedia {
            media: "snare.wav".into(),
            source_rate: 48000.0,
            channels: 2,
        }),
    ];
    let mut report = Vec::new();
    let attached = attach_media(&mut p, &build.media, &loaded, &[], Some(&mut report));
    assert_eq!(attached, 3);
    let kick = p.tracks()[1];
    for c in p.clip_ids(kick) {
        assert_eq!(
            p.graph().get_box(c).unwrap().get(key::MEDIA).to_text(),
            "kick.wav"
        );
    }
    assert_eq!(p.media_source_rate(&build.media[0].file), 44100.0);
    assert_eq!(p.missing_media(), ["gone.wav"]);
    assert!(report.is_empty());
}

#[test]
fn takes_are_trimmed_to_their_windows_once_their_sources_are_known() {
    let (mut p, build) = import(COMPS);
    assert_eq!(build.takes.len(), 3, "the comp lanes' items are not takes");
    let take = build.takes[0].take;
    let tw: TakeWindow = build.takes[0].clone();
    apply_take_windows(
        &mut p,
        &build.takes,
        |t| if t == take { 10 * 48000 } else { 0 },
    );
    let tc = TimeConv::new(48000.0);
    let b = p.graph().get_box(take).unwrap();
    assert_eq!(boxtime::trim_l(b, &tc), tw.offset);
    assert_eq!(boxtime::trim_r(b, &tc), 10 * 48000 - tw.offset - tw.length);
    assert_eq!(
        boxtime::slide(b, &tc),
        tw.position - tw.region_start - tw.offset
    );
    let other = p.graph().get_box(build.takes[1].take).unwrap();
    assert!(!other.has(key::TAKE_TRIM_L_SEC), "no audio: left whole");
    let cg = p.comp_group_ids(p.tracks()[0])[0];
    assert_eq!(
        schema::child_ids(p.graph().get_box(cg).unwrap(), key::TAKES).len(),
        3
    );
}

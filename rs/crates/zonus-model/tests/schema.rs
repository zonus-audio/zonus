//! The schema half of `tests/Tests_BoxGraph.cpp` ("box graph"), plus what the C++ suite could not
//! check: that the boxes these builders make have the shape of the boxes the C++ app wrote into the
//! oracle corpus, key for key and type for type.

use std::path::PathBuf;

use zonus_box::{BoxData, BoxGraph, Uuid, Value, ValueType, json};
use zonus_model::boxtime;
use zonus_model::schema::{self, ClipSpec, key, types};
use zonus_model::time::TimeConv;
use zonus_model::timeline::{Comp, CompSegment, Marker, MeterPoint, TempoPoint, TimeSignature};

fn get(g: &BoxGraph, id: Uuid) -> &BoxData {
    g.get_box(id).expect("box exists")
}

#[test]
fn root_and_tracks_with_undo_and_serialization() {
    let mut g = BoxGraph::new();
    let root = schema::create_root(&mut g, "My Song", 128.0);
    assert_eq!(
        get(&g, root).get(key::TEMPO).to_double(),
        128.0,
        "root tempo stored"
    );
    assert_eq!(g.num_boxes(), 1, "one box after root");

    let t1 = schema::add_track(&mut g, root, "Drums", Uuid::nil());
    // Three, not two: a track is born with its default FX tree as a child box, so that nothing
    // downstream has to special-case a track with no insert section at all.
    assert_eq!(
        g.num_boxes(),
        3,
        "addTrack creates the track and its default FX tree"
    );
    assert_eq!(
        schema::child_ids(get(&g, root), key::TRACKS),
        [t1],
        "track linked under root"
    );

    g.set(t1, key::GAIN, 0.5);
    assert_eq!(get(&g, t1).get(key::GAIN).to_double(), 0.5);
    g.undo();
    assert_eq!(
        get(&g, t1).get(key::GAIN).to_double(),
        1.0,
        "undo restores gain"
    );
    g.redo();

    g.undo();
    g.undo(); // the whole addTrack
    assert!(
        g.get_box(t1).is_none(),
        "undo addTrack removes the track box"
    );
    assert!(
        schema::child_ids(get(&g, root), key::TRACKS).is_empty(),
        "and unlinks it"
    );
    assert_eq!(g.num_boxes(), 1, "and its FX tree");
    g.redo();
    assert_eq!(
        schema::child_ids(get(&g, root), key::TRACKS).len(),
        1,
        "redo relinks"
    );
    g.redo();

    let mut g2 = BoxGraph::new();
    assert!(g2.read_from_str(&g.write_to_string()));
    assert_eq!(get(&g2, root).get(key::TEMPO).to_double(), 128.0);
    assert_eq!(schema::child_ids(get(&g2, root), key::TRACKS).len(), 1);
    assert_eq!(
        get(&g2, t1).get(key::GAIN).to_double(),
        0.5,
        "track gain round-trips"
    );
}

#[test]
fn remove_child_of_an_absent_id_records_nothing() {
    let mut g = BoxGraph::new();
    let root = schema::create_root(&mut g, "x", 120.0);
    let mark = g.history_mark();
    schema::remove_child(&mut g, root, key::TRACKS, Uuid::new_v4());
    assert_eq!(g.history_mark(), mark, "an unchanged list is not an edit");
}

#[test]
fn names_child_boxes_tells_children_from_references() {
    let mut g = BoxGraph::new();
    let root = schema::create_root(&mut g, "x", 120.0);
    let a = schema::add_track(&mut g, root, "A", Uuid::nil());
    let fx = get(&g, a).get(key::FX_TREES);
    assert!(
        schema::names_child_boxes(&g, &fx),
        "an FX tree list names children"
    );
    let tracks = get(&g, root).get(key::TRACKS);
    assert!(
        !schema::names_child_boxes(&g, &tracks),
        "a list of tracks does not: a track never holds a track"
    );
    let names: Value = vec![Value::from("not an id")].into();
    assert!(!schema::names_child_boxes(&g, &names));
}

#[test]
fn clip_window_is_written_start_first_through_boxtime() {
    let tc = TimeConv::new(44100.0);
    let mut g = BoxGraph::new();
    let root = schema::create_root(&mut g, "x", 120.0);
    let t = schema::add_track(&mut g, root, "A", Uuid::nil());
    let spec = ClipSpec {
        name: "c".into(),
        start: 22051,
        offset: 7,
        length: 22050,
        ..ClipSpec::default()
    };
    let c = schema::add_clip(&mut g, t, &tc, &spec);
    let b = get(&g, c);
    assert_eq!(boxtime::start(b, &tc), 22051);
    assert_eq!(
        boxtime::length(b, &tc),
        22050,
        "the length is measured from the start just written"
    );
    assert_eq!(boxtime::offset(b, &tc), 7);
    assert!(b.get(key::START_SEC).is_double() && b.get(key::COLOUR).value_type() == ValueType::Int);
    assert!(
        !b.has(key::SOURCE_FILE) && !b.has(key::MEDIA),
        "empty names are not written"
    );
    assert_eq!(schema::child_ids(get(&g, t), key::CLIPS), [c]);
}

#[test]
fn comps_are_written_as_positions_and_clamped() {
    let tc = TimeConv::new(48000.0);
    let mut g = BoxGraph::new();
    let root = schema::create_root(&mut g, "x", 120.0);
    let t = schema::add_track(&mut g, root, "A", Uuid::nil());
    let cg = schema::add_comp_group(&mut g, t, &tc, 48000, 96000, 480);
    let comps = vec![Comp {
        name: "A".into(),
        segments: vec![
            CompSegment {
                from: 0,
                to: 24000,
                lane: 0,
            },
            CompSegment {
                from: 24000,
                to: 96000,
                lane: 1,
            },
        ],
        xfade: 480,
    }];
    schema::write_comps_onto(&mut g, cg, &tc, &comps, 5);
    let b = get(&g, cg);
    assert_eq!(
        b.get(key::ACTIVE_COMP).to_int(),
        0,
        "the active comp is clamped into range"
    );
    let text = b.get(key::COMPS).to_string();
    assert_eq!(
        text,
        r#"[{"name":"A","comp":[{"fromSec":0.0,"toSec":0.5,"take":0},{"fromSec":0.5,"toSec":2.0,"take":1}],"xfadeSec":0.01}]"#
    );
}

#[test]
fn root_lists_are_written_in_their_one_shape() {
    let tc = TimeConv::new(48000.0);
    let tempo = schema::tempo_points_to_value(&[TempoPoint {
        beat: 0.0,
        bpm: 120.0,
        ramp: true,
    }]);
    assert_eq!(
        tempo.to_string(),
        r#"[{"beat":0.0,"bpm":120.0,"ramp":true}]"#
    );
    let meter = schema::meter_points_to_value(&[MeterPoint {
        bar: 2,
        sig: TimeSignature {
            numerator: 7,
            denominator: 8,
        },
    }]);
    assert_eq!(meter.to_string(), r#"[{"bar":2,"num":7,"den":8}]"#);
    let markers = schema::markers_to_value(
        &tc,
        &[Marker {
            start: 48000,
            length: 24000,
            name: "V".into(),
            colour: 0xff00_00ff,
        }],
    );
    assert_eq!(
        markers.to_string(),
        r#"[{"startSec":1.0,"lengthSec":0.5,"name":"V","colour":-16776961}]"#,
        "the colour is the packed ARGB as a signed int, bit for bit as C++ writes it"
    );
}

#[test]
fn clip_playback_travels_and_absent_keys_stay_absent() {
    let tc = TimeConv::new(48000.0);
    let mut g = BoxGraph::new();
    let root = schema::create_root(&mut g, "x", 120.0);
    let t = schema::add_track(&mut g, root, "A", Uuid::nil());
    let a = schema::add_clip(
        &mut g,
        t,
        &tc,
        &ClipSpec {
            media: "m.wav".into(),
            length: 100,
            ..ClipSpec::default()
        },
    );
    g.set(a, key::STRETCH_RATIO, 1.5);
    let b = schema::add_clip(
        &mut g,
        t,
        &tc,
        &ClipSpec {
            length: 100,
            ..ClipSpec::default()
        },
    );
    schema::copy_clip_playback(&mut g, a, b);
    let bb = get(&g, b);
    assert_eq!(bb.get(key::MEDIA).to_text(), "m.wav");
    assert_eq!(bb.get(key::STRETCH_RATIO).to_double(), 1.5);
    assert!(
        !bb.has(key::TRANSPOSE),
        "a key the original lacks stays absent in the copy"
    );
}

#[test]
fn sidechain_keys() {
    assert_eq!(key::sidechain_src_for(0), "sidechainSource");
    assert_eq!(key::sidechain_tap_for(2), "sidechainTap2");
    assert_eq!(schema::param_key("cutoff"), "param.cutoff");
}

// --- the oracle: the corpus boxes the C++ app wrote -------------------------------------------

fn corpus_dir() -> Option<PathBuf> {
    let dir = match std::env::var_os("ZONUS_ORACLE_CORPUS") {
        Some(d) => PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|d| d.join("zonus-oracle-corpus-4/2026-10-19"))
            .find(|d| d.is_dir())?,
    };
    dir.is_dir().then_some(dir)
}

/// Every key the Rust builder writes is on every corpus box of that type, with the same value
/// type: a builder that writes `1` where C++ writes `1.0` would change every fingerprint.
fn assert_shape(corpus: &[(String, Value)], box_type: &str, ours: &BoxData) {
    let mut seen = 0;
    for (project, graph) in corpus {
        for b in graph.get("boxes").as_array().unwrap() {
            if b.get("type").as_str() != Some(box_type) {
                continue;
            }
            seen += 1;
            let props = b.get("props");
            for (k, v) in ours.properties() {
                let theirs = props.get(k);
                assert!(
                    props.has_property(k),
                    "{project}: a C++ {box_type} has no `{k}`"
                );
                assert_eq!(
                    theirs.value_type(),
                    v.value_type(),
                    "{project}: {box_type}.{k} is {} in C++, {} here",
                    theirs,
                    v
                );
            }
        }
    }
    println!(
        "{box_type}: {} keys checked against {seen} C++ boxes",
        ours.properties().count()
    );
    assert!(seen > 0, "the corpus has no {box_type}");
}

#[test]
fn builders_make_the_boxes_cpp_makes() {
    let Some(dir) = corpus_dir() else {
        println!("SKIPPED: no oracle corpus (set ZONUS_ORACLE_CORPUS)");
        return;
    };
    let mut corpus = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "zproj") {
            let text = std::fs::read_to_string(p.join("project.json")).unwrap();
            let v = json::parse(&text).unwrap();
            corpus.push((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                v.get("graph").clone(),
            ));
        }
    }

    let tc = TimeConv::new(48000.0);
    let mut g = BoxGraph::new();
    let root = schema::create_root(&mut g, "x", 120.0);
    let t = schema::add_track(&mut g, root, "A", Uuid::nil());
    let tree = schema::child_ids(get(&g, t), key::FX_TREES)[0];
    let clip = schema::add_clip(
        &mut g,
        t,
        &tc,
        &ClipSpec {
            media: "m.wav".into(),
            length: 100,
            ..ClipSpec::default()
        },
    );
    let cg = schema::add_comp_group(&mut g, t, &tc, 0, 96000, 480);

    assert_shape(&corpus, types::ROOT, get(&g, root));
    assert_shape(&corpus, types::TRACK, get(&g, t));
    assert_shape(&corpus, types::FX_TREE, get(&g, tree));
    assert_shape(&corpus, types::COMP_GROUP, get(&g, cg));
    // Takes are AudioClip boxes too and lack the track-clip keys, so only track clips are compared.
    let clip_corpus: Vec<(String, Value)> = corpus
        .iter()
        .map(|(n, graph)| {
            let take_ids: Vec<String> = graph
                .get("boxes")
                .as_array()
                .unwrap()
                .iter()
                .filter(|b| b.get("type").as_str() == Some(types::COMP_GROUP))
                .flat_map(|b| {
                    b.get("props")
                        .get(key::TAKES)
                        .as_array()
                        .unwrap_or(&[])
                        .iter()
                        .map(Value::to_text)
                        .collect::<Vec<_>>()
                })
                .collect();
            let boxes: Value = graph
                .get("boxes")
                .as_array()
                .unwrap()
                .iter()
                .filter(|b| !take_ids.contains(&b.get("id").to_text()))
                .cloned()
                .collect();
            (
                n.clone(),
                zonus_box::Object::new().with("boxes", boxes).into(),
            )
        })
        .collect();
    assert_shape(&clip_corpus, types::AUDIO_CLIP, get(&g, clip));
}

/// Files hold an opaque colour both ways: as a negative number and as one past the 32-bit integers.
#[test]
fn a_colour_reads_the_same_from_either_form() {
    for stored in [0xff33_66cc_u32 as i32 as i64, 0xff33_66cc] {
        assert_eq!(schema::colour_argb(&stored.into()), 0xff33_66cc);
    }
    assert_eq!(schema::colour_argb(&Value::Void), 0, "none of its own");
}

use serde_json::{Value, json};
use zonus_agent_protocol::{AgentError, TempoRequest, TimelineEdit};
use zonus_app_core::agent::{edit_tempo, edit_timeline};
use zonus_box::{Uuid, json as document_json};
use zonus_model::boxtime;
use zonus_model::midi_clip::{MidiClip, Note};
use zonus_model::project::{ClipInput, Project};
use zonus_model::tempo_map::{PPQN, TempoMap};

fn document(project: &Project) -> Value {
    let json =
        document_json::to_string(&project.graph().to_value(), document_json::Spacing::Pretty);
    let mut document: Value = serde_json::from_str(&json).unwrap();
    for node in document["boxes"].as_array_mut().unwrap() {
        // BoxGraph can restore an absent property as Void, which is serialised as null.
        node["props"]
            .as_object_mut()
            .unwrap()
            .retain(|_, value| !value.is_null());
    }
    document
}

fn edit_once(project: &mut Project, request: Value) {
    let before = document(project);
    let (steps, _) = project.graph().history_steps();
    let tool = request["tool"].clone();
    let request = serde_json::from_value(request).unwrap();
    let response = edit_tempo(project, request).unwrap();
    assert_eq!(
        serde_json::to_value(response).unwrap(),
        json!({"tool": tool, "changed": true})
    );
    let after = document(project);
    assert_ne!(after, before);
    assert_eq!(project.graph().history_steps(), (steps + 1, 0));
    project.undo();
    assert_eq!(document(project), before);
    project.redo();
    assert_eq!(document(project), after);
}

fn assert_near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1.0e-8, "{actual} != {expected}");
}

#[test]
fn named_regions_use_the_current_aligned_tempo_map_for_both_tempo_tools() {
    let mut project = Project::new();
    project.set_tempo(120.0);
    project.add_tempo_point(8.0, 160.0, true);
    let rate = project.sample_rate();
    let time = project.time_conv();
    project.add_marker(time.to_samples(1.0), "Chorus", 0, rate as i64);
    project.add_marker(time.to_samples(3.0), "Chorus", 0, 0);
    edit_once(&mut project, json!({"tool":"align_bars","position":1.5}));
    let map = project.tempo_map();
    let beats = json!({"start": map.time_to_beat(1.0), "end": map.time_to_beat(2.0)});
    for (tool, parameter, value) in [
        ("scale_tempo", "factor", 0.75),
        ("ritardando", "to_bpm", 80.0),
    ] {
        let mut request = json!({"tool": tool, "range": beats, parameter: value});
        edit_once(&mut project, request.clone());
        let expected = project.tempo_map();
        project.undo();
        request["range"] = json!({"region": "Chorus"});
        edit_once(&mut project, request);
        assert_eq!(project.tempo_map(), expected);
        project.undo();
    }

    project.add_marker(time.to_samples(3.0), "Chorus", 0, rate as i64);
    let before = document(&project);
    let steps = project.graph().history_steps();
    for (name, error) in [
        (
            "chorus",
            AgentError::RegionNotFound {
                name: "chorus".into(),
            },
        ),
        (
            "Chorus",
            AgentError::AmbiguousRegion {
                name: "Chorus".into(),
            },
        ),
    ] {
        let request = serde_json::from_value(json!({
            "tool": "scale_tempo", "range": {"region": name}, "factor": 0.75
        }))
        .unwrap();
        assert_eq!(edit_tempo(&mut project, request), Err(error));
    }
    assert_eq!(document(&project), before);
    assert_eq!(project.graph().history_steps(), steps);
}

#[test]
fn marker_edits_validate_sample_edges_and_add_one_undo_step() {
    let mut project = Project::new();
    let before = document(&project);
    let steps = project.graph().history_steps();
    for position in [-1.0, f64::NAN, f64::MAX] {
        assert_eq!(
            edit_timeline(
                &mut project,
                TimelineEdit::AddMarker {
                    name: "Flag".into(),
                    position
                }
            ),
            Err(AgentError::InvalidMarkerPosition)
        );
    }
    for (start, end) in [(2.0, 1.0), (1.0, 1.0 + 1e-8), (0.0, f64::INFINITY)] {
        assert_eq!(
            edit_timeline(
                &mut project,
                TimelineEdit::AddRegion {
                    name: "Chorus".into(),
                    start,
                    end
                }
            ),
            Err(AgentError::InvalidRegionRange)
        );
    }
    assert_eq!(document(&project), before);
    assert_eq!(project.graph().history_steps(), steps);

    let response = edit_timeline(
        &mut project,
        TimelineEdit::AddMarker {
            name: "Flag".into(),
            position: 0.25,
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(response).unwrap(),
        json!({
            "tool": "add_marker",
            "marker": {"name": "Flag", "start_seconds": 0.25, "length_seconds": 0.0, "colour_argb": 0}
        })
    );
    assert_eq!(project.graph().history_steps(), (steps.0 + 1, 0));
    project.undo();
    assert_eq!(document(&project), before);
}

#[test]
fn agent_tempo_points_use_the_aligned_grid_and_meter_uses_zero_based_bars() {
    let mut project = Project::new();
    project.set_tempo(120.0);
    edit_once(&mut project, json!({"tool":"align_bars","position":1.5}));
    assert_near(project.tempo_map().time_to_beat(1.5), 4.0);
    edit_once(
        &mut project,
        json!({"tool":"set_tempo_point","position":5.0,"bpm":90.0,"transition":"ramp"}),
    );
    assert_near(project.tempo_map().points()[1].beat, 4.0);
    assert_near(project.tempo_map().tempo_at(3.0), 105.0);
    edit_once(
        &mut project,
        json!({"tool":"set_tempo_point","position":5.0,"bpm":90.0,"transition":"jump"}),
    );
    assert_near(project.tempo_map().tempo_at(3.0), 120.0);
    edit_once(
        &mut project,
        json!({"tool":"remove_tempo_point","position":5.0}),
    );
    assert_eq!(project.tempo_map().points().len(), 1);
    edit_once(
        &mut project,
        json!({"tool":"set_meter","bar":2,"signature":"7/8"}),
    );
    let meter = project.meter_map();
    assert_eq!(meter.points()[1].bar, 2);
    assert_eq!(meter.points()[1].sig.numerator, 7);
    assert_near(meter.bar_start_beat(3), 11.5);
}

#[test]
fn agent_scale_tempo_preserves_outside_ramps_and_scales_internal_jumps() {
    let mut project = Project::new();
    project.set_tempo(120.0);
    project.add_tempo_point(4.0, 160.0, true);
    project.add_tempo_point(8.0, 100.0, false);
    project.add_tempo_point(12.0, 140.0, true);
    let before = project.tempo_map();
    edit_once(
        &mut project,
        json!({"tool":"scale_tempo","range":{"start":2.0,"end":10.0},"factor":0.5}),
    );
    let after = project.tempo_map();
    for beat in [0.0, 1.0, 1.999, 10.0, 11.0, 12.0, 13.0] {
        assert_near(after.tempo_at(beat), before.tempo_at(beat));
    }
    for beat in [2.0, 3.0, 4.0, 7.999, 8.0, 9.0, 9.999] {
        assert_near(after.tempo_at(beat), before.tempo_at(beat) * 0.5);
        assert_near(after.time_to_beat(after.beat_to_time(beat)), beat);
    }
    let seconds = 6.0 * (140.0_f64 / 120.0).ln() + 12.0 * (80.0_f64 / 70.0).ln();
    assert_near(after.beat_to_time(4.0), seconds);
}

#[test]
fn agent_ritardando_keeps_midi_ticks_and_following_audio_on_the_grid() {
    let mut project = Project::new();
    let rate = 48_000;
    project.prepare_for_engine(f64::from(rate));
    project.set_tempo(120.0);
    let audio_track = project.add_track("Audio", Uuid::nil());
    let clip = project.add_clip(
        audio_track,
        &ClipInput {
            name: "Audio".into(),
            start: i64::from(rate),
            length: i64::from(rate) * 2,
            media: "audio.wav".into(),
            ..ClipInput::default()
        },
        "",
    );
    project.note_media_length("audio.wav", Some(i64::from(rate) * 2));
    edit_once(
        &mut project,
        json!({"tool":"follow_tempo","clip_id":clip,"on":true}),
    );
    assert!(project.is_clip_following_tempo(clip));

    let midi_track = project.add_track("MIDI", Uuid::nil());
    let mut midi = MidiClip::default();
    midi.timeline_start_tick = i64::from(PPQN) * 2;
    midi.add_note(Note {
        start_tick: i64::from(PPQN) * 2,
        length_ticks: 240,
        note_number: 60,
        velocity: 100,
        channel: 1,
    });
    let midi_id = project.add_midi_clip_box(midi_track, &midi);
    let clip_beats = |project: &Project, map: &TempoMap| {
        let b = project.graph().get_box(clip).unwrap();
        let tc = project.time_conv();
        let start = boxtime::start(b, &tc);
        (
            map.time_to_beat(tc.to_seconds(start)),
            map.time_to_beat(tc.to_seconds(start + boxtime::length(b, &tc))),
        )
    };
    let before = project.tempo_map();
    let start_end = clip_beats(&project, &before);
    edit_once(
        &mut project,
        json!({"tool":"ritardando","range":{"start":2.0,"end":6.0},"to_bpm":80.0}),
    );
    let after = project.tempo_map();
    assert_near(after.tempo_at(4.0), 100.0);
    assert_near(after.tempo_at(6.0), 80.0);
    assert!(after.beat_to_time(4.0) > before.beat_to_time(4.0));
    assert_eq!(project.midi_clip(midi_id).unwrap(), midi);
    let (start, end) = clip_beats(&project, &after);
    assert_near(start, start_end.0);
    assert!(
        (end - start_end.1).abs() < 0.0001,
        "{end} vs {}",
        start_end.1
    );
    assert!(project.clip_stretch_ratio(clip) > 1.0);
    edit_once(
        &mut project,
        json!({"tool":"follow_tempo","clip_id":clip,"on":false}),
    );
    assert!(!project.is_clip_following_tempo(clip));
}

#[test]
fn agent_invalid_tempo_edits_and_no_ops_preserve_the_graph_and_redo() {
    let mut project = Project::new();
    project.set_tempo(120.0);
    let track = project.add_track("MIDI", Uuid::nil());
    let midi = project.add_midi_clip_box(track, &MidiClip::default());
    project.add_tempo_point(4.0, 100.0, true);
    project.undo();
    let before = document(&project);
    let history = project.graph().history_steps();
    for (input, error) in [
        (
            json!({"tool":"remove_tempo_point","position":0.0}),
            AgentError::TempoAnchorFixed,
        ),
        (
            json!({"tool":"remove_tempo_point","position":4.0}),
            AgentError::TempoPointNotFound,
        ),
        (
            json!({"tool":"scale_tempo","range":{"start":4.0,"end":2.0},"factor":2.0}),
            AgentError::InvalidTempoRange,
        ),
        (
            json!({"tool":"scale_tempo","range":{"start":0.0,"end":4.0},"factor":0.0}),
            AgentError::InvalidTempoFactor,
        ),
        (
            json!({"tool":"scale_tempo","range":{"start":0.0,"end":4.0},"factor":10.0}),
            AgentError::InvalidTempoBpm,
        ),
        (
            json!({"tool":"ritardando","range":{"start":0.0,"end":4.0},"to_bpm":130.0}),
            AgentError::InvalidTempoBpm,
        ),
        (
            json!({"tool":"set_meter","bar":1,"signature":"4294967300/4"}),
            AgentError::InvalidMeter,
        ),
        (
            json!({"tool":"follow_tempo","clip_id":midi,"on":false}),
            AgentError::AudioClipRequired { clip_id: midi },
        ),
    ] {
        let request: TempoRequest = serde_json::from_value(input).unwrap();
        assert_eq!(edit_tempo(&mut project, request), Err(error));
    }
    for input in [
        json!({"tool":"scale_tempo","range":{"start":0.0,"end":4.0},"factor":1.0}),
        json!({"tool":"align_bars","position":0.0}),
    ] {
        let no_op = serde_json::from_value(input).unwrap();
        assert!(!edit_tempo(&mut project, no_op).unwrap().changed);
    }
    assert_eq!(document(&project), before);
    assert_eq!(project.graph().history_steps(), history);
}

#[test]
fn agent_ritardando_keeps_a_jump_at_the_end_of_the_range() {
    let mut project = Project::new();
    project.set_tempo(120.0);
    project.add_tempo_point(8.0, 140.0, false);
    edit_once(
        &mut project,
        json!({"tool":"ritardando","range":{"start":4.0,"end":8.0},"to_bpm":80.0}),
    );
    let after = project.tempo_map();
    assert_near(after.tempo_at(6.0), 100.0);
    assert_near(after.tempo_at(8.0), 140.0);
    assert_near(after.tempo_at(10.0), 140.0);
}

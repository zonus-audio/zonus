//! Detect Tempo from Clip and Detect Bars (the C++ `ArrangementView::detectTempoFromClip`,
//! `detectBarsFromClip`): a clip of clicks at 100 BPM, accented every fourth, analysed as the app
//! does it -- the request on the message thread, the run, the result applied as one undo step --
//! and the words for a clip too short.

use zonus_app_core::session::Session;
use zonus_app_core::tempo_detect::*;
use zonus_media::source::make_ram_source;
use zonus_model::project::ClipInput;

const SR: f64 = 48_000.0;

/// `seconds` of clicks at `bpm`, every fourth louder (a downbeat).
fn clicks(bpm: f64, seconds: f64) -> Vec<f32> {
    let n = (seconds * SR) as usize;
    let mut x = vec![0.0f32; n];
    let beat = 60.0 / bpm * SR;
    let mut i = 0;
    while (i as f64 * beat) < n as f64 {
        let at = (i as f64 * beat) as usize;
        let amp = if i % 4 == 0 { 0.9 } else { 0.4 };
        for k in 0..400.min(n - at) {
            let decay = (-(k as f32) / 60.0).exp();
            x[at + k] += amp * decay * ((k as f32) * 0.35).sin();
        }
        i += 1;
    }
    x
}

fn clip_of(s: &mut Session, audio: &[f32]) -> (zonus_box::Uuid, ClipAudio) {
    let track = s.project.add_track("Drums", Default::default());
    let clip = s.project.add_clip(
        track,
        &ClipInput {
            name: "Clicks".into(),
            length: audio.len() as i64,
            source_rate: SR,
            ..Default::default()
        },
        "",
    );
    let audio = ClipAudio {
        source: make_ram_source(vec![audio.to_vec()]),
        source_offset: 0,
        start_sample: 0,
        length_samples: audio.len() as i64,
        source_rate: SR,
    };
    (clip, audio)
}

#[test]
fn detect_tempo_writes_the_tempo_map_and_the_clips_own_tempo_as_one_step() {
    let mut s = Session::untitled(SR, 24);
    let (clip, audio) = clip_of(&mut s, &clicks(100.0, 30.0));
    let before = s.project.tempo_map().tempo_at(0.0);
    let req = request(&s.project, Detection::Tempo, clip, audio, SR).unwrap();
    let mut last = 0.0;
    let found = run(&req, &mut |f| last = f);
    let said = apply(&mut s.project, &req, found);
    let tempo = s.project.tempo_map().tempo_at(4.0);
    println!(
        "{said:?}; tempo {tempo:.2}, the clip's {:.2}, progress {last}",
        s.project.clip_native_tempo(clip)
    );
    assert_eq!(said.title, "Detect Tempo");
    assert!(
        said.text.starts_with("Detected a steady 100.0 BPM"),
        "{}",
        said.text
    );
    assert!((tempo - 100.0).abs() < 0.5, "the project's tempo: {tempo}");
    assert!(
        (s.project.clip_native_tempo(clip) - 100.0).abs() < 0.5,
        "the clip's own"
    );
    assert_eq!(last, 1.0, "progress to the end");
    s.project.undo();
    let undone = s.project.tempo_map().tempo_at(4.0);
    assert_eq!(undone, before, "one undo step takes it all back");
    assert_eq!(s.project.clip_native_tempo(clip), 0.0);
}

#[test]
fn detect_bars_writes_a_per_bar_map_in_the_projects_meter() {
    let mut s = Session::untitled(SR, 24);
    s.project
        .set_tempo_points(vec![zonus_model::timeline::TempoPoint {
            beat: 0.0,
            bpm: 100.0,
            ramp: false,
        }]);
    let (clip, audio) = clip_of(&mut s, &clicks(100.0, 30.0));
    let req = request(&s.project, Detection::Bars, clip, audio, SR).unwrap();
    let found = run(&req, &mut |_| {});
    let said = apply(&mut s.project, &req, found);
    println!("{said:?}");
    assert_eq!(said.title, "Detect Bars");
    assert!(said.text.starts_with("Detected "), "{}", said.text);
    assert!(
        said.text.contains("bars in 4/4 near 100 BPM"),
        "{}",
        said.text
    );
    let tempo = s.project.tempo_map().tempo_at(8.0);
    assert!((tempo - 100.0).abs() < 1.0, "the bars' tempo: {tempo}");
}

#[test]
fn a_clip_too_short_or_with_nothing_to_find_says_so_and_changes_nothing() {
    let mut s = Session::untitled(SR, 24);
    let (clip, audio) = clip_of(&mut s, &vec![0.0; 1000]);
    let e = request(&s.project, Detection::Tempo, clip, audio.clone(), SR)
        .err()
        .unwrap();
    assert_eq!(e.text, "The clip is too short to estimate a tempo.");
    let e = request(&s.project, Detection::Bars, clip, audio, SR)
        .err()
        .unwrap();
    assert_eq!(e.text, "The clip is too short.");

    let (clip, audio) = clip_of(&mut s, &vec![0.0; (10.0 * SR) as usize]);
    let mark = s.project.graph().history_mark();
    let req = request(&s.project, Detection::Tempo, clip, audio.clone(), SR).unwrap();
    let said = apply(&mut s.project, &req, run(&req, &mut |_| {}));
    assert_eq!(said.text, "Couldn't find a clear tempo in this clip.");
    let req = request(&s.project, Detection::Bars, clip, audio, SR).unwrap();
    let said = apply(&mut s.project, &req, run(&req, &mut |_| {}));
    assert_eq!(
        said.text,
        "Couldn't detect bars near 120 BPM. Set the project tempo close to the feel and try again."
    );
    assert_eq!(s.project.graph().history_mark(), mark, "nothing written");
}

#[test]
fn detect_beat_grid_writes_a_point_per_beat_near_the_projects_tempo() {
    let mut s = Session::untitled(SR, 24);
    s.project
        .set_tempo_points(vec![zonus_model::timeline::TempoPoint {
            beat: 0.0,
            bpm: 100.0,
            ramp: false,
        }]);
    let (clip, audio) = clip_of(&mut s, &clicks(100.0, 20.0));
    let req = request(&s.project, Detection::BeatGrid, clip, audio.clone(), SR).unwrap();
    let mark = s.project.graph().history_mark();
    let said = apply(&mut s.project, &req, run(&req, &mut |_| {}));
    let points = s.project.tempo_map().points().len();
    println!("{said:?}; {points} points");
    assert_eq!(said.title, "Detect Beat Grid");
    assert!(said.text.starts_with("Tracked "), "{}", said.text);
    assert!(
        said.text
            .contains("beats near 100 BPM \u{2014} the grid follows the performance."),
        "{}",
        said.text
    );
    assert!(points > 20, "a point per beat");
    assert!((s.project.tempo_map().tempo_at(8.0) - 100.0).abs() < 2.0);
    s.project.undo();
    let depth = s.project.graph().history_mark().depth;
    assert_eq!(depth, mark.depth, "one undo step");

    let (clip, audio) = clip_of(&mut s, &vec![0.0; 1000]);
    let e = request(&s.project, Detection::BeatGrid, clip, audio, SR)
        .err()
        .unwrap();
    assert_eq!(
        (e.title, e.text.as_str()),
        ("Detect Beat Grid", "The clip is too short.")
    );
    let (clip, audio) = clip_of(&mut s, &vec![0.0; (10.0 * SR) as usize]);
    let req = request(&s.project, Detection::BeatGrid, clip, audio, SR).unwrap();
    let said = apply(&mut s.project, &req, run(&req, &mut |_| {}));
    assert_eq!(
        said.text,
        "Couldn't track a clear beat near 100 BPM. Set the project tempo close to the feel and try again."
    );
}

#[test]
fn align_bars_slides_the_grid_so_the_nearest_bar_line_is_at_the_playhead() {
    // 120 BPM, 4/4: a bar is 2 s. At 4.6 s the nearest bar line (4 s, bar 3) moves onto it.
    let mut s = Session::untitled(SR, 24);
    let mark = s.project.graph().history_mark();
    align_bars(&mut s.project, 4.6);
    let tm = s.project.tempo_map();
    let beat = tm.time_to_beat(4.6);
    println!("offset {} beat at the playhead {beat}", tm.beat_offset());
    assert!(
        (beat - 8.0).abs() < 1e-9,
        "bar 3's line under the playhead: {beat}"
    );
    s.project.undo();
    let depth = s.project.graph().history_mark().depth;
    assert_eq!(depth, mark.depth, "one undo step");
    // Nearer the next bar line (5.4 s: 0.6 s to 6 s), that one comes back.
    align_bars(&mut s.project, 5.4);
    let beat = s.project.tempo_map().time_to_beat(5.4);
    assert!((beat - 12.0).abs() < 1e-9, "{beat}");
}

#[test]
fn a_clips_menu_offers_the_analyses_on_one_clip_and_align_bars_always() {
    // C++ `ArrangementViewClipMenu`: an analysis reads ONE clip and writes the project's tempo
    // map, so over a selection of several it is not offered; Align Bars needs no clip.
    use zonus_app_core::menu_rows::MenuRow;
    let enabled = |rows: &[MenuRow]| -> Vec<(String, bool)> {
        rows.iter()
            .filter_map(|r| match r {
                MenuRow::Item { label, enabled, .. } => Some((label.clone(), *enabled)),
                _ => None,
            })
            .collect()
    };
    let one = enabled(&clip_menu_rows(false));
    println!("{one:?}");
    assert_eq!(
        one,
        [
            ("Detect Tempo from Clip".into(), true),
            ("Detect Bars (auto downbeats)".into(), true),
            ("Align Bars to Playhead".into(), true),
            ("Detect Beat Grid (follow tempo)".into(), true),
        ]
    );
    let several = enabled(&clip_menu_rows(true));
    let live: Vec<&str> = several
        .iter()
        .filter(|(_, e)| *e)
        .map(|(l, _)| l.as_str())
        .collect();
    assert_eq!(live, ["Align Bars to Playhead"]);
}

//! The arrangement's view model: where the lanes are (the C++ `TrackLayout`), where the grid lines
//! fall, the one scroll state and the zoom gestures, and what each strip is told to draw.

use zonus_app_core::arrangement::{Arrangement, ClipKind, INDENT_STEP, content_end_seconds};
use zonus_app_core::grid_lines::{GridLineKind, for_each_grid_line};
use zonus_app_core::track_layout::{
    DEFAULT_TRACK_COLOUR, MIN_TRACK_HEIGHT, SMALL_TRACK_HEIGHT, TrackRows, total_height,
};
use zonus_app_core::view_state::{View, ViewState};
use zonus_box::Uuid;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::{ClipInput, Project, TrackView};
use zonus_model::timeline::TimeSignature;

const SR: f64 = 48000.0;

/// A master, a folder with two children (one 200 px tall), and a track with a clip, at 120 BPM.
struct Fx {
    p: Project,
    folder: Uuid,
    child: Uuid,
    tall: Uuid,
    last: Uuid,
}

fn fx() -> Fx {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.ensure_master_track();
    p.set_tempo(120.0);
    let folder = p.add_track("Band", Uuid::nil());
    let child = p.add_track("Bass", folder);
    let tall = p.add_track("Keys", folder);
    let last = p.add_track("Vox", Uuid::nil());
    p.set_track_height(tall, 200);
    p.set_track_colour(folder, 0xff10_2030);
    Fx {
        p,
        folder,
        child,
        tall,
        last,
    }
}

fn names(rows: &TrackRows, lanes: &[zonus_app_core::track_layout::LaneRow]) -> Vec<String> {
    lanes
        .iter()
        .map(|l| rows.tracks[l.index].name.clone())
        .collect()
}

#[test]
fn lanes_stack_by_height_and_fold_with_their_folders() {
    let mut f = fx();
    let rows = TrackRows::of(&f.p);
    let lanes = rows.lanes(1.0, false);
    assert_eq!(
        names(&rows, &lanes),
        ["Band", "Bass", "Keys", "Vox"],
        "the master's lane is not shown by default"
    );
    let d = zonus_app_core::track_layout::DEFAULT_TRACK_HEIGHT;
    let tops: Vec<i32> = lanes.iter().map(|l| l.top).collect();
    assert_eq!(tops, [0, d, 2 * d, 2 * d + 200]);
    assert_eq!(total_height(&lanes), 3 * d + 200);
    assert!(rows.tracks[rows.find(f.folder).unwrap()].folder);
    assert_eq!(
        rows.tracks[rows.find(f.last).unwrap()].colour,
        DEFAULT_TRACK_COLOUR
    );

    // Small children: a 22 px strip each; collapsed: gone, and the rows renumber.
    f.p.set_track_collapse(f.folder, 1);
    let rows = TrackRows::of(&f.p);
    let lanes = rows.lanes(1.0, false);
    assert_eq!(lanes[1].height, SMALL_TRACK_HEIGHT);
    assert!(lanes[1].small && lanes[2].small);
    f.p.set_track_collapse(f.folder, 2);
    let rows = TrackRows::of(&f.p);
    let lanes = rows.lanes(1.0, false);
    assert_eq!(names(&rows, &lanes), ["Band", "Vox"]);
    assert_eq!(lanes[1].row, 1, "alternating by row on screen");

    // Hidden unless peeking; the vertical zoom scales and clamps.
    f.p.set_track_collapse(f.folder, 0);
    f.p.set_track_hidden(f.child, TrackView::Arrangement, true);
    let rows = TrackRows::of(&f.p);
    assert_eq!(names(&rows, &rows.lanes(1.0, false)).len(), 3);
    assert_eq!(names(&rows, &rows.lanes(1.0, true)).len(), 4);
    let z = rows.lanes(0.1, false);
    assert!(
        z.iter().all(|l| l.height == MIN_TRACK_HEIGHT),
        "never under the minimum: {z:?}"
    );
    let _ = f.tall;
}

#[test]
fn grid_lines_are_rounded_once_and_bounded_on_both_sides() {
    let mut p = Project::new();
    p.add_meter_point(
        2,
        TimeSignature {
            numerator: 3,
            denominator: 4,
        },
    );
    let meter = p.meter_map();
    let ppb = 10.5;
    let mut lines = Vec::new();
    let mut bars = Vec::new();
    for_each_grid_line(
        &meter,
        ppb,
        100,
        180,
        1.0,
        true,
        &mut |x, k| lines.push((x, k)),
        &mut |bar, x, sig| bars.push((bar, x, sig.numerator)),
    );
    // Bars at beats 0, 4, 8, 11, 14, 17: x 0, 42, 84, 115.5, 147, 178.5 -- halves to the even
    // pixel.
    assert_eq!(bars, [(2, 84, 3), (3, 116, 3), (4, 147, 3), (5, 178, 3)]);
    assert!(lines.contains(&(116, GridLineKind::Bar)));
    assert!(
        lines.iter().all(|(x, _)| (100..=180).contains(x)),
        "{lines:?}"
    );
    // A sub step of a beat lands on every beat; the beat's line is the one drawn last.
    let at_126: Vec<_> = lines
        .iter()
        .filter(|(x, _)| *x == 126)
        .map(|l| l.1)
        .collect();
    assert_eq!(at_126, [GridLineKind::Sub, GridLineKind::Beat], "{lines:?}");
    // Closer than six pixels, the sub grid is not drawn.
    let mut n = 0;
    for_each_grid_line(
        &meter,
        4.0,
        0,
        400,
        0.5,
        false,
        &mut |_, k| n += (k == GridLineKind::Sub) as i32,
        &mut |_, _, _| {},
    );
    assert_eq!(n, 0);
}

#[test]
fn one_scroll_keeps_the_strips_together_and_the_zoom_holds_its_anchor() {
    let mut f = fx();
    f.p.add_clip(
        f.last,
        &ClipInput {
            name: "take".into(),
            start: 4 * 48000,
            length: 60 * 48000,
            ..Default::default()
        },
        "take.wav",
    );
    let mut v = ViewState::default();
    v.set_meter_map(f.p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&f.p, &v);
    a.set_size(&v, 800.0, 200.0);
    // 64 s at 120 BPM is 128 beats, at 28 px a beat; and 200 px of air.
    assert_eq!(a.content_width(&v), 128.0 * 28.0 + 200.0);
    a.scroll_to(&v, 1.0e9, 1.0e9);
    assert_eq!(
        a.scroll_x,
        a.content_width(&v) - 800.0,
        "clamped to the end"
    );
    let d = f64::from(zonus_app_core::track_layout::DEFAULT_TRACK_HEIGHT);
    assert_eq!(a.scroll_y, 3.0 * d + 200.0 + 46.0 - 200.0);

    // ⌘-wheel at x 300: the time under the pointer stays under it.
    a.scroll_to(&v, 500.0, 0.0);
    let before = a.seconds_at_x(&v, a.scroll_x + 300.0);
    a.zoom_x(&mut v, 1.25, 300.0);
    let after = a.seconds_at_x(&v, a.scroll_x + 300.0);
    assert!((before - after).abs() < 1e-9, "{before} -> {after}");
    assert_eq!(v.zoom_x(), 1.25);

    // ⌥-wheel: the lane under the pointer keeps the pointer at the same fraction of it.
    a.scroll_to(&v, 0.0, 0.0);
    a.zoom_y(&mut v, 2.0, 150.0);
    let keys = a.lanes()[2];
    assert_eq!(keys.height, 400);
    assert!(
        (a.scroll_y + 150.0 - (f64::from(keys.top) + (150.0 - 2.0 * d) / 200.0 * 400.0)).abs()
            < 1.0,
        "scroll {}",
        a.scroll_y
    );

    // The scenes: the ruler's bars and the lanes' clip from the same scroll, tall enough to show
    // every lane.
    a.zoom_reset(&mut v);
    a.set_size(&v, 800.0, 1000.0);
    a.scroll_to(&v, 56.0, 0.0);
    let ruler = a.ruler(&v, Some((2.0, 4.0)));
    assert_eq!(
        ruler.bars[0],
        (-56.0, "1".into()),
        "bar 1 off the left edge"
    );
    assert_eq!(ruler.bars[1].0, 56.0, "bar 2 at beat 4");
    assert_eq!(ruler.looped, Some((56.0, 168.0)));
    assert_eq!(a.on_screen(&v, 3.0), Some(112.0), "the playhead's x");
    let lanes = a.lanes_scene(&f.p, &v);
    assert_eq!(a.on_screen(&v, 0.0), None, "off screen");
    let clip = &lanes.clips[0];
    assert_eq!(clip.kind, ClipKind::Audio);
    assert_eq!((clip.x, clip.name.as_str()), (8.0 * 28.0 - 56.0, "take"));
    let vox = a.lanes()[3];
    assert_eq!(
        (clip.y, clip.h),
        (vox.top as f32 + 4.0, vox.base as f32 - 10.0)
    );
    assert_eq!(clip.colour, DEFAULT_TRACK_COLOUR, "the track's colour");
}

#[test]
fn headers_carry_their_folders_rails_and_the_content_ends_at_the_last_clip_of_any_kind() {
    let mut f = fx();
    let mut v = ViewState::default();
    v.select_track(Some(f.child));
    let mut a = Arrangement::default();
    a.refresh(&f.p, &v);
    a.set_size(&v, 800.0, 1000.0);
    let h = a.headers(&v);
    let bass = h.rows.iter().find(|r| r.name == "Bass").unwrap();
    assert_eq!(bass.rails, [(0.0, 0xff10_2030)], "the folder's colour");
    assert_eq!(bass.indent, INDENT_STEP);
    assert!(bass.selected && bass.folder.is_none());
    assert_eq!(h.rows[0].folder, Some(0));

    // A MIDI clip ending at beat 40 is the end, at 120 BPM 20 s.
    let mut riff = MidiClip::default();
    riff.name = "riff".into();
    riff.timeline_start_tick = 960 * 8;
    riff.window_length_ticks = 960 * 32;
    f.p.add_midi_clip_box(f.last, &riff);
    assert_eq!(content_end_seconds(&f.p, &f.p.tempo_map()), 20.0);
    a.refresh(&f.p, &v);
    let midi = a.lanes_scene(&f.p, &v);
    let riff = midi
        .clips
        .iter()
        .find(|c| c.kind == ClipKind::Midi)
        .unwrap();
    assert_eq!((riff.x, riff.w), (8.0 * 28.0, 32.0 * 28.0));
    let _ = (View::Arrangement, f.tall);
}

/// A stereo file's summary -- silent for a second, then the left at 0.5 and the right at -0.25
/// for a second -- written beside the project as a save writes it. The file itself is not needed:
/// the summary draws it.
fn media_with_peaks(p: &mut Project, tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("zonus-waves-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (media, peaks) = (dir.join("media"), dir.join("peaks"));
    std::fs::create_dir_all(&media).unwrap();
    std::fs::create_dir_all(&peaks).unwrap();
    let n = 48000;
    let mut l = vec![0.0f32; 2 * n];
    let mut r = vec![0.0f32; 2 * n];
    l[n..].fill(0.5);
    r[n..].fill(-0.25);
    let mut w = zonus_media::peaks::WaveformPeaks::default();
    w.build(&[l, r]);
    std::fs::write(peaks.join("clip_0.wfc"), w.to_bytes()).unwrap();
    p.set_media_folders(&media, &peaks);
    // What the engine reports when it opens the file.
    p.note_media_length("clip_0.wav", Some(2 * n as i64));
    dir
}

#[test]
fn an_audio_clip_draws_its_summary_scaled_by_its_gain_and_fades_and_a_midi_clip_its_notes() {
    let mut f = fx();
    let dir = media_with_peaks(&mut f.p, "waves");
    let clip = f.p.add_clip(
        f.last,
        &ClipInput {
            name: "take".into(),
            start: 0,
            length: 2 * 48000,
            media: "clip_0.wav".into(),
            ..Default::default()
        },
        "/elsewhere/take.wav",
    );
    let mut v = ViewState::default();
    let mut a = Arrangement::default();
    a.refresh(&f.p, &v);
    a.set_size(&v, 800.0, 1000.0);
    let wave_of = |a: &mut Arrangement, v: &ViewState, p: &Project| {
        let s = a.lanes_scene(p, v);
        let c = s.clips.iter().find(|c| c.id == clip).unwrap().clone();
        c.wave.expect("its summary is known")
    };
    // Two seconds at 120 BPM are four beats, 112 px; the columns run 2 px in from each edge.
    let w = wave_of(&mut a, &v, &f.p);
    assert_eq!(w.wave.lanes, 2, "a lane per channel");
    assert_eq!(w.x, 2.0);
    let cols = |w: &zonus_app_core::arrangement::WaveDraw, x: usize| {
        (w.wave.cols[x * 2], w.wave.cols[x * 2 + 1])
    };
    assert_eq!(
        cols(&w, 10),
        ((0.0, 0.0), (0.0, 0.0)),
        "silent first second"
    );
    assert_eq!(
        cols(&w, 80),
        ((0.0, 0.5), (-0.25, 0.0)),
        "then left up, right down"
    );

    // Gain doubles it; a fade-in over the whole clip leaves the start of the second at half.
    f.p.set_clip_gain(clip, 2.0);
    f.p.set_clip_fade_in(clip, 2 * 48000, 0);
    let w = wave_of(&mut a, &v, &f.p);
    // Column 60 starts 62 px into the 112 px clip, and a linear fade-in is that far up.
    let ((_, hi), _) = cols(&w, 60);
    assert!((hi - 2.0 * 0.5 * (62.0 / 112.0)).abs() < 1e-4, "{hi}");

    // Mono: one lane over both channels.
    v.set_waveform_mono(true);
    assert_eq!(wave_of(&mut a, &v, &f.p).wave.lanes, 1);
    let _ = std::fs::remove_dir_all(dir);

    // A MIDI clip: its notes, the lowest at the bottom of the body and the highest at the top.
    let mut riff = MidiClip::default();
    riff.timeline_start_tick = 0;
    riff.window_length_ticks = 960 * 4;
    riff.add_note(zonus_model::midi_clip::Note {
        start_tick: 0,
        length_ticks: 960,
        note_number: 60,
        velocity: 100,
        channel: 1,
    });
    riff.add_note(zonus_model::midi_clip::Note {
        start_tick: 960,
        length_ticks: 960,
        note_number: 72,
        velocity: 100,
        channel: 1,
    });
    let id = f.p.add_midi_clip_box(f.child, &riff);
    a.refresh(&f.p, &v);
    let s = a.lanes_scene(&f.p, &v);
    let c = s.clips.iter().find(|c| c.id == id).unwrap();
    assert_eq!(c.notes.len(), 2);
    let ((x0, x1, low), (_, _, high)) = (c.notes[0], c.notes[1]);
    assert_eq!((x0, x1), (0.0, 28.0));
    assert_eq!(low, (c.y + c.h - 3.0).floor());
    assert_eq!(high, low - (c.h - 8.0).floor());
}

#[test]
fn a_frozen_captures_tail_past_its_clips_counts_in_the_content_end() {
    use zonus_engine::buffer::AudioBuffer;
    use zonus_model::project::ClipInput;
    const SR: i64 = 48000;
    let dir = std::env::temp_dir().join(format!("zonus-frozen-end-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_freeze_dir(Some(&dir));
    let track = p.add_track("One", Uuid::nil());
    let input = ClipInput {
        name: "take".into(),
        start: 0,
        length: 20 * SR,
        media: "take.wav".into(),
        ..Default::default()
    };
    p.add_clip(track, &input, "take.wav");
    let v = ViewState::default();
    let mut a = Arrangement::default();
    a.set_size(&v, 200.0, 400.0);
    a.refresh(&p, &v);
    let clips_only = a.content_width(&v);

    // The capture runs 40 s past its clips: the tail the chain was still sounding.
    let file = zonus_model::freeze_files::file_for(p.project_id(), track, p.freeze_dir());
    let audio = AudioBuffer::new(1, (60 * SR) as usize);
    zonus_engine::freeze_store::write(&file, &audio, SR as f64, 0).unwrap();
    p.set_track_frozen(track, true);
    a.refresh(&p, &v);
    let with_tail = a.content_width(&v);
    let want = a.x_of_seconds(&v, 60.0) - a.x_of_seconds(&v, 20.0);
    assert!(
        (with_tail - clips_only - want).abs() < 1.0,
        "{clips_only} -> {with_tail}, wanted {want} more"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// C++ `drawFrozenLane`: a six-channel freeze in an ordinary lane folds into one waveform lane,
/// and says how many channels it folded -- folded, it would look mono. The mono view folds
/// nothing: it is a choice, and says nothing.
#[test]
fn a_folded_frozen_block_says_how_many_channels_it_folded() {
    use zonus_engine::buffer::AudioBuffer;
    const SR: i64 = 48000;
    let dir = std::env::temp_dir().join(format!("zonus-frozen-fold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_freeze_dir(Some(&dir));
    let track = p.add_track("Surround", Uuid::nil());
    let file = zonus_model::freeze_files::file_for(p.project_id(), track, p.freeze_dir());
    let audio = AudioBuffer::new(6, (4 * SR) as usize);
    zonus_engine::freeze_store::write(&file, &audio, SR as f64, 0).unwrap();
    p.set_track_frozen(track, true);
    let mut v = ViewState::default();
    let mut a = Arrangement::default();
    a.set_size(&v, 800.0, 400.0);
    a.refresh(&p, &v);
    let s = a.lanes_scene(&p, &v);
    let f = s.frozen.first().expect("the frozen block");
    assert_eq!(
        (f.folded, f.wave.lanes, f.wave.channels, f.name.as_str()),
        (6, 1, 6, "Surround"),
        "folded in a {} px band",
        f.wave_h
    );
    v.set_waveform_mono(true);
    a.refresh(&p, &v);
    let s = a.lanes_scene(&p, &v);
    let f = s.frozen.first().expect("the frozen block");
    assert_eq!((f.folded, f.wave.lanes), (0, 1), "mono folds nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A frozen block at another engine rate sits where the capture sounds, in seconds, and draws
/// its audio there: the summary is in the file's rate (scanned in chunks, never read whole) and a
/// rate change rescales it -- before, the lane kept the length and start it had first counted.
#[test]
fn a_frozen_block_keeps_its_place_and_waveform_when_the_rate_changes() {
    use zonus_engine::buffer::AudioBuffer;
    let dir = std::env::temp_dir().join(format!("zonus-frozen-rate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    p.set_freeze_dir(Some(&dir));
    let track = p.add_track("Pad", Uuid::nil());
    // Two seconds at 48 kHz from 1 s: silent, then 0.5.
    let file = zonus_model::freeze_files::file_for(p.project_id(), track, p.freeze_dir());
    let mut ch = vec![0.0f32; 96000];
    ch[48000..].fill(0.5);
    let audio = AudioBuffer::from_channels(vec![ch]);
    zonus_engine::freeze_store::write(&file, &audio, 48000.0, 48000).unwrap();
    p.set_track_frozen(track, true);
    let v = ViewState::default();
    let mut a = Arrangement::default();
    a.set_size(&v, 800.0, 400.0);

    for rate in [48000.0, 44100.0, 96000.0] {
        p.set_sample_rate(rate);
        a.refresh(&p, &v);
        let s = a.lanes_scene(&p, &v);
        let f = s.frozen.first().expect("the frozen block");
        let (x0, x1) = (a.x_of_seconds(&v, 1.0), a.x_of_seconds(&v, 3.0));
        assert!(
            (f.x - x0 as f32).abs() < 1.0 && (f.x + f.w - x1 as f32).abs() < 1.0,
            "at {rate} Hz the block is {}..{}, the capture sounds at {x0}..{x1}",
            f.x,
            f.x + f.w
        );
        // A column a quarter in (silent) and three quarters in (0.5).
        let lanes = f.wave.lanes;
        let col = |sec: f64| {
            let x = (a.x_of_seconds(&v, sec) as f32 - f.wave_x).round() as usize;
            f.wave.cols[x * lanes]
        };
        let (quiet, loud) = (col(1.5), col(2.5));
        assert!(
            quiet == (0.0, 0.0) && (loud.1 - 0.5).abs() < 1e-6,
            "at {rate} Hz: {quiet:?} at 1.5 s, {loud:?} at 2.5 s"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_looped_clip_marks_where_its_original_ends_and_each_repeat() {
    use zonus_model::midi_clip::MidiClip;
    use zonus_model::project::ClipInput;
    use zonus_model::tempo_map::PPQN;
    const SR: i64 = 48000;
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let track = p.add_track("One", Uuid::nil());
    // A clip 5 s long over 2 s of source: the original ends at 2 s, repeats end at 4 s.
    let input = ClipInput {
        name: "take".into(),
        start: 0,
        length: 5 * SR,
        media: "take.wav".into(),
        ..Default::default()
    };
    let clip = p.add_clip(track, &input, "take.wav");
    p.note_media_length("take.wav", Some(2 * SR));
    p.set_clip_looped(clip, true);
    // A MIDI clip of 4 beats looping every beat, from 6 s: seams at 6.5, 7 and 7.5 s.
    let mut m = MidiClip::default();
    m.timeline_start_tick = 12 * i64::from(PPQN);
    m.window_length_ticks = 4 * i64::from(PPQN);
    let midi = p.add_midi_clip_box(track, &m);
    p.set_midi_clip_loop(midi, i64::from(PPQN));
    let v = ViewState::default();
    let mut a = Arrangement::default();
    a.set_size(&v, 2000.0, 400.0);
    a.refresh(&p, &v);
    let s = a.lanes_scene(&p, &v);
    let x = |sec: f64| a.x_of_seconds(&v, sec) as f32;
    let edges = |id| {
        s.clips
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .loop_edges
            .clone()
    };
    let near = |got: Vec<f32>, want: Vec<f32>| {
        got.len() == want.len() && got.iter().zip(&want).all(|(g, w)| (g - w).abs() < 1.0)
    };
    let (audio, notes) = (edges(clip), edges(midi));
    assert!(near(audio.clone(), vec![x(2.0), x(4.0)]), "{audio:?}");
    assert!(
        near(notes.clone(), vec![x(6.5), x(7.0), x(7.5)]),
        "{notes:?}"
    );
    p.set_clip_looped(clip, false);
    let s = a.lanes_scene(&p, &v);
    let c = s.clips.iter().find(|c| c.id == clip).unwrap();
    assert!(c.loop_edges.is_empty(), "not looped: no seams");
}

#[test]
fn a_stretched_loops_seams_follow_its_stretched_source() {
    use zonus_model::project::ClipInput;
    const SR: i64 = 48000;
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let track = p.add_track("One", Uuid::nil());
    let input = ClipInput {
        name: "take".into(),
        start: 0,
        length: SR,
        media: "take.wav".into(),
        ..Default::default()
    };
    let clip = p.add_clip(track, &input, "take.wav");
    p.note_media_length("take.wav", Some(SR));
    // A second of source played at half speed: a cycle of 2 s.
    p.set_clip_stretch_ratio(clip, 2.0);
    p.set_clip_looped(clip, true);
    let tc = p.time_conv();
    zonus_model::boxtime::set_length(p.graph_mut(), clip, 5 * SR, &tc);
    assert_eq!(p.played_media_length_of(clip), 2 * SR);
    let v = ViewState::default();
    let mut a = Arrangement::default();
    a.set_size(&v, 2000.0, 400.0);
    a.refresh(&p, &v);
    let s = a.lanes_scene(&p, &v);
    let edges = &s.clips.iter().find(|c| c.id == clip).unwrap().loop_edges;
    let want = [
        a.x_of_seconds(&v, 2.0) as f32,
        a.x_of_seconds(&v, 4.0) as f32,
    ];
    assert!(
        edges.len() == 2 && edges.iter().zip(want).all(|(g, w)| (g - w).abs() < 1.0),
        "{edges:?} against {want:?}"
    );
}

#[test]
fn a_clips_header_says_its_gain_and_which_switches_are_on() {
    use zonus_app_core::arrangement::clip_gain_label;
    use zonus_model::project::ClipInput;
    assert_eq!(clip_gain_label(1.0), "", "unity: no number");
    assert_eq!(clip_gain_label(0.5), "-6.0 dB");
    assert_eq!(clip_gain_label(2.0), "+6.0 dB");
    assert_eq!(
        clip_gain_label(0.0),
        "-24.0 dB",
        "floored at the gain line's bottom"
    );

    const SR: i64 = 48000;
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    let track = p.add_track("One", Uuid::nil());
    let input = ClipInput {
        name: "take".into(),
        start: 0,
        length: 4 * SR,
        media: "take.wav".into(),
        ..Default::default()
    };
    let clip = p.add_clip(track, &input, "take.wav");
    p.note_media_length("take.wav", Some(4 * SR));
    p.set_clip_gain(clip, 0.5);
    p.set_clip_muted(clip, true);
    p.set_clip_looped(clip, true);
    let v = ViewState::default();
    let mut a = Arrangement::default();
    a.set_size(&v, 2000.0, 400.0);
    a.refresh(&p, &v);
    let s = a.lanes_scene(&p, &v);
    let b = &s.clips.iter().find(|c| c.id == clip).unwrap().badges;
    assert_eq!(b.gain, "-6.0 dB");
    assert!(b.muted && b.looped && !b.reversed && !b.phase, "{b:?}");
}

/// A clip whose media is gone is drawn as a labelled placeholder (C++ `drawClip`'s missing
/// branch): the right size, saying why, never filled as audio that merely renders quietly.
#[test]
fn a_clip_whose_media_is_gone_is_marked_missing() {
    let mut f = fx();
    let clip = f.p.add_clip(
        f.last,
        &ClipInput {
            name: "take".into(),
            start: 0,
            length: 2 * 48000,
            media: "gone.wav".into(),
            ..Default::default()
        },
        "/elsewhere/gone.wav",
    );
    let v = ViewState::default();
    let mut a = Arrangement::default();
    a.refresh(&f.p, &v);
    a.set_size(&v, 800.0, 1000.0);
    let missing = |a: &mut Arrangement, p: &Project| {
        let s = a.lanes_scene(p, &v);
        s.clips.iter().find(|c| c.id == clip).unwrap().media_missing
    };
    assert!(!missing(&mut a, &f.p), "its media is known");
    f.p.note_missing_media("gone.wav");
    a.refresh(&f.p, &v);
    assert!(missing(&mut a, &f.p), "the runtime could not load it");
}

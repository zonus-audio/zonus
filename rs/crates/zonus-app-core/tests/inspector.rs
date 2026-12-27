//! The Inspector (C++ `InspectorPanel`): which selection it is about, what it shows of it, and its
//! edits, one undo step each.

use crate::fx_fixture::project;
use zonus_app_core::inspector::{Fade, Inspected, InspectorEdit, apply, inspected, scene};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::project::{ClipInput, Project};

fn clip(p: &mut Project, track: Uuid) -> Uuid {
    p.add_clip(
        track,
        &ClipInput {
            name: "Take 1".into(),
            length: 48000,
            source_rate: 48000.0,
            media: "vox.wav".into(),
            ..ClipInput::default()
        },
        "/nowhere/vox.wav",
    )
}

#[test]
fn one_track_shows_its_mixing_rows_and_an_edit_is_one_step() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let mut v = ViewState::default();
    v.select_track(Some(t));
    let what = inspected(&v, &p);
    assert_eq!(what, Inspected::Track(t));
    let s = scene(&p, &v, what, &[]);
    assert_eq!(s.name.as_deref(), Some("Vox"));
    assert!(
        s.gain.is_some() && s.pan.is_some() && s.width.is_some() && s.soloed.is_some(),
        "a track's rows: {s:?}"
    );
    assert!(s.fade_in.is_none() && s.reversed.is_none(), "no clip rows");
    assert!(apply(&mut p, what, InspectorEdit::Pan(-0.5)));
    assert!(apply(&mut p, what, InspectorEdit::Name("Lead".into())));
    let s = scene(&p, &v, what, &[]);
    assert_eq!((s.pan, s.name.as_deref()), (Some(-0.5), Some("Lead")));
    p.undo();
    assert_eq!(
        scene(&p, &v, what, &[]).name.as_deref(),
        Some("Vox"),
        "one step each"
    );
    assert!(
        !apply(&mut p, what, InspectorEdit::Reversed(true)),
        "a clip's edit does nothing to a track"
    );
}

#[test]
fn one_clip_shows_its_rows_and_its_fades_in_milliseconds() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let c = clip(&mut p, t);
    let mut v = ViewState::default();
    v.select_track(Some(t));
    v.select_clip(c);
    let what = inspected(&v, &p);
    assert_eq!(what, Inspected::Clip(c), "a clip wins over its track");
    let s = scene(&p, &v, what, &[]);
    assert_eq!(s.name.as_deref(), Some("Take 1"));
    assert!(s.pan.is_none() && s.reversed == Some(false));
    let fade = Fade {
        ms: 250.0,
        curve: 1,
    };
    assert!(apply(&mut p, what, InspectorEdit::FadeIn(fade)));
    let s = scene(&p, &v, what, &[]);
    let got = s.fade_in.unwrap();
    assert!(
        (got.ms - 250.0).abs() < 1.0 && got.curve == 1,
        "the fade as set: {got:?}"
    );
    assert!(apply(&mut p, what, InspectorEdit::Reversed(true)));
    assert_eq!(scene(&p, &v, what, &[]).reversed, Some(true));
}

/// A fade typed in milliseconds is that long however the device's rate differs from the
/// project's (C++ `fadeSampleRate`: 10 ms typed came out 9.2 ms on such a session).
#[test]
fn a_fade_in_milliseconds_holds_when_the_device_runs_at_another_rate() {
    use zonus_model::schema::key;
    let mut p = project();
    let declared = p.sample_rate();
    p.prepare_for_engine(if declared == 44100.0 {
        48000.0
    } else {
        44100.0
    });
    let t = p.add_track("Vox", Uuid::nil());
    let c = clip(&mut p, t);
    let mut v = ViewState::default();
    v.select_clip(c);
    let what = inspected(&v, &p);
    let fade = Fade { ms: 10.0, curve: 0 };
    assert!(apply(&mut p, what, InspectorEdit::FadeIn(fade)));
    let stored = p
        .graph()
        .get_box(c)
        .unwrap()
        .get(key::FADE_IN_SEC)
        .to_double();
    assert!(
        (stored - 0.010).abs() < 1e-4,
        "10 ms typed is stored as {stored} s (project {declared} Hz, engine {} Hz)",
        p.time_conv().rate()
    );
    let shown = scene(&p, &v, what, &[]).fade_in.unwrap().ms;
    assert!(
        (shown - 10.0).abs() < 0.05,
        "10 ms set reads back as {shown} ms"
    );
}

#[test]
fn several_or_nothing_selected_is_a_summary() {
    let mut p = project();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let mut v = ViewState::default();
    assert_eq!(
        scene(&p, &v, inspected(&v, &p), &[]).summary.as_deref(),
        Some("No selection"),
        "C++'s words"
    );
    v.set_selected_tracks(vec![a, b], Some(a));
    let what = inspected(&v, &p);
    assert_eq!(what, Inspected::None);
    assert_eq!(
        scene(&p, &v, what, &[]).summary.as_deref(),
        Some("2 tracks selected")
    );
}

#[test]
fn a_stereo_clip_offers_its_channels_and_its_own_waveform() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let c = clip(&mut p, t);
    let mut v = ViewState::default();
    v.select_clip(c);
    let what = inspected(&v, &p);
    assert_eq!(
        scene(&p, &v, what, &[]).channel_mode,
        None,
        "a file of unknown width offers nothing"
    );
    p.note_media_length("vox.wav", Some(48000));
    p.note_media_channels("vox.wav", Some(2));
    let (labels, at) = scene(&p, &v, what, &[]).channel_mode.unwrap();
    assert_eq!(labels, ["Stereo", "Mono mix", "Left only", "Right only"]);
    assert_eq!(at, Some(0));
    assert!(apply(&mut p, what, InspectorEdit::ChannelMode(2)));
    assert_eq!(scene(&p, &v, what, &[]).channel_mode.unwrap().1, Some(2));
    assert_eq!(scene(&p, &v, what, &[]).waveform, Some(0), "the project's");
    assert!(apply(&mut p, what, InspectorEdit::Waveform(2)));
    assert_eq!(scene(&p, &v, what, &[]).waveform, Some(2));
}

#[test]
fn a_clip_without_a_colour_shows_its_tracks_and_the_waveform_says_what_it_follows() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    p.set_track_colour(t, 0xFF33_6699);
    let c = clip(&mut p, t);
    let mut v = ViewState::default();
    v.select_clip(c);
    let what = inspected(&v, &p);
    let s = scene(&p, &v, what, &[]);
    assert_eq!(s.colour, Some(0xFF33_6699), "inherited from the track");
    assert!(s.colours_editor, "a clip has the colours editor");
    assert_eq!(
        s.waveforms.first().map(String::as_str),
        Some("Project Default (Plain)")
    );
    let vca = p.add_vca_track("VCA");
    v.select_clips(Vec::new());
    v.select_track(Some(vca));
    assert_eq!(inspected(&v, &p), Inspected::Track(vca));
    let s = scene(&p, &v, inspected(&v, &p), &[]);
    assert!(!s.colours_editor, "a VCA holds no clips: no colours editor");
}

#[test]
fn on_a_wide_track_pan_and_width_say_they_shape_the_first_pair() {
    let mut p = project();
    let t = p.add_track("Wide", Uuid::nil());
    let mut v = ViewState::default();
    v.select_track(Some(t));
    assert!(
        !scene(&p, &v, inspected(&v, &p), &[]).pair_note,
        "stereo: no note"
    );
    p.set_track_channels(t, 6);
    assert!(
        scene(&p, &v, inspected(&v, &p), &[]).pair_note,
        "six channels: pan and width are 1/2's"
    );
}

#[test]
fn a_comp_is_named_by_its_own_name_and_a_take_knows_its_group_and_lane() {
    let f = crate::folds_fixture::fx();
    let mut p = f.p;
    p.set_comp_name(f.cg, 0, "Verse");
    let mut v = ViewState::default();
    v.select_comps(vec![f.cg]);
    let what = inspected(&v, &p);
    let comps = scene(&p, &v, what, &[]).comps.expect("a comp's rows");
    assert_eq!(comps.0[0], "Verse", "its name before its letter");
    let take = p.take_ids(f.cg)[1];
    assert_eq!(
        zonus_app_core::inspector::take_place(&p, take),
        Some((f.cg, p.take_lane(take).max(1))),
        "the second take: its group and its lane"
    );
}

/// A project whose media folder holds a tagged file of `channels` (channel `c` holds `0.05 * (c+1)`
/// throughout) and two boxes that play it: a clip and a take. Nothing tells the model the file's
/// width -- only the runtime's build of the tracks can.
struct Wide {
    dir: std::path::PathBuf,
    p: Project,
    clip: Uuid,
    take: Uuid,
}

impl Drop for Wide {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const RATE: f64 = 48000.0;

fn opts() -> zonus_engine::runtime::BuildOptions {
    zonus_engine::runtime::BuildOptions {
        sample_rate: RATE,
        block: 256,
        final_quality: false,
    }
}

fn wide(name: &str, channels: usize) -> Wide {
    let dir = std::env::temp_dir().join(format!("zonus-inspector-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("media")).unwrap();
    let chans: Vec<Vec<f32>> = (0..channels)
        .map(|c| vec![0.05 * (c + 1) as f32; 4800])
        .collect();
    let views: Vec<&[f32]> = chans.iter().map(Vec::as_slice).collect();
    let spec = zonus_wav::WavSpec {
        channels: channels as u16,
        sample_rate: RATE as u32,
        format: zonus_wav::SampleFormat::Float32,
    };
    zonus_wav::write_file(dir.join("media").join("f.wav"), spec, None, &views).unwrap();
    let mut p = project();
    p.set_sample_rate(RATE);
    p.set_media_folders(&dir.join("media"), &dir.join("peaks"));
    let t = p.add_track("Vox", Uuid::nil());
    let clip = p.add_clip(
        t,
        &ClipInput {
            name: "Clip".into(),
            length: 4800,
            source_rate: RATE,
            media: "f.wav".into(),
            ..ClipInput::default()
        },
        "/nowhere/f.wav",
    );
    let group = p.add_comp_group(t, 10_000, 4800);
    let take = p.add_recorded_take(
        group,
        &zonus_model::project::RecordedTakeSpec {
            name: "Take".into(),
            media: "f.wav".into(),
            source_file: "/nowhere/f.wav".into(),
            lane: 0,
            start: 10_000,
            offset: 0,
            length: 4800,
            media_length: 4800,
        },
    );
    Wide {
        dir,
        p,
        clip,
        take,
    }
}

fn picker(w: &Wide, id: Uuid) -> Option<(Vec<String>, Option<usize>)> {
    let mut v = ViewState::default();
    v.select_clip(id);
    scene(&w.p, &v, inspected(&v, &w.p), &[]).channel_mode
}

#[test]
fn the_channels_row_takes_its_width_from_the_runtime_not_from_a_hand() {
    let mut w = wide("stereo", 2);
    let _ = zonus_engine::runtime::build_tracks(&mut w.p, &opts());
    let (labels, at) = picker(&w, w.clip).expect("a stereo file offers its channels");
    assert_eq!(labels, ["Stereo", "Mono mix", "Left only", "Right only"]);
    assert_eq!(at, Some(0));
    assert!(picker(&w, w.take).is_some(), "the take of the same file too");
}

#[test]
fn a_mono_file_offers_no_channels_row_and_a_wide_one_lists_every_channel() {
    let mut mono = wide("mono", 1);
    let _ = zonus_engine::runtime::build_tracks(&mut mono.p, &opts());
    assert_eq!(picker(&mono, mono.clip), None, "mono: no row");
    assert_eq!(picker(&mono, mono.take), None, "mono take: no row");
    let mut six = wide("six", 6);
    let _ = zonus_engine::runtime::build_tracks(&mut six.p, &opts());
    let (labels, _) = picker(&six, six.clip).expect("six channels");
    assert!(
        labels.iter().any(|l| l.contains('6')),
        "channel 6 is offered: {labels:?}"
    );
}

#[test]
fn a_media_that_is_gone_clears_the_width_and_the_row() {
    let mut w = wide("gone", 2);
    let _ = zonus_engine::runtime::build_tracks(&mut w.p, &opts());
    assert!(picker(&w, w.clip).is_some());
    std::fs::remove_file(w.dir.join("media").join("f.wav")).unwrap();
    let _ = zonus_engine::runtime::build_tracks(&mut w.p, &opts());
    assert_eq!(picker(&w, w.clip), None, "not loaded: no row");
}

#[test]
fn picking_a_channel_in_the_inspector_changes_what_the_engine_plays() {
    use zonus_engine::clip_audio::clip_window_peak;
    use zonus_engine::runtime_clips::MediaCache;
    let mut w = wide("plays", 2);
    let _ = zonus_engine::runtime::build_tracks(&mut w.p, &opts());
    let peak = |w: &mut Wide| {
        clip_window_peak(&mut w.p, w.clip, &opts(), &mut MediaCache::default()).unwrap_or(-1.0)
    };
    let before = peak(&mut w);
    let mut v = ViewState::default();
    v.select_clip(w.clip);
    let what = inspected(&v, &w.p);
    // "Left only" is the third choice; it commits one undoable edit.
    assert!(apply(&mut w.p, what, InspectorEdit::ChannelMode(2)));
    let left = peak(&mut w);
    assert!(
        (left - 0.05).abs() < 1.0e-3 && (before - left).abs() > 0.01,
        "the played peak was {before} (stereo: the louder channel), is {left} for Left only (channel 1 holds 0.05)"
    );
    assert!(apply(&mut w.p, what, InspectorEdit::ChannelMode(3)));
    let right = peak(&mut w);
    assert!(
        (right - 0.10).abs() < 1.0e-3,
        "Right only plays channel 2 (0.10): {right}"
    );
    w.p.undo();
    let undone = peak(&mut w);
    assert!(
        (undone - left).abs() < 1.0e-3,
        "one undo steps back to Left only: {undone} vs {left}"
    );
}

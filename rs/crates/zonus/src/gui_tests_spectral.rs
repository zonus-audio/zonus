//! Coloured and spectrogram waveforms in the app: View > Waveforms changes the project's mode and
//! its tick, the lanes ask for what they lack, the engine's own source is analysed while the
//! transport is stopped, and the lanes are drawn again when it arrives.

use std::time::{Duration, Instant};

use super::*;

/// The scene's audio clips: (colours per column, has a spectrogram picture, dark body).
fn clips(f: &mut Fixture) -> Vec<(usize, bool, bool)> {
    f.app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view)
        .clips
        .iter()
        .filter_map(|c| {
            let w = c.wave.as_ref()?;
            Some((w.wave.colours.len(), w.picture.is_some(), c.spectral_body))
        })
        .collect()
}

/// The app's frame loop until `done`, as the shell runs it: what arrived is drawn.
fn until(f: &mut Fixture, what: &str, done: impl Fn(&[(usize, bool, bool)]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        f.with(|a, h| a.poll_spectral(h.ui(), Instant::now()));
        if done(&clips(f)) {
            return;
        }
        assert!(Instant::now() < deadline, "{what}: nothing arrived");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn view_waveforms_colour_the_clips_and_draw_spectrograms_from_the_engines_sources() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "spectral") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let tick = |f: &Fixture, id| (f.app.ticked())(id);
    assert_eq!(tick(&f, commands::WAVEFORM_PLAIN), Some(true));
    let plain = clips(&mut f);
    assert!(!plain.is_empty(), "the corpus project draws waveforms");
    assert!(plain.iter().all(|c| *c == (0, false, false)), "{plain:?}");

    f.command(commands::WAVEFORM_COLOURED);
    assert_eq!(tick(&f, commands::WAVEFORM_COLOURED), Some(true));
    assert_eq!(tick(&f, commands::WAVEFORM_PLAIN), Some(false));
    until(&mut f, "bands", |c| {
        c.iter().all(|&(n, _, body)| n > 0 && body)
    });

    f.command(commands::WAVEFORM_SPECTROGRAM);
    until(&mut f, "spectrograms", |c| {
        c.iter().all(|&(n, p, body)| n == 0 && p && body)
    });
    // The grid over a spectral body is the quiet one: white at 0.025 / 0.045 / 0.08 (sub, beat,
    // bar; 6, 11, 20 of 255), never a plain clip's 0.15 bar (C++ `drawGridOverContent`).
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let c = scene.clips.iter().find(|c| c.spectral_body).unwrap();
    let alphas: std::collections::BTreeSet<u32> =
        f.h.ui
            .display_list(lanes)
            .unwrap()
            .items()
            .iter()
            .filter_map(|p| match p {
                zonus_ui::Primitive::Rect {
                    rect,
                    fill: zonus_ui::Paint::Solid(col),
                    ..
                } if rect.w == 1.0
                    && rect.x >= c.x
                    && rect.x < c.x + c.w
                    && rect.y >= c.y
                    && rect.y + rect.h <= c.y + c.h + 0.5
                    && col.0 >> 8 == 0xffffff =>
                {
                    Some(col.0 & 0xff)
                }
                _ => None,
            })
            .collect();
    assert!(
        [6, 11, 20].iter().all(|a| alphas.contains(a)) && !alphas.contains(&38),
        "white lines at the quiet weights over the spectral body: alphas {alphas:?}"
    );
    // The analysis is kept with the project.
    let kept = std::fs::read_dir(copy.join("peaks"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| zonus_media::spectral::store::is_analysis_file(&e.path()))
        .count();
    assert!(kept >= 2, "{kept} analysis files in peaks/");

    f.command(commands::WAVEFORM_PLAIN);
    let back = clips(&mut f);
    assert!(back.iter().all(|c| *c == (0, false, false)), "{back:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Zoomed in past half a summary bucket a column, a clip's waveform is read off the engine's
/// source rather than repeated from the bucket (C++ `waveDetail.read`): adjacent columns differ
/// where the summary would have drawn steps. Without the sources the same zoom is all steps.
#[test]
fn a_waveform_zoomed_finer_than_its_summary_is_read_from_the_audio() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "finewave") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    // About 20 samples a column: a 512-sample bucket would answer some 25 columns with one pair.
    f.app.view.set_zoom_x(43.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let rate = f.app.session.project.time_conv().rate();
    let per_column = rate * 60.0 / 120.0 / f.app.view.pixels_per_beat();
    assert!(
        per_column < 256.0,
        "{per_column} samples a column: finer than half a bucket"
    );
    // Of each clip's columns, how many repeat the one before: a bucket's steps.
    let repeats = |f: &mut Fixture| {
        let scene = f
            .app
            .arrangement
            .lanes_scene(&f.app.session.project, &f.app.view);
        let (mut same, mut all) = (0usize, 0usize);
        for c in &scene.clips {
            let Some(w) = &c.wave else { continue };
            let lanes = w.wave.lanes.max(1);
            for col in lanes..w.wave.cols.len() {
                all += 1;
                same += usize::from(w.wave.cols[col] == w.wave.cols[col - lanes]);
            }
        }
        assert!(all > 100, "columns on screen: {all}");
        same as f64 / all as f64
    };
    // Drawn from the summary at first, then as the audio arrives.
    f.with(|a, h| a.finish_wave_detail(h.ui()));
    let read = repeats(&mut f);
    assert_eq!(
        f.app.arrangement.poll_wave_detail(),
        (false, false),
        "drawn again without reading again"
    );
    f.app.arrangement.set_media_sources(Default::default());
    let summary = repeats(&mut f);
    assert!(
        read < 0.3 && summary > 0.8,
        "a column repeats the last {:.0}% of the time read from the audio, {:.0}% from the summary \
         alone ({per_column:.1} samples a column)",
        read * 100.0,
        summary * 100.0
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A media the engine has not opened is opened for its analysis alone, at the engine's rate and as
/// long as the engine plays it (C++ analysed the clip's own buffer, always there).
#[test]
fn a_media_the_engine_has_not_opened_is_opened_for_its_analysis() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "unopened") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let p = &f.app.session.project;
    let rate = f.app.audio.rate();
    let clip = (p.tracks().into_iter())
        .find_map(|t| p.clip_ids(t).first().copied())
        .expect("a clip");
    let media = p
        .graph()
        .get_box(clip)
        .unwrap()
        .get(zonus_model::schema::key::MEDIA)
        .to_text();
    let kept = f
        .app
        .audio
        .handle
        .kept_source(p, &media)
        .expect("the engine's");
    let opened = super::super::spectral::analysis_source(p, &media, rate).expect("opened");
    assert_eq!(
        (opened.len(), opened.channels()),
        (kept.len(), kept.channels()),
        "the same frames and channels as the engine's source"
    );
    assert!(super::super::spectral::analysis_source(p, "gone.wav", rate).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

//! Analyze > Detect Tempo from Clip, Detect Bars, Detect Beat Grid and Align Bars, driven as the
//! app is (lane I): a WAV of clicks at 100 BPM imported, its clip selected, each command run and
//! its analysis finished as the loop would poll it; the project's tempo becomes the clip's, the
//! person is told, one Undo takes it back, and Align Bars brings a bar line to the playhead.

use super::import::finish_import;
use super::*;
use std::time::{Duration, Instant};

/// `seconds` of clicks at `bpm`, every fourth louder, written to `path` at `rate`.
pub(super) fn clicks(path: &Path, rate: u32, bpm: f64, seconds: f64) {
    let n = (seconds * rate as f64) as usize;
    let mut x = vec![0.0f32; n];
    let beat = 60.0 / bpm * rate as f64;
    let mut i = 0;
    while (i as f64 * beat) < n as f64 {
        let at = (i as f64 * beat) as usize;
        let amp = if i % 4 == 0 { 0.9 } else { 0.4 };
        for k in 0..400.min(n - at) {
            x[at + k] += amp * (-(k as f32) / 60.0).exp() * ((k as f32) * 0.35).sin();
        }
        i += 1;
    }
    let spec = zonus_wav::WavSpec {
        channels: 1,
        sample_rate: rate,
        format: zonus_wav::SampleFormat::Float32,
    };
    zonus_wav::write_file(path, spec, None, &[&x]).expect("a WAV written");
}

/// The analysis run to its end, as the loop would poll it.
pub(super) fn finish_detection(f: &mut Fixture) {
    let until = Instant::now() + Duration::from_secs(60);
    while f
        .with(|a, h| a.poll_tempo_detect(h, Instant::now()))
        .is_some()
    {
        assert!(Instant::now() < until, "the analysis never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
    f.h.frame();
}

#[test]
fn the_analyze_commands_take_the_selected_clips_tempo_and_align_the_bars() {
    let dir = std::env::temp_dir().join(format!("zonus-gui-detect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    let wav = dir.join("clicks.wav");
    clicks(&wav, f.app.audio.rate() as u32, 100.0, 30.0);
    f.s.files.push_back(vec![wav]);
    f.command(commands::IMPORT_AUDIO);
    finish_import(&mut f);
    let p = &f.app.session.project;
    let clip = p
        .tracks()
        .iter()
        .flat_map(|t| p.clip_ids(*t))
        .next()
        .expect("the clip imported");
    let tempo = |f: &Fixture| f.app.session.project.tempo_map().tempo_at(8.0);
    let before = tempo(&f);

    // Nothing selected: nothing runs.
    f.app.view.clear_all_selection();
    f.command(commands::DETECT_TEMPO);
    assert!(f.app.settings_ui.detect.is_none());

    // From the clip's own menu: the right press selects it and opens the menu.
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    let c = scene.clips.iter().find(|c| c.id == clip).unwrap().clone();
    let body = zonus_ui::Point::new(o.x + c.x + 40.0, o.y + c.y + c.h * 0.85);
    f.h.press(zonus_ui::PointerButton::Secondary, body);
    f.h.release(zonus_ui::PointerButton::Secondary, body);
    f.deliver();
    assert!(
        f.app.view.is_clip_selected(clip),
        "the right press selected it"
    );
    let main = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-clip-menu");
    f.h.click_on(Role::MenuItem, Some("Detect Tempo from Clip"));
    f.deliver();
    assert!(f.app.settings_ui.detect.is_some(), "running");
    // Behind the progress window, as C++'s `runWithProgress`: titled, no Cancel (the analysis
    // cannot stop halfway); shown at once here, as a slow analysis's comes up.
    f.with(|a, h| {
        if let Some(j) = &mut a.settings_ui.detect {
            j.run.show_now(h);
        }
    });
    let win = (f.app.settings_ui.detect.as_ref())
        .and_then(|j| j.run.window())
        .expect("the progress window");
    let spec = f.s.opened.last().expect("the window's spec").clone();
    assert_eq!(spec.title, "Detecting tempo\u{2026}", "titled as C++'s");
    let main = f.h.window;
    f.h.set_window(win);
    f.h.frame();
    assert!(
        f.h.access().find(Role::Button, Some("Cancel")).is_none(),
        "no Cancel"
    );
    f.h.set_window(main);
    finish_detection(&mut f);
    assert!(
        f.h.ui.root(win).is_none(),
        "the window went with the analysis"
    );
    let told = f.s.alerts.last().cloned().expect("told");
    println!(
        "{}: {}; tempo {before} -> {:.2}",
        told.title,
        told.text,
        tempo(&f)
    );
    assert_eq!(told.title, "Detect Tempo");
    assert!(
        told.text.starts_with("Detected a steady 100.0 BPM"),
        "{}",
        told.text
    );
    assert!((tempo(&f) - 100.0).abs() < 0.5);
    assert!(f.app.session.is_dirty());
    // The loop brings the readouts up to date before it sleeps.
    f.with(|a, h| a.idle(h.ui(), Instant::now()));
    f.deliver();
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-detect-tempo");

    assert!(f.key("Cmd+Z"));
    assert_eq!(tempo(&f), before, "one undo step");

    f.app.view.select_clip(clip);
    f.command(commands::DETECT_BARS);
    finish_detection(&mut f);
    let told = f.s.alerts.last().cloned().expect("told");
    println!("{}: {}", told.title, told.text);
    assert_eq!(told.title, "Detect Bars");

    f.app.view.select_clip(clip);
    f.command(commands::DETECT_BEAT_GRID);
    finish_detection(&mut f);
    let told = f.s.alerts.last().cloned().expect("told");
    println!("{}: {}", told.title, told.text);
    assert_eq!(told.title, "Detect Beat Grid");
    assert!(told.text.starts_with("Tracked "), "{}", told.text);

    // Align Bars: the nearest bar line comes to the playhead.
    let rate = f.app.audio.rate();
    f.app.audio.transport().set_position((4.6 * rate) as i64);
    f.command(commands::ALIGN_BARS);
    let at = f.app.playhead_seconds();
    let p = &f.app.session.project;
    let beat = p.tempo_map().time_to_beat(at);
    let bar_start = p
        .meter_map()
        .bar_start_beat(p.meter_map().bar_for_beat(beat + 1e-6));
    println!("Align Bars: beat {beat} at the playhead, its bar starts at {bar_start}");
    assert!(
        (beat - bar_start).abs() < 1e-6,
        "a bar line at the playhead"
    );
    let _ = std::fs::remove_dir_all(dir);
}

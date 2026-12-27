//! The built-in devices from the bundle, as the app loads them: a project's devices made by the
//! engine (no stand-ins), and the project told about them. Skipped without a built bundle
//! (`ZONUS_DEVICES_CLAP`; the C++ bundle script lives in the private `zonus-zfx` repository).

use super::*;

/// The native device bundle: `ZONUS_RUST_DEVICES_CLAP`, else this checkout's build.
pub(super) fn bundle() -> Option<PathBuf> {
    std::env::var_os("ZONUS_RUST_DEVICES_CLAP")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../../devices/build-rust/ZonusDevices.clap"),
            )
        })
        .filter(|p| p.exists())
}

#[test]
fn a_projects_devices_are_made_from_the_bundle_and_none_is_a_stand_in() {
    let Some(b) = bundle() else {
        println!("SKIPPED: no ZonusDevices.clap");
        return;
    };
    let Some((dir, copy)) = corpus_copy("fx-chains.zproj", "devices") else {
        return;
    };
    let mut f = Fixture::new();
    f.app.audio.use_device_bundle(&b).expect("the bundle opens");
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let devices = f
        .app
        .audio
        .handle
        .devices_mut()
        .expect("devices handed over");
    assert!(!devices.is_empty(), "the project's devices run");
    let missing = devices.missing();
    assert!(missing.is_empty(), "every device made: {missing:?}");
    drop(devices);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn freeze_renders_a_track_draws_it_instead_of_its_clips_and_unfreeze_takes_it_back() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "freeze") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let track = *p
        .tracks()
        .iter()
        .find(|t| !p.clip_ids(**t).is_empty() && !p.track_name(**t).contains("Muted"))
        .expect("a track with clips");
    let clips = p.clip_ids(track);
    let file = zonus_model::freeze_files::file_for(p.project_id(), track, p.freeze_dir());
    let frozen = |f: &Fixture| {
        f.app
            .session
            .project
            .track_box(track)
            .unwrap()
            .get(zonus_model::schema::key::FROZEN)
            .to_bool()
    };
    f.app.view.select_track(Some(track));
    f.command(commands::FREEZE_SELECTED_TRACK);
    assert!(f.app.freezing(), "rendering in the idle turns");
    assert!(!frozen(&f), "not frozen before the render is done");
    while f.app.freezing() {
        f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
    }
    assert!(
        f.s.alerts.is_empty(),
        "{:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    assert!(frozen(&f), "the flag up");
    assert!(file.is_file(), "the capture written at {}", file.display());
    assert!(f.app.ctx.selected_track_frozen, "the menu says Unfreeze");
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    assert_eq!(scene.frozen.len(), 1, "its lane is the render");
    assert!(
        scene.frozen[0]
            .wave
            .cols
            .iter()
            .any(|(mn, mx)| mx - mn > 0.1),
        "with the capture's waveform"
    );
    assert!(
        scene.clips.iter().all(|c| !clips.contains(&c.id)),
        "and not its clips"
    );
    // With the grid over the clips, a frozen block takes it too, as a clip does: a bar line at
    // 0.15 in its contrast (C++ `noteGridOverBlock (block, frozenFill)`).
    let was = f.app.view.is_grid_over_clips();
    if !was {
        f.command(commands::GRID_OVER_CLIPS);
    }
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let b = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view)
        .frozen[0]
        .clone();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let over: Vec<u32> = (f.h.ui.display_list(lanes).unwrap().items().iter())
        .filter_map(|p| match p {
            zonus_ui::Primitive::Rect {
                rect,
                fill: zonus_ui::Paint::Solid(col),
                ..
            } if rect.w == 1.0
                && rect.x >= b.x
                && rect.x < b.x + b.w
                && (rect.y - b.y).abs() < 0.5
                && (rect.h - b.h).abs() < 0.5 =>
            {
                Some(col.0)
            }
            _ => None,
        })
        .collect();
    println!("{} grid lines over the frozen block: {over:x?}", over.len());
    assert!(
        over.iter()
            .any(|c| c & 0xff == 38 && matches!(c >> 8, 0 | 0xffffff)),
        "a bar line over the frozen block"
    );
    if !was {
        f.command(commands::GRID_OVER_CLIPS);
    }

    f.command(commands::FREEZE_SELECTED_TRACK);
    assert!(!frozen(&f), "unfrozen");
    assert!(!file.exists(), "the file gone with the flag");
    let scene = f
        .app
        .arrangement
        .lanes_scene(&f.app.session.project, &f.app.view);
    assert!(scene.frozen.is_empty(), "its clips again");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fill_with_click_gives_a_track_without_an_instrument_the_metronome() {
    let Some(b) = bundle() else {
        println!("SKIPPED: no ZonusDevices.clap");
        return;
    };
    let mut f = Fixture::new();
    f.app.audio.use_device_bundle(&b).expect("the bundle opens");
    f.with(|a, _| a.adopt_engine()).unwrap();
    let track = f
        .app
        .session
        .project
        .add_track("Click", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.command(commands::ADD_MIDI_CLIP);
    f.command(commands::FILL_CLIP_WITH_CLICK);
    f.h.click_on(Role::Button, Some("Fill"));
    f.deliver();
    assert_eq!(
        zonus_app_core::click_fill::metronomes(&f.app.session.project),
        1,
        "the Metronome on the track"
    );
    assert_eq!(
        f.status(),
        zonus_app_core::click_fill::filled_text(1, false)
    );
}

/// The freezing track, its capture's file and whether its flag is up.
fn freeze_target(f: &mut Fixture, tag: &str) -> Option<(PathBuf, zonus_box::Uuid, PathBuf)> {
    let (dir, copy) = corpus_copy("audio-plain.zproj", tag)?;
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let track = *p
        .tracks()
        .iter()
        .find(|t| !p.clip_ids(**t).is_empty())
        .expect("a track with clips");
    let file = zonus_model::freeze_files::file_for(p.project_id(), track, p.freeze_dir());
    f.app.view.select_track(Some(track));
    Some((dir, track, file))
}

fn is_frozen(f: &Fixture, track: zonus_box::Uuid) -> bool {
    (f.app.session.project.track_box(track))
        .is_some_and(|b| b.get(zonus_model::schema::key::FROZEN).to_bool())
}

/// C++ `runWithProgress`: a freeze shows its progress, and its Cancel leaves nothing behind.
#[test]
fn a_freezes_cancel_leaves_the_track_as_it_was() {
    let mut f = Fixture::new();
    let Some((dir, track, file)) = freeze_target(&mut f, "freeze-cancel") else {
        return;
    };
    f.command(commands::FREEZE_SELECTED_TRACK);
    assert!(f.app.freezing());
    f.with(|a, h| a.show_freeze_window(h));
    let win = f.app.freeze_window().expect("the progress window");
    let main = f.h.window;
    f.h.set_window(win);
    f.h.frame();
    f.h.click_on(Role::Button, Some("Cancel"));
    f.deliver();
    f.h.set_window(main);
    f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
    let titles: Vec<String> = f.s.alerts.iter().map(|a| a.title.clone()).collect();
    assert!(
        !f.app.freezing() && !is_frozen(&f, track) && !file.exists() && titles.is_empty(),
        "cancelled: freezing {}, frozen {}, file {}, said {titles:?}",
        f.app.freezing(),
        is_frozen(&f, track),
        file.exists()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The window is not modal: an edit made while the render runs would be frozen out of date, so
/// the render is dropped and the person told.
#[test]
fn a_freeze_the_project_changed_under_is_not_kept() {
    let mut f = Fixture::new();
    let Some((dir, track, file)) = freeze_target(&mut f, "freeze-changed") else {
        return;
    };
    f.command(commands::FREEZE_SELECTED_TRACK);
    assert!(f.app.freezing());
    f.app.session.project.set_track_name(track, "Renamed");
    while f.app.freezing() {
        f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
    }
    let titles: Vec<String> = f.s.alerts.iter().map(|a| a.title.clone()).collect();
    assert!(
        !is_frozen(&f, track) && !file.exists() && titles == ["Freeze not kept"],
        "frozen {}, file {}, said {titles:?}",
        is_frozen(&f, track),
        file.exists()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// `state` with `from` replaced by `to` in its text.
fn edited_state(state: &[u8], from: &str, to: &str) -> Vec<u8> {
    let text = std::str::from_utf8(state).expect("a device state is text");
    assert!(text.contains(from), "{text}");
    text.replace(from, to).into_bytes()
}

/// The model a running Z-FX device plays, off its whole state.
fn model_of(p: &zonus_model::project::Project, d: zonus_box::Uuid) -> String {
    let whole = p.device_whole_state(d).expect("the device runs");
    zonus_model::device_state::extra(&whole, "model").to_text()
}

#[test]
fn a_z_fx_amps_model_is_saved_and_comes_back_when_the_project_is_opened() {
    let (Some(native), Some(zfx)) = (bundle(), std::env::var_os("ZONUS_TEST_ZFX_BUNDLE")) else {
        println!("SKIPPED: set ZONUS_TEST_ZFX_BUNDLE to a ZonusZfx.clap");
        return;
    };
    let bundles = [native, PathBuf::from(zfx)];
    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundles(&bundles)
        .expect("the bundles open");
    f.with(|a, _| a.adopt_engine()).unwrap();
    let p = &mut f.app.session.project;
    let t = p.add_track("Amp", zonus_box::Uuid::nil());
    let first = p.add_effect(t, "zfxamp");
    f.with(|a, _| a.adopt_engine()).unwrap();
    let p = &mut f.app.session.project;
    assert_eq!(model_of(p, first), "", "a new amp names no model");
    // The model is no parameter: only the device's state carries it (a paste gives it this way).
    let whole = p.device_whole_state(first).unwrap();
    let plexi = edited_state(&whole, r#""extra":{}"#, r#""extra":{"model":"brit-plexi"}"#);
    let d = p.add_effect_with_state(t, "zfxamp", &plexi, 1.0);
    f.with(|a, _| a.adopt_engine()).unwrap();
    assert_eq!(
        model_of(&f.app.session.project, d),
        "brit-plexi",
        "the pasted model plays"
    );

    let dir = std::env::temp_dir().join(format!("zonus-zfx-model-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("amp.zproj");
    zonus_model::bundle::save_folder(&mut f.app.session.project, 48_000.0, &folder).expect("saved");
    let mut g = Fixture::new();
    g.app
        .audio
        .use_device_bundles(&bundles)
        .expect("the bundles open");
    g.with(|a, _| a.open_path(&folder)).unwrap();
    let p = &g.app.session.project;
    assert_eq!(
        (model_of(p, first), model_of(p, d)),
        (String::new(), "brit-plexi".to_string()),
        "each amp opens with the model it was saved with"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The peak of what the device plays after a delay was fed and then `panic` (or a plain stop), past
/// the content's end, so only a tail could sound: the delay's own, built from the bundle.
fn tail_after(b: &Path, panic: bool) -> Option<f32> {
    let (dir, copy) = corpus_copy(
        "audio-plain.zproj",
        if panic { "tail-panic" } else { "tail-stop" },
    )?;
    let mut f = Fixture::new();
    f.app.audio.use_device_bundle(b).expect("the bundle opens");
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let p = &mut f.app.session.project;
    let t = p.tracks()[0];
    let d = p.add_effect(t, "plexdelay");
    assert!(!d.is_nil(), "the bundle has the delay");
    p.set_effect_param(d, "decay", 20.0);
    f.with(|a, _| a.adopt_engine()).unwrap();
    let speakers = zonus_io_api::DeviceId("speakers".into());
    let rate = f.app.audio.rate();
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    f.app.audio.transport().play();
    f.backend.pump(&speakers, (rate as usize / block).max(1));
    if panic {
        // The sound card keeps calling while the panic waits for it.
        let (backend, dev) = (f.backend.clone(), speakers.clone());
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let pump = {
            let done = std::sync::Arc::clone(&done);
            std::thread::spawn(move || {
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    backend.pump(&dev, 1);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            })
        };
        f.command(commands::PANIC);
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        pump.join().unwrap();
    } else {
        f.command(commands::TRANSPORT_STOP);
    }
    let end = f.app.session.content_end;
    f.app
        .audio
        .transport()
        .set_position(end + (10.0 * rate) as i64);
    f.app.audio.transport().play();
    // Past the de-clicker's start ramp: what is left is the tail.
    f.backend.pump(&speakers, 4);
    let _ = f.backend.take_output(&speakers, 0);
    f.backend.pump(&speakers, 8);
    let out = f.backend.take_output(&speakers, 0);
    let _ = std::fs::remove_dir_all(dir);
    Some(out.iter().fold(0.0f32, |m, v| m.max(v.abs())))
}

#[test]
fn a_panic_silences_a_built_in_delays_tail() {
    let Some(b) = bundle() else {
        println!("SKIPPED: no ZonusDevices.clap");
        return;
    };
    let Some(stop) = tail_after(&b, false) else {
        return;
    };
    let panic = tail_after(&b, true).unwrap();
    println!("the delay's tail past the end: {stop:.4} after a stop, {panic:.6} after a panic");
    assert!(stop > 1e-3, "after a stop the delay rings on: {stop}");
    assert!(panic < 1e-6, "after a panic, silence: {panic}");
}

/// The person's report (2026-10-26): the whole chain's bypass did nothing while the transport
/// played. A Gain at zero silences the track; the power half of its FX pad, pressed in the header
/// as a person does, and then in the mixer strip, must let the audio through at once, and again
/// silence it.
#[test]
fn the_fx_pads_power_half_bypasses_the_chain_while_it_plays() {
    let Some(b) = bundle() else {
        println!("SKIPPED: no ZonusDevices.clap");
        return;
    };
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "chain-bypass") else {
        return;
    };
    let mut f = Fixture::new();
    f.app.audio.use_device_bundle(&b).expect("the bundle opens");
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let p = &mut f.app.session.project;
    let t = (p.tracks().into_iter())
        .find(|t| !p.clip_ids(*t).is_empty())
        .expect("a track with audio");
    let d = p.add_effect(t, "gain");
    assert!(!d.is_nil(), "the bundle has the gain");
    p.set_effect_param(d, "gain", 0.0);
    // Only this track heard.
    let master = |o: zonus_box::Uuid| p.caps(o).is_some_and(|c| c.is_master());
    let others: Vec<_> = (p.tracks().into_iter())
        .filter(|o| *o != t && !master(*o))
        .collect();
    for other in others {
        p.set_track_muted(other, true);
    }
    f.with(|a, _| a.adopt_engine()).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let speakers = zonus_io_api::DeviceId("speakers".into());
    // What plays for a while, past any render ahead (500 ms at most) and the de-clicker's ramps.
    let peak = |f: &mut Fixture| {
        let rate = f.app.audio.rate();
        let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
        // From the start each time: the clip is short.
        f.app.audio.transport().set_position(0);
        f.backend
            .pump(&speakers, (rate as usize / block / 4).max(1));
        let _ = f.backend.take_output(&speakers, 0);
        f.backend.pump(&speakers, 8);
        let out = f.backend.take_output(&speakers, 0);
        out.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    };
    f.app.audio.transport().play();
    let silent = peak(&mut f);

    // The power half: the right half of the FX pad in the track's header.
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = *(f.app.arrangement.lanes().iter())
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == t)
        .expect("the track's lane");
    let scroll = f.app.arrangement.scroll_y as f32;
    let pad: Vec<(f32, f32)> = (0..300)
        .flat_map(|x| (lane.top..lane.top + lane.base).map(move |y| (x as f32, y as f32 - scroll)))
        .filter(|&(x, y)| {
            (f.app.arrangement.slot_at(x, y))
                .is_some_and(|(id, s, _)| id == t && s == zonus_app_core::track_slots::Slot::Fx)
        })
        .collect();
    assert!(!pad.is_empty(), "the FX pad on screen");
    let x1 = pad.iter().fold(0.0f32, |m, p| m.max(p.0));
    let (_, y) = pad[pad.len() / 2];
    let power = zonus_ui::Point::new(o.x + x1 - 3.0, o.y + y);
    f.h.click(power);
    f.deliver();
    let bypassed = f.app.session.project.graph().get_box(t).unwrap();
    assert!(
        bypassed
            .get(zonus_model::schema::key::FX_CHAIN_BYPASS)
            .to_bool(),
        "the click bypassed the chain in the project"
    );
    let heard = peak(&mut f);
    f.h.click(power);
    f.deliver();
    let again = peak(&mut f);
    println!("peak: gain at zero {silent}, bypassed {heard}, on again {again}");
    assert!(silent < 1e-4, "the gain at zero silences it: {silent}");
    assert!(
        heard > 0.01,
        "bypassed while playing, the audio passes: {heard}"
    );
    assert!(again < 1e-4, "on again, silent again: {again}");

    // The same from the mixer: the lower half of the strip's FX box.
    let Some(mixer) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        panic!("the default layout shows the mixer");
    };
    let o = f.h.ui.rect(mixer).unwrap();
    let r = (f.app.mixer.placed().into_iter())
        .find(|(s, _)| s.id == t)
        .map(|(_, r)| r.fx)
        .expect("the track's strip");
    let power = zonus_ui::Point::new(
        o.x + (r.x + r.w / 2) as f32,
        o.y + (r.y + r.h * 3 / 4) as f32,
    );
    f.h.click(power);
    f.deliver();
    let heard = peak(&mut f);
    f.h.click(power);
    f.deliver();
    let again = peak(&mut f);
    println!("mixer: bypassed {heard}, on again {again}");
    assert!(
        heard > 0.01,
        "bypassed from the mixer, the audio passes: {heard}"
    );
    assert!(again < 1e-4, "on again from the mixer, silent: {again}");
    let _ = std::fs::remove_dir_all(dir);
}

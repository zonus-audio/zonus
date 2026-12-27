//! Open native project from the combined bundle, rendered with the public bundle.
use super::rig::{peak, scratch};
use super::*;
use zonus_app_core::export_audio::{ExportChoice, ExportRange};
use zonus_model::automation_curve::AutomationPoint;
use zonus_model::schema::param_key;

fn import_impulses(f: &mut Fixture, dir: &Path) -> zonus_box::Uuid {
    let rate = f.app.audio.rate() as u32;
    let frames = 8192;
    let channels = [
        (0..frames)
            .map(|i| if i % 997 == 200 { 0.63 } else { 0.0 })
            .collect::<Vec<_>>(),
        (0..frames)
            .map(|i| if i % 1319 == 330 { -0.47 } else { 0.0 })
            .collect::<Vec<_>>(),
    ];
    let wav = dir.join("impulses.wav");
    let spec = zonus_wav::WavSpec {
        channels: 2,
        sample_rate: rate,
        format: zonus_wav::SampleFormat::Float32,
    };
    zonus_wav::write_file(&wav, spec, None, &[&channels[0], &channels[1]]).unwrap();
    f.s.files.push_back(vec![wav]);
    f.command(commands::IMPORT_AUDIO);
    super::import::finish_import(f);
    let p = &f.app.session.project;
    p.tracks()
        .into_iter()
        .find(|&t| !p.clip_ids(t).is_empty())
        .unwrap()
}

fn sup_distance(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(&a, &b)| (a - b).abs())
        .fold(0.0, f32::max)
}

#[test]
#[ignore = "requires a packaged native Rust CLAP"]
fn native_project_matches_the_combined_bundle_reference() {
    let dir = scratch("native-package");
    let project_file = dir.join("native.zproj");
    let bundle = PathBuf::from(
        std::env::var_os("ZONUS_RUST_DEVICES_CLAP").expect("set ZONUS_RUST_DEVICES_CLAP"),
    );
    let load_bundle = |f: &mut Fixture| {
        f.app.audio.use_device_bundle(&bundle).unwrap();
        f.app.adopt_engine().unwrap();
    };

    let mut f = Fixture::new();
    load_bundle(&mut f);
    let track = import_impulses(&mut f, &dir);
    let p = &mut f.app.session.project;
    let gain = p.add_effect(track, "gain");
    assert!(!gain.is_nil());
    p.set_effect_param(gain, "gain", 0.75);
    let delay = p.add_effect(track, "delay");
    assert!(!delay.is_nil());

    let lane = p.add_automation_lane(gain, &param_key("gain"));
    let points = vec![
        AutomationPoint::new(0, 0.45),
        AutomationPoint::new(8192, 0.55),
    ];
    p.set_automation_points(lane, points.clone());
    f.with(|a, h| a.fx_edited(h.ui()));
    f.s.saves.push_back(project_file.clone());
    f.command(commands::SAVE_PROJECT_AS_FOLDER);
    f.with(|a, h| a.finish_saving(h));
    assert!(
        project_file.join("project.json").is_file(),
        "{:?}",
        f.s.alerts
    );
    let trees = f.app.session.project.fx_trees_to_value(track);
    drop(f);

    let mut reopened = Fixture::new();
    load_bundle(&mut reopened);
    reopened.with(|a, _| a.open_path(&project_file)).unwrap();
    let p = &reopened.app.session.project;
    assert_eq!(p.effect_ids(track), [gain, delay]);
    assert_eq!(p.fx_trees_to_value(track), trees);
    assert_eq!(p.automation_points(lane), points);
    let render_choice = ExportChoice {
        range: ExportRange::Whole,
        tail_seconds: 0.0,
        bit_depth: 32,
    };
    let path = dir.join("native.wav");
    reopened
        .with(|a, _| a.export_audio_to(&path, &render_choice))
        .unwrap();
    let actual = zonus_wav::read_file(path).unwrap();
    let reference =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/package-split/native.wav");
    let expected = zonus_wav::read_file(reference).unwrap();
    assert_eq!(expected.info.spec, actual.info.spec);
    assert_eq!(actual.channels.len(), 2);
    for (a, e) in actual.channels.iter().zip(&expected.channels) {
        assert!(a.iter().all(|x| x.is_finite()));
        assert!(peak(a) > 1e-5);
        let distance = sup_distance(a, e);
        assert!(distance <= 1e-6, "maximum sample error {distance:e}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires packaged native and Z-FX CLAPs and a Cab state with responses of its own"]
fn zfx_installation_restores_a_project_saved_with_missing_devices() {
    const IDS: [&str; 5] = ["zfxdrive", "zfxamp", "zfxflanger", "zfxchorus", "zfxcab"];
    let dir = scratch("optional-zfx");
    let app_data = dir.join("app-data");
    let plugins = app_data.join("Zonus").join("PlugIns");
    std::fs::create_dir_all(&plugins).unwrap();
    let installed = plugins.join(zonus_device_chain::ZFX_BUNDLE_NAME);
    let native = PathBuf::from(
        std::env::var_os("ZONUS_RUST_DEVICES_CLAP").expect("set ZONUS_RUST_DEVICES_CLAP"),
    );
    let reference_bundle = PathBuf::from(
        std::env::var_os("ZONUS_TEST_ZFX_BUNDLE").expect("set ZONUS_TEST_ZFX_BUNDLE"),
    )
    .canonicalize()
    .unwrap();
    let embedded =
        std::fs::read(std::env::var_os("ZONUS_TEST_CAB_STATE").expect("set ZONUS_TEST_CAB_STATE"))
            .unwrap();
    let install = || {
        #[cfg(unix)]
        std::os::unix::fs::symlink(&reference_bundle, &installed).unwrap();
        #[cfg(not(unix))]
        std::fs::copy(&reference_bundle, &installed).unwrap();
    };
    let launch = |with_zfx: bool| {
        let paths = zonus_device_chain::find_bundles(&dir, &app_data);
        assert_eq!(paths.first(), Some(&native));
        assert_eq!(paths.get(1) == Some(&installed), with_zfx);
        let mut f = Fixture::new();
        f.app.audio.use_device_bundles(&paths).unwrap();
        assert!(f.app.audio.bundle_failures().is_empty());
        f.app.adopt_engine().unwrap();
        let libraries: Vec<_> = f.app.audio.devices.iter().map(|(_, l)| &**l).collect();
        let registry = super::super::fx::device_registry(&libraries);
        assert!(registry.iter().any(|d| d.id == "gain"));
        for id in IDS {
            assert_eq!(
                registry.iter().filter(|d| d.id == id).count(),
                usize::from(with_zfx)
            );
        }
        f.app.fx.panel.set_registry(registry);
        f.command(commands::BROWSE_PRESETS);
        assert_eq!(
            f.app
                .fx
                .preset_rows()
                .iter()
                .any(|(title, header)| *header && title == "Z-FX Chorus"),
            with_zfx
        );
        f
    };
    let save = |f: &mut Fixture, path: &Path| {
        f.s.saves.push_back(path.to_owned());
        f.command(commands::SAVE_PROJECT_AS_FOLDER);
        f.with(|a, h| a.finish_saving(h));
        assert!(path.join("project.json").is_file(), "{:?}", f.s.alerts);
    };
    let render = |f: &mut Fixture, name: &str| {
        let wav = dir.join(name);
        let choice = ExportChoice {
            range: ExportRange::Whole,
            tail_seconds: 0.0,
            bit_depth: 32,
        };
        f.with(|a, _| a.export_audio_to(&wav, &choice)).unwrap();
        zonus_wav::read_file(wav).unwrap()
    };

    drop(launch(false));
    install();
    let mut f = launch(true);
    let track = import_impulses(&mut f, &dir);
    let p = &mut f.app.session.project;
    let gain = p.add_effect(track, "gain");
    p.set_effect_param(gain, "gain", 0.75);
    let devices = IDS.map(|id| p.add_effect(track, id));
    let cab = p.add_effect_with_state(track, "zfxcab", &embedded, 1.0);
    p.move_effect_parallel(track, cab, devices[4]);
    let chorus = devices[3];
    let lane = p.add_automation_lane(chorus, &param_key("mix"));
    let points = vec![
        AutomationPoint::new(0, 0.45),
        AutomationPoint::new(8192, 0.55),
    ];
    p.set_automation_points(lane, points.clone());
    f.with(|a, h| a.fx_edited(h.ui()));
    let original = dir.join("original.zproj");
    save(&mut f, &original);
    f.with(|a, _| a.open_path(&original)).unwrap();
    let p = &f.app.session.project;
    let effect_ids = p.effect_ids(track);
    let layout = |p: &zonus_model::project::Project| {
        use zonus_model::schema::key;
        p.fx_tree_ids(track)
            .into_iter()
            .map(|id| p.graph().get_box(id).unwrap().get(key::FX_TREE))
            .collect::<Vec<_>>()
    };
    let states = |p: &zonus_model::project::Project| {
        use zonus_model::schema::key;
        devices
            .into_iter()
            .chain([cab])
            .map(|id| {
                let device = p.graph().get_box(id).unwrap();
                device
                    .properties()
                    .filter(|(k, _)| *k == key::PLUGIN_STATE || k.starts_with(key::PARAM_PREFIX))
                    .map(|(k, v)| (k.to_string(), v.to_text()))
                    .collect::<std::collections::BTreeMap<_, _>>()
            })
            .collect::<Vec<_>>()
    };
    let trees = layout(p);
    let zfx_state = states(p);
    let state = p.device_whole_state(cab).expect("the embedded Cab state");
    assert!(
        state.len() > 100_000,
        "the saved Cab includes its responses"
    );
    let expected = render(&mut f, "installed.wav");
    drop(f);

    std::fs::remove_file(&installed).unwrap();
    let mut absent = launch(false);
    absent.with(|a, _| a.open_path(&original)).unwrap();
    let mut missing: Vec<_> = absent
        .app
        .audio
        .handle
        .devices_mut()
        .unwrap()
        .missing()
        .into_iter()
        .map(|m| m.device_box)
        .collect();
    missing.sort_unstable();
    let mut expected_missing = [devices.as_slice(), &[cab]].concat();
    expected_missing.sort_unstable();
    assert_eq!(missing, expected_missing);
    let check_project = |f: &Fixture| {
        let p = &f.app.session.project;
        assert_eq!(p.effect_ids(track), effect_ids);
        let actual = layout(p);
        assert_eq!(actual.len(), trees.len());
        for (actual, expected) in actual.iter().zip(&trees) {
            assert_eq!(actual, expected);
        }
        assert!(
            states(p) == zfx_state,
            "the saved Z-FX state or parameters changed"
        );
        assert_eq!(p.automation_lanes(chorus), [lane]);
        assert_eq!(p.automation_points(lane), points);
    };
    check_project(&absent);
    absent.s.answers.push_back(Some(0));
    absent.with(|a, h| a.report_missing_devices(h));
    assert!(
        absent
            .s
            .alerts
            .last()
            .unwrap()
            .text
            .contains("Install the optional Z-FX package")
    );

    let main = absent.app.main_window().unwrap();
    absent.command(commands::EXPORT_AUDIO);
    let dialog = absent.app.fx.export.dialog_window().unwrap();
    absent.h.set_window(dialog);
    absent.h.frame();
    let pickers = absent.s.save_dialogs.len();
    absent.s.answers.push_back(Some(0));
    absent.h.click_on(Role::Button, Some("Export..."));
    absent.deliver();
    absent.h.set_window(main);
    absent.deliver();
    let warning = absent.s.alerts.last().unwrap();
    assert_eq!(warning.title, "Export with missing devices");
    assert!(warning.text.contains("optional Z-FX"));
    assert_eq!(absent.s.save_dialogs.len(), pickers);
    assert!(!absent.app.exporting());

    let missing_wav = dir.join("missing.wav");
    absent.s.saves.push_back(missing_wav.clone());
    absent.s.answers.push_back(Some(1));
    absent.command(commands::EXPORT_AUDIO);
    absent
        .h
        .set_window(absent.app.fx.export.dialog_window().unwrap());
    absent.h.frame();
    absent.h.click_on(Role::Button, Some("Export..."));
    absent.deliver();
    absent.h.set_window(main);
    absent.deliver();
    assert!(absent.app.exporting());
    while absent.app.exporting() {
        absent.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
    }
    let without = zonus_wav::read_file(missing_wav).unwrap();
    assert!(
        peak(&without.channels[0]) > 1e-5,
        "native gain still renders"
    );
    let expected_left = &expected.channels[0];
    assert!(sup_distance(&without.channels[0][..expected_left.len()], expected_left) > 1e-5);
    let saved_without = dir.join("saved-without-zfx.zproj");
    save(&mut absent, &saved_without);
    check_project(&absent);
    drop(absent);

    install();
    let mut restored = launch(true);
    restored.with(|a, _| a.open_path(&saved_without)).unwrap();
    check_project(&restored);
    assert!(
        restored
            .app
            .audio
            .handle
            .devices_mut()
            .unwrap()
            .missing()
            .is_empty()
    );
    assert!(
        restored
            .app
            .session
            .project
            .device_whole_state(cab)
            .as_deref()
            == Some(state.as_slice()),
        "the restored Cab reports its saved state"
    );
    let actual = render(&mut restored, "restored.wav");
    assert_eq!(actual.info.spec, expected.info.spec);
    assert_eq!(actual.channels.len(), 2);
    for (a, e) in actual.channels.iter().zip(&expected.channels) {
        assert!(a.iter().all(|sample| sample.is_finite()));
        let distance = sup_distance(a, e);
        println!("Restored Z-FX render: maximum sample error {distance:e}");
        assert!(distance <= 1e-6, "maximum sample error {distance:e}");
    }
    drop(restored);
    std::fs::remove_dir_all(dir).unwrap();
}

//! `zonus snapshot`: the main window rendered headless, for checking a look without a screen.

use super::*;

/// `zonus snapshot`: the main window rendered headless into a PPM file at scale 2, with a menu
/// open when `menu` names one (its index in the menu bar), `project` open when given, at `zoom`.
/// The engine runs on a fake device; no real one is opened.
pub fn snapshot(
    path: &str,
    size: Option<Size>,
    menu: Option<usize>,
    project: Option<&Path>,
    zoom: Option<f64>,
) -> Result<(), String> {
    let gpu = zonus_ui_wgpu::Gpu::headless()?;
    let dir = settings_folder();
    let model = ShellModel::load(dir.as_deref());
    // A fake device at 48 kHz, so the engine opens the project's media as the app does -- the
    // waveforms need the lengths it reports -- and nothing is played or changed on a real one.
    let mut speakers = zonus_io_api::fake::FakeDevice::interface("snapshot", 0, 2);
    speakers.info.is_default_output = true;
    let backend = zonus_io_api::fake::FakeAudioBackend::new(vec![speakers]);
    let audio = crate::audio::pick_device(&backend, None)
        .and_then(|d| Audio::open(&backend, d, None))
        .unwrap_or_else(|_| Audio::silent());
    let mut app = ZonusApp::new(model, audio, audio_settings(dir.as_deref()));
    if let Some(p) = project {
        app.open_path(p)?;
    }
    if let Some(z) = zoom {
        app.view.set_zoom_x(z);
    }
    let start = Instant::now();
    let mut ui = Ui::new(start);
    let size = size.unwrap_or_else(|| app.window_spec("main", String::new()).size);
    ui.set_theme(zonus_app_ui::theme::zonus_theme());
    let win = ui.add_window(Container::with_background(tokens::PANEL), size, 2.0);
    app.build_view(&mut ui, win, "main");
    app.refresh_readouts(&mut ui);
    app.refresh_arrangement(&mut ui);
    let mut now = start;
    for _ in 0..3 {
        now += Duration::from_millis(16);
        ui.frame(win, now);
        // What the views reported as they were laid out: the arrangement's and the mixer's sizes.
        for action in ui.take_actions() {
            let event = app.views[0].1.on_action(
                &mut ui,
                &app.model,
                &app.ctx,
                &|_| None,
                &|_| true,
                &action,
            );
            match event {
                Some(ShellEvent::Arrangement(e)) => app.arrangement_event(&mut ui, e),
                Some(ShellEvent::Mixer(a)) => app.mixer_event(&mut ui, a),
                Some(ShellEvent::Fx(a)) => app.fx_event(&mut ui, a),
                _ => {}
            }
        }
    }
    app.finish_wave_detail(&mut ui);
    now += Duration::from_millis(16);
    ui.frame(win, now);
    let (ticked, enabled) = (app.ticked(), app.enabled());
    if let Some(i) = menu
        && let Some((_, v)) = app.views.first_mut()
    {
        v.open_menu(&mut ui, &app.model, &app.ctx, &ticked, &enabled, i);
        now += Duration::from_millis(16);
        ui.frame(win, now);
    }
    let background = ui.theme().window_background();
    let shot = zonus_ui_wgpu::Snapshot::take(&gpu, &mut ui, win, now, background);
    shot.write_ppm(std::path::Path::new(path))
        .map_err(|e| format!("{path}: {e}"))?;
    println!("wrote {path} ({}x{})", shot.width, shot.height);
    Ok(())
}

//! The ring modulator's editor, without a window: the knobs and the carrier list edit the device,
//! the host's changes reach them, the spectrum shows what came in and what went out, the carrier
//! strip draws the shape and rides the phase; and a snapshot to look at.

use super::*;
use zonus_devices::ringmod::editor::{CarrierStrip, RingModApp, SpectrumPlot};
use zonus_devices::ringmod::{self, Shape};
use zonus_ui::{Combo, ComboAction, Widget};

fn open_ring() -> Open<RingModApp> {
    let context = EditorContext::detached_for(&ringmod::DEF);
    let (w, h) = ringmod::DEF.editor.expect("an editor").size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = RingModApp::new(context.clone());
    let key = app.build(&mut ui, Size::new(w as f32, h as f32), SCALE);
    let mut o = Open {
        ui,
        key,
        app,
        context,
        now,
    };
    o.frame(Duration::from_millis(16));
    o
}

fn ring_value(o: &Open<RingModApp>, key: &str) -> f64 {
    o.context.value(o.context.index_of(key).unwrap())
}

#[test]
fn ring_mod_editor_is_the_cpp_views_size_and_lays_out_its_parts() {
    assert_eq!(ringmod::DEF.editor.unwrap().size(), (640, 320));
    let o = open_ring();
    let p = o.app.probe().unwrap();
    let rect = |id| o.ui.rect(id).unwrap();
    let (shape, plot, carrier) = (rect(p.shape), rect(p.plot), rect(p.carrier));
    let knobs: Vec<_> = p.knobs.iter().map(|k| rect(*k)).collect();
    println!("shape {shape:?}\nplot {plot:?}\ncarrier {carrier:?}\nknobs {knobs:?}");
    assert_eq!(
        (shape.x, shape.y, shape.w, shape.h),
        (10.0, 10.0, 110.0, 24.0)
    );
    assert!(
        plot.y >= shape.y + shape.h && plot.h > 80.0,
        "the plot under the list"
    );
    assert_eq!((carrier.x, carrier.w, carrier.h), (10.0, 620.0, 52.0));
    assert!(carrier.y >= plot.y + plot.h, "the carrier under the plot");
    assert_eq!(knobs.len(), 4);
    assert!(
        knobs
            .iter()
            .all(|k| k.y >= carrier.y + carrier.h && k.y + k.h <= 320.0)
    );
    // Centred on what they use, a cell of 104 each.
    let span = knobs[3].x + knobs[3].w - knobs[0].x;
    assert!(
        (knobs[0].x - (640.0 - (knobs[0].x + span))).abs() < 1.0,
        "centred"
    );
    assert!((knobs[1].x - knobs[0].x - 104.0).abs() < 0.5);
}

#[test]
fn ring_mod_every_parameter_but_mute_dry_has_a_control() {
    // MUTE DRY is the host's: the FX panel's D badge in Zonus, the preset row elsewhere (C++
    // `PresetBar`), never the device's own view.
    let o = open_ring();
    let p = o.app.probe().unwrap();
    let mut on: Vec<&str> = p
        .knobs
        .iter()
        .map(|k| {
            let tip = o.ui.widget::<Knob>(*k).and_then(Widget::tooltip).unwrap();
            ringmod::DEF
                .params
                .iter()
                .find(|s| s.name == tip)
                .unwrap()
                .key
        })
        .collect();
    on.push("shape");
    on.sort();
    let mut all: Vec<&str> = ringmod::DEF
        .params
        .iter()
        .map(|s| s.key)
        .filter(|k| *k != "drymute")
        .collect();
    all.sort();
    println!("on screen {on:?}");
    assert_eq!(on, all);
}

#[test]
fn ring_mod_knob_drag_and_the_carrier_list_edit_the_device() {
    let mut o = open_ring();
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.knobs[0]).unwrap();
    let from = Point::new(r.x + r.w / 2.0, r.y + 42.0);
    drag(&mut o, from, Point::new(from.x, from.y - 40.0));
    let freq = ring_value(&o, "freq");
    println!("FREQ after 40 px up: {freq:.2} Hz");
    assert!(freq > 220.0, "an upward drag raises the carrier");
    let shown =
        o.ui.widget::<CarrierStrip>(p.carrier)
            .unwrap()
            .caption()
            .to_string();
    println!("the strip says {shown:?}");
    assert!(shown.starts_with("CARRIER"), "{shown}");
    assert_ne!(shown, "CARRIER  220 Hz", "the strip follows the knob");

    // The list says what it chose, as a combo's selection does.
    o.ui.with_widget::<Combo, _>(p.shape, |c, ctx| {
        c.set_selected(ctx, 2);
        ctx.submit(ComboAction::Selected(2));
    });
    o.app.update(&mut o.ui, o.key);
    o.frame(Duration::from_millis(16));
    println!("shape now {}", ring_value(&o, "shape"));
    assert_eq!(ring_value(&o, "shape"), 2.0);
    assert_eq!(
        o.ui.widget::<CarrierStrip>(p.carrier).unwrap().shape(),
        Shape::Square
    );
}

#[test]
fn ring_mod_controls_follow_the_host() {
    let mut o = open_ring();
    let p = o.app.probe().unwrap();
    assert!(!o.app.poll(), "nothing moved yet");
    o.context.set(o.context.index_of("depth").unwrap(), 0.3);
    o.context.set(o.context.index_of("shape").unwrap(), 3.0);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(16));
    let depth = o.ui.widget::<Knob>(p.knobs[1]).map(Knob::value);
    let shape = o.ui.widget::<Combo>(p.shape).map(Combo::selected);
    println!("depth knob {depth:?}, list {shape:?}");
    assert!((depth.unwrap() - 0.3).abs() < 1e-6);
    assert_eq!(shape, Some(3));
    assert_eq!(
        o.ui.widget::<CarrierStrip>(p.carrier).unwrap().shape(),
        Shape::Saw
    );
}

#[test]
fn ring_mod_spectrum_shows_the_partial_in_and_the_sidebands_out_and_the_marker_rides() {
    let mut o = open_ring();
    let p = o.app.probe().unwrap();
    let rate = 48_000.0;
    // What the device would see and make: 1000 Hz in, 850 and 1150 out (a 150 Hz carrier).
    let sine = |hz: f64| -> Vec<f32> {
        (0..4096)
            .map(|i| 0.5 * (std::f64::consts::TAU * hz * i as f64 / rate).sin() as f32)
            .collect()
    };
    let input = sine(1000.0);
    let output: Vec<f32> = sine(850.0)
        .iter()
        .zip(sine(1150.0))
        .map(|(a, b)| 0.5 * (a + b))
        .collect();
    o.context.feed_input(&[input.clone(), input], 4096, rate);
    o.context.feed_output(&[output.clone(), output], 4096, rate);
    o.context.feed_meter(ringmod::PHASE_SLOT, 0.5);
    assert!(o.app.poll(), "new audio wakes the window");
    o.frame(Duration::from_millis(16));
    let plot = o.ui.widget::<SpectrumPlot>(p.plot).unwrap();
    let (in_1000, out_1000) = plot.levels_at(1000.0);
    let (in_850, out_850) = plot.levels_at(850.0);
    println!(
        "1000 Hz: in {in_1000:.1} out {out_1000:.1} dBFS; 850 Hz: in {in_850:.1} out {out_850:.1}"
    );
    assert!(
        in_1000 > -10.0 && out_1000 < in_1000 - 20.0,
        "the partial in, gone out"
    );
    assert!(
        out_850 > -20.0 && in_850 < out_850 - 20.0,
        "a sideband out, none in"
    );
    let phase = o.ui.widget::<CarrierStrip>(p.carrier).unwrap().phase();
    assert_eq!(phase, 0.5, "the marker rides the device's phase");
    assert!(!o.app.poll(), "drawn: nothing new");
}

#[test]
fn ring_mod_carrier_trace_is_the_audios_function() {
    let trace = CarrierStrip::trace(Shape::Square, 400.0);
    println!(
        "square across 400 px: {} points, {:.3} at 50, {:.3} at 150",
        trace.len(),
        trace[50],
        trace[150]
    );
    assert_eq!(trace.len(), 401);
    assert!(
        trace[50] > 0.99 && trace[150] < -0.99,
        "two cycles: high, then low"
    );
    assert_eq!(
        trace[37],
        ringmod::carrier(Shape::Square, 37.0 / 400.0 * 2.0, 2.0 / 400.0)
    );
}

#[test]
fn ring_mod_editor_renders_and_can_be_looked_at() {
    let mut o = open_ring();
    let rate = 48_000.0;
    let noise: Vec<f32> = zonus_device_testkit::null::noise(3, 4096)
        .iter()
        .map(|v| v * 0.3)
        .collect();
    let out: Vec<f32> = noise
        .iter()
        .enumerate()
        .map(|(i, v)| v * (std::f64::consts::TAU * 220.0 * i as f64 / rate).sin() as f32)
        .collect();
    o.context.feed_input(&[noise.clone(), noise], 4096, rate);
    o.context.feed_output(&[out.clone(), out], 4096, rate);
    o.context.feed_meter(ringmod::PHASE_SLOT, 0.3);
    o.frame(Duration::from_millis(16));
    let gpu = super::snapshot_gpu();
    let snap = Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D);
    assert_eq!((snap.width, snap.height), (1280, 640), "640 x 320 at 2x");
    let distinct: std::collections::HashSet<u32> = (0..snap.height)
        .flat_map(|y| (0..snap.width).map(move |x| (x, y)))
        .map(|(x, y)| snap.pixel(x, y))
        .collect();
    println!("{} distinct colours", distinct.len());
    assert!(distinct.len() > 30, "plots, knobs and text are drawn");
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        snap.write_ppm(&std::path::Path::new(&dir).join("ringmod-editor.ppm"))
            .expect("write the snapshot");
    }

    // The host's Light theme: the pictures follow it as the knobs do.
    o.context
        .feed_host_theme(zonus_theme::built_in("Light").expect("Light is built in"));
    assert!(o.app.poll(), "a new theme wakes the window");
    o.frame(Duration::from_millis(16));
    let light = Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0xFF_FF_FF);
    let (dark_px, light_px) = (snap.pixel(400, 300), light.pixel(400, 300));
    println!("the plot's ground: dark {dark_px:08x}, light {light_px:08x}");
    assert_ne!(
        dark_px, light_px,
        "the plot's ground changed with the theme"
    );
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        light
            .write_ppm(&std::path::Path::new(&dir).join("ringmod-editor-light.ppm"))
            .expect("write the snapshot");
    }
}

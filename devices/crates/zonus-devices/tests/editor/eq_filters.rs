//! The editors of wave 2c (the crossover, the filter, the parametric and the graphic EQ, the tone
//! match, the formant filter, the vocoder) and the two EQs' mini views, without a window: each the
//! C++ view's size (a controls row more where the C++ left the detector's parameters to nothing),
//! every parameter reachable, the pictures' gestures editing the device; and snapshots.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::*;
use zonus_device_sdk::DeviceDef;
use zonus_devices::crossover::editor::SplitView;
use zonus_devices::crossover::{self, Half};
use zonus_devices::editor_kit::KitApp;
use zonus_devices::eq::editor::{EqApp, EqPlot};
use zonus_devices::formant::editor::VowelView;
use zonus_devices::graphiceq::editor::SlidersView;
use zonus_devices::tonematch::editor::{MATCH, MatchView};
use zonus_devices::vocoder::editor::BandsView;
use zonus_devices::{eq, filter, formant, graphiceq, tonematch, vocoder};
use zonus_ui::Widget;

fn sizes() -> Vec<(&'static str, (u32, u32))> {
    [
        &crossover::DEF,
        &filter::DEF,
        &eq::DEF,
        &graphiceq::DEF,
        &tonematch::DEF,
        &formant::DEF,
        &vocoder::DEF,
    ]
    .iter()
    .map(|d: &&DeviceDef| (d.id, d.editor.unwrap().size()))
    .collect()
}

#[test]
fn wave_2c_editors_are_the_cpp_views_sizes() {
    let s = sizes();
    println!("{s:?}");
    assert_eq!(
        s,
        [
            ("crossover", (660, 400)),
            // 250 in C++, and a 22 px row more for SC EXT and SC LISTEN.
            ("filter", (710, 272)),
            ("eq", (640, 506)),
            ("graphiceq", (660, 350)),
            ("tonematch", (700, 400)),
            // 400 in C++, and the same row.
            ("formant", (680, 422)),
            ("vocoder", (680, 400)),
        ]
    );
}

#[test]
fn filter_formant_and_vocoder_put_every_parameter_on_screen() {
    let f = open_kit(&filter::DEF, &filter::editor::EDITOR);
    assert_eq!(on_screen(&f, &filter::DEF), all_but_mute_dry(&filter::DEF));
    let m = open_kit(&formant::DEF, &formant::editor::EDITOR);
    assert_eq!(
        on_screen(&m, &formant::DEF),
        all_but_mute_dry(&formant::DEF)
    );
    let v = open_kit(&vocoder::DEF, &vocoder::editor::EDITOR);
    assert_eq!(
        on_screen(&v, &vocoder::DEF),
        all_but_mute_dry(&vocoder::DEF)
    );
}

#[test]
fn filter_dims_the_knobs_its_source_does_not_use() {
    let mut o = open_kit(&filter::DEF, &filter::editor::EDITOR);
    let enabled = |o: &Open<KitApp<filter::editor::ResponseView>>, i: usize| {
        let id = o.app.knob_of(i).unwrap();
        o.ui.widget::<Knob>(id).unwrap().is_enabled()
    };
    let env = (
        enabled(&o, filter::SENS),
        enabled(&o, filter::PEDAL),
        enabled(&o, filter::RATE),
    );
    o.context.set(filter::SOURCE, 2.0);
    o.frame(Duration::from_millis(50));
    let lfo = (
        enabled(&o, filter::SENS),
        enabled(&o, filter::PEDAL),
        enabled(&o, filter::RATE),
    );
    println!("envelope: sens/pedal/rate {env:?}; LFO {lfo:?}");
    assert_eq!(env, (true, false, false));
    assert_eq!(lfo, (false, false, true));
}

// --- the crossover ------------------------------------------------------------------------------

#[test]
fn crossover_buttons_choose_the_half_the_knobs_edit_and_its_dot_drags_pan_and_level() {
    let mut o = open_kit(&crossover::DEF, &crossover::editor::EDITOR);
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.picture).unwrap();
    let size = Size::new(r.w, r.h);
    let areas = SplitView::areas(size);
    let b = SplitView::button(areas.head, Half::HighRight);
    click(
        &mut o,
        Point::new(r.x + b.x + b.w / 2.0, r.y + b.y + b.h / 2.0),
    );
    o.frame(Duration::from_millis(16));
    let bound: Vec<usize> = o.app.knobs.iter().map(|k| k.index).collect();
    println!("HIGH R chosen: knobs on {bound:?}");
    assert_eq!(
        bound,
        [
            crossover::FREQ,
            crossover::level(Half::HighRight),
            crossover::pan(Half::HighRight),
            crossover::OUTPUT
        ]
    );
    // Every half's level and pan is one choice away.
    let mut reachable: Vec<usize> = Vec::new();
    for h in crossover::HALVES {
        let b = SplitView::button(areas.head, h);
        click(
            &mut o,
            Point::new(r.x + b.x + b.w / 2.0, r.y + b.y + b.h / 2.0),
        );
        o.frame(Duration::from_millis(16));
        reachable.extend(o.app.knobs.iter().map(|k| k.index));
    }
    reachable.sort();
    reachable.dedup();
    assert_eq!(
        reachable,
        (0..crossover::DEF.params.len()).collect::<Vec<_>>()
    );
    // Drag LOW L's dot to the middle of the field: pan near 0, level near -24 dB.
    let v = o.ui.widget::<SplitView>(p.picture).unwrap();
    let from = v.dot(areas.field, Half::LowLeft);
    let to = Point::new(
        areas.field.x + areas.field.w / 2.0,
        areas.field.y + areas.field.h / 2.0,
    );
    drag(
        &mut o,
        Point::new(r.x + from.x + 2.0, r.y + from.y + 2.0),
        Point::new(r.x + to.x, r.y + to.y),
    );
    let (pan, lvl) = (
        o.context.value(crossover::pan(Half::LowLeft)),
        o.context.value(crossover::level(Half::LowLeft)),
    );
    println!("LOW L dragged to the middle: pan {pan:.3}, level {lvl:.1} dB");
    assert!(pan.abs() < 0.05 && (lvl + 24.0).abs() < 2.0);
    // A drag on the plot moves the split.
    let at = Point::new(
        r.x + areas.plot.x + 10.0,
        r.y + areas.plot.y + areas.plot.h / 2.0,
    );
    drag(&mut o, at, Point::new(at.x - 5.0, at.y));
    let hz = o.context.value(crossover::FREQ);
    println!("the line dragged near the left edge: {hz:.1} Hz");
    assert!(hz < 40.0);
}

// --- the parametric EQ --------------------------------------------------------------------------

fn open_eq() -> Open<EqApp> {
    let context = EditorContext::detached_for(&eq::DEF);
    let (w, h) = eq::DEF.editor.unwrap().size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = EqApp::new(context.clone());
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

#[test]
fn eq_points_drag_frequency_and_gain_and_the_knobs_follow_the_selection() {
    let mut o = open_eq();
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.plot).unwrap();
    let plot = zonus_ui::Rect::new(0.0, 0.0, r.w, r.h);
    let at = o.ui.widget::<EqPlot>(p.plot).unwrap().band_pos(plot, 1);
    let from = Point::new(r.x + at.x, r.y + at.y);
    drag(&mut o, from, Point::new(from.x + 80.0, from.y - 60.0));
    let (hz, db) = (
        o.context.value(eq::param(1, eq::FREQ)),
        o.context.value(eq::param(1, eq::GAIN)),
    );
    let bound: Vec<usize> = o.app.knobs.iter().map(|k| k.index).collect();
    println!("band 2 dragged: {hz:.0} Hz, {db:+.1} dB; knobs on {bound:?}");
    assert!(hz > 500.0 && db > 5.0);
    assert_eq!(o.app.selected(), Some(1));
    assert_eq!(bound[0], eq::param(1, eq::FREQ));
    // Every band parameter but on (the point itself) is on a control of the selected band.
    let mut covered: Vec<usize> = bound.clone();
    covered.extend([
        eq::param(1, eq::BYPASS),
        eq::param(1, eq::SOLO),
        eq::param(1, eq::DYN),
    ]);
    covered.extend([eq::param(1, eq::TYPE), eq::param(1, eq::DYN_SOURCE)]);
    covered.sort();
    let all: Vec<usize> = (0..eq::PER_BAND)
        .map(|k| eq::param(1, k))
        .filter(|i| *i != eq::param(1, eq::ON))
        .collect();
    assert_eq!(covered, all);
}

#[test]
fn eq_double_click_adds_a_band_right_click_removes_it_and_a_shelf_demotes_the_other() {
    let mut o = open_eq();
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.plot).unwrap();
    let empty = Point::new(r.x + r.w * 0.55, r.y + r.h * 0.3);
    for _ in 0..2 {
        o.pointer(PointerKind::Down(PointerButton::Primary), empty);
        o.pointer(PointerKind::Up(PointerButton::Primary), empty);
    }
    o.frame(Duration::from_millis(16));
    let on: Vec<usize> = (0..eq::MAX_BANDS)
        .filter(|b| o.context.value(eq::param(*b, eq::ON)) > 0.5)
        .collect();
    println!(
        "after a double-click: bands on {on:?}, selected {:?}",
        o.app.selected()
    );
    assert_eq!(on, [0, 1, 2, 3, 4]);
    assert_eq!(o.app.selected(), Some(4));
    let plot = zonus_ui::Rect::new(0.0, 0.0, r.w, r.h);
    let at = o.ui.widget::<EqPlot>(p.plot).unwrap().band_pos(plot, 4);
    o.pointer(
        PointerKind::Down(PointerButton::Secondary),
        Point::new(r.x + at.x, r.y + at.y),
    );
    o.frame(Duration::from_millis(16));
    assert_eq!(
        o.context.value(eq::param(4, eq::ON)),
        0.0,
        "right-click removed it"
    );
    // Band 2 made a low shelf: band 1, which was one, becomes a peak (one of each shelf).
    o.app.set_shape(1, eq::Shape::LowShelf);
    o.frame(Duration::from_millis(16));
    let types: Vec<f64> = (0..4)
        .map(|b| o.context.value(eq::param(b, eq::TYPE)))
        .collect();
    println!("types after band 2 became the low shelf: {types:?}");
    assert_eq!(types, [1.0, 0.0, 1.0, 2.0]);
}

#[test]
fn eq_mini_view_draws_its_curve_and_drags_a_band() {
    let device = EditorContext::detached_for(&eq::DEF);
    device.set(eq::param(1, eq::GAIN), 12.0);
    let mut m = eq::mini::make();
    let (w, h) = (120u32, 60u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    assert!(m.render(&device, &mut buf, w, h, (w * 4) as usize, 0xff18_191d));
    let lit = buf.chunks(4).filter(|p| p[2] > 0x80).count();
    // Band 2 at 500 Hz, +12 dB: x = 1.5 + 117 * ln(50)/ln(3000), y = 1.5 + 57 * 12/48.
    let x = (1.5 + 117.0 * (50f32.ln() / 3000f32.ln())) as i32;
    let y = (1.5 + 57.0 * 0.25) as i32;
    let grabbed = m.handle_at(&device, w, h, x, y);
    let dragged = m.drag_to(&device, 1, w, h, x + 10, y + 10);
    println!("{lit} lit pixels; band 2 at ({x}, {y}): {grabbed:?}; dragged: {dragged:?}");
    assert!(lit > 40);
    assert_eq!(grabbed, Some(1));
    assert_eq!(dragged[0].0, "b2freq");
    assert!(dragged[0].1 > 500.0 && dragged[1].1 < 12.0);
}

// --- the graphic EQ -----------------------------------------------------------------------------

#[test]
fn graphic_eq_sliders_set_the_band_gains_and_flat_resets_them() {
    let mut o = open_kit(&graphiceq::DEF, &graphiceq::editor::EDITOR);
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.picture).unwrap();
    let size = Size::new(r.w, r.h);
    let s = SlidersView::areas(size).sliders;
    let (thumb, lane) = {
        let v = o.ui.widget::<SlidersView>(p.picture).unwrap();
        (v.thumb(size, 5), v.lane(s, 5))
    };
    let from = Point::new(r.x + thumb.x, r.y + thumb.y);
    drag(&mut o, from, Point::new(from.x, from.y - 40.0));
    let g = o.context.value(graphiceq::gain(5));
    println!("band 6 dragged up 40 px: {g:+.1} dB");
    assert!(g > 3.0);
    let at = Point::new(r.x + lane.x + lane.w / 2.0, r.y + lane.y + 5.0);
    for _ in 0..2 {
        o.pointer(PointerKind::Down(PointerButton::Primary), at);
        o.pointer(PointerKind::Up(PointerButton::Primary), at);
    }
    o.frame(Duration::from_millis(16));
    // 0 dB to the last digits of a click's place on the travel.
    assert!(
        o.context.value(graphiceq::gain(5)).abs() < 1e-6,
        "a double-click is 0 dB"
    );
    o.context.set(graphiceq::gain(2), 6.0);
    o.context.set(graphiceq::gain(7), -4.0);
    let flat = button(&o, "FLAT");
    click_on(&mut o, flat);
    let gains: Vec<f64> = (0..10)
        .map(|i| o.context.value(graphiceq::gain(i)))
        .collect();
    println!("after FLAT: {gains:?}");
    assert!(gains.iter().all(|g| g.abs() < 1e-6));
}

#[test]
fn graphic_eq_mini_view_grabs_the_nearest_band() {
    let device = EditorContext::detached_for(&graphiceq::DEF);
    let mut m = graphiceq::mini::make();
    let (w, h) = (100u32, 40u32);
    // 1 kHz (band 6) on a 20 Hz .. 20 kHz axis over 97 px.
    let x = (1.5 + 97.0 * (50f32.ln() / 1000f32.ln())) as i32;
    let grabbed = m.handle_at(&device, w, h, x, 20);
    let dragged = m.drag_to(&device, 5, w, h, x, 5);
    println!("at x {x}: band {grabbed:?}; dragged up: {dragged:?}");
    assert_eq!(grabbed, Some(5));
    assert_eq!(dragged[0].0, "b6gain");
    assert!(dragged[0].1 > 6.0);
}

// --- the tone match, the formant, the vocoder ---------------------------------------------------

#[test]
fn tone_match_writes_the_difference_on_match_and_forget_signals_the_device() {
    let mut o = open_kit(&tonematch::DEF, &tonematch::editor::EDITOR);
    let match_id = o.app.action_of(MATCH).unwrap();
    let enabled = |o: &Open<_>| {
        o.ui.widget::<zonus_ui::Button>(match_id)
            .unwrap()
            .accepts_focus()
    };
    let before = enabled(&o);
    for b in 0..tonematch::BANDS {
        o.context
            .feed_meter(tonematch::REF_SLOT + b, if b == 12 { -20.0 } else { -30.0 });
        o.context.feed_meter(tonematch::SRC_SLOT + b, -30.0);
    }
    o.context.feed_meter(tonematch::REF_COUNT_SLOT, 48_000.0);
    o.context.feed_meter(tonematch::SRC_COUNT_SLOT, 48_000.0);
    o.frame(Duration::from_millis(50));
    let after = enabled(&o);
    let b = button(&o, "MATCH");
    click_on(&mut o, b);
    let m12 = o.context.value(tonematch::matched(12));
    let m3 = o.context.value(tonematch::matched(3));
    println!("MATCH enabled {before} -> {after}; band 13 {m12:.3} dB, band 4 {m3:.3}");
    assert!(!before && after);
    // Snapped to the parameter's 0.01 dB step.
    assert!((m12 - (10.0 - 10.0 / 24.0)).abs() < 0.006 && (m3 + 10.0 / 24.0).abs() < 0.006);
    o.context.take_signals();
    let b = button(&o, "FORGET");
    click_on(&mut o, b);
    assert_eq!(
        o.context.take_signals(),
        1 << tonematch::FORGET,
        "FORGET is the device's signal 0"
    );
    let b = button(&o, "CLEAR");
    click_on(&mut o, b);
    assert!(o.context.value(tonematch::matched(12)).abs() < 1e-6);
    let v =
        o.ui.widget::<MatchView>(o.app.probe().unwrap().picture)
            .unwrap();
    assert_eq!(v.heard(), (true, true));
}

#[test]
fn formant_track_drags_the_morph_in_manual_only() {
    let mut o = open_kit(&formant::DEF, &formant::editor::EDITOR);
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.picture).unwrap();
    let track = VowelView::areas(Size::new(r.w, r.h)).track;
    let y = r.y + track.y + track.h / 2.0;
    drag(
        &mut o,
        Point::new(r.x + track.x + track.w * 0.5, y),
        Point::new(r.x + track.x + track.w * 0.8, y),
    );
    let control = o.context.value(formant::CONTROL);
    println!("the morph dragged to 80 %: control {control:.3}");
    assert!((control - 0.8).abs() < 0.02);
    o.context.set(formant::SOURCE, 2.0);
    o.frame(Duration::from_millis(16));
    drag(
        &mut o,
        Point::new(r.x + track.x + track.w * 0.8, y),
        Point::new(r.x + track.x + track.w * 0.2, y),
    );
    assert!(
        (o.context.value(formant::CONTROL) - control).abs() < 1e-9,
        "the LFO owns it"
    );
}

#[test]
fn vocoder_bands_follow_the_device_and_say_when_no_modulator_arrives() {
    let mut o = open_kit(&vocoder::DEF, &vocoder::editor::EDITOR);
    let p = o.app.probe().unwrap();
    let silent = o.ui.widget::<BandsView>(p.picture).unwrap().present();
    o.context.feed_meter(vocoder::PRESENT_SLOT, 1.0);
    o.context.feed_meter(vocoder::BAND_SLOT + 3, 0.4);
    o.frame(Duration::from_millis(50));
    let v = o.ui.widget::<BandsView>(p.picture).unwrap();
    println!(
        "present {silent} -> {}; band 4 shows {:.3}",
        v.present(),
        v.shown()[3]
    );
    assert!(!silent && v.present());
    assert!((v.shown()[3] - 0.4).abs() < 1e-6);
}

// --- snapshots ----------------------------------------------------------------------------------

fn tone(o: &EditorContext, hz: f64, amp: f64) {
    let x: Vec<f32> = (0..4096)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / 48_000.0).sin()) as f32)
        .collect();
    let noise = zonus_device_testkit::null::noise(3, 4096);
    let mixed: Vec<f32> = x.iter().zip(&noise).map(|(a, b)| a + 0.05 * b).collect();
    o.feed_input(&[mixed.clone(), mixed.clone()], 4096, 48_000.0);
    o.feed_output(&[mixed.clone(), mixed], 4096, 48_000.0);
}

#[test]
fn wave_2c_editors_render_and_can_be_looked_at() {
    let mut c = open_kit(&crossover::DEF, &crossover::editor::EDITOR);
    tone(&c.context, 300.0, 0.3);
    c.context.feed_meter(crossover::SIGNAL_SLOT, 0.4);
    c.context.feed_meter(crossover::SIGNAL_SLOT + 3, 0.1);
    c.frame(Duration::from_millis(50));
    snapshot(&mut c, "crossover", (660, 400));

    let mut f = open_kit(&filter::DEF, &filter::editor::EDITOR);
    f.context.feed_meter(filter::CUTOFF_SLOT, 900.0);
    f.frame(Duration::from_millis(50));
    snapshot(&mut f, "filter", (710, 272));

    let mut e = open_eq();
    e.context.set(eq::param(1, eq::GAIN), 6.0);
    e.context.set(eq::param(2, eq::GAIN), -4.0);
    e.context.set(eq::param(2, eq::DYN), 1.0);
    e.context.feed_meter(eq::DYN_SLOT + 2, -3.0);
    tone(&e.context, 1000.0, 0.3);
    e.frame(Duration::from_millis(50));
    snapshot(&mut e, "eq", (640, 506));

    let mut g = open_kit(&graphiceq::DEF, &graphiceq::editor::EDITOR);
    for (i, db) in [(0, 4.0), (2, -3.0), (5, 6.0), (8, -6.0)] {
        g.context.set(graphiceq::gain(i), db);
    }
    g.frame(Duration::from_millis(50));
    snapshot(&mut g, "graphiceq", (660, 350));

    let mut t = open_kit(&tonematch::DEF, &tonematch::editor::EDITOR);
    for b in 0..tonematch::BANDS {
        let x = b as f32;
        t.context.feed_meter(
            tonematch::REF_SLOT + b,
            -30.0 - 0.6 * x + 4.0 * (x * 0.7).sin(),
        );
        t.context
            .feed_meter(tonematch::SRC_SLOT + b, -28.0 - 0.9 * x);
        t.context
            .set(tonematch::matched(b), f64::from(3.0 * (x * 0.5).sin()));
    }
    t.context.feed_meter(tonematch::REF_COUNT_SLOT, 1.0e5);
    t.context.feed_meter(tonematch::SRC_COUNT_SLOT, 1.0e5);
    t.frame(Duration::from_millis(50));
    snapshot(&mut t, "tonematch", (700, 400));

    let mut m = open_kit(&formant::DEF, &formant::editor::EDITOR);
    m.frame(Duration::from_millis(50));
    snapshot(&mut m, "formant", (680, 422));

    let mut v = open_kit(&vocoder::DEF, &vocoder::editor::EDITOR);
    v.context.feed_meter(vocoder::PRESENT_SLOT, 1.0);
    v.context.feed_meter(vocoder::LEVEL_SLOT, 0.3);
    for b in 0..16 {
        v.context.feed_meter(
            vocoder::BAND_SLOT + b,
            0.02 + 0.3 * ((b as f32) * 0.6).sin().abs(),
        );
    }
    v.frame(Duration::from_millis(50));
    snapshot(&mut v, "vocoder", (680, 400));
    let mut w = open_kit(&vocoder::DEF, &vocoder::editor::EDITOR);
    w.frame(Duration::from_millis(50));
    snapshot(&mut w, "vocoder-no-modulator", (680, 400));
}

//! Wave 2d, the rest: the reverb's and the plate's knob panels, the shimmer, the doubler and the
//! resonator, without a window; and snapshots.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::time::{all_inside, key_value, picture_rect};
use super::*;
use zonus_device_sdk::DeviceDef;
use zonus_devices::doubler::editor::FieldView;
use zonus_devices::editor_kit::KitApp;
use zonus_devices::knob_panel::PanelApp;
use zonus_devices::resonator::editor::ResonatorPlot;
use zonus_devices::{doubler, plate, resonator, reverb, shimmer};

// --- the knob panels ----------------------------------------------------------------------------

pub(super) fn open_panel(def: &'static DeviceDef, panel: &'static KnobPanel) -> Open<PanelApp> {
    let context = EditorContext::detached_for(def);
    let (w, h) = def.editor.unwrap().size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = panel.app(context.clone());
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

/// Which parameter each knob of the window edits: each dragged up in turn, the one that moved.
pub(super) fn knob_targets<A: EditorApp>(o: &mut Open<A>, def: &DeviceDef) -> Vec<&'static str> {
    let knobs: Vec<zonus_ui::WidgetId> =
        o.ui.paint_order(o.key)
            .into_iter()
            .filter(|id| o.ui.widget::<Knob>(*id).is_some())
            .collect();
    let mut out = Vec::new();
    for id in knobs {
        let before: Vec<f64> = (0..def.params.len()).map(|i| o.context.value(i)).collect();
        let r = o.ui.rect(id).unwrap();
        // The face, in the upper part of the cell above the read-out (as `knob_centre`).
        let from = Point::new(r.x + r.w / 2.0, r.y + 18.0 + 24.0);
        // Down first, and up when that moved nothing (a knob at its bottom).
        let moved_by = |o: &mut Open<A>, dy: f32| {
            // A second press soon after the first at the same place is a double-click (the default).
            o.frame(Duration::from_secs(1));
            drag(o, from, Point::new(from.x, from.y + dy));
            (0..def.params.len())
                .filter(|i| o.context.value(*i) != before[*i])
                .collect::<Vec<usize>>()
        };
        let mut moved = moved_by(o, 30.0);
        if moved.is_empty() {
            moved = moved_by(o, -30.0);
        }
        assert_eq!(
            moved.len(),
            1,
            "one knob at {r:?} edits one parameter: {moved:?}"
        );
        out.push(def.params[moved[0]].key);
    }
    out.sort();
    out
}

#[test]
fn reverb_and_plate_panels_drive_every_parameter() {
    for (def, panel) in [
        (&reverb::DEF, reverb::editor()),
        (&plate::DEF, plate::editor()),
    ] {
        let mut o = open_panel(def, panel);
        all_inside(&o, def.id, def.editor.unwrap().size());
        let reached = knob_targets(&mut o, def);
        println!("{}: the knobs edit {reached:?}", def.id);
        assert_eq!(reached, all_but_mute_dry(def));
    }
}

// --- the shimmer --------------------------------------------------------------------------------

#[test]
fn shimmer_puts_every_parameter_on_screen_and_the_ladder_follows_the_shift() {
    use zonus_devices::shimmer::editor::LadderView;
    let mut o = open_kit(&shimmer::DEF, &shimmer::editor::EDITOR);
    assert_eq!(
        on_screen(&o, &shimmer::DEF),
        all_but_mute_dry(&shimmer::DEF)
    );
    all_inside(&o, "shimmer", (620, 332));
    let pic = o.app.probe().unwrap().picture;
    let up = o.ui.widget::<LadderView>(pic).unwrap().range();
    o.context.set(shimmer::SHIFT, -12.0);
    o.frame(Duration::from_millis(16));
    let down = o.ui.widget::<LadderView>(pic).unwrap().range();
    println!("the ladder's span: shift up {up:?}, an octave down {down:?}");
    assert!(up.1 > 12.0 && down.0 < -12.0 && down.1 < 6.0);
}

// --- the doubler --------------------------------------------------------------------------------

fn open_doubler() -> Open<KitApp<FieldView>> {
    open_kit(&doubler::DEF, &doubler::editor::EDITOR)
}

#[test]
fn doubler_markers_drag_the_pans_sideways_only() {
    let mut o = open_doubler();
    // Three dubs, so every clone is on the field.
    o.context.set(doubler::DUBS, 2.0);
    o.frame(Duration::from_millis(16));
    let mut on: Vec<&str> = on_screen(&o, &doubler::DEF);
    let (r, size) = picture_rect(&o);
    // `inner`: 2 in, 6 off the bottom; the pan across it, -1 to 1.
    let inner = zonus_ui::Rect::new(2.0, 2.0, size.w - 4.0, size.h - 6.0);
    for (m, target) in [
        (0usize, -0.5f32),
        (1, 0.25),
        (2, 0.8),
        (doubler::MAX_VOICES, -0.2),
    ] {
        let at =
            o.ui.widget::<FieldView>(o.app.probe().unwrap().picture)
                .unwrap()
                .marker(size, m);
        let from = Point::new(r.x + at.x, r.y + at.y);
        let x = r.x + inner.x + (target + 1.0) * 0.5 * inner.w;
        drag(&mut o, from, Point::new(x, from.y + 25.0));
        let index = FieldView::param_of(m);
        let pan = o.context.value(index);
        println!(
            "marker {m} ({}) from x {:.1} to {target}: {pan:.3}",
            doubler::DEF.params[index].key,
            at.x
        );
        assert!((pan - f64::from(target)).abs() < 0.01);
        on.push(doubler::DEF.params[index].key);
    }
    on.sort();
    assert_eq!(on, all_but_mute_dry(&doubler::DEF));
    all_inside(&o, "doubler", (580, 316));
    // Below the markers there is nothing to grab.
    let before = o.context.value(doubler::pan(0));
    drag(
        &mut o,
        Point::new(r.x + r.w / 2.0 + 37.0, r.y + r.h - 8.0),
        Point::new(r.x + 20.0, r.y + r.h - 8.0),
    );
    assert_eq!(o.context.value(doubler::pan(0)), before);
}

// --- the resonator ------------------------------------------------------------------------------

fn open_resonator() -> Open<KitApp<ResonatorPlot>> {
    open_kit(&resonator::DEF, &resonator::editor::EDITOR)
}

/// The plot inside the picture (`ResonatorPlot::plot`: 5 px of strips above, the 26 px level scale
/// at the right, the 13 px frequency scale under it).
fn plot_of(size: Size) -> zonus_ui::Rect {
    zonus_ui::Rect::new(0.0, 5.0, size.w - 26.0, size.h - 5.0 - 13.0)
}

fn hz_for(g: zonus_ui::Rect, x: f32) -> f32 {
    let t = ((x - g.x) / g.w).clamp(0.0, 1.0);
    10.0f32.powf(20f32.log10() + t * (20_000f32.log10() - 20f32.log10()))
}

fn db_for(g: zonus_ui::Rect, y: f32) -> f32 {
    18.0 - ((y - g.y) / g.h).clamp(0.0, 1.0) * 60.0
}

#[test]
fn resonator_selectors_rebind_the_upper_row_and_on_so_all_four_are_reachable() {
    use resonator::{FB, LOC, LVL, OFF, ON, PAN, Q, RESONATORS, param};
    let mut o = open_resonator();
    all_inside(&o, "resonator", (700, 400));
    let mut reached: Vec<&str> = Vec::new();
    for r in 0..RESONATORS {
        let b = button(&o, &format!("{}", r + 1));
        click_on(&mut o, b);
        let row: Vec<usize> = o.app.knobs.iter().take(6).map(|k| k.index).collect();
        let on = o.app.switches[0].index;
        println!("selector {}: upper row {row:?}, ON {on}", r + 1);
        assert_eq!(
            row,
            [OFF, FB, LOC, Q, LVL, PAN].map(|w| param(r, w)).to_vec()
        );
        assert_eq!(on, param(r, ON));
        reached.extend(on_screen(&o, &resonator::DEF));
        // The knob shows the chosen resonator's value, not the last one's.
        let knob = o.ui.widget::<Knob>(o.app.knobs[5].id).unwrap().value();
        assert_eq!(knob, o.context.value(param(r, PAN)));
    }
    reached.sort();
    reached.dedup();
    assert_eq!(reached, all_but_mute_dry(&resonator::DEF));

    // ON switches the chosen one (resonator 4 now) out, and only it.
    let on = button(&o, "ON");
    click_on(&mut o, on);
    let ons: Vec<f64> = (0..RESONATORS)
        .map(|r| o.context.value(param(r, ON)))
        .collect();
    println!("ON pressed with 4 chosen: {ons:?}");
    assert_eq!(ons, [1.0, 1.0, 1.0, 0.0]);
}

#[test]
fn resonator_peak_drag_tunes_in_manual_and_moves_the_root_in_chord() {
    use resonator::{LVL, OFF, ROOT, param};
    let mut o = open_resonator();
    let (r, size) = picture_rect(&o);
    let g = plot_of(size);
    let marker = |o: &Open<KitApp<ResonatorPlot>>, n: usize| {
        let m =
            o.ui.widget::<ResonatorPlot>(o.app.probe().unwrap().picture)
                .unwrap()
                .marker(g, n);
        Point::new(r.x + m.x, r.y + m.y)
    };

    let root_before = key_value(&o, "root");
    // Manual: peak 2 to 600 Hz, -12 dB: its interval from the 110 Hz root and its level.
    let from = marker(&o, 1);
    let tx = g.x + g.w * ((600f32.log10() - 20f32.log10()) / 3.0);
    let ty = g.y + (18.0 + 12.0) / 60.0 * g.h;
    drag(&mut o, from, Point::new(r.x + tx, r.y + ty));
    let (st, lvl) = (
        o.context.value(param(1, OFF)),
        o.context.value(param(1, LVL)),
    );
    let want_st = 12.0 * (hz_for(g, tx) / 110.0).log2();
    let want_lvl = 10f32.powf(db_for(g, ty) / 20.0);
    println!(
        "manual, peak 2 to {:.1} Hz / {:.1} dB: r2off {st:.3} st (want {want_st:.3}), \
         r2lvl {lvl:.4} (want {want_lvl:.4}); chosen {}",
        hz_for(g, tx),
        db_for(g, ty),
        o.app.knobs[0].index
    );
    assert!((st - f64::from(want_st)).abs() < 0.02);
    assert!((lvl - f64::from(want_lvl)).abs() < 0.002);
    assert_eq!(
        o.app.knobs[0].index,
        param(1, OFF),
        "the dragged peak is chosen"
    );
    assert_eq!(
        key_value(&o, "root"),
        root_before,
        "manual leaves the root alone"
    );

    // Chord: the same gesture on peak 3 moves the root, the interval stays the chord's.
    o.context.set(resonator::MODE, 1.0);
    o.frame(Duration::from_millis(16));
    let off3 = o.context.value(param(2, OFF));
    let from = marker(&o, 2);
    let tx = g.x + g.w * ((440f32.log10() - 20f32.log10()) / 3.0);
    drag(&mut o, from, Point::new(r.x + tx, from.y));
    let root = o.context.value(ROOT);
    let chord = resonator::CHORDS[0][2];
    let want = hz_for(g, tx) / 2f32.powf(chord / 12.0);
    println!(
        "chord, peak 3 ({chord} st) to {:.1} Hz: root {root:.2} Hz (want {want:.2}); r3off {} -> {}",
        hz_for(g, tx),
        off3,
        o.context.value(param(2, OFF))
    );
    assert!((root - f64::from(want)).abs() < 0.5);
    assert_eq!(o.context.value(param(2, OFF)), off3);
}

#[test]
fn resonator_says_whether_anything_rings() {
    let mut o = open_resonator();
    let pic = o.app.probe().unwrap().picture;
    let state =
        |o: &Open<KitApp<ResonatorPlot>>| o.ui.widget::<ResonatorPlot>(pic).unwrap().state();
    let silent = state(&o);
    o.context.feed_meter(resonator::INPUT_SLOT, 0.3);
    o.frame(Duration::from_millis(16));
    let dull = state(&o);
    o.context.feed_meter(resonator::RING_SLOT + 2, 0.2);
    o.frame(Duration::from_millis(16));
    let ringing = state(&o);
    println!("{silent} -> {dull} -> {ringing}");
    assert_eq!(
        (silent, dull, ringing),
        ("NO INPUT", "NOT RESONATING", "RESONATING")
    );
}

// --- snapshots ----------------------------------------------------------------------------------

fn tone(o: &EditorContext, hz: f64, amp: f64) {
    let x: Vec<f32> = (0..4096)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / 48_000.0).sin()) as f32)
        .collect();
    let noise = zonus_device_testkit::null::noise(5, 4096);
    let mixed: Vec<f32> = x.iter().zip(&noise).map(|(a, b)| a + 0.05 * b).collect();
    o.feed_input(&[mixed.clone(), mixed.clone()], 4096, 48_000.0);
    o.feed_output(&[mixed.clone(), mixed], 4096, 48_000.0);
}

#[test]
fn wave_2d_rest_renders_and_can_be_looked_at() {
    let mut v = open_panel(&reverb::DEF, reverb::editor());
    snapshot(&mut v, "reverb", reverb::DEF.editor.unwrap().size());
    let mut p = open_panel(&plate::DEF, plate::editor());
    snapshot(&mut p, "plate", plate::DEF.editor.unwrap().size());

    let mut s = open_kit(&shimmer::DEF, &shimmer::editor::EDITOR);
    s.context.set(shimmer::FEEDBACK, 0.7);
    s.frame(Duration::from_millis(50));
    snapshot(&mut s, "shimmer", (620, 332));

    let mut d = open_doubler();
    d.context.set(doubler::DUBS, 2.0);
    d.frame(Duration::from_millis(50));
    snapshot(&mut d, "doubler", (580, 316));

    let mut r = open_resonator();
    tone(&r.context, 220.0, 0.3);
    r.context.feed_meter(resonator::INPUT_SLOT, 0.3);
    r.context.feed_meter(resonator::RING_SLOT, 0.4);
    r.context.feed_meter(resonator::RING_SLOT + 1, 0.05);
    r.frame(Duration::from_millis(50));
    snapshot(&mut r, "resonator", (700, 400));
    let mut c = open_resonator();
    c.context.set(resonator::MODE, 1.0);
    c.context.set(resonator::CHORD, 3.0);
    c.frame(Duration::from_millis(50));
    snapshot(&mut c, "resonator-chord", (700, 400));
}

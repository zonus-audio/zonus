//! The compressor's editor and mini view: the C++ view's size and layout, every parameter on
//! screen, the curve's handles dragged into the threshold and the ratio, the operating point and
//! the gain-reduction meter following the device, the sidechain banner; the mini view's picture,
//! handles and drags; snapshots.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::*;
use zonus_devices::compressor::editor::{Handle, TransferView};
use zonus_devices::compressor::{self, mini};
use zonus_devices::editor_kit::KitApp;

fn open_comp() -> Open<KitApp<TransferView>> {
    open_kit(&compressor::DEF, &compressor::editor::EDITOR)
}

#[test]
fn compressor_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    assert_eq!(compressor::DEF.editor.unwrap().size(), (580, 330));
    let o = open_comp();
    assert_eq!(
        on_screen(&o, &compressor::DEF),
        all_but_mute_dry(&compressor::DEF)
    );
    let p = o.app.probe().unwrap();
    let plot = o.ui.rect(p.picture).unwrap();
    let ext = o.ui.rect(p.top[0]).unwrap();
    let knob = o.ui.rect(p.knobs[0]).unwrap();
    println!("plot {plot:?}, SC EXT {ext:?}, first knob {knob:?}");
    assert!(
        ext.y >= plot.y + plot.h && knob.y >= ext.y + ext.h,
        "plot, switches, knobs"
    );
    assert!(
        (ext.x + 70.0 + 4.0 + 86.0 - (580.0 - 8.0)).abs() < 1.0,
        "the switches at the right"
    );
}

#[test]
fn compressor_handles_drag_the_threshold_and_the_ratio() {
    let mut o = open_comp();
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.picture).unwrap();
    let size = Size::new(r.w, r.h);
    let at = |o: &Open<KitApp<TransferView>>, h| {
        let c =
            o.ui.widget::<TransferView>(p.picture)
                .unwrap()
                .handle_pos(size, h);
        Point::new(r.x + c.x, r.y + c.y)
    };
    let from = at(&o, Handle::Threshold);
    drag(&mut o, from, Point::new(from.x - 60.0, from.y));
    let thr = o.context.value(compressor::THRESHOLD);
    let from = at(&o, Handle::Ratio);
    drag(&mut o, from, Point::new(from.x, from.y + 30.0));
    let ratio = o.context.value(compressor::RATIO);
    println!("threshold after 60 px left {thr:.1} dB; ratio after 30 px down {ratio:.2}:1");
    assert!(thr < -18.0 - 3.0, "the threshold went down");
    assert!(ratio > 4.0, "a lower end is a higher ratio");
}

#[test]
fn compressor_operating_point_and_meter_follow_the_device_and_the_banner_says_listen() {
    let mut o = open_comp();
    let p = o.app.probe().unwrap();
    o.context.feed_meter(compressor::DETECTOR_SLOT, -9.0);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(50));
    let v = o.ui.widget::<TransferView>(p.picture).unwrap();
    println!("detector {} dB, meter {:?}", v.detector_db(), v.meter());
    assert_eq!(v.detector_db(), -9.0);
    o.context.set(compressor::SC_LISTEN, 1.0);
    o.frame(Duration::from_millis(50));
    let on = o.ui.widget::<zonus_ui::Button>(p.top[1]).unwrap().is_on();
    assert!(on, "SC LISTEN lit with the parameter");
}

#[test]
fn compressor_mini_view_draws_its_curve_and_its_handles_set_the_threshold_and_the_ratio() {
    let device = EditorContext::detached_for(&compressor::DEF);
    let mut m = mini::make();
    let (w, h) = (120u32, 80u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    assert!(m.render(&device, &mut buf, w, h, (w * 4) as usize, 0xff18_191d));
    let lit = buf.chunks(4).filter(|p| p[0] > 0x60 && p[0] > p[2]).count();
    // The interior is 117 x 77 from (1.5, 1.5): the knee (-18 dB in, -18 out) at (83.4, 24.6), the
    // curve's end (0 dB in, -13.5 out) at (118.5, 18.8).
    let thr = m.handle_at(&device, w, h, 83, 25);
    let end = m.handle_at(&device, w, h, 118, 19);
    let none = m.handle_at(&device, w, h, 20, 70);
    let drag = m.drag_to(&device, 0, w, h, 60, 37);
    println!(
        "{lit} blue pixels; handles {thr:?} {end:?} {none:?}; threshold drag to x 60: {drag:?}"
    );
    assert!(lit > 40, "the curve is drawn");
    assert_eq!((thr, end, none), (Some(0), Some(1), None));
    assert_eq!(drag.len(), 1);
    assert_eq!(drag[0].0, "threshold");
    assert!((drag[0].1 - -30.0).abs() < 0.01, "{:?}", drag);
    assert!(m.is_live());
}

#[test]
fn compressor_editor_renders_and_can_be_looked_at() {
    let mut o = open_comp();
    o.context.set(compressor::KNEE, 6.0);
    o.context.feed_meter(compressor::DETECTOR_SLOT, -8.0);
    o.frame(Duration::from_millis(50));
    snapshot(&mut o, "compressor", (580, 330));
}

// --- the gate family ------------------------------------------------------------------------------

use zonus_devices::gate::editor::{GainLawView, Handle as GateHandle};
use zonus_devices::gate::{self, mini as gate_mini};

fn open_gate(def: &'static zonus_device_sdk::DeviceDef) -> Open<KitApp<GainLawView>> {
    let editor = match def.id {
        "ducker" => &gate::editor::DUCKER_EDITOR,
        "expander" => &gate::editor::EXPANDER_EDITOR,
        _ => &gate::editor::GATE_EDITOR,
    };
    open_kit(def, editor)
}

#[test]
fn gate_family_editors_are_the_cpp_views_size_with_every_parameter_on_screen() {
    for def in [&gate::GATE_DEF, &gate::DUCKER_DEF, &gate::EXPANDER_DEF] {
        assert_eq!(def.editor.unwrap().size(), (580, 330));
        let o = open_gate(def);
        let on = on_screen(&o, def);
        println!("{}: {on:?}", def.id);
        assert_eq!(on, all_but_mute_dry(def));
    }
}

#[test]
fn gate_handles_drag_the_threshold_the_hysteresis_and_the_range() {
    let mut o = open_gate(&gate::GATE_DEF);
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.picture).unwrap();
    let size = Size::new(r.w, r.h);
    let at = |o: &Open<KitApp<GainLawView>>, h| {
        let c =
            o.ui.widget::<GainLawView>(p.picture)
                .unwrap()
                .handle_pos(size, h);
        Point::new(r.x + c.x, r.y + c.y)
    };
    let from = at(&o, GateHandle::Threshold);
    drag(&mut o, from, Point::new(from.x + 40.0, from.y));
    let thr = o.context.value(gate::THRESHOLD);
    let from = at(&o, GateHandle::Hysteresis);
    drag(&mut o, from, Point::new(from.x - 20.0, from.y));
    let hyst = o.context.value(gate::HYST);
    let from = at(&o, GateHandle::Range);
    drag(&mut o, from, Point::new(from.x, from.y - 40.0));
    let range = o.context.value(gate::RANGE);
    println!("threshold {thr:.1} dB, hysteresis {hyst:.1} dB, range {range:.1} dB");
    assert!(thr > -40.0 + 3.0, "the threshold went up");
    assert!(
        hyst > 3.0,
        "dragging the release line left widens the hysteresis"
    );
    assert!(range > -60.0 + 5.0, "the range came up");
}

#[test]
fn gate_operating_point_follows_the_detector_and_the_applied_gain() {
    let mut o = open_gate(&gate::DUCKER_DEF);
    let p = o.app.probe().unwrap();
    o.context.feed_meter(gate::DETECTOR_SLOT, -12.0);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(50));
    let point =
        o.ui.widget::<GainLawView>(p.picture)
            .unwrap()
            .operating_point();
    println!("operating point {point:?}");
    assert_eq!(point.0, -12.0);
}

#[test]
fn gate_mini_views_draw_their_laws_and_their_handles_set_threshold_and_range() {
    for (make, id) in [
        (
            gate_mini::make_gate as fn() -> Box<dyn zonus_device_sdk::MiniView>,
            "gate",
        ),
        (gate_mini::make_ducker, "ducker"),
        (gate_mini::make_expander, "expander"),
    ] {
        let def = [&gate::GATE_DEF, &gate::DUCKER_DEF, &gate::EXPANDER_DEF]
            .into_iter()
            .find(|d| d.id == id)
            .unwrap();
        let device = EditorContext::detached_for(def);
        let mut m = make();
        let (w, h) = (120u32, 80u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        assert!(m.render(&device, &mut buf, w, h, (w * 4) as usize, 0xff18_191d));
        let lit = buf.chunks(4).filter(|p| p[0] > 0x60 && p[0] > p[2]).count();
        // Threshold -40 dB: x 1.5 + 20/60 * 117 = 40.5; half way between 0 and the -60 range.
        let thr = m.handle_at(&device, w, h, 40, 40);
        let drag = m.drag_to(&device, 1, w, h, 60, 20);
        println!("{id}: {lit} blue pixels, threshold handle {thr:?}, range drag {drag:?}");
        assert!(lit > 40, "{id}: the law is drawn");
        assert_eq!(thr, Some(0), "{id}");
        assert_eq!(drag[0].0, "range");
        assert!(m.is_live());
    }
}

#[test]
fn gate_family_editors_render_and_can_be_looked_at() {
    for def in [&gate::GATE_DEF, &gate::DUCKER_DEF, &gate::EXPANDER_DEF] {
        let mut o = open_gate(def);
        o.context.feed_meter(gate::DETECTOR_SLOT, -30.0);
        o.frame(Duration::from_millis(50));
        snapshot(&mut o, def.id, (580, 330));
    }
}

// --- the limiter, dynamic distortion, the multiband ---------------------------------------------

use zonus_device_ui::spectrum::LogAxis;
use zonus_devices::dyndist::editor::DriveView;
use zonus_devices::limiter::editor::HistoryView;
use zonus_devices::multiband::editor::BandsView;
use zonus_devices::{dyndist, limiter, multiband};

#[test]
fn limiter_editor_is_the_cpp_views_size_and_its_history_edits_the_ceiling_and_the_input() {
    assert_eq!(limiter::DEF.editor.unwrap().size(), (600, 318));
    let mut o = open_kit(&limiter::DEF, &limiter::editor::EDITOR);
    assert_eq!(
        on_screen(&o, &limiter::DEF),
        all_but_mute_dry(&limiter::DEF)
    );
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.picture).unwrap();
    let look = o.ui.rect(p.top[0]).unwrap();
    println!("history {r:?}, look-ahead list {look:?}");
    assert!(
        look.x < 20.0 && look.y >= r.y + r.h,
        "the look-ahead list at the left, under the picture"
    );
    let y =
        o.ui.widget::<HistoryView>(p.picture)
            .unwrap()
            .ceiling_y(Size::new(r.w, r.h));
    let from = Point::new(r.x + r.w / 2.0, r.y + y);
    drag(&mut o, from, Point::new(from.x, from.y + 40.0));
    let ceiling = o.context.value(limiter::CEILING);
    let from = Point::new(r.x + r.w / 2.0, r.y + r.h - 30.0);
    drag(&mut o, from, Point::new(from.x, from.y - 30.0));
    let input = o.context.value(limiter::INPUT);
    println!("ceiling after 40 px down {ceiling:.1} dB, input after 30 px up {input:.1} dB");
    assert!(ceiling < -0.3 - 3.0, "the ceiling came down");
    assert!(input > 3.0, "dragging elsewhere raised the input");
    o.context.feed_meter(limiter::LATENCY_SLOT, 96.0);
    o.context.feed_meter(limiter::OUT_PEAK_SLOT, -1.5);
    o.context.feed_meter(limiter::HISTORY_SLOT, -3.0);
    o.context.feed_meter(limiter::HISTORY_SLOT + 1, -6.0);
    o.context.feed_meter(limiter::HISTORY_SLOT + 2, -3.0);
    o.context.feed_meter(limiter::HISTORY_WRITE_SLOT, 1.0);
    o.frame(Duration::from_millis(50));
    let v = o.ui.widget::<HistoryView>(p.picture).unwrap();
    println!(
        "read-out {:?}, newest column {:?}",
        v.readout(),
        v.shown().last()
    );
    assert_eq!(v.readout(), (-1.5, 96));
    assert_eq!(v.shown().last(), Some(&(-3.0, -6.0)));
    snapshot(&mut o, "limiter", (600, 318));
}

#[test]
fn dyndist_editor_is_the_cpp_views_size_and_dragging_the_band_moves_it() {
    assert_eq!(dyndist::DEF.editor.unwrap().size(), (700, 380));
    let mut o = open_kit(&dyndist::DEF, &dyndist::editor::EDITOR);
    assert_eq!(
        on_screen(&o, &dyndist::DEF),
        all_but_mute_dry(&dyndist::DEF)
    );
    let p = o.app.probe().unwrap();
    let r = o.ui.rect(p.picture).unwrap();
    let v = o.ui.widget::<DriveView>(p.picture).unwrap();
    let drawn = (v.drive_at_db(900.0), v.drive_at_db(40.0));
    println!("picture {r:?}; drawn drive {drawn:?}");
    assert!(
        (drawn.0 - 12.0).abs() < 0.6 && drawn.1.abs() < 1.0,
        "the drawn drive is the band"
    );
    drag(
        &mut o,
        Point::new(r.x + 40.0, r.y + 100.0),
        Point::new(r.x + 60.0, r.y + 30.0),
    );
    let (hz, gain) = (
        o.context.value(dyndist::FFREQ),
        o.context.value(dyndist::FGAIN),
    );
    println!("after the drag: {hz:.0} Hz, {gain:.1} dB");
    assert!(hz < 200.0 && gain > 15.0, "the band went low and up");
    o.context.feed_meter(dyndist::PEAK_SLOT, 0.4);
    o.frame(Duration::from_millis(50));
    assert!(
        o.ui.widget::<DriveView>(p.picture).unwrap().peak() > 0.3,
        "the peak rides the curve"
    );
    snapshot(&mut o, "dyndist", (700, 380));
}

#[test]
fn multiband_editor_is_the_cpp_views_size_and_its_knobs_follow_the_chosen_band() {
    assert_eq!(multiband::DEF.editor.unwrap().size(), (680, 378));
    let mut o = open_kit(&multiband::DEF, &multiband::editor::EDITOR);
    let p = o.app.probe().unwrap();
    for (slot, hz) in [(1usize, 150.0), (2, 600.0), (3, 2500.0), (4, 8000.0)] {
        o.context.set(multiband::param(slot, multiband::ON), 1.0);
        o.context.set(multiband::param(slot, multiband::FREQ), hz);
    }
    o.frame(Duration::from_millis(50));
    let r = o.ui.rect(p.picture).unwrap();
    // The graph is the picture less the dB axis (34 px) and the frequency axis and hint (39 px).
    let g_w = r.w - 34.0;
    let axis = LogAxis::new(20.0, 20_000.0);
    let x_at = |hz: f32| r.x + axis.proportion(hz) * g_w;
    let mut seen: Vec<&str> = Vec::new();
    for (slot, hz) in [
        (0usize, 60.0f32),
        (1, 300.0),
        (2, 1200.0),
        (3, 4500.0),
        (4, 13_000.0),
    ] {
        click(&mut o, Point::new(x_at(hz), r.y + r.h - 60.0));
        o.frame(Duration::from_millis(16));
        let chosen = o.ui.widget::<BandsView>(p.picture).unwrap().selected();
        assert_eq!(chosen, slot, "a click in band {} chooses it", slot + 1);
        assert_eq!(
            o.app.knobs[0].index,
            multiband::param(slot, multiband::FREQ)
        );
        seen.extend(on_screen(&o, &multiband::DEF));
    }
    seen.sort();
    seen.dedup();
    // A band's ON is Cmd-click, as in C++ (below).
    let mut want = all_but_mute_dry(&multiband::DEF);
    want.retain(|k| !(k.starts_with('b') && k.ends_with("on")));
    assert_eq!(seen, want, "every band's parameters are reachable");
    let bands = o.ui.widget::<BandsView>(p.picture).unwrap().bands();
    println!("graph from x {}, bands {bands:?}", r.x);
    assert_eq!(bands, vec![0, 1, 2, 3, 4]);
    let from = Point::new(x_at(600.0), r.y + r.h - 80.0);
    drag(&mut o, from, Point::new(from.x + 40.0, from.y));
    let moved = o.context.value(multiband::param(2, multiband::FREQ));
    println!("divider at 600 Hz dragged 40 px right: {moved:.0} Hz");
    assert!(moved > 800.0);
    // Cmd-click the divider at 2.5 kHz: band 4 goes; Cmd-click empty space: a band comes back.
    let cmd_click = |o: &mut Open<KitApp<BandsView>>, at: Point| {
        let m = zonus_ui::Modifiers {
            meta: true,
            ctrl: true,
            ..Default::default()
        };
        for kind in [
            PointerKind::Down(PointerButton::Primary),
            PointerKind::Up(PointerButton::Primary),
        ] {
            o.now += Duration::from_millis(16);
            o.ui.pointer_event(o.key, zonus_ui::PointerEvent::new(kind, at, m), o.now);
            o.app.update(&mut o.ui, o.key);
        }
        o.frame(Duration::from_millis(16));
    };
    cmd_click(&mut o, Point::new(x_at(2500.0), r.y + r.h - 80.0));
    let removed = o.context.value(multiband::param(3, multiband::ON));
    cmd_click(&mut o, Point::new(x_at(3500.0), r.y + r.h - 80.0));
    let (back, at) = (
        o.context.value(multiband::param(3, multiband::ON)),
        o.context.value(multiband::param(3, multiband::FREQ)),
    );
    println!("band 4 removed: on {removed}; added back: on {back} at {at:.0} Hz");
    assert!(removed < 0.5 && back > 0.5 && (at - 3500.0).abs() < 200.0);
    o.context.feed_meter(multiband::GR_SLOT + 1, -6.0);
    o.frame(Duration::from_millis(50));
    assert_eq!(
        o.ui.widget::<BandsView>(p.picture)
            .unwrap()
            .gain_reduction()[1],
        -6.0
    );
    snapshot(&mut o, "multiband", (680, 378));
}

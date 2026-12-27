//! The rotary's editor (`editor_kit`), without a window: the C++ view's size with every parameter
//! on screen, the two cabinets laid out as `RotaryView` lays them, the rotors and their rates
//! following the device's metering, the right microphone dragged round the rim to set MIC WIDTH;
//! and a snapshot.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::time::{all_inside, picture_rect};
use super::*;
use zonus_devices::editor_kit::KitApp;
use zonus_devices::rotary::editor::{CabinetView, balance_label, width_label, xover_label};
use zonus_devices::rotary::{
    self, DRUM_ANGLE_SLOT, DRUM_RATE_SLOT, HORN_ANGLE_SLOT, HORN_RATE_SLOT,
};

fn open_rotary() -> Open<KitApp<CabinetView>> {
    open_kit(&rotary::DEF, &rotary::editor::EDITOR)
}

fn view(o: &Open<KitApp<CabinetView>>) -> &CabinetView {
    o.ui.widget::<CabinetView>(o.app.probe().unwrap().picture)
        .unwrap()
}

#[test]
fn rotary_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    let o = open_rotary();
    let size = rotary::DEF.editor.unwrap().size();
    let shown = on_screen(&o, &rotary::DEF);
    println!("size {size:?}, on screen {shown:?}");
    assert_eq!(size, (640, 320));
    assert_eq!(shown, all_but_mute_dry(&rotary::DEF));
    all_inside(&o, "rotary", (640, 320));
    // C++ `resized`: the speed list 100 px at the top left inside the 10 px margin; the picture
    // under it, split in two cells 4 px in from each side of their halves.
    let speed = o.ui.rect(o.app.combo_of(rotary::SPEED).unwrap()).unwrap();
    let (pic, psize) = picture_rect(&o);
    let [horn, drum] = CabinetView::areas(psize);
    println!("speed {speed:?}, picture {pic:?}, horn cell {horn:?}, drum cell {drum:?}");
    assert!((speed.x - 10.0).abs() < 0.5 && (speed.w - 100.0).abs() < 0.5);
    assert!((pic.x - 10.0).abs() < 0.5 && (pic.w - 620.0).abs() < 0.5);
    assert!(pic.y >= speed.y + speed.h + 5.5);
    assert_eq!((horn.x, horn.w, drum.x, drum.w), (4.0, 302.0, 314.0, 302.0));
    let c = CabinetView::cabinet(horn).unwrap();
    // The caption and rate strips (13 + 2 px each) off first, then the microphones' 19 px ring.
    let want = (psize.h - 30.0).min(horn.w) * 0.5 - 19.0;
    println!("horn cabinet {c:?} (radius want {want})");
    assert!((c.radius - want).abs() < 1.0e-3);
    assert!((c.centre.y - psize.h * 0.5).abs() < 1.0e-3);
}

#[test]
fn rotary_knob_labels_read_as_the_cpp_ones() {
    let cases = [
        (xover_label(800.0), "800 Hz"),
        (xover_label(1200.0), "1.20 kHz"),
        (balance_label(0.01), "even"),
        (balance_label(-0.6), "60 drum"),
        (balance_label(0.25), "25 horn"),
        (width_label(0.0), "mono"),
        (width_label(0.7), "126\u{b0}"),
    ];
    for (got, want) in &cases {
        println!("{got:?} (want {want:?})");
        assert_eq!(got, want);
    }
}

#[test]
fn rotary_rotors_and_rates_follow_the_device() {
    let mut o = open_rotary();
    // Before the device's first block: what the C++ device holds then, both at their slow rates.
    println!(
        "before a block: {:?} / {:?}",
        view(&o).rate_text(0),
        view(&o).rate_text(1)
    );
    assert_eq!(view(&o).rate_text(0), "0.80 Hz");
    assert_eq!(view(&o).rate_text(1), "0.65 Hz");

    // Fast, the horn arrived and the drum still ramping.
    o.context.set(rotary::SPEED, 2.0);
    o.context.feed_meter(HORN_ANGLE_SLOT, 0.25);
    o.context.feed_meter(DRUM_ANGLE_SLOT, 0.1);
    o.context.feed_meter(HORN_RATE_SLOT, 6.78);
    o.context.feed_meter(DRUM_RATE_SLOT, 3.1);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(16));
    let v = view(&o);
    let (h, d) = (v.rate_text(0), v.rate_text(1));
    println!(
        "fast: horn {h:?} ({}), drum {d:?} ({}), drawn at {} and {} turns",
        v.arrived(0),
        v.arrived(1),
        v.drawn_angle(0),
        v.drawn_angle(1)
    );
    assert_eq!(h, "6.78 Hz");
    assert_eq!(d, "3.10 Hz ...");
    assert!(v.arrived(0) && !v.arrived(1));
    // The drum turns the other way, so it is drawn mirrored (C++ `1 - drumAngle`).
    assert_eq!((v.drawn_angle(0), v.drawn_angle(1)), (0.25, 0.9));

    // A turn too small to see is not redrawn (C++ 0.002 of a turn).
    o.context.feed_meter(HORN_ANGLE_SLOT, 0.2505);
    o.frame(Duration::from_millis(16));
    println!("after a 0.0005 turn: shown {}", view(&o).drawn_angle(0));
    assert_eq!(view(&o).drawn_angle(0), 0.25);

    // Stopped: the targets are 0, so a rotor still turning reads as ramping.
    o.context.set(rotary::SPEED, 0.0);
    o.frame(Duration::from_millis(16));
    println!("stop: horn {:?}", view(&o).rate_text(0));
    assert_eq!(view(&o).rate_text(0), "6.78 Hz ...");
}

#[test]
fn rotary_right_microphone_drags_round_the_rim_to_set_the_width() {
    let mut o = open_rotary();
    o.context.set(rotary::WIDTH, 0.25);
    o.frame(Duration::from_millis(16));
    let (pic, size) = picture_rect(&o);
    for (cell, label) in [(0usize, "horn"), (1, "drum")] {
        let c = CabinetView::cabinet(CabinetView::areas(size)[cell]).unwrap();
        // To three o'clock is a quarter turn, width 0.5; to six, half a turn, width 1; a little
        // past six folds back (C++ `1 - turns`) rather than wrapping round to mono.
        for (to, want) in [
            (Point::new(c.centre.x + c.radius, c.centre.y), 0.5),
            (Point::new(c.centre.x, c.centre.y + c.radius), 1.0),
            (Point::new(c.centre.x - 3.0, c.centre.y + c.radius), 0.981),
        ] {
            let start = view(&o).right_mic(c);
            drag(
                &mut o,
                Point::new(pic.x + start.x, pic.y + start.y),
                Point::new(pic.x + to.x, pic.y + to.y),
            );
            let w = o.context.value(rotary::WIDTH);
            println!("{label}: right mic dragged to {to:?}: width {w:.4} (want {want})");
            assert!((w - want).abs() < 0.01);
        }
        o.context.set(rotary::WIDTH, 0.25);
        o.frame(Duration::from_millis(16));
    }
    // The left microphone is the reference, not a handle.
    let c = CabinetView::cabinet(CabinetView::areas(size)[0]).unwrap();
    let left = Point::new(pic.x + c.centre.x, pic.y + c.centre.y - c.radius - 10.0);
    drag(&mut o, left, Point::new(left.x + 60.0, left.y + 60.0));
    let w = o.context.value(rotary::WIDTH);
    println!("the left mic dragged: width {w} (want 0.25)");
    assert!((w - 0.25).abs() < 1.0e-6);
}

#[test]
fn rotary_editor_renders_and_can_be_looked_at() {
    let mut o = open_rotary();
    o.context.set(rotary::SPEED, 2.0);
    o.context.feed_meter(HORN_ANGLE_SLOT, 0.12);
    o.context.feed_meter(DRUM_ANGLE_SLOT, 0.37);
    o.context.feed_meter(HORN_RATE_SLOT, 6.8);
    o.context.feed_meter(DRUM_RATE_SLOT, 2.4);
    o.frame(Duration::from_millis(16));
    snapshot(&mut o, "rotary", (640, 320));
    o.context.set(rotary::WIDTH, 0.0);
    o.frame(Duration::from_millis(16));
    snapshot(&mut o, "rotary-mono", (640, 320));
}

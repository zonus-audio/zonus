//! Wave 2g: the amp's editor (C++ `AmpView`), without a window: the C++ view's size, every
//! parameter on screen, the selectors under the plot and their captions over them, the knobs a
//! stack does not have greyed, the curves the netlist's, the drive meters following the device's
//! metering; and a snapshot.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::time::all_inside;
use super::*;
use zonus_devices::amp::editor::AmpPicture;
use zonus_devices::amp::{self, tone_stack, tone_stacks};
use zonus_ui::{Combo, ComboAction};

#[test]
fn amp_editor_keeps_the_cpp_plot_with_every_parameter_on_screen() {
    let size = amp::DEF.editor.unwrap().size();
    println!("amp editor {size:?}");
    // 760 x 400 in C++, grown by the taller knob row so the plot keeps the C++ height.
    assert_eq!(size, (760, 425));
    let o = open_kit(&amp::DEF, &amp::editor::EDITOR);
    assert_eq!(on_screen(&o, &amp::DEF), all_but_mute_dry(&amp::DEF));
    all_inside(&o, "amp", size);

    // The selectors in a row under the plot, the knobs under them, nine in the C++ order.
    let p = o.app.probe().unwrap();
    let picture = o.ui.rect(p.picture).unwrap();
    let lists: Vec<_> = o
        .app
        .combos
        .iter()
        .map(|c| o.ui.rect(c.id).unwrap())
        .collect();
    let knobs: Vec<_> = p.knobs.iter().map(|k| o.ui.rect(*k).unwrap()).collect();
    println!(
        "picture {picture:?}; lists {lists:?}; first knob {:?}",
        knobs[0]
    );
    assert!(lists.iter().all(|l| l.y >= picture.y + picture.h));
    assert!(knobs.iter().all(|k| k.y >= lists[0].y + lists[0].h));
    let order: Vec<&str> = o
        .app
        .knobs
        .iter()
        .map(|k| amp::DEF.params[k.index].key)
        .collect();
    assert_eq!(
        order,
        [
            "gain",
            "bass",
            "mid",
            "treble",
            "presence",
            "resonance",
            "spkfreq",
            "master",
            "output"
        ]
    );
    let plot = AmpPicture::plot_area(Size::new(picture.w, picture.h));
    println!("plot {plot:?} (C++ 736 x 233)");
    assert_eq!(
        (plot.w, plot.h),
        (736.0, 233.0),
        "the plot keeps the C++ size"
    );
}

#[test]
fn amp_editor_draws_the_netlists_curve_and_greys_what_a_stack_lacks() {
    let mut o = open_kit(&amp::DEF, &amp::editor::EDITOR);
    let p = o.app.probe().unwrap();
    let v = o.ui.widget::<AmpPicture>(p.picture).unwrap();
    let modern = tone_stacks::by_index(0);
    for hz in [100.0f32, 400.0, 3000.0] {
        let want = 20.0
            * tone_stack::response(modern, 0.6, 0.5, 0.5, f64::from(hz))
                .abs()
                .log10();
        println!(
            "{hz} Hz: drawn {:.3} dB, the netlist {want:.3} dB",
            v.stack_db(hz)
        );
        assert!((f64::from(v.stack_db(hz)) - want).abs() < 1e-4);
    }
    let (at, away) = (v.speaker_db(85.0), v.speaker_db(1000.0));
    println!("speaker load: {at:.2} dB at its 85 Hz resonance, {away:.2} dB at 1 kHz");
    assert!(at > away + 3.0, "the load lifts the resonance");
    println!("title {:?}", v.title());
    assert!(v.title().contains("Modern") && v.title().contains("85 Hz"));

    let enabled = |o: &Open<zonus_devices::editor_kit::KitApp<AmpPicture>>, index: usize| {
        let id = o.app.knob_of(index).unwrap();
        o.ui.widget::<zonus_ui::Knob>(id).unwrap().is_enabled()
    };
    assert!(enabled(&o, amp::MID), "Modern has a middle");
    // Two Knob: no middle; then One Knob: neither treble nor bass.
    let list = o.app.combo_of(amp::STACK).unwrap();
    for (stack, want) in [(4usize, [true, false, true]), (9, [false, true, false])] {
        o.ui.with_widget::<Combo, _>(list, |c, ctx| {
            c.set_selected(ctx, stack);
            ctx.submit(ComboAction::Selected(stack));
        });
        o.frame(Duration::from_millis(16));
        let got = [amp::TREBLE, amp::MID, amp::BASS].map(|i| enabled(&o, i));
        println!(
            "{}: treble, middle, bass enabled {got:?}",
            tone_stacks::NAMES[stack]
        );
        assert_eq!(o.context.value(amp::STACK), stack as f64);
        assert_eq!(got, want);
    }
    let v = o.ui.widget::<AmpPicture>(p.picture).unwrap();
    assert!(v.title().contains("One Knob") && v.title().contains("its 1 controls"));
}

#[test]
fn amp_editor_meters_follow_the_drive_and_its_knobs_edit_the_device() {
    let mut o = open_kit(&amp::DEF, &amp::editor::EDITOR);
    let p = o.app.probe().unwrap();
    o.context.feed_meter(amp::PREAMP_SLOT, 0.8);
    o.context.feed_meter(amp::POWER_SLOT, 0.3);
    o.frame(Duration::from_millis(16));
    let shown = o.ui.widget::<AmpPicture>(p.picture).unwrap().meters();
    println!("meters shown {shown:?}");
    assert_eq!(shown, (0.8, 0.3));
    // They rise at once and ease back.
    o.context.feed_meter(amp::PREAMP_SLOT, 0.0);
    o.frame(Duration::from_millis(16));
    let eased = o.ui.widget::<AmpPicture>(p.picture).unwrap().meters();
    println!("after the drive stopped {eased:?}");
    assert!(eased.0 < 0.8 && eased.0 > 0.5);

    let gain = o.app.knob_of(amp::GAIN).unwrap();
    let r = o.ui.rect(gain).unwrap();
    let from = Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let before = o.context.value(amp::GAIN);
    drag(&mut o, from, Point::new(from.x, from.y - 40.0));
    let after = o.context.value(amp::GAIN);
    println!("gain {before} -> {after} after 40 px up");
    assert!(after > before);
    o.context.feed_meter(amp::PREAMP_SLOT, 0.62);
    o.context.feed_meter(amp::POWER_SLOT, 0.41);
    o.frame(Duration::from_millis(16));
    snapshot(&mut o, "amp", (760, 425));
}

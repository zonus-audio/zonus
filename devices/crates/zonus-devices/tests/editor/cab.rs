//! Wave 2g: the cab's editor (C++ `CabView`), without a window: the C++ picture's size with every
//! parameter on screen, the second microphone's knobs under the first's, the curves the chain's
//! own, the lists and the polarity switch editing the device, a microphone dragged across and up
//! the speaker; and a snapshot.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::time::{all_inside, picture_rect};
use super::*;
use zonus_devices::cab::editor::{CabPicture, FACE_W};
use zonus_devices::cab::{self, response_db, speaker_load};
use zonus_devices::editor_kit::KitApp;
use zonus_ui::{Button, Combo, ComboAction, ToggleAction};

type CabOpen = Open<KitApp<CabPicture>>;

fn open() -> CabOpen {
    open_kit(&cab::DEF, &cab::editor::EDITOR)
}

fn values(o: &CabOpen) -> Vec<f64> {
    (0..cab::DEF.params.len())
        .map(|i| o.context.value(i))
        .collect()
}

#[test]
fn cab_editor_keeps_the_cpp_picture_with_every_parameter_on_screen() {
    let size = cab::DEF.editor.unwrap().size();
    println!("cab editor {size:?}");
    // 720 x 470 in C++, grown by the taller knob rows so the picture keeps the C++ size.
    assert_eq!(size, (720, 526));
    let o = open();
    assert_eq!(on_screen(&o, &cab::DEF), all_but_mute_dry(&cab::DEF));
    all_inside(&o, "cab", size);
    let (picture, psize) = picture_rect(&o);
    println!("picture {picture:?} (C++ 696 x 266), the speaker {FACE_W} wide");
    assert_eq!((psize.w, psize.h), (696.0, 266.0));

    // The lists under the picture, the knobs under them; the second microphone's under the first's.
    let lists: Vec<_> = o
        .app
        .combos
        .iter()
        .map(|c| o.ui.rect(c.id).unwrap())
        .collect();
    assert!(lists.iter().all(|l| l.y >= picture.y + picture.h));
    let at = |index: usize| o.ui.rect(o.app.knob_of(index).unwrap()).unwrap();
    for (first, second) in [
        (cab::pos(0), cab::pos(1)),
        (cab::dist(0), cab::dist(1)),
        (cab::lvl(0), cab::lvl(1)),
        (cab::RES, cab::OUTPUT),
    ] {
        let (a, b) = (at(first), at(second));
        println!(
            "{} at {:?}, {} at {:?}",
            cab::DEF.params[first].key,
            a,
            cab::DEF.params[second].key,
            b
        );
        assert_eq!(a.x, b.x, "the same column");
        assert!(b.y > a.y && a.y >= lists[0].y + lists[0].h);
    }
    let order: Vec<&str> = o
        .app
        .knobs
        .iter()
        .map(|k| cab::DEF.params[k.index].key)
        .collect();
    assert_eq!(
        order,
        [
            "res", "top", "pos1", "dist1", "lvl1", "output", "pos2", "dist2", "lvl2"
        ]
    );
}

#[test]
fn cab_editor_draws_the_chains_own_response_and_the_drivers_impedance() {
    let mut o = open();
    let p = o.app.probe().unwrap();
    let check = |o: &CabOpen| {
        let v = o.ui.widget::<CabPicture>(p.picture).unwrap();
        let params = values(o);
        for hz in [80.0f32, 1009.0, 3000.0] {
            let want = response_db(&params, 48_000.0, f64::from(hz));
            println!(
                "{hz} Hz: drawn {:.3} dB, the chain {want:.3} dB",
                v.response_db(hz)
            );
            assert_eq!(v.response_db(hz), want);
        }
        let ohms = speaker_load(&params).ohms(params[cab::RES]);
        println!(
            "impedance at resonance {ohms:.1} ohm, drawn {:.1}; {:?}; {:?}",
            v.ohms(params[cab::RES] as f32),
            v.driver_line(),
            v.impedance_line()
        );
        assert_eq!(v.ohms(params[cab::RES] as f32), ohms);
        (v.driver_line(), v.impedance_line())
    };
    let (driver, impedance) = check(&o);
    assert!(driver.starts_with("Vintage 25W") && driver.contains("75 Hz, 5.0 kHz, 98 dB"));
    assert!(impedance.contains("at 85 Hz"));

    // The speaker's list: Studio 80W, the one whose impedance was measured.
    let list = o.app.combo_of(cab::SPK).unwrap();
    o.ui.with_widget::<Combo, _>(list, |c, ctx| {
        c.set_selected(ctx, 3);
        ctx.submit(ComboAction::Selected(3));
    });
    o.frame(Duration::from_millis(16));
    assert_eq!(o.context.value(cab::SPK), 3.0);
    let (driver, impedance) = check(&o);
    assert!(driver.starts_with("Studio 80W"));
    assert_ne!(impedance, "");

    // The second microphone on at 20 cm against the first's 3: the comb shows in the curve.
    o.context.set(cab::lvl(1), 0.0);
    o.frame(Duration::from_millis(16));
    let v = o.ui.widget::<CabPicture>(p.picture).unwrap();
    let (notch, beside) = (v.response_db(1009.0), v.response_db(700.0));
    println!("with both microphones: {notch:.1} dB at 1009 Hz, {beside:.1} dB at 700 Hz");
    assert!(notch < beside - 6.0);
    check(&o);

    // The polarity switch.
    let switch = o.app.switches[0].id;
    assert_eq!(o.app.switches[0].index, cab::INV);
    o.ui.with_widget::<Button, _>(switch, |_, ctx| ctx.submit(ToggleAction::Changed(true)));
    o.frame(Duration::from_millis(16));
    println!("inv after the switch: {}", o.context.value(cab::INV));
    assert_eq!(o.context.value(cab::INV), 1.0);
}

#[test]
fn cab_editor_drags_a_microphone_across_and_up_the_speaker() {
    let mut o = open();
    let p = o.app.probe().unwrap();
    let (picture, psize) = picture_rect(&o);
    let face = CabPicture::face(psize);
    let v = o.ui.widget::<CabPicture>(p.picture).unwrap();
    let from = v.mic_point(face, 0);
    let to = Point::new(from.x + 40.0, from.y - 60.0);
    let want = CabPicture::placed_at(face, to);
    let before = (o.context.value(cab::pos(0)), o.context.value(cab::dist(0)));
    let other = (o.context.value(cab::pos(1)), o.context.value(cab::dist(1)));
    drag(
        &mut o,
        Point::new(picture.x + from.x, picture.y + from.y),
        Point::new(picture.x + to.x, picture.y + to.y),
    );
    let after = (o.context.value(cab::pos(0)), o.context.value(cab::dist(0)));
    let sanitised = (
        cab::DEF.params[cab::pos(0)].sanitise(want.0),
        cab::DEF.params[cab::dist(0)].sanitise(want.1),
    );
    println!("mic 1 {before:?} -> {after:?}, the point dropped on means {want:?} ({sanitised:?})");
    assert_eq!(after, sanitised);
    assert!(after.0 > before.0 && after.1 > before.1);
    // The other microphone did not move.
    assert_eq!(
        (o.context.value(cab::pos(1)), o.context.value(cab::dist(1))),
        other
    );

    o.context.set(cab::lvl(1), -6.0);
    o.frame(Duration::from_millis(16));
    snapshot(&mut o, "cab", (720, 526));
}

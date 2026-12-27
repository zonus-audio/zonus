//! The ruler's mouse (C++ `TimeRuler`): a drag makes or resizes the loop region, a click locates,
//! both on the grid unless ⌘; and the loop and punch bands over the lanes.

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::ruler_edit::{RulerGesture, RulerRelease};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::project::Project;

const SR: i64 = 48000;

fn fx() -> (Project, ViewState, Arrangement) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let t = p.add_track("A", Uuid::nil());
    p.add_comp_group(t, 0, 60 * SR);
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 400.0);
    (p, v, a)
}

#[test]
fn a_drag_makes_a_snapped_loop_and_a_click_locates_on_the_grid() {
    let (p, v, a) = fx();
    // 28 px a beat at 120 BPM: x 100 is beat 3.57, on the beat grid 4 (2 s); x 200, beat 7 (3.5 s).
    let mut g = RulerGesture::press(&a, &p, &v, 100.0, false, None);
    assert_eq!(
        g.drag_to(&a, &p, &v, 101.0, false),
        None,
        "a jiggle stays a click"
    );
    assert_eq!(
        g.drag_to(&a, &p, &v, 200.0, false),
        Some((2 * SR, 7 * SR / 2))
    );
    assert_eq!(
        g.release(&a, &p, &v, 200.0, false),
        RulerRelease::Loop {
            start: 2 * SR,
            end: 7 * SR / 2,
            on: true
        }
    );
    // Dragged back over its start: the region is the other way round.
    let mut g = RulerGesture::press(&a, &p, &v, 200.0, false, None);
    assert_eq!(
        g.drag_to(&a, &p, &v, 100.0, false),
        Some((2 * SR, 7 * SR / 2))
    );
    let g = RulerGesture::press(&a, &p, &v, 100.0, false, None);
    assert_eq!(
        g.release(&a, &p, &v, 100.0, false),
        RulerRelease::Locate(2 * SR)
    );
    let g = RulerGesture::press(&a, &p, &v, 100.0, true, None);
    let RulerRelease::Locate(free) = g.release(&a, &p, &v, 100.0, true) else {
        panic!("a click");
    };
    assert!((free - 2 * SR).abs() > SR / 10, "⌘ does not snap: {free}");
}

#[test]
fn a_press_near_a_loop_edge_resizes_it_with_the_other_pinned() {
    let (p, v, a) = fx();
    let looped = Some((2 * SR, 4 * SR)); // x 112 to 224
    assert_eq!(a.loop_edge_at(&p, &v, 110.0, looped), -1);
    assert_eq!(a.loop_edge_at(&p, &v, 228.0, looped), 1);
    assert_eq!(a.loop_edge_at(&p, &v, 170.0, looped), 0);
    let mut g = RulerGesture::press(&a, &p, &v, 226.0, false, looped);
    assert_eq!(
        g.drag_to(&a, &p, &v, 280.0, false),
        Some((2 * SR, 5 * SR)),
        "the end moves to beat 10, the start stays"
    );
    assert_eq!(a.region_band(&p, &v, looped), Some((112.0, 224.0)));
    assert_eq!(a.region_band(&p, &v, Some((SR, SR))), None, "empty");
}

#[test]
fn a_bars_meter_menu_sets_types_and_removes_its_change() {
    use zonus_app_core::menu_rows::MenuRow;
    use zonus_app_core::ruler_meter::{self as rm, MeterChoice};
    use zonus_model::timeline::TimeSignature;
    let (mut p, mut v, a) = fx();
    let sig = |numerator, denominator| TimeSignature {
        numerator,
        denominator,
    };
    // Bar 3 (index 2) starts at beat 8, 224 px in at 28 px a beat.
    assert_eq!(rm::bar_at_x(&a, &v, 230.0), 2);
    let ticks = |rows: &[MenuRow]| -> Vec<String> {
        rows.iter()
            .filter_map(|r| match r {
                MenuRow::Item { label, checked, .. } => Some(format!(
                    "{label}{}",
                    if *checked == Some(true) { " *" } else { "" }
                )),
                MenuRow::Header(h) => Some(format!("[{h}]")),
                _ => None,
            })
            .collect()
    };
    let rows = rm::meter_menu(&v, 2);
    assert_eq!(
        ticks(&rows)[..3],
        ["[Bar 3 time signature]", "4/4 *", "3/4"]
    );
    assert_eq!(
        ticks(&rows).last().unwrap(),
        "Custom",
        "no removal: bar 3 carries no change"
    );

    assert_eq!(
        rm::choice(&v, 2, rm::SIGNATURE + 7),
        MeterChoice::Set(sig(7, 8))
    );
    assert!(rm::apply(&mut p, 2, MeterChoice::Set(sig(7, 8))));
    v.set_meter_map(p.meter_map());
    assert_eq!(rm::meter_of(&v, 2), sig(7, 8));
    assert_eq!(
        rm::meter_of(&v, 1),
        sig(4, 4),
        "the bars before keep theirs"
    );
    let rows = rm::meter_menu(&v, 2);
    assert!(ticks(&rows).contains(&"7/8 *".to_string()));
    assert_eq!(ticks(&rows).last().unwrap(), "Remove change at this bar");

    // Its label: painted at the foot of the bar line, where a click finds it.
    let (x, y, w, h) = rm::label_rect(&a, &v, 2, 30.0);
    assert_eq!((x, y, w, h), (228.0, 14.0, 44.0, 14.0));
    assert_eq!(rm::label_at(&a, &v, 240.0, 20.0, 30.0), Some(2));
    assert_eq!(
        rm::label_at(&a, &v, 240.0, 5.0, 30.0),
        None,
        "above it: the ruler's"
    );
    assert_eq!(
        rm::label_at(&a, &v, 120.0, 20.0, 30.0),
        None,
        "bar 2 paints none"
    );

    assert!(rm::typed(&mut p, 2, "5/4"));
    assert!(!rm::typed(&mut p, 2, "five"), "not a signature: nothing");
    v.set_meter_map(p.meter_map());
    assert_eq!(rm::meter_of(&v, 2), sig(5, 4));
    assert_eq!(rm::choice(&v, 2, rm::REMOVE), MeterChoice::Remove(1));
    assert!(rm::apply(&mut p, 2, MeterChoice::Remove(1)));
    v.set_meter_map(p.meter_map());
    assert_eq!(rm::meter_of(&v, 2), sig(4, 4));
    assert_eq!(
        rm::choice(&v, 0, rm::REMOVE),
        MeterChoice::Nothing,
        "bar 1's stays"
    );
}

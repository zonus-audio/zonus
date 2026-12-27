//! The gain-reduction meter held to what the C++ `GainReductionMeter` promises: a bar that jumps
//! to a deeper reduction and falls by 0.82 a tick, a peak hold that stays a second and then falls
//! by 0.985 a tick (never below the bar), a scale every 6 dB over the range, its colours from the
//! theme, the layout of its bar, scale and caption.

use zonus_device_sdk::{EditorContext, ParamSpec};
use zonus_device_ui::gain_reduction::{
    BAR_DECAY, GainReductionMeter, HOLD_DECAY, HOLD_TICKS, REFRESH_HZ, bar_area, scale_ticks,
};
use zonus_device_ui::parts::Palette;
use zonus_ui::{Colour, Rect};

#[test]
fn the_ballistics_are_the_mixer_meters_and_the_hold_is_one_second() {
    println!("{BAR_DECAY} {HOLD_DECAY} {HOLD_TICKS} {REFRESH_HZ}");
    assert_eq!((BAR_DECAY, HOLD_DECAY), (0.82, 0.985), "MixerStripMath.h");
    assert_eq!(HOLD_TICKS, 24, "one second at 24 Hz");
    assert_eq!(REFRESH_HZ, 24.0);
}

#[test]
fn the_bar_jumps_to_a_deeper_reduction_and_falls_back_by_the_decay() {
    let mut m = GainReductionMeter::new(24.0);
    m.tick(-10.0);
    let jumped = m.bar();
    m.tick(0.0);
    let one = m.bar();
    m.tick(0.0);
    let two = m.bar();
    println!("jumped {jumped}, then {one}, then {two}");
    assert_eq!(jumped, 10.0);
    assert!((one - 10.0 * BAR_DECAY).abs() < 1e-5, "{one}");
    assert!((two - 10.0 * BAR_DECAY * BAR_DECAY).abs() < 1e-5, "{two}");
}

#[test]
fn a_reduction_that_holds_steady_does_not_flicker() {
    // The C++ comment: `gr > shown ? gr : shown * decay` flickered on a closed gate at its range.
    let mut m = GainReductionMeter::new(60.0);
    let mut seen = Vec::new();
    for _ in 0..10 {
        m.tick(-60.0);
        seen.push(m.bar());
    }
    println!("{seen:?}");
    assert!(seen.iter().all(|&b| b == 60.0), "{seen:?}");
}

#[test]
fn the_reduction_is_clamped_to_the_range_and_a_boost_is_none() {
    let mut m = GainReductionMeter::new(24.0);
    m.tick(-40.0);
    let deep = m.bar();
    let mut m2 = GainReductionMeter::new(24.0);
    m2.tick(3.0);
    println!("-40 dB over a 24 dB range: {deep}; +3 dB: {}", m2.bar());
    assert_eq!(deep, 24.0);
    assert_eq!(m2.bar(), 0.0);
    assert_eq!(
        GainReductionMeter::new(0.0).range(),
        1.0,
        "at least 1 dB, as the C++"
    );
}

#[test]
fn the_hold_stays_a_second_then_falls_slowly_but_never_under_the_bar() {
    let mut m = GainReductionMeter::new(24.0);
    m.tick(-12.0);
    assert_eq!(m.hold(), 12.0);
    // The bar has long fallen; the hold is kept for HOLD_TICKS ticks of less reduction.
    let mut held = 0;
    for _ in 0..40 {
        m.tick(0.0);
        if m.hold() == 12.0 {
            held += 1;
        }
    }
    println!("held for {held} ticks, now {}", m.hold());
    assert_eq!(
        held,
        HOLD_TICKS as usize - 1,
        "the first tick of less already counts"
    );
    let before = m.hold();
    m.tick(0.0);
    println!("hold {before} then {}", m.hold());
    assert!(
        (m.hold() - before * HOLD_DECAY).abs() < 1e-5,
        "{} vs {}",
        m.hold(),
        before * HOLD_DECAY
    );
    assert!(m.hold() >= m.bar());
    // Deeper again: the hold jumps and is held anew.
    m.tick(-20.0);
    assert_eq!(m.hold(), 20.0);
    assert!(m.busy());
}

#[test]
fn it_goes_quiet_when_nothing_is_reduced() {
    let mut m = GainReductionMeter::new(24.0);
    assert!(!m.busy());
    m.tick(-6.0);
    assert!(m.busy());
    for _ in 0..2000 {
        m.tick(0.0);
    }
    println!("bar {}, hold {}", m.bar(), m.hold());
    assert!(!m.busy(), "bar and hold both under 0.01 dB");
}

#[test]
fn the_scale_has_a_tick_every_6_db_down_to_the_range() {
    for (range, want) in [
        (24.0, vec![0.0, 6.0, 12.0, 18.0, 24.0]),
        (60.0, (0..=10).map(|k| k as f32 * 6.0).collect()),
        (20.0, vec![0.0, 6.0, 12.0, 18.0]),
    ] {
        let got = scale_ticks(range);
        println!("{range} dB: {got:?}");
        assert_eq!(got, want, "range {range}");
    }
}

#[test]
fn the_bar_leaves_the_caption_below_and_the_scale_beside() {
    let bar = bar_area(Rect::new(10.0, 5.0, 58.0, 200.0));
    println!("{bar:?}");
    assert_eq!((bar.x, bar.y), (12.0, 5.0));
    assert_eq!(bar.w, 58.0 - 22.0 - 4.0, "22 px of scale, 2 px each side");
    assert_eq!(bar.h, 200.0 - 13.0, "13 px of caption");
}

#[test]
fn the_refresh_reads_the_devices_reduction_at_most_24_times_a_second() {
    static PARAMS: [ParamSpec; 1] = [ParamSpec::float("gain", "Gain", 0.0, 1.0, 0.5)];
    let device = EditorContext::detached(&PARAMS);
    let mut m = GainReductionMeter::new(24.0);
    // A detached device reports no reduction (0 dB): the first refresh ticks, and nothing moved.
    assert!(!m.refresh(&device), "0 dB reduction moves nothing");
    assert!(!m.refresh(&device), "and a second call at once is not due");
}

#[test]
fn the_colours_come_from_the_theme() {
    let dark = zonus_device_ui::theme::built_in("Dark");
    let light = zonus_device_ui::theme::built_in("Light");
    let (d, l) = (Palette::of(&dark), Palette::of(&light));
    println!(
        "bar {:?} / {:?}; hold {:?} / {:?}",
        d.warning, l.warning, d.text_bright, l.text_bright
    );
    assert_eq!(
        d.warning,
        Colour::rgb(0xFFA500),
        "the C++ armOrange in Dark"
    );
    assert_ne!(d.warning, l.warning, "Light has its own");
    assert_ne!(d.text_bright, l.text_bright);
}

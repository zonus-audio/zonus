//! The mixer meter's drawing, as numbers (C++ `meterlook`, `ModernMixerSkin::drawMeter`,
//! `AnalogMixerSkin::drawMeter`): the column split into the scale, the bars, the gain-reduction lane
//! and the peak read-out; the scale's ticks; a bar's fill, LED ladder, hold, overlay and clip cap.

use zonus_app_core::geometry::Rect;
use zonus_app_core::meter_look::{BarFill, meter_draw};
use zonus_app_core::meter_style::{MeterConfig, MeterMode, MeterScale, MeterStyle};
use zonus_app_core::metering_state::{ChannelLevels, ChannelMeter};
use zonus_app_core::mixer_skin::SkinLook;

fn stereo(l: f32, r: f32) -> ChannelLevels {
    let mut lv = ChannelLevels::default();
    lv.ch[0] = ChannelMeter {
        bar: l,
        rms: l * 0.5,
        hold: l,
        peak: l,
        clip: false,
    };
    lv.ch[1] = ChannelMeter {
        bar: r,
        rms: r * 0.5,
        hold: r,
        peak: r,
        clip: false,
    };
    lv
}

/// A Modern meter column: 38 wide, 211 tall.
const AREA: Rect = Rect {
    x: 100,
    y: 50,
    w: 38,
    h: 211,
};

#[test]
fn the_column_is_the_scale_then_the_bars_with_the_peak_under_them() {
    let d = meter_draw(
        AREA,
        &stereo(0.5, 0.25),
        MeterConfig::default(),
        SkinLook::Modern,
    );
    println!(
        "scale {:?} peak {:?} bars {:?}",
        d.scale,
        d.peak,
        d.bars.iter().map(|b| b.rect).collect::<Vec<_>>()
    );
    assert_eq!(d.peak, Rect::new(100, 250, 38, 11));
    assert_eq!(d.scale, Rect::new(100, 50, 24, 200));
    // 14 px left for two bars two apart: 6 each.
    assert_eq!(d.bars[0].rect, Rect::new(124, 50, 6, 200));
    assert_eq!(d.bars[1].rect, Rect::new(132, 50, 6, 200));
    assert!(d.gr.is_none(), "no lane without dynamics");
    assert_eq!(d.peak_label, "-6.0");
    assert!(!d.peak_clipped);
}

#[test]
fn a_track_with_dynamics_gives_the_right_edge_to_its_gain_reduction() {
    let mut lv = stereo(0.5, 0.5);
    lv.has_dynamics = true;
    lv.gr_db = -5.0;
    let m = meter_draw(AREA, &lv, MeterConfig::default(), SkinLook::Modern);
    let gr = m.gr.expect("a lane");
    println!("modern gr {gr:?}");
    // Modern: 4 px off the right, its first pixel a gap; a quarter of 200 filled from the top.
    assert_eq!(gr.rect, Rect::new(135, 50, 3, 200));
    assert_eq!(gr.filled, 50);
    assert_eq!(m.bars[1].rect.right(), 134);
    let a = meter_draw(
        Rect::new(0, 0, 48, 211),
        &lv,
        MeterConfig::default(),
        SkinLook::Analog,
    );
    println!(
        "analog gr {:?} bars {:?}",
        a.gr,
        a.bars.iter().map(|b| b.rect).collect::<Vec<_>>()
    );
    assert_eq!(a.gr.unwrap().rect, Rect::new(44, 0, 4, 200), "analog: 5 px");
}

#[test]
fn the_scale_ticks_sit_on_the_meters_db_and_name_it_signed() {
    let d = meter_draw(
        AREA,
        &stereo(0.0, 0.0),
        MeterConfig::default(),
        SkinLook::Modern,
    );
    let ticks: Vec<(i32, i32, &str)> = d
        .ticks
        .iter()
        .map(|t| (t.db, t.y, t.label.as_str()))
        .collect();
    println!("{ticks:?}");
    // 0..-60 over 200 px: 0 at the top, -6 at 180 px up, -48 at 40 px up.
    assert_eq!(
        ticks,
        [
            (0, 50, "0"),
            (-6, 70, "-6"),
            (-12, 90, "-12"),
            (-24, 130, "-24"),
            (-48, 210, "-48")
        ]
    );
    // The label is 14 tall round its tick, right-aligned 5 px short of the column's edge.
    assert_eq!(d.ticks[1].label_rect, Rect::new(100, 63, 19, 14));
    let analog = MeterConfig {
        scale: MeterScale::Analog,
        ..MeterConfig::default()
    };
    let a = meter_draw(AREA, &stereo(0.0, 0.0), analog, SkinLook::Modern);
    assert_eq!(a.ticks[0].label, "+6");
    assert_eq!(a.ticks[1].y, 250 - (40.0f32 / 46.0 * 200.0).round() as i32);
}

#[test]
fn a_bar_fills_to_its_level_and_holds_and_clips() {
    let mut lv = stereo(0.5, 1.0);
    lv.ch[1].clip = true;
    lv.ch[0].hold = 0.7;
    let d = meter_draw(AREA, &lv, MeterConfig::default(), SkinLook::Modern);
    let BarFill::Bar { filled } = d.bars[0].fill else {
        panic!("bar style")
    };
    // -6.02 dB on 0..-60: 0.8997 of 200.
    println!("filled {filled}, hold {:?}", d.bars[0].hold_y);
    assert_eq!(filled, 180);
    assert_eq!(
        d.bars[0].hold_y,
        Some(250 - (0.7f32.log10() * 20.0 / 60.0 * 200.0 + 200.0).round() as i32)
    );
    assert!(d.bars[1].clip && !d.bars[0].clip);
    assert_eq!(d.peak_label, "0.0");
    assert!(d.peak_clipped);
}

#[test]
fn peak_plus_rms_fills_the_rms_and_lines_the_peak() {
    let cfg = MeterConfig {
        mode: MeterMode::PeakRms,
        ..MeterConfig::default()
    };
    let d = meter_draw(AREA, &stereo(0.5, 0.5), cfg, SkinLook::Modern);
    let BarFill::Bar { filled } = d.bars[0].fill else {
        panic!()
    };
    let over = d.bars[0].overlay_y.expect("the peak's line");
    println!("rms filled {filled}, peak line {over}");
    assert_eq!(
        filled,
        (((0.25f32).log10() * 20.0 + 60.0) / 60.0 * 200.0).round() as i32
    );
    assert_eq!(over, 250 - 180);
}

#[test]
fn the_led_ladder_is_three_lit_pixels_in_four_and_its_hold_stays_lit() {
    let cfg = MeterConfig {
        style: MeterStyle::Led,
        ..MeterConfig::default()
    };
    let d = meter_draw(AREA, &stereo(0.5, 0.5), cfg, SkinLook::Modern);
    let BarFill::Led { segments, hold } = &d.bars[0].fill else {
        panic!("led style")
    };
    println!(
        "{} segments, first {:?}, hold {:?}",
        segments.len(),
        segments.first(),
        hold
    );
    assert_eq!(segments.len(), 50);
    assert_eq!(segments[0].rect, Rect::new(124, 247, 6, 3));
    assert_eq!(segments[49].rect.y, 51);
    // Lit up to 0.8997: 44 of 50.
    assert_eq!(segments.iter().filter(|s| s.lit).count(), 44);
    let h = hold.expect("the hold's segment");
    assert_eq!(h.rect.y, segments[44].rect.y);
    assert!((h.norm - 45.0 / 50.0).abs() < 1e-6);
}

#[test]
fn many_channels_pack_their_bars_a_pixel_apart_and_analog_bars_stay_three_wide() {
    let lv = ChannelLevels {
        num_channels: 6,
        ..ChannelLevels::default()
    };
    let d = meter_draw(
        Rect::new(0, 0, 38 + 12, 100),
        &lv,
        MeterConfig::default(),
        SkinLook::Modern,
    );
    println!("{:?}", d.bars.iter().map(|b| b.rect).collect::<Vec<_>>());
    assert_eq!(d.bars.len(), 6);
    assert_eq!(d.bars[1].rect.x - d.bars[0].rect.right(), 1);
    assert_eq!(d.bars[0].rect.w, 3);
    let narrow = meter_draw(
        Rect::new(0, 0, 28, 100),
        &stereo(0.0, 0.0),
        MeterConfig::default(),
        SkinLook::Analog,
    );
    assert_eq!(
        narrow.bars[0].rect.w, 3,
        "no narrower than 3 on an analog skin"
    );
}

#[test]
fn a_meter_squeezed_to_nothing_draws_no_line_rather_than_failing() {
    // A short mixer: the rows above take the fader's and the meter's height.
    for h in [0, 5, 11, 12] {
        let d = meter_draw(
            Rect::new(0, 0, 38, h),
            &stereo(0.9, 1.0),
            MeterConfig::default(),
            SkinLook::Modern,
        );
        println!(
            "{h}: {:?}",
            d.bars
                .iter()
                .map(|b| (b.rect, b.hold_y))
                .collect::<Vec<_>>()
        );
        assert!(d.bars.iter().all(|b| b.rect.h > 0 || b.hold_y.is_none()));
    }
}

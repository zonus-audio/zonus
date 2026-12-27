//! The editors of the bit crusher, the enhancer and dimension (`editor_kit`): the C++ views' sizes,
//! every parameter on screen but MUTE DRY, the pictures following the device; and snapshots.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::*;
use zonus_devices::bitcrusher::editor::WaveDemo;
use zonus_devices::dimension::editor::{CorrelationView, opening};
use zonus_devices::enhancer::editor::BandView;
use zonus_devices::{bitcrusher, dimension, enhancer};

#[test]
fn colour_editors_are_the_cpp_views_size_with_every_parameter_on_screen() {
    let sizes: Vec<(u32, u32)> = [&bitcrusher::DEF, &enhancer::DEF, &dimension::DEF]
        .iter()
        .map(|d| d.editor.unwrap().size())
        .collect();
    println!("{sizes:?}");
    assert_eq!(sizes, [(580, 286), (520, 216), (520, 216)]);
    let b = open_kit(&bitcrusher::DEF, &bitcrusher::editor::EDITOR);
    assert_eq!(
        on_screen(&b, &bitcrusher::DEF),
        all_but_mute_dry(&bitcrusher::DEF)
    );
    let e = open_kit(&enhancer::DEF, &enhancer::editor::EDITOR);
    assert_eq!(
        on_screen(&e, &enhancer::DEF),
        all_but_mute_dry(&enhancer::DEF)
    );
    let d = open_kit(&dimension::DEF, &dimension::editor::EDITOR);
    assert_eq!(
        on_screen(&d, &dimension::DEF),
        all_but_mute_dry(&dimension::DEF)
    );
}

#[test]
fn bit_crusher_wave_is_the_audios_staircase_and_the_rate_reads_off_at_the_host_rate() {
    let mut o = open_kit(&bitcrusher::DEF, &bitcrusher::editor::EDITOR);
    let probe = o.app.probe().unwrap();
    let rate = o.app.knob_of(bitcrusher::RATE).unwrap();
    // The host runs it at 48 kHz: the default 200 kHz reduces nothing.
    o.context.feed_output(&[vec![0.0; 16]], 16, 48_000.0);
    o.frame(Duration::from_millis(16));
    let off = o.ui.widget::<Knob>(rate).unwrap().shown();
    o.context.set(bitcrusher::RATE, 6000.0);
    o.context.set(bitcrusher::BITS, 3.0);
    o.frame(Duration::from_millis(16));
    let on = o.ui.widget::<Knob>(rate).unwrap().shown();
    let w = o.ui.widget::<WaveDemo>(probe.picture).unwrap();
    let crushed = w.crushed();
    let mut levels: Vec<i64> = crushed.iter().map(|v| (v * 1e6).round() as i64).collect();
    levels.sort();
    levels.dedup();
    let runs = crushed.windows(2).filter(|p| p[1] != p[0]).count();
    println!(
        "rate at 200 kHz {off:?}, at 6 kHz {on:?}; caption {:?}; {} levels, {runs} changes over {} samples",
        w.caption(),
        levels.len(),
        crushed.len()
    );
    assert_eq!((off.as_str(), on.as_str()), ("off", "6.0 kHz"));
    assert_eq!(w.caption(), "3.0 bits - 8 levels   holding 8.0 samples");
    assert!(levels.len() <= 9, "three bits: a handful of levels");
    assert!(
        runs <= crushed.len() / 8 + 1,
        "held eight samples at a time"
    );
}

#[test]
fn enhancer_bands_follow_the_knobs_and_light_with_the_activity() {
    let mut o = open_kit(&enhancer::DEF, &enhancer::editor::EDITOR);
    let probe = o.app.probe().unwrap();
    o.context.set(enhancer::HF_FREQ, 6000.0);
    o.context.feed_meter(enhancer::HF_ACTIVITY_SLOT, 0.7);
    o.context.feed_meter(enhancer::LF_ACTIVITY_SLOT, 0.2);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(16));
    let shown = o.ui.widget::<BandView>(probe.picture).unwrap().shown();
    println!("bands and activity {shown:?}");
    // The low band's edge is the fresh device's 120 Hz, as C++ starts it (119.99999).
    let lf = o.context.value(enhancer::LF_FREQ) as f32;
    assert_eq!(shown, (lf, 6000.0, 0.2, 0.7));
    assert!((lf - 120.0).abs() < 1e-3);
}

#[test]
fn dimension_meter_opens_with_the_correlation() {
    let mut o = open_kit(&dimension::DEF, &dimension::editor::EDITOR);
    let probe = o.app.probe().unwrap();
    o.context.feed_meter(dimension::CORRELATION_SLOT, 0.4);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(16));
    let c =
        o.ui.widget::<CorrelationView>(probe.picture)
            .unwrap()
            .correlation();
    println!(
        "correlation {c}, opening {}; mono {}, out of phase {}",
        opening(c),
        opening(1.0),
        opening(-0.3)
    );
    assert_eq!(c, 0.4);
    assert_eq!((opening(1.0), opening(-0.3)), (0.0, 1.0));
    assert!((opening(c) - 0.6).abs() < 1e-6);
}

#[test]
fn colour_editors_render_and_can_be_looked_at() {
    let mut b = open_kit(&bitcrusher::DEF, &bitcrusher::editor::EDITOR);
    b.context.feed_output(&[vec![0.0; 16]], 16, 48_000.0);
    b.context.set(bitcrusher::RATE, 8000.0);
    b.context.set(bitcrusher::BITS, 4.0);
    b.frame(Duration::from_millis(16));
    snapshot(&mut b, "bitcrusher", (580, 286));

    let mut e = open_kit(&enhancer::DEF, &enhancer::editor::EDITOR);
    e.context.feed_meter(enhancer::HF_ACTIVITY_SLOT, 0.6);
    e.context.feed_meter(enhancer::LF_ACTIVITY_SLOT, 0.35);
    e.frame(Duration::from_millis(16));
    snapshot(&mut e, "enhancer", (520, 216));

    let mut d = open_kit(&dimension::DEF, &dimension::editor::EDITOR);
    d.context.feed_meter(dimension::CORRELATION_SLOT, 0.35);
    d.frame(Duration::from_millis(16));
    snapshot(&mut d, "dimension", (520, 216));
}

// --- the saturator -------------------------------------------------------------------------------

use zonus_devices::saturation::{self, editor::CurveView};
use zonus_fx::saturation::{Character, compensation, saturate};

#[test]
fn saturation_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    let o = open_kit(&saturation::DEF, &saturation::editor::EDITOR);
    let size = saturation::DEF.editor.unwrap().size();
    let shown = on_screen(&o, &saturation::DEF);
    println!("size {size:?}, on screen {shown:?}");
    assert_eq!(size, (580, 330));
    assert_eq!(shown, all_but_mute_dry(&saturation::DEF));
    // The character and the oversampling at the left of the controls row, AUTO at its right
    // (the C++ `removeFromRight (64)` of the 564 px inside the margins).
    let rects: Vec<_> = o
        .app
        .combos
        .iter()
        .chain(&o.app.switches)
        .map(|b| {
            (
                saturation::DEF.params[b.index].key,
                o.ui.rect(b.id).unwrap(),
            )
        })
        .collect();
    println!("controls {rects:?}");
    let auto = rects.iter().find(|(k, _)| *k == "autogain").unwrap().1;
    let character = rects.iter().find(|(k, _)| *k == "character").unwrap().1;
    assert!(
        (auto.x + auto.w - 572.0).abs() < 1.0,
        "AUTO ends at {}",
        auto.x + auto.w
    );
    assert!(
        (character.x - 8.0).abs() < 1.0,
        "the character starts at {}",
        character.x
    );
}

#[test]
fn saturation_curve_is_the_audios_and_the_readout_says_the_cost() {
    let mut o = open_kit(&saturation::DEF, &saturation::editor::EDITOR);
    let probe = o.app.probe().unwrap();
    o.context.set(saturation::CHARACTER, 1.0);
    o.context.set(saturation::DRIVE, 12.0);
    o.context.set(saturation::BIAS, 0.3);
    o.context.set(saturation::OS, 2.0);
    o.context.feed_meter(saturation::LATENCY_SLOT, 6.0);
    o.context.feed_meter(saturation::PEAK_SLOT, 0.42);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(16));
    let v = o.ui.widget::<CurveView>(probe.picture).unwrap();
    // The audio's arithmetic on the values the device holds (the bias as its knob makes it, a
    // hair off 0.3): drive in dB as a gain, the bias, the auto gain at the reference.
    let drive = 10.0f32.powf(o.context.value(saturation::DRIVE) as f32 * 0.05);
    let bias = o.context.value(saturation::BIAS) as f32;
    let comp = compensation(Character::Tube, drive, bias);
    let worst = [-1.2f32, -0.4, 0.0, 0.25, 0.9]
        .iter()
        .map(|x| (v.curve_at(*x) - saturate(Character::Tube, x * drive, bias) * comp).abs())
        .fold(0.0f32, f32::max);
    let want = format!(
        "auto {}   4x - 6 smp latency",
        zonus_devices::compressor::editor::db_label(f64::from(20.0 * comp.log10()))
    );
    println!(
        "curve within {worst:e} of the audio's; peak {}; readout {:?} (want {want:?})",
        v.peak(),
        v.readout()
    );
    assert_eq!(worst, 0.0);
    assert_eq!(v.peak(), 0.42);
    assert_eq!(v.readout(), want);

    // Auto gain off and oversampling off: nothing to read out.
    o.context.set(saturation::AUTO_GAIN, 0.0);
    o.context.set(saturation::OS, 0.0);
    o.context.feed_meter(saturation::LATENCY_SLOT, 0.0);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(16));
    let v = o.ui.widget::<CurveView>(probe.picture).unwrap();
    println!("readout off: {:?}", v.readout());
    assert_eq!(v.readout(), "");
    assert_eq!(
        v.curve_at(0.5),
        saturate(Character::Tube, 0.5 * drive, bias)
    );
}

#[test]
fn saturation_editor_renders_and_can_be_looked_at() {
    let mut o = open_kit(&saturation::DEF, &saturation::editor::EDITOR);
    o.context.set(saturation::DRIVE, 14.0);
    o.context.set(saturation::BIAS, 0.15);
    o.context.feed_meter(saturation::LATENCY_SLOT, 4.0);
    o.context.feed_meter(saturation::PEAK_SLOT, 0.6);
    o.frame(Duration::from_millis(16));
    snapshot(&mut o, "saturation", (580, 330));
}

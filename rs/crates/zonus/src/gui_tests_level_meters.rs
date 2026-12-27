//! Level metering as the app shows it: a playing track's level is what the engine produced, read
//! once per frame by the metering state and drawn by the header's meter, the mixer strip's meter
//! (and its peak read-out) and the toolbar's OUT meter. The truth they are held to is the
//! samples the device was handed.

use super::rig::*;
use super::*;
use std::time::Instant;
use zonus_app_core::meter_bars::linear_to_norm;
use zonus_app_core::meter_style::MeterConfig;

fn db(x: f32) -> f32 {
    20.0 * x.log10()
}

#[test]
fn a_playing_tracks_meters_show_the_level_the_engine_produced() {
    let dir = scratch("level-meters");
    let mut f = Fixture::new();
    // A mixer with room for its strips, as a person has it.
    super::mixer::tall(&mut f);
    let track = import_dc(&mut f, &dir, 0.5, 1.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();

    // Silence first: the meters read nothing before anything plays.
    f.with(|a, h| a.idle(h.ui(), Instant::now()));
    let quiet = f.app.metering.track(track).ch[0].peak;
    assert_eq!(quiet, 0.0, "nothing played yet, the track's peak {quiet}");

    // Play twenty blocks, then let the app's idle turn read the meters once.
    f.app.audio.transport().set_position(0);
    f.backend.take_output(&speakers(), 0);
    f.backend.take_output(&speakers(), 1);
    f.command(commands::TRANSPORT_PLAY_STOP);
    f.backend.pump(&speakers(), 20);
    let out = [0, 1].map(|c| peak(&f.backend.take_output(&speakers(), c)));
    f.with(|a, h| a.idle(h.ui(), Instant::now()));
    f.deliver();

    // What the engine produced: the device's own output.
    println!("device output peaks: L {} R {}", out[0], out[1]);
    assert!(out[0] > 0.05, "the clip is audible at the device: {out:?}");

    // The metering state (the one reader of the engine's meter atomics).
    let lv = f.app.metering.track(track);
    let (tl, tr) = (lv.ch[0].peak, lv.ch[1].peak);
    println!("track meter peaks: L {tl} R {tr}; bar L {}", lv.ch[0].bar);
    assert!(
        (tl - out[0]).abs() < 1e-5 && (tr - out[1]).abs() < 1e-5,
        "the track's meter holds the output's peaks: meter {tl}/{tr} against device {out:?}"
    );
    let master_out = f.app.metering.output().ch[0].peak;
    println!("OUT meter peak {master_out}");
    assert!(
        (master_out - out[0]).abs() < 1e-5,
        "the program's meter holds it too: {master_out} against {}",
        out[0]
    );

    // What the real-app tests read of it: the probe's `meters` are these same numbers.
    let state = f.app.probe_state(&f.h.ui);
    let probe_peak = |v: &zonus_box::Value| v.get("peak").as_array().unwrap()[0].to_double() as f32;
    let (pt, po) = (
        probe_peak(
            state
                .get("meters")
                .get("tracks")
                .get(&zonus_box::uuid_to_string(track)),
        ),
        probe_peak(state.get("meters").get("output")),
    );
    println!("probe meters: track {pt}, output {po}");
    assert!(
        (pt - tl).abs() < 1e-6 && (po - master_out).abs() < 1e-6,
        "the probe reports the metering state: {pt}/{po} against {tl}/{master_out}"
    );

    // The header column's bar for the track: the same level on the -60..0 dB bar.
    let headers = f.app.arrangement.header_meters(&f.app.metering);
    let lane = (f.app.arrangement.lanes().iter())
        .position(|l| f.app.arrangement.rows.tracks[l.index].id == track)
        .expect("the track's lane");
    let first = headers[lane].bars.clone();
    println!("header bars (norm, clip): {first:?}, lane {lane}");
    let want = linear_to_norm(lv.ch[0].bar);
    assert!(
        (first[0].0 - want).abs() < 1e-6 && want > 0.5,
        "the header's bar is the level on the dB bar: {} against {want}",
        first[0].0
    );

    // The mixer strip's meter: the peak read-out under it says the same number in dB.
    let st = &f.app.model.settings;
    let config = MeterConfig::from_stored(
        st.mixer_meter_style,
        st.mixer_meter_scale,
        st.mixer_meter_mode,
    );
    let scene = f
        .app
        .mixer
        .scene(&f.app.view, &f.app.metering, config, None);
    let strip = scene
        .strips
        .iter()
        .find(|s| s.id == track)
        .expect("the track's strip");
    let want_label = format!("{:.1}", db(out[0]));
    println!(
        "strip peak read-out {:?} (device peak is {want_label} dB)",
        strip.meter.peak_label
    );
    assert_eq!(
        strip.meter.peak_label, want_label,
        "the read-out is the output's peak in dB"
    );
    assert!(!strip.meter.bars.is_empty(), "the strip draws a bar");

    // The toolbar's OUT meter widget carries the bar it was handed.
    let outs: Vec<_> = (f.h.access().all(Role::Meter).into_iter())
        .filter(|n| n.label() == Some("OUT"))
        .map(|n| n.widget())
        .collect();
    assert!(!outs.is_empty(), "the toolbar has an OUT meter");
    let levels = f
        .h
        .ui
        .with_widget::<zonus_app_ui::toolbar_widgets::ToolbarMeter, _>(outs[0], |m, _| m.levels())
        .expect("the OUT meter widget");
    println!("OUT widget levels {levels:?}");
    assert!(
        (levels[0] - out[0]).abs() < 1e-5,
        "the OUT widget shows the program's level: {} against {}",
        levels[0],
        out[0]
    );

    // Stopped, the bar falls away rather than freezing.
    f.command(commands::TRANSPORT_STOP);
    f.backend.pump(&speakers(), 2);
    for _ in 0..60 {
        f.with(|a, h| a.idle(h.ui(), Instant::now()));
    }
    let fallen = f.app.metering.track(track).ch[0].bar;
    println!("bar after 60 idle frames of silence: {fallen}");
    assert!(fallen < out[0] * 0.2, "the bar decayed: {fallen}");
    assert_eq!(
        f.app.metering.track(track).ch[0].peak,
        tl,
        "the read-out keeps its held peak until reset"
    );
    let _ = std::fs::remove_dir_all(dir);
}

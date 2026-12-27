//! Input monitoring (C++ `AudioEngineRender.cpp:575`): a track's input is heard through it only
//! while the track monitors (its I pip, or Input-Monitor Track), or while it is armed and the
//! transport records or counts in -- arming alone is silent. Driven on a fake device whose
//! inputs carry a non-periodic signal (so a measured delay is unique), the pips clicked in the
//! track's header, the device's output read.

use super::headers::{slot_rect, tall_first_track};
use super::rig::*;
use super::*;
use std::time::{Duration, Instant};
use zonus_app_core::track_slots::Slot;
use zonus_io_api::fake::InputSignal;

/// The signal on both inputs, sample `t` of the stream: hashed noise in -0.5..0.5, which repeats
/// nowhere in a run, so the lag at which the output equals it is the one lag there is.
fn signal(t: u64) -> f32 {
    let mut x = (t as u32).wrapping_mul(0x9E37_79B1);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    (x as f32 / u32::MAX as f32) - 0.5
}

/// A stopped pass's takes collected, as the loop would.
fn finish(f: &mut Fixture) {
    let until = Instant::now() + Duration::from_secs(10);
    while f.with(|a, h| a.poll_record(h, Instant::now())).is_some() {
        assert!(Instant::now() < until, "the takes never came back");
        f.backend.pump(&speakers(), 1);
    }
}

/// A click on a slot of the track's header, where the pip is drawn.
fn click_slot(f: &mut Fixture, track: zonus_box::Uuid, slot: Slot) {
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let r = slot_rect(f, track, slot);
    f.h.click(zonus_ui::Point::new(
        o.x + (r.x + r.w / 2) as f32,
        o.y + (r.y + r.h / 2) as f32,
    ));
    f.deliver();
}

/// `blocks` pumped; what channel 0 of the device produced meanwhile.
fn run(f: &mut Fixture, blocks: usize) -> Vec<f32> {
    f.backend.take_output(&speakers(), 0);
    f.backend.pump(&speakers(), blocks);
    f.backend.take_output(&speakers(), 0)
}

#[test]
fn a_monitored_tracks_input_is_heard_at_the_output_and_an_armed_one_is_not_until_it_records() {
    let input = InputSignal::Generator(Box::new(|_, t| signal(t)));
    let mut f = Fixture::with_device(FakeDevice::interface("speakers", 2, 2).with_input(input));
    let vox = f
        .app
        .session
        .project
        .add_track("Vox", zonus_box::Uuid::nil());
    f.app.session.project.set_track_input_bus(vox, ""); // the first channels
    f.app.adopt_engine().unwrap();
    let track = tall_first_track(&mut f);
    assert_eq!(track, vox, "the header column's first track is the new one");
    let blk = block(&f);
    let blocks = 40;
    let flag = |f: &Fixture, k: &str| {
        f.app
            .session
            .project
            .graph()
            .get_box(track)
            .unwrap()
            .get(k)
            .to_bool()
    };

    // Armed from its header, monitoring off, the transport stopped: the input is not heard.
    click_slot(&mut f, track, Slot::Arm);
    assert!(
        flag(&f, zonus_model::schema::key::ARMED),
        "the R pip armed it"
    );
    assert!(
        !flag(&f, zonus_model::schema::key::MONITORING),
        "not monitoring"
    );
    let out = run(&mut f, blocks);
    println!(
        "armed, monitoring off: output peak {} over {} samples",
        peak(&out),
        out.len()
    );
    assert!(
        out.len() >= blocks * blk,
        "the device ran {} samples",
        out.len()
    );
    assert!(
        peak(&out) < 1e-6,
        "arming alone is silent: peak {}",
        peak(&out)
    );

    // The I pip: the tone reaches the output.
    click_slot(&mut f, track, Slot::Monitor);
    assert!(
        flag(&f, zonus_model::schema::key::MONITORING),
        "the I pip set monitoring"
    );
    let out = run(&mut f, blocks);
    // Output sample n of this run is the tone `lag` samples before the stream's clock there; the
    // stream had run the silent blocks above before this run began.
    let ran_before = (blocks as u64) * blk as u64;
    let best = (0..2048usize)
        .map(|lag| {
            let worst = out
                .iter()
                .enumerate()
                .skip(2048)
                .map(|(n, v)| (v - signal(ran_before + (n - lag) as u64)).abs())
                .fold(0.0f32, f32::max);
            (lag, worst)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    println!(
        "monitoring: output peak {} against the input's 0.5; the output is the input delayed by {} samples, worst difference {:e}",
        peak(&out),
        best.0,
        best.1
    );
    assert!(peak(&out) > 0.45, "the input is heard: peak {}", peak(&out));
    assert!(
        best.1 < 1e-4,
        "it is the input itself: best lag {} samples, worst difference {:e}",
        best.0,
        best.1
    );
    assert_eq!(
        best.0, 0,
        "the fake device has no latency, so no delay: {}",
        best.0
    );

    // The I pip again: silent once more.
    click_slot(&mut f, track, Slot::Monitor);
    assert!(!flag(&f, zonus_model::schema::key::MONITORING));
    let out = run(&mut f, blocks);
    println!("monitoring off again: output peak {}", peak(&out));
    assert!(peak(&out) < 1e-6, "silent again: peak {}", peak(&out));

    // Armed and counting in (a one-bar count-in from bar 3), monitoring still off: heard too.
    f.command(commands::CYCLE_COUNT_IN);
    f.command(commands::NEXT_BAR);
    f.command(commands::NEXT_BAR);
    f.command(commands::TRANSPORT_RECORD);
    assert!(f.app.audio.handle.live().is_counting_in(), "counting in");
    let out = run(&mut f, blocks);
    // The click is in the output as well, so the input is looked for by correlation: how much of
    // the signal (at the stream clock three runs in) the output holds.
    let ran_before = 3 * (blocks as u64) * blk as u64;
    let (mut dot, mut norm) = (0.0f64, 0.0f64);
    for (n, v) in out.iter().enumerate() {
        let x = signal(ran_before + n as u64) as f64;
        dot += *v as f64 * x;
        norm += x * x;
    }
    let share = dot / norm;
    println!(
        "armed and counting in: output peak {}, the signal's share of it {share:.4}",
        peak(&out)
    );
    assert!(
        f.app.audio.handle.live().is_counting_in(),
        "still counting in"
    );
    assert!(
        (share - 1.0).abs() < 0.05,
        "the input is heard during the count-in: share {share}"
    );
    f.command(commands::TRANSPORT_STOP);
    finish(&mut f);
    f.command(commands::CYCLE_COUNT_IN); // 1 -> 2
    f.command(commands::CYCLE_COUNT_IN); // 2 -> 0
    assert_eq!(f.app.model.settings.metronome_count_in_bars, 0);
    f.command(commands::RETURN_TO_START);

    // Armed and recording, monitoring still off: the input is heard (auto-monitor).
    f.command(commands::TRANSPORT_RECORD);
    assert!(
        f.s.alerts.is_empty(),
        "no refusal: {:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    let out = run(&mut f, blocks);
    println!("armed and recording: output peak {}", peak(&out));
    assert!(
        peak(&out) > 0.45,
        "heard while it records: peak {}",
        peak(&out)
    );
    f.command(commands::TRANSPORT_STOP);
    finish(&mut f);
    zonus_model::scratch_media::discard(f.app.session.project.root());
}

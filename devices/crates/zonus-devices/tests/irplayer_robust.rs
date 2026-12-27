//! The IR player under load and under attack: the worst block with four stereo seconds of
//! response while START is dragged, at 48 and 96 kHz in blocks of 32, 64 and 512, timed on the
//! wall clock and on the thread's own clock; and responses a hostile or broken state might carry (a cut
//! text, characters that are not base64, channels of different lengths), which must leave the device empty, never panic through the C ABI.

use zonus_device_sdk::State;
use zonus_device_sdk::json::{Value, json};
use zonus_device_testkit::ParamEvent;
use zonus_device_testkit::null::noise;
use zonus_devices::irplayer::impulse::{Impulse, KEY};

use crate::bundles::rust_bundle;
use crate::irplayer::{id_of, run, state_blob};

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
unsafe extern "C" {
    fn clock_gettime(clock: i32, tp: *mut Timespec) -> i32;
}

#[cfg(target_os = "macos")]
const CLOCK_THREAD_CPUTIME_ID: i32 = 16;
#[cfg(target_os = "linux")]
const CLOCK_THREAD_CPUTIME_ID: i32 = 3;

/// The calling thread's own running time, seconds (`CLOCK_THREAD_CPUTIME_ID`): what the block
/// cost, without the time the scheduler gave other threads.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn thread_seconds() -> f64 {
    let mut t = Timespec { sec: 0, nsec: 0 };
    // SAFETY: a valid out pointer; the clock id is the platform's thread CPU clock.
    let r = unsafe { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut t) };
    assert_eq!(r, 0, "clock_gettime");
    t.sec as f64 + t.nsec as f64 * 1e-9
}

/// Elsewhere (Windows, the BSDs) there is no thread clock bound here: 0, so only the wall clock
/// is measured and the thread-clock figures read 0.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn thread_seconds() -> f64 {
    0.0
}

fn stats(mut v: Vec<f64>) -> (f64, f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[v.len() * 99 / 100], v[v.len() - 1])
}

#[test]
fn ir_player_worst_block_with_four_stereo_seconds_while_start_is_dragged() {
    let lib = rust_bundle();
    let mut medians_over = Vec::new();
    for (rate, block) in [
        (48_000.0, 32usize),
        (48_000.0, 64),
        (48_000.0, 512),
        (96_000.0, 32),
        (96_000.0, 64),
        (96_000.0, 512),
    ] {
        let frames = (4.0 * rate) as usize;
        let imp = Impulse {
            channels: vec![noise(1, frames), noise(2, frames)],
            rate,
            name: "four seconds".into(),
        };
        let mut i = lib
            .create(&zonus_device_sdk::plugin_id("irplayer"))
            .unwrap();
        assert!(i.load_state(&state_blob(&imp, &[])));
        i.activate(rate, block as u32);
        let start = id_of(&i, "start");
        let x = vec![noise(3, block), noise(4, block)];
        let blocks = (1.5 * rate) as usize / block;
        let (mut wall, mut own) = (Vec::new(), Vec::new());
        for k in 0..blocks {
            // START dragged over the first second, a new value every block; still after.
            let ev = if (k * block) < rate as usize {
                vec![ParamEvent {
                    time: 0,
                    id: start,
                    value: (k * block) as f64 / rate * 100.0,
                }]
            } else {
                Vec::new()
            };
            let (t0, c0) = (std::time::Instant::now(), thread_seconds());
            i.process(&x, &ev);
            let (c1, t1) = (thread_seconds(), t0.elapsed().as_secs_f64());
            // The first blocks warm the caches and the testkit's buffers.
            if k >= 16 {
                wall.push(t1 * 1e3);
                own.push((c1 - c0) * 1e3);
            }
        }
        let deadline = block as f64 / rate * 1e3;
        let (wm, w99, ww) = stats(wall);
        let (om, o99, ow) = stats(own);
        println!(
            "{rate} Hz, blocks of {block} ({deadline:.3} ms): thread's own median {om:.4} p99 {o99:.4} \
             worst {ow:.4} ms; wall median {wm:.4} p99 {w99:.4} worst {ww:.4} ms ({} build)",
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        );
        if om >= deadline {
            medians_over.push(format!(
                "{rate} Hz, {block}: median {om:.4} ms of {deadline:.3}"
            ));
        }
    }
    // The median is what holds still from run to run; the worst is printed (memory of the lanes:
    // assert on the median, read the worst). A debug build is not held.
    if !cfg!(debug_assertions) {
        assert!(medians_over.is_empty(), "{medians_over:?}");
    }
}

/// A state for the IR player with `impulse` as its response, whatever that is.
fn raw_state(impulse: &Value) -> Vec<u8> {
    let mut state = State::new("irplayer");
    state.extra.insert(KEY.into(), impulse.clone());
    state.to_bytes()
}

#[test]
fn ir_player_refuses_hostile_or_broken_responses_and_stays_empty() {
    let four = Impulse {
        channels: vec![vec![0.0; 4]],
        rate: 48_000.0,
        name: String::new(),
    };
    let good = four.to_value()["channels"][0].as_str().unwrap().to_owned();
    // "AACAfw==" is an infinity.
    let mut cases = vec![
        (
            "no channels",
            json!({ "sampleRate": 48_000.0, "channels": [] }),
        ),
        ("no list of channels", json!({ "channels": good })),
        (
            "a channel that is no text",
            json!({ "channels": [[0.0, 1.0]] }),
        ),
        ("an empty channel", json!({ "channels": [""] })),
        (
            "a cut text",
            json!({ "channels": [&good[..good.len() - 3]] }),
        ),
        ("half a sample", json!({ "channels": ["AAA="] })),
        ("not the alphabet", json!({ "channels": ["AAAA!AAA"] })),
        (
            "channels of two lengths",
            json!({ "channels": [good, "AAAAAA=="] }),
        ),
        ("an infinite sample", json!({ "channels": ["AACAfw=="] })),
        ("not an object", json!("AAAAAA==")),
    ];
    assert!(cases.iter().all(|(_, v)| Impulse::from_value(v).is_none()));
    // The rate is taken as missing, and the four zeros play: a response of silence.
    let no_rate = json!({ "sampleRate": 1e-300, "channels": [good] });
    assert_eq!(Impulse::from_value(&no_rate).map(|i| i.rate), Some(0.0));
    cases.push(("a rate of nothing", no_rate));

    let lib = rust_bundle();
    let x = vec![noise(5, 2048), noise(6, 2048)];
    for (what, impulse) in &cases {
        // Loaded before activate and while active: the device is a wire (nothing loaded).
        let mut i = lib
            .create(&zonus_device_sdk::plugin_id("irplayer"))
            .unwrap();
        assert!(i.load_state(&raw_state(impulse)), "{what}");
        i.activate(48_000.0, 512);
        let first = run(&mut i, &x, &[]);
        assert!(i.load_state(&raw_state(impulse)), "{what}");
        let second = run(&mut i, &x, &[]);
        if *what != "a rate of nothing" {
            assert_eq!(first, x, "{what}");
            assert_eq!(second, x, "{what}");
        }
    }
}

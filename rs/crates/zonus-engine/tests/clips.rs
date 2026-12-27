//! What an audio clip renders: its window, fades, loop, polarity and channel mode (the engine
//! halves of `Tests_CompsRender` "[clip sourceOffset]", `Tests_Clips` fades / loop / phase, and
//! `Tests_Multichannel` MC-0). The model halves wait for the runtime reconcile.

use zonus_engine::audio_clip::{AudioClip, ChannelMode, fade_gain};
use zonus_engine::buffer::AudioBuffer;
use zonus_model::timeline::FadeCurve;

fn dc(v: f32, len: usize) -> Vec<Vec<f32>> {
    vec![vec![v; len]]
}

fn render(clip: &mut AudioClip, channels: usize, at: i64, n: usize) -> AudioBuffer {
    let mut out = AudioBuffer::new(channels, n);
    clip.render_into(&mut out, at, n);
    out
}

fn near(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() < tol
}

#[test]
fn a_hidden_head_and_tail_do_not_play() {
    let (len, head) = (2000usize, 500usize);
    let body = |tail_from: usize| -> Vec<Vec<f32>> {
        vec![
            (0..len)
                .map(|i| {
                    if i < head {
                        0.25
                    } else if i >= tail_from {
                        0.9
                    } else {
                        0.75
                    }
                })
                .collect(),
        ]
    };
    let mut rec = AudioClip::from_channels("rec", body(len), 1000);
    rec.set_source_offset(head as i64);
    assert_eq!(rec.length_samples(), (len - head) as i64);
    assert_eq!(rec.start_sample(), 1000);
    assert_eq!(rec.end_sample(), 1000 + (len - head) as i64);
    let v = render(&mut rec, 1, 1000, 512).sample(0, 0);
    assert!(near(v, 0.75, 1e-6), "the body at the record point: {v}");

    let mut plain = AudioClip::from_channels("rec2", body(len), 1000);
    let v = render(&mut plain, 1, 1000, 512).sample(0, 0);
    assert!(near(v, 0.25, 1e-6), "no head: buffer[0] at the start: {v}");

    let v = render(&mut rec, 1, 1000 - head as i64, 512).sample(0, 0);
    assert!(
        near(v, 0.0, 1e-6),
        "the hidden head is silent before the start: {v}"
    );

    let tail_from = 1300usize;
    let mut win = AudioClip::from_channels("rec3", body(tail_from), 1000);
    win.set_source_offset(head as i64);
    win.set_visible_length((tail_from - head) as i64);
    assert_eq!(win.length_samples(), (tail_from - head) as i64);
    assert_eq!(win.end_sample(), 1000 + (tail_from - head) as i64);
    assert!(near(
        render(&mut win, 1, 1000, 512).sample(0, 0),
        0.75,
        1e-6
    ));
    let end = 1000 + (tail_from - head) as i64;
    let v = render(&mut win, 1, end, 512).sample(0, 0);
    assert!(
        near(v, 0.0, 1e-6),
        "the hidden tail is silent past the window: {v}"
    );
}

#[test]
fn fades_shape_the_edges() {
    let mut a = AudioClip::from_channels("f", dc(1.0, 1000), 0);
    a.set_fade_in(100, FadeCurve::Linear);
    let out = render(&mut a, 1, 0, 1000);
    let (s0, s50, s200) = (out.sample(0, 0), out.sample(0, 50), out.sample(0, 200));
    assert!(s0.abs() < 1e-3, "starts silent: {s0}");
    assert!(near(s50, 0.5, 0.02), "half way: {s50}");
    assert!(near(s200, 1.0, 1e-4), "full past it: {s200}");

    let mut b = AudioClip::from_channels("f2", dc(1.0, 1000), 0);
    b.set_fade_out(100, FadeCurve::EqualPower);
    let out = render(&mut b, 1, 0, 1000);
    let (s999, s500) = (out.sample(0, 999), out.sample(0, 500));
    assert!(s999.abs() < 0.05, "equal power ends silent: {s999}");
    assert!(near(s500, 1.0, 1e-4), "full before it: {s500}");

    b.set_fade_in(5000, FadeCurve::Linear);
    assert_eq!(b.fade_in_len(), 1000, "a fade is cut to the clip");
}

#[test]
fn a_looped_clip_repeats_its_source() {
    let ramp: Vec<f32> = (0..100).map(|i| i as f32).collect();
    let mut c = AudioClip::from_channels("c", vec![ramp], 0);
    c.set_visible_length(250);
    assert_eq!(
        c.length_samples(),
        100,
        "without the loop the window stops at the source"
    );
    c.set_looped(true);
    c.set_visible_length(250);
    assert_eq!(c.length_samples(), 250, "looped, it may run past");
    let out = render(&mut c, 1, 0, 250);
    for (at, want) in [(50, 50.0), (100, 0.0), (230, 30.0)] {
        let v = out.sample(0, at);
        assert!(near(v, want, 1e-3), "at {at}: {v}, want {want}");
    }
    c.set_reversed(true);
    let out = render(&mut c, 1, 0, 250);
    assert!(
        near(out.sample(0, 0), 99.0, 1e-3) && near(out.sample(0, 101), 98.0, 1e-3),
        "reversed and looped, each cycle backwards: {} {}",
        out.sample(0, 0),
        out.sample(0, 101)
    );
}

/// The person's loop (2026-10-27, Rust only): a clip that names the part of its source its loop
/// repeats -- the window as it was when the loop was switched on -- repeats that part, not the
/// source from its head to its end; a head moved inside it (a split half) plays on from there.
#[test]
fn a_loop_that_names_its_part_repeats_only_that_part() {
    let ramp: Vec<f32> = (0..100).map(|i| i as f32).collect();
    let mut c = AudioClip::from_channels("c", vec![ramp], 0);
    c.set_looped(true);
    c.set_source_offset(20);
    c.set_loop_region(Some((20, 30)));
    c.set_visible_length(100);
    let out = render(&mut c, 1, 0, 100);
    let got: Vec<f32> = [0, 29, 30, 59, 60, 95]
        .iter()
        .map(|&i| out.sample(0, i))
        .collect();
    println!("named part [20, 50): {got:?}");
    assert_eq!(got, [20.0, 49.0, 20.0, 49.0, 20.0, 25.0]);

    // The head 10 into the part: from 30 to the part's end, then the part again.
    c.set_source_offset(30);
    let out = render(&mut c, 1, 0, 100);
    let got: Vec<f32> = [0, 19, 20, 49, 50]
        .iter()
        .map(|&i| out.sample(0, i))
        .collect();
    println!("the head 10 in: {got:?}");
    assert_eq!(got, [30.0, 49.0, 20.0, 49.0, 20.0]);

    c.set_reversed(true);
    c.set_source_offset(20);
    let out = render(&mut c, 1, 0, 60);
    let got: Vec<f32> = [0, 29, 30].iter().map(|&i| out.sample(0, i)).collect();
    assert_eq!(got, [49.0, 20.0, 49.0], "reversed: the part back to front");

    // None named: the source from the head to its end, as before.
    c.set_reversed(false);
    c.set_loop_region(None);
    let out = render(&mut c, 1, 0, 100);
    assert_eq!(
        (out.sample(0, 79), out.sample(0, 80)),
        (99.0, 20.0),
        "the C++ loop: 80 samples from the head to the end"
    );
}

#[test]
fn polarity_flips_both_paths() {
    let mut c = AudioClip::from_channels("p", dc(1.0, 500), 0);
    assert!(render(&mut c, 1, 0, 500).sample(0, 0) > 0.99);
    c.set_phase_invert(true);
    let v = render(&mut c, 1, 0, 500).sample(0, 0);
    assert!(v < -0.99, "fast path: {v}");

    let mut f = AudioClip::from_channels("pf", dc(1.0, 1000), 0);
    f.set_fade_in(100, FadeCurve::Linear);
    f.set_phase_invert(true);
    let out = render(&mut f, 1, 0, 1000);
    assert!(
        near(out.sample(0, 50), -0.5, 0.02),
        "per-sample midpoint: {}",
        out.sample(0, 50)
    );
    assert!(out.sample(0, 200) < -0.99);

    f.set_muted(true);
    assert_eq!(
        render(&mut f, 1, 0, 1000).sample(0, 200),
        0.0,
        "a muted clip adds nothing"
    );
}

const CHANNELS: usize = 6;
const RATE: f64 = 48000.0;

fn tag_of(ch: usize) -> f32 {
    (ch + 1) as f32 / 8.0
}

fn tagged(len: usize) -> Vec<Vec<f32>> {
    (0..CHANNELS).map(|ch| vec![tag_of(ch); len]).collect()
}

#[test]
fn a_clip_plays_the_channels_its_mode_picks() {
    let average = (0..CHANNELS).map(tag_of).sum::<f32>() / 6.0;
    let cases = [
        (
            ChannelMode::Normal,
            0,
            tag_of(0),
            tag_of(1),
            "normal plays 1/2",
        ),
        (
            ChannelMode::Single,
            4,
            tag_of(4),
            tag_of(4),
            "single 5 on both sides",
        ),
        (
            ChannelMode::Pair,
            2,
            tag_of(2),
            tag_of(3),
            "a pair from 3 plays 3/4",
        ),
        (
            ChannelMode::Downmix,
            0,
            average,
            average,
            "a downmix averages all six",
        ),
        (
            ChannelMode::Single,
            9,
            tag_of(5),
            tag_of(5),
            "a missing channel plays the last",
        ),
        (
            ChannelMode::Pair,
            5,
            tag_of(5),
            tag_of(5),
            "a pair off the end repeats the last",
        ),
    ];
    for (mode, first, l, r, what) in cases {
        for per_sample in [false, true] {
            let mut clip = AudioClip::from_channels("c", tagged(1000), 0);
            clip.set_channel_mode(mode, first);
            if per_sample {
                clip.set_fade_in(50, FadeCurve::Linear);
            }
            let out = render(&mut clip, 2, 0, 256);
            let (hl, hr) = (out.sample(0, 100), out.sample(1, 100));
            assert!(
                near(hl, l, 1e-5) && near(hr, r, 1e-5),
                "{what} (per-sample {per_sample}): L={hl} R={hr}, want {l} / {r}"
            );
        }
    }

    let mut clip = AudioClip::from_channels("xf", tagged(1000), 0);
    clip.set_channel_mode(ChannelMode::Pair, 2);
    let mut dest = AudioBuffer::new(2, 256);
    clip.render_fade(&mut dest, 0, 256, 0, 256, true, FadeCurve::Linear);
    let env = fade_gain(FadeCurve::Linear, 128.0 / 256.0);
    let (l, r) = (dest.sample(0, 128), dest.sample(1, 128));
    assert!(
        near(l, tag_of(2) * env, 1e-5) && near(r, tag_of(3) * env, 1e-5),
        "a crossfade reads the pair: L={l} R={r}"
    );
}

#[test]
fn a_real_time_stretch_reads_through_the_same_mapping() {
    let sines: Vec<Vec<f32>> = (0..CHANNELS)
        .map(|ch| {
            (0..48000)
                .map(|i| {
                    0.5 * (std::f64::consts::TAU * 110.0 * (ch + 1) as f64 * i as f64 / RATE).sin()
                        as f32
                })
                .collect()
        })
        .collect();
    for mode in [ChannelMode::Single, ChannelMode::Normal] {
        let mut clip = AudioClip::from_channels("rt", sines.clone(), 0);
        clip.set_channel_mode(mode, 3);
        clip.set_realtime_ratio(1.25, 0.0, false, RATE, 512, false);
        assert!(clip.is_realtime_stretched());
        assert_eq!(
            clip.window_limit(),
            60000,
            "the window measures the stretched length"
        );
        let (mut max_diff, mut level) = (0.0f32, 0.0f32);
        let mut dest = AudioBuffer::new(2, 512);
        for block in 0..40 {
            dest.clear();
            clip.render_into(&mut dest, block * 512, 512);
            if block < 30 {
                continue;
            }
            for i in 0..512 {
                max_diff = max_diff.max((dest.sample(0, i) - dest.sample(1, i)).abs());
                level = level.max(dest.sample(0, i).abs());
            }
        }
        if mode == ChannelMode::Single {
            assert!(
                max_diff <= 0.0 && level > 0.05,
                "single: max |L-R| {max_diff}, peak {level}"
            );
        } else {
            assert!(max_diff > 0.05, "normal: max |L-R| {max_diff}");
        }
        assert_eq!(clip.realtime_player().map(|p| p.prime_count()), Some(1));
    }
    let mut neutral = AudioClip::from_channels("n", sines, 0);
    neutral.set_realtime_ratio(1.0, 0.0, false, RATE, 512, false);
    assert!(!neutral.is_realtime_stretched(), "a neutral stretch is off");
}

#[test]
fn lanes_reach_and_peaks_follow_the_mode() {
    let lanes_of = |mode, first, fold| {
        let mut c = AudioClip::from_channels("w", tagged(16), 0);
        c.set_channel_mode(mode, first);
        c.wave_lanes(CHANNELS as i32, fold)
            .iter()
            .map(|l| format!("{}-{}", l.first, l.end))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        lanes_of(ChannelMode::Normal, 0, false),
        "0-1 1-2 2-3 3-4 4-5 5-6"
    );
    assert_eq!(lanes_of(ChannelMode::Normal, 0, true), "0-6");
    assert_eq!(lanes_of(ChannelMode::Single, 4, false), "4-5");
    assert_eq!(lanes_of(ChannelMode::Pair, 2, false), "2-3 3-4");
    assert_eq!(lanes_of(ChannelMode::Pair, 2, true), "2-4");
    assert_eq!(lanes_of(ChannelMode::Downmix, 0, false), "0-6");

    let mut c = AudioClip::from_channels("r", tagged(16), 0);
    assert_eq!(c.output_channels(), 6);
    assert_eq!(
        c.channels_not_reached(2),
        4,
        "six on a stereo track lose four"
    );
    assert_eq!(
        AudioClip::destination_reach(1, 6),
        2,
        "mono reaches the first pair"
    );
    assert_eq!(c.window_peak(), tag_of(5));
    c.set_channel_mode(ChannelMode::Pair, 1);
    assert_eq!((c.output_channels(), c.channels_not_reached(2)), (2, 0));
    assert_eq!(
        c.window_peak(),
        tag_of(2),
        "the peak of the channels it plays"
    );
}

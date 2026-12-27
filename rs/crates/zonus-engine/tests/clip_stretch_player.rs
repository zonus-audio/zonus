//! The clip stretch player (the `ClipStretchPlayer` half of `Tests_TimeStretch.cpp` and the
//! real-time warp of `Tests_ClipStretchRealtime.cpp`). Pitch is measured off the buffer by rising
//! zero crossings, never by asking the library what it was told.

use zonus_engine::clip_stretch_player::ClipStretchPlayer;
use zonus_engine::warp_schedule::{Point, WarpSchedule};
use zonus_media::source::{AudioSource, RamAudioSource};
use zonus_media::stretch::{Engine, Mode};

const SR: f64 = 48000.0;
const BLOCK: usize = 512;

fn tone(hz: f64, seconds: f64, channels: usize) -> RamAudioSource {
    let n = (seconds * SR).round() as usize;
    let c: Vec<f32> = (0..n)
        .map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / SR).sin()) as f32)
        .collect();
    RamAudioSource::new(vec![c; channels])
}

/// Rising zero crossings over the steady middle half.
fn dominant_hz(b: &[f32]) -> f64 {
    let n = b.len();
    if n < 2048 {
        return 0.0;
    }
    let (from, to) = (n / 4, n - n / 4);
    let (mut crossings, mut first, mut last) = (0, None, 0);
    for i in from + 1..to {
        if b[i - 1] <= 0.0 && b[i] > 0.0 {
            first.get_or_insert(i);
            last = i;
            crossings += 1;
        }
    }
    match first {
        Some(f) if crossings >= 2 && last > f => (crossings - 1) as f64 * SR / (last - f) as f64,
        _ => 0.0,
    }
}

fn peak(b: &[f32]) -> f32 {
    b.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn player(channels: usize, spread: i32) -> ClipStretchPlayer {
    let mut p = ClipStretchPlayer::new();
    p.prepare(
        SR,
        channels,
        BLOCK,
        spread,
        Engine::default_for(Mode::RealTime),
    );
    p
}

/// One block into a two-channel scratch.
fn read2(
    p: &mut ClipStretchPlayer,
    src: &RamAudioSource,
    pos: i64,
    l: &mut [f32],
    r: &mut [f32],
) -> usize {
    let n = l.len();
    p.read(src, pos, &mut [l, r], n)
}

#[test]
fn streaming_a_clip_at_a_ratio() {
    let src = tone(440.0, 3.0, 2);
    let mut pl = ClipStretchPlayer::new();
    assert!(!pl.is_prepared());
    assert_eq!(
        pl.read(&src, 0, &mut [], BLOCK),
        0,
        "unprepared reads nothing"
    );

    pl.prepare_default(SR, 2, BLOCK);
    pl.set_ratio(2.0, 0.0, false);
    assert!(pl.is_prepared() && (pl.time_ratio() - 2.0).abs() < 1e-9);

    let want = src.len() * 2;
    let (mut l, mut r) = (vec![0.0f32; want + BLOCK], vec![0.0f32; want + BLOCK]);
    let (mut written, mut silent) = (0usize, 0);
    let mut pos = 0;
    while pos + BLOCK <= want {
        let got = read2(
            &mut pl,
            &src,
            pos as i64,
            &mut l[pos..pos + BLOCK],
            &mut r[pos..pos + BLOCK],
        );
        if got == 0 {
            if written > 0 {
                break;
            }
            silent += 1;
        } else {
            written = pos + got;
        }
        pos += BLOCK;
    }
    assert_eq!(pl.prime_count(), 1, "straight through primes once");
    assert!(
        (2..=8).contains(&silent),
        "the first prime is spread ({silent} silent blocks)"
    );
    assert!(
        written > want * 9 / 10,
        "the stretched length ({written} of {want})"
    );
    let settled = &l[want / 4..want / 4 + want / 2];
    assert!(peak(settled) > 0.3, "audio, peak {}", peak(settled));
    let hz = dominant_hz(settled);
    assert!((hz - 440.0).abs() < 5.0, "untouched in pitch: {hz:.1} Hz");
}

#[test]
fn a_locate_is_a_re_prime_not_a_wrong_answer() {
    let src = tone(440.0, 3.0, 2);
    let mut pl = player(2, 4);
    pl.set_ratio(1.5, 0.0, false);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    for i in 0..8 {
        read2(&mut pl, &src, (i * BLOCK) as i64, &mut l, &mut r);
    }
    assert_eq!(pl.prime_count(), 1, "eight sequential blocks, one prime");

    let landing = 60000i64;
    let (mut jl, mut jr) = (vec![0.0f32; BLOCK * 40], vec![0.0f32; BLOCK * 40]);
    for i in 0..40 {
        let s = i * BLOCK..(i + 1) * BLOCK;
        read2(
            &mut pl,
            &src,
            landing + s.start as i64,
            &mut jl[s.clone()],
            &mut jr[s],
        );
    }
    assert_eq!(pl.prime_count(), 2, "a locate costs exactly one more prime");
    assert!(peak(&jl) > 0.3, "audio after the jump, peak {}", peak(&jl));
    let hz = dominant_hz(&jl);
    assert!((hz - 440.0).abs() < 5.0, "still 440 Hz: {hz:.1}");

    let past = (src.len() as f64 * 1.5) as i64 + 10000;
    let got = read2(&mut pl, &src, past, &mut l, &mut r);
    assert!(
        got < BLOCK,
        "past the end returns short ({got}), never invents audio"
    );
}

#[test]
fn the_prime_lands_where_playback_got_to() {
    let src = tone(440.0, 4.0, 2);
    let mut pl = player(2, 4);
    pl.set_ratio(1.0, 0.0, false);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let landing = 96000i64;
    let (mut silent, mut produced, mut asked) = (0, 0, 0i64);
    for i in 0..20 {
        let pos = landing + (i * BLOCK) as i64;
        let got = read2(&mut pl, &src, pos, &mut l, &mut r);
        if got == 0 {
            silent += 1;
            continue;
        }
        (produced, asked) = (got, pos);
        break;
    }
    assert!((2..=8).contains(&silent), "a few silent blocks ({silent})");
    assert!(!pl.is_priming() && produced > 0);
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for (i, a) in l.iter().enumerate().take(produced) {
        let b = src.sample(0, asked + i as i64) as f64;
        let a = *a as f64;
        (dot, na, nb) = (dot + a * b, na + a * a, nb + b * b);
    }
    let corr = dot / (na * nb).sqrt();
    assert!(
        corr > 0.9,
        "resumed where playback GOT TO: correlation {corr:.3}"
    );
}

#[test]
fn the_spread_is_a_choice() {
    let src = tone(440.0, 2.0, 2);
    let mut pl = player(2, 1);
    pl.set_ratio(1.5, 0.0, false);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let got = read2(&mut pl, &src, 0, &mut l, &mut r);
    assert!(!pl.is_priming(), "a spread of 1 primes inside the one call");
    assert_eq!(got, BLOCK, "and hands back a full block");
}

#[test]
fn changing_the_ratio_re_primes() {
    let src = tone(330.0, 2.0, 2);
    let mut pl = player(2, 4);
    pl.set_ratio(1.0, 0.0, false);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    for i in 0..4 {
        read2(&mut pl, &src, (i * BLOCK) as i64, &mut l, &mut r);
    }
    let before = pl.prime_count();
    pl.set_ratio(1.0, 0.0, false);
    read2(&mut pl, &src, (BLOCK * 4) as i64, &mut l, &mut r);
    assert_eq!(pl.prime_count(), before, "the same numbers cost nothing");
    pl.set_ratio(1.5, 0.0, false);
    read2(&mut pl, &src, (BLOCK * 5) as i64, &mut l, &mut r);
    assert_eq!(pl.prime_count(), before + 1, "a real change re-primes");
}

#[test]
fn a_bend_can_be_played_instead_of_rendered() {
    let sch = WarpSchedule {
        points: vec![Point {
            src: 48000,
            dst: 72000,
        }],
        head_rate: 72000.0 / 48000.0,
        tail_rate: (96000.0 - 72000.0) / (96000.0 - 48000.0),
    };
    assert!((sch.rate_at_source(0) - 1.5).abs() < 1e-9);
    assert!((sch.rate_at_source(60000) - 0.5).abs() < 1e-9);
    assert_eq!(sch.output_for_source(48000), 72000);
    assert_eq!(sch.source_for_output(72000), 48000);
    assert!(sch.next_break_after(0) == 48000 && sch.next_break_after(48000) == -1);

    // A rising tone, so where a frequency lands says how the time was distributed.
    let len = 96000usize;
    let mut ph = 0.0f64;
    let media: Vec<f32> = (0..len)
        .map(|i| {
            ph += std::f64::consts::TAU * (200.0 + 600.0 * i as f64 / len as f64) / SR;
            (0.5 * ph.sin()) as f32
        })
        .collect();
    let src = RamAudioSource::new(vec![media]);
    let mut pl = player(1, 1);
    pl.set_stretch(&sch, 0.0, false);
    let mut out = vec![0.0f32; len];
    let mut written = 0;
    while written < len {
        let n = BLOCK.min(len - written);
        let got = pl.read(
            &src,
            written as i64,
            &mut [&mut out[written..written + n]],
            n,
        );
        if got == 0 {
            break;
        }
        written += got;
    }
    assert!(written > len * 3 / 4, "streamed through ({written})");
    let at_marker = dominant_hz(&out[72000 - 4096..72000 + 4096]);
    assert!(
        (at_marker - 500.0).abs() < 60.0,
        "at the marker: {at_marker:.1} Hz, want 500 (straight through would be 650)"
    );
}

/// `block`-frame reads of a two-channel stretch of `src`, `n` frames of the first channel, and each
/// read's time.
fn played(
    p: &mut ClipStretchPlayer,
    src: &RamAudioSource,
    block: usize,
    n: usize,
) -> (Vec<f32>, Vec<f64>) {
    let (mut out, mut took) = (Vec::with_capacity(n), Vec::new());
    let (mut l, mut r) = (vec![0.0f32; block], vec![0.0f32; block]);
    let mut pos = 0i64;
    while out.len() < n {
        let t0 = std::time::Instant::now();
        let got = read2(p, src, pos, &mut l, &mut r);
        took.push(t0.elapsed().as_secs_f64() * 1.0e6);
        assert_eq!(got, block, "at {pos}");
        out.extend_from_slice(&l);
        pos += block as i64;
    }
    out.truncate(n);
    (out, took)
}

#[test]
fn a_uniform_stretch_is_fed_as_the_stretcher_asks_and_sounds_the_same_at_any_block() {
    // The player pushes a uniform stretch's input a hop at a time, as the stretcher asks, so a
    // 32-frame block no longer pays for a 1024-frame chunk. That leans on the stretcher's output not
    // depending on how its input was cut at a constant ratio: 32-frame reads and 512-frame reads,
    // which cut it differently, must agree to the bit.
    let src = tone(330.0, 4.0, 2);
    let n = 3 * SR as usize;
    let mut small = player(2, 1);
    small.set_ratio(1.0338, 0.0, false);
    let (a, took) = played(&mut small, &src, 32, n);
    let mut large = player(2, 1);
    large.set_ratio(1.0338, 0.0, false);
    let (b, _) = played(&mut large, &src, 512, n);
    let first = a
        .iter()
        .zip(&b)
        .position(|(x, y)| x.to_bits() != y.to_bits());
    assert_eq!(
        first, None,
        "32-frame and 512-frame reads differ first at frame {first:?}"
    );
    assert!(peak(&a) > 0.1, "the stretch is heard: peak {}", peak(&a));
    let mut sorted = took[16..].to_vec(); // past the prime
    sorted.sort_by(|x, y| x.total_cmp(y));
    let q = |p: f64| sorted[((sorted.len() - 1) as f64 * p) as usize];
    println!(
        "32-frame reads: median {:.1} us, p99 {:.1}, p99.9 {:.1}, worst {:.1}",
        q(0.5),
        q(0.99),
        q(0.999),
        q(1.0)
    );
}

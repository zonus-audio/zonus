//! `ShifterBank` and `DryDelay`: the C++ has no unit test of its own for them; the pitch devices'
//! `Tests_RtSafety` sweep (QUALITY moved Low to High during playback allocates nothing and the host
//! is told High's latency) is held here at bank level, with the dry delay's alignment.

use zonus_stretch::{DryDelay, Quality, ShifterBank, SpectralShifter};

use crate::count_allocations;
use crate::signals::{BLOCK, SR, best_lag, chirp};

#[test]
fn the_choice_runs_short_to_long() {
    let got: Vec<Quality> = (-1..4).map(ShifterBank::quality_for_choice).collect();
    println!("choices -1..=3 -> {got:?}");
    assert_eq!(
        got,
        [
            Quality::Low,
            Quality::Low,
            Quality::Medium,
            Quality::Standard,
            Quality::Standard
        ]
    );
}

#[test]
fn a_quality_switch_allocates_nothing_and_carries_its_latency() {
    let mut bank = ShifterBank::default();
    assert_eq!(bank.latency_samples(), 0, "zero before prepare");
    bank.prepare(SR, 2, 2, Quality::Low, BLOCK);
    let high = {
        let mut s = SpectralShifter::new();
        s.prepare(SR, 1, Quality::Standard, BLOCK);
        s.latency_samples()
    };

    let mut voice = vec![0.0f32; BLOCK];
    let mut left = vec![0.0f32; BLOCK];
    let mut right = vec![0.0f32; BLOCK];
    let mut changes = Vec::new();
    let mut allocations = 0;
    // Thirty-two blocks, the choice swept from Low to High as an automation lane would.
    for k in 0..32usize {
        for (i, v) in voice.iter_mut().enumerate() {
            *v = (((k * BLOCK + i) as f32) * 0.03).sin() * 0.5;
        }
        left.copy_from_slice(&voice);
        right.copy_from_slice(&voice);
        let quality = ShifterBank::quality_for_choice((k * 3 / 32) as i32);
        let mut changed = false;
        allocations += count_allocations(|| {
            if bank.select(quality) {
                changed = true;
                for v in 0..bank.num_voices() {
                    bank.voice(v).set_semitones(v as f32 * 7.0);
                }
            }
            for v in 0..bank.num_voices() {
                bank.voice(v).process_mono(&mut voice);
            }
            bank.delay_dry(&mut [&mut left[..], &mut right[..]], BLOCK);
        });
        if changed {
            changes.push((k, quality, bank.latency_samples()));
        }
    }
    println!(
        "changes (block, quality, latency): {changes:?}; allocations {allocations}; High's latency {high}"
    );
    assert_eq!(allocations, 0, "the sweep allocates nothing");
    assert_eq!(changes.len(), 2, "two changes: Low -> Medium -> High");
    assert_eq!(
        bank.latency_samples(),
        high,
        "the host is told High's latency"
    );
    assert_eq!(bank.selected(), Some(Quality::Standard));
    assert!(
        !bank.select(Quality::Standard),
        "selecting the selected one is no change"
    );
}

#[test]
fn the_dry_waits_exactly_as_long_as_the_wet() {
    for q in Quality::ALL {
        let mut bank = ShifterBank::default();
        bank.prepare(SR, 1, 1, q, BLOCK);
        let input = chirp(SR, 200.0, 2000.0, 3.0, 0.5);
        let mut wet = input.clone();
        let mut dry = input.clone();
        for (w, d) in wet.chunks_mut(BLOCK).zip(dry.chunks_mut(BLOCK)) {
            let n = w.len();
            bank.voice(0).process_mono(w);
            bank.delay_dry(&mut [d], n);
        }
        let latency = bank.latency_samples();
        let wet_lag = best_lag(&input, &wet, latency * 2);
        let dry_lag = best_lag(&input, &dry, latency * 2);
        println!("{q:?}: latency {latency}, wet delayed {wet_lag}, dry delayed {dry_lag}");
        assert_eq!(wet_lag, latency);
        assert_eq!(dry_lag, latency);
    }
}

#[test]
fn the_dry_delay_is_whole_samples_and_clamped() {
    let mut d = DryDelay::default();
    d.prepare(100, 1);
    d.set_delay(250);
    let clamped = d.delay_samples();
    d.set_delay(37);
    let mut x = vec![0.0f32; 64];
    x[3] = 1.0;
    let mut y = x.clone();
    d.process(&mut [&mut y[..]], 64);
    let at = y.iter().position(|&v| v == 1.0);
    println!(
        "a delay of 250 in a line of 100 is {clamped}; an impulse at 3 delayed 37 arrives at {at:?}"
    );
    assert_eq!(clamped, 100);
    assert_eq!(at, Some(40));
}

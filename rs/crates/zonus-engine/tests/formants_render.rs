//! Preserve Formants changes what is rendered (C++ `Tests_ClipTranspose.cpp`, "formants are a
//! decision, not a default"): a clip transposed by seven semitones, built from its boxes the way the
//! app builds it and played block by block, sounds different with the flag on than off.

use std::cell::RefCell;
use std::rc::Rc;

use zonus_engine::stretch_cache::StretchCache;

use crate::stretch_fixture::{build, play};

/// The 7-semitone transpose of the fixture's 440 Hz tone (no time stretch), formants `on` or not.
fn rendered(name: &str, formants: bool) -> Vec<f32> {
    let (mut p, t, c) = crate::stretch_fixture::project(name);
    p.set_clip_stretch_ratio(c, 1.0);
    p.set_clip_transpose(c, 7.0);
    p.set_clip_preserve_formants(c, formants);
    let cache = Rc::new(RefCell::new(StretchCache::default()));
    let mut tracks = build(&mut p, &cache, false);
    let track = tracks.iter_mut().find(|x| x.box_id() == t).unwrap();
    assert!(
        cache.borrow().entry(c).is_some_and(|e| e.buffer.is_some()),
        "a transposed clip at ratio 1 is still rendered offline"
    );
    play(track)
}

/// Pitch in Hz from rising zero crossings over the middle half (the tone is a single sine).
fn hz(audio: &[f32]) -> f64 {
    let (a, b) = (audio.len() / 4, audio.len() * 3 / 4);
    let n = (a + 1..b)
        .filter(|&i| audio[i - 1] <= 0.0 && audio[i] > 0.0)
        .count();
    n as f64 * crate::stretch_fixture::SR / (b - a) as f64
}

#[test]
fn preserve_formants_changes_the_rendered_samples() {
    let (off, on) = (
        rendered("formants-off", false),
        rendered("formants-on", true),
    );
    assert_eq!(off.len(), on.len(), "same length");
    let mut max = 0.0f32;
    let mut sum = 0.0f64;
    for (a, b) in off.iter().zip(&on) {
        let d = (a - b).abs();
        max = max.max(d);
        sum += (d * d) as f64;
    }
    let (hz_off, hz_on) = (hz(&off), hz(&on));
    println!("pitch off {hz_off:.1} Hz, on {hz_on:.1} Hz");
    assert!(
        (hz_off - hz_on).abs() < 5.0,
        "the pitch is where it was: off {hz_off:.1} Hz, on {hz_on:.1} Hz"
    );
    let rms = (sum / off.len() as f64).sqrt();
    println!(
        "formants off vs on, {} samples: max |difference| = {max:.6}, rms = {rms:.6}",
        off.len()
    );
    assert!(
        max > 1.0e-4,
        "the flag reaches the stretcher: max |difference| {max}, rms {rms} (threshold 1e-4)"
    );
}

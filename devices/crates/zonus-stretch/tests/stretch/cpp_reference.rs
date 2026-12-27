//! Against the frozen C++ engine's own output, when there is one to compare with: set
//! `ZONUS_STRETCH_CPP_DIR` to a directory of dumps made by a harness that runs the C++
//! `SpectralShifter` (compiled as the bundle compiles it) over the same signals — one
//! `<kind>_q<quality>_<source Hz, 2 decimals>_<semitones, signed, 2 decimals>_f<formants>.f32` per case, mono
//! float32, 2.5 s at 48 kHz in blocks of 256. Without it, the test says so and passes.
//!
//! Per case it prints the difference from the C++ (dB below the C++ output's level, after the
//! vocoder has settled), both pitch readings and both levels: the class B criteria seen side by side.

use std::path::Path;

use zonus_stretch::Quality;

use crate::signals::{
    SR, cents_text, make, measure_fundamental, measure_hz, rms, run, saw, settled, sine,
};

fn read_f32(path: &Path) -> Option<Vec<f32>> {
    let bytes = std::fs::read(path).ok()?;
    Some(
        bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect(),
    )
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-30).log10()
}

#[test]
fn the_output_beside_the_cpp_engines() {
    let Ok(dir) = std::env::var("ZONUS_STRETCH_CPP_DIR") else {
        println!("ZONUS_STRETCH_CPP_DIR is not set: nothing to compare with");
        return;
    };
    let dir = Path::new(&dir);

    let mut cases: Vec<(&str, Quality, f64, f32, bool)> = Vec::new();
    for q in [Quality::Standard, Quality::Medium, Quality::Low] {
        for src in [82.41, 110.0, 220.0, 440.0] {
            for st in [-12.0, -5.0, 7.0, 12.0] {
                cases.push(("saw", q, src, st, false));
            }
        }
    }
    for q in [Quality::Standard, Quality::Medium, Quality::Low] {
        cases.push(("saw", q, 220.0, 7.0, true));
    }
    for q in [Quality::Standard, Quality::Medium, Quality::Low] {
        cases.push(("sine", q, 220.0, 7.0, false));
    }
    // The C++ test's own tables.
    for kind in ["sine", "saw"] {
        for q in [Quality::Standard, Quality::Medium, Quality::Low] {
            for src in [82.0, 110.0, 220.0, 440.0] {
                for st in [-12.0, -0.25, 7.0, 12.0] {
                    cases.push((kind, q, src, st, false));
                }
            }
        }
    }

    let mut worst_null = f64::NEG_INFINITY;
    let mut worst_level = 0.0f64;
    let mut compared = 0;
    for (kind, q, src, st, formants) in cases {
        let name = format!(
            "{kind}_q{}_{src:.2}_{st:+.2}_f{}.f32",
            q as usize, formants as u8
        );
        let Some(cpp) = read_f32(&dir.join(&name)) else {
            println!("{name}: no dump");
            continue;
        };
        let input = if kind == "saw" {
            saw(SR, src, 2.5, 0.5)
        } else {
            sine(SR, src, 2.5, 0.5)
        };
        let mut s = make(SR, st, q);
        s.set_preserve_formants(formants);
        let ours = run(&mut s, &input);
        assert_eq!(ours.len(), cpp.len(), "{name}: the lengths match");
        assert!(
            ours.iter().all(|x| x.is_finite()),
            "{name}: no NaN or infinity"
        );

        let from = settled(&s, SR);
        let diff: Vec<f32> = ours.iter().zip(&cpp).map(|(a, b)| a - b).collect();
        let level_cpp = rms(&cpp, from, cpp.len());
        let level_ours = rms(&ours, from, ours.len());
        let null = db(rms(&diff, from, diff.len()) / level_cpp);
        let level_delta = db(level_ours / level_cpp);
        let want = src * 2f64.powf(st as f64 / 12.0);
        let (got_cpp, got_ours) = if kind == "saw" {
            (
                measure_fundamental(&cpp, SR, from, from + SR as usize),
                measure_fundamental(&ours, SR, from, from + SR as usize),
            )
        } else {
            (
                measure_hz(&cpp, SR, from, from + SR as usize),
                measure_hz(&ours, SR, from, from + SR as usize),
            )
        };
        println!(
            "{name:32} null {null:7.1} dB   level C++ {:6.2} dB, ours {:+.3} dB   pitch C++ {:>7} ours {:>7}",
            db(level_cpp),
            level_delta,
            cents_text(got_cpp, want),
            cents_text(got_ours, want),
        );
        if null > -40.0 {
            // Where it parted: the null in each 100 ms, from the start.
            let seg = (SR / 10.0) as usize;
            let trace: Vec<String> = (0..diff.len() / seg)
                .map(|k| {
                    let (a, b) = (k * seg, (k + 1) * seg);
                    format!("{:.0}", db(rms(&diff, a, b) / rms(&cpp, a, b).max(1e-12)))
                })
                .collect();
            println!("    per 100 ms: {}", trace.join(" "));
        }
        worst_null = worst_null.max(null);
        worst_level = worst_level.max(level_delta.abs());
        compared += 1;
    }
    println!(
        "{compared} cases: worst null {worst_null:.1} dB, worst level difference {worst_level:.3} dB"
    );
}

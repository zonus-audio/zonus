//! Randomise and mutate: new sounds within musical limits, to start from rather than to keep.
//! `mutate` nudges a patch by `force` (0..1); `randomise` is a mutate that may also change the
//! algorithm. What stays put on purpose: the output level, the voice mode, the effects' mixes and
//! the controller settings, which are about how it is played and not what it sounds like.

use super::lfo::Rng;
use super::params::{self as p, PARAMS};

/// What may be nudged: the sound's own parameters, by name of their group.
fn is_sound_parameter(index: usize) -> bool {
    if (p::OP_FIRST..p::LEGACY_COUNT).contains(&index) {
        return true;
    }
    matches!(index, p::FEEDBACK | p::ALGO)
        || (p::PITCH_EG..p::PITCH_EG + 8).contains(&index)
        || (p::OP1_WAVE..p::OP1_WAVE + 6).contains(&index)
}

/// `values` nudged by `force`: each sound parameter moves by a random part of its range, scaled by the
/// force; ratios (coarse) stay on whole numbers and the operators keep their rank (a carrier stays
/// audible). With `change_algorithm` a high force may also pick another algorithm.
pub fn mutate(values: &[f64], force: f64, change_algorithm: bool, seed: u32) -> Vec<(usize, f64)> {
    let mut rng = Rng::new(seed);
    let force = force.clamp(0.0, 1.0);
    let mut out = Vec::new();
    for (i, spec) in PARAMS.iter().enumerate() {
        if !is_sound_parameter(i) || (i == p::ALGO && !change_algorithm) {
            continue;
        }
        let span = spec.max - spec.min;
        // The operators' output levels and the envelope levels move gently: a patch that was
        // playable stays playable. Rates, ratios and the rest move by the full force.
        let gentle = (p::OP_FIRST..p::LEGACY_COUNT).contains(&i)
            && matches!((i - p::OP_FIRST) % p::OP_STRIDE, p::LEVEL | 5 | 7 | 9 | 11);
        let amount =
            f64::from(rng.next_bipolar()) * force * span * if gentle { 0.15 } else { 0.35 };
        let moved = if i == p::ALGO && force > 0.5 && f64::from(rng.next_bipolar()) > 0.0 {
            f64::from(rng.next_bipolar()).abs() * 31.0 + 1.0
        } else {
            values[i] + amount
        };
        let value = spec.sanitise(moved);
        if value != values[i] {
            out.push((i, value));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Vec<f64> {
        PARAMS.iter().map(|s| s.default).collect()
    }

    #[test]
    fn no_force_changes_nothing_and_a_force_changes_the_sound_only() {
        let base = defaults();
        assert!(mutate(&base, 0.0, false, 1).is_empty());
        let changed = mutate(&base, 0.6, false, 7);
        assert!(changed.len() > 20, "{} parameters moved", changed.len());
        for (i, v) in &changed {
            assert!(
                is_sound_parameter(*i),
                "{} is not part of the sound",
                PARAMS[*i].key
            );
            assert!(
                (PARAMS[*i].min..=PARAMS[*i].max).contains(v),
                "{} = {v}",
                PARAMS[*i].key
            );
            assert!(*i != p::ALGO && *i != p::OUTPUT && *i != p::MODE && *i != p::CHORUS_MIX);
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_sound_and_another_gives_another() {
        let base = defaults();
        assert_eq!(mutate(&base, 0.5, true, 3), mutate(&base, 0.5, true, 3));
        assert_ne!(mutate(&base, 0.5, true, 3), mutate(&base, 0.5, true, 4));
    }

    #[test]
    fn more_force_moves_further() {
        let base = defaults();
        let spread = |force: f64| -> f64 {
            mutate(&base, force, false, 11)
                .iter()
                .map(|(i, v)| ((v - base[*i]) / (PARAMS[*i].max - PARAMS[*i].min)).abs())
                .sum()
        };
        assert!(spread(0.9) > 2.0 * spread(0.2));
    }
}

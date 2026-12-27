//! Dragging an envelope's points on its graph: where each of the four points sits, and what a drag
//! of one means in rate and level. The drawing is the real generator's (`trace_envelope`); the points
//! are placed from the same time law the span uses (`envelope_span_seconds`), which is exact for the
//! straight segments and close for the attack, which decelerates.
//!
//! A point is where a stage ends: the first three on the way up and down to the sustain, the fourth
//! at the end of the release, which begins where the key comes up.

use super::core::LOG_MAX;
use super::envelope::{EnvelopeParams, attenuation_for_level, full_sweep_seconds};

/// A stage's full sweep at `rate`, its time multiplier `time` applied.
fn sweep(rate: i32, time: f64) -> f64 {
    full_sweep_seconds(rate) * time
}

/// A point as fractions of the picture: `x` 0..1 left to right, `loud` 0..1 bottom to top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub loud: f32,
}

/// What the picture is drawn to: the whole span in seconds, the speed multiplier of key rate
/// scaling, the operator's ceiling and where the key comes up.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub span_seconds: f64,
    pub speed: f64,
    pub ceiling: i32,
    pub release_at: f64,
}

/// How many points the drawn trace has: the picture runs the generator at this many samples over its
/// span, which is the sample rate an attack's deceleration was measured at.
pub const TRACE_POINTS: f64 = 320.0;

/// How loud a stage level is, 0..1.
fn loudness(level: i32, ceiling: i32) -> f32 {
    let attenuation = if level <= 0 {
        LOG_MAX
    } else {
        (attenuation_for_level(level) + ceiling).clamp(0, LOG_MAX)
    };
    1.0 - attenuation as f32 / LOG_MAX as f32
}

/// The attenuation of a stage's target: silence for level 0, else the level's taper under the
/// operator's ceiling.
fn target_attenuation(level: i32, ceiling: i32) -> i32 {
    if level <= 0 {
        LOG_MAX
    } else {
        (attenuation_for_level(level) + ceiling).clamp(0, LOG_MAX)
    }
}

/// How long the real generator takes to run a segment from level `from` to `to` at `rate`. A segment
/// towards silence is a straight line in the log domain: its share of the full range times the
/// full sweep. One towards loud decelerates: its derived coefficient crosses the whole range in the
/// sweep, so it covers this distance in the logarithm of the ratio of distances. `time` is the
/// stage's time multiplier (`EnvelopeParams::time`).
fn segment_seconds(rate: i32, time: f64, from: i32, to: i32, frame: &Frame) -> f64 {
    let sweep = sweep(rate, time) / frame.speed;
    let (a, b) = (
        f64::from(target_attenuation(from, frame.ceiling)),
        f64::from(target_attenuation(to, frame.ceiling)),
    );
    let range = f64::from(LOG_MAX);
    let distance = (a - b).abs();
    if distance <= 0.0 {
        return 0.0;
    }
    if b > a {
        return sweep * distance / range;
    }
    let window = (range / (sweep * TRACE_POINTS / frame.span_seconds)).max(1.0);
    sweep * (distance / window).max(2.0).ln() / (range / window).max(2.0).ln()
}

/// The four points of `eg` in `frame`.
pub fn points(eg: &EnvelopeParams, frame: &Frame) -> [Point; 4] {
    let mut out = [Point { x: 0.0, loud: 0.0 }; 4];
    let mut time = 0.0;
    let mut from = 0;
    for s in 0..3 {
        time += segment_seconds(eg.rate[s], eg.time[s], from, eg.level[s], frame);
        from = eg.level[s];
        out[s] = Point {
            x: (time / frame.span_seconds) as f32,
            loud: loudness(eg.level[s], frame.ceiling),
        };
    }
    let release = segment_seconds(eg.rate[3], eg.time[3], eg.level[2], eg.level[3], frame);
    out[3] = Point {
        x: (frame.release_at + release / frame.span_seconds) as f32,
        loud: loudness(eg.level[3], frame.ceiling),
    };
    out
}

/// The level whose point sits at loudness `loud`.
pub fn level_for_loudness(loud: f32, ceiling: i32) -> i32 {
    (0..=99)
        .min_by(|a, b| {
            (loudness(*a, ceiling) - loud)
                .abs()
                .total_cmp(&(loudness(*b, ceiling) - loud).abs())
        })
        .unwrap_or(0)
}

/// The rate at which a segment from `from` to `to` takes `seconds` (the nearest of the hundred),
/// at the stage's time multiplier `time`.
fn rate_for_seconds(seconds: f64, time: f64, from: i32, to: i32, frame: &Frame) -> i32 {
    if from == to || seconds <= 0.0 {
        return 99;
    }
    (0..=99)
        .min_by(|a, b| {
            (segment_seconds(*a, time, from, to, frame) - seconds)
                .abs()
                .total_cmp(&(segment_seconds(*b, time, from, to, frame) - seconds).abs())
        })
        .unwrap_or(99)
}

/// What dragging point `stage` to (`x`, `loud`) sets: the stage's new rate and level.
pub fn drag(stage: usize, x: f32, loud: f32, eg: &EnvelopeParams, frame: &Frame) -> (i32, i32) {
    let level = level_for_loudness(loud, frame.ceiling);
    let pts = points(eg, frame);
    // The segment's duration is how far the point is from where the segment began.
    let began = match stage {
        0 => 0.0,
        3 => frame.release_at as f32,
        s => pts[s - 1].x,
    };
    let seconds = f64::from(x - began).max(0.0) * frame.span_seconds;
    let from = match stage {
        0 => 0,
        s => eg.level[s - 1],
    };
    (
        rate_for_seconds(seconds, eg.time[stage], from, level, frame),
        level,
    )
}

/// What dragging point `stage` to (`x`, `loud`) makes of `eg`, the other points staying where they
/// are in `frame`: the stage's new rate and level, and the segment after it a new rate so the next
/// point keeps its time. A rate is a speed, so a new level alone would move the next point (its
/// segment now has a different distance to cover at the same speed).
pub fn drag_keeping(
    stage: usize,
    x: f32,
    loud: f32,
    eg: &EnvelopeParams,
    frame: &Frame,
) -> EnvelopeParams {
    let (rate, level) = drag(stage, x, loud, eg, frame);
    let mut out = *eg;
    out.rate[stage] = rate;
    out.level[stage] = level;
    let next = stage + 1;
    if next < 4 {
        let before = points(eg, frame);
        let now = points(&out, frame);
        // The release begins where the key comes up, whatever the stages before it did.
        let begins = if next == 3 {
            frame.release_at
        } else {
            f64::from(now[stage].x)
        };
        let seconds = (f64::from(before[next].x) - begins).max(0.0) * frame.span_seconds;
        out.rate[next] = rate_for_seconds(seconds, eg.time[next], level, eg.level[next], frame);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        Frame {
            span_seconds: 2.0,
            speed: 1.0,
            ceiling: 0,
            release_at: 0.66,
        }
    }

    fn envelope() -> EnvelopeParams {
        EnvelopeParams {
            rate: [80, 60, 45, 50],
            level: [99, 70, 50, 0],
            ..EnvelopeParams::default()
        }
    }

    #[test]
    fn dragging_a_point_leaves_the_others_where_they_are() {
        let (eg, f) = (envelope(), frame());
        let before = points(&eg, &f);
        for (stage, dx, dloud) in [
            (0, 0.03, -0.1),
            (1, 0.05, -0.15),
            (1, -0.04, 0.1),
            (2, 0.04, -0.2),
        ] {
            let p = before[stage];
            let out = drag_keeping(stage, p.x + dx, p.loud + dloud, &eg, &f);
            let after = points(&out, &f);
            println!("stage {stage}: {before:?}\n      -> {after:?}");
            for other in (0..4).filter(|o| *o != stage) {
                assert!(
                    (after[other].x - before[other].x).abs() < 0.02
                        && (after[other].loud - before[other].loud).abs() < 1e-6,
                    "stage {stage} moved point {other}: {:?} -> {:?}",
                    before[other],
                    after[other]
                );
            }
            assert!(
                (after[stage].x - (p.x + dx)).abs() < 0.03,
                "the dragged point follows"
            );
        }
    }

    #[test]
    fn a_stretched_attack_and_release_move_their_points_and_a_drag_still_lands_where_it_is() {
        let f = frame();
        let plain = points(&envelope(), &f);
        let eg = EnvelopeParams {
            time: [2.0, 1.0, 1.0, 0.5],
            ..envelope()
        };
        let p = points(&eg, &f);
        println!("plain {plain:?}\nstretched {p:?}");
        assert!(p[0].x > plain[0].x * 1.5, "a doubled attack ends later");
        let release = |q: &[Point; 4]| q[3].x - 0.66;
        assert!(
            (release(&p) - release(&plain) * 0.5).abs() < 1e-3,
            "a halved release takes half as long: {} vs {}",
            release(&p),
            release(&plain)
        );
        for stage in [0, 3] {
            let (rate, _) = drag(stage, p[stage].x, p[stage].loud, &eg, &f);
            assert!(
                (rate - eg.rate[stage]).abs() <= 1,
                "stage {stage}: rate {rate}, was {}",
                eg.rate[stage]
            );
        }
    }

    #[test]
    fn the_points_run_left_to_right_and_sit_at_their_levels() {
        let p = points(&envelope(), &frame());
        assert!(
            p[0].x < p[1].x && p[1].x < p[2].x,
            "the first three are in time order: {p:?}"
        );
        assert!(p[3].x > 0.66, "the release ends after the key came up");
        assert!(
            p[0].loud > p[1].loud && p[1].loud > p[2].loud && p[3].loud < 0.02,
            "99, 70, 50 and 0: loud to silent"
        );
    }

    #[test]
    fn dragging_a_point_to_where_it_is_sets_what_it_already_is() {
        let (eg, f) = (envelope(), frame());
        let p = points(&eg, &f);
        for stage in 0..4 {
            let (rate, level) = drag(stage, p[stage].x, p[stage].loud, &eg, &f);
            println!(
                "stage {stage}: rate {rate} (was {}), level {level} (was {})",
                eg.rate[stage], eg.level[stage]
            );
            assert!((rate - eg.rate[stage]).abs() <= 1, "rate of stage {stage}");
            assert!(
                (level - eg.level[stage]).abs() <= 1,
                "level of stage {stage}"
            );
        }
    }

    #[test]
    fn dragging_right_slows_a_segment_and_dragging_up_raises_its_level() {
        let (eg, f) = (envelope(), frame());
        let p = points(&eg, &f);
        let (slower, _) = drag(1, p[1].x + 0.1, p[1].loud, &eg, &f);
        let (faster, _) = drag(1, p[1].x - 0.05, p[1].loud, &eg, &f);
        assert!(
            slower < eg.rate[1] && faster > eg.rate[1],
            "{slower} < {} < {faster}",
            eg.rate[1]
        );
        let (_, higher) = drag(1, p[1].x, p[1].loud + 0.1, &eg, &f);
        assert!(higher > eg.level[1]);
        // A point can be dragged to either edge of the picture without leaving the dials' ranges.
        for (x, loud) in [(-1.0, -1.0), (5.0, 2.0)] {
            let (rate, level) = drag(2, x, loud, &eg, &f);
            assert!((0..=99).contains(&rate) && (0..=99).contains(&level));
        }
    }
}

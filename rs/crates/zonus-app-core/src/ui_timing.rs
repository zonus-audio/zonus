//! A stopwatch for the message thread, silent unless asked for (the C++ `app/UiTiming`).
//! `ZONUS_UI_TIME=1` turns it on. It AGGREGATES: one line per name per second with the count, the
//! average, the worst and how many crossed the threshold -- a line per slow call made a trace
//! nobody could read. Each name is aggregated on its own once-a-second budget.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
struct Stat {
    last_print: f64,
    calls: u32,
    slow: u32,
    total: f64,
    worst: f64,
}

/// The aggregation, with the clock and the output handed in so it can be tested.
#[derive(Debug, Default)]
pub struct UiTimings {
    stats: HashMap<&'static str, Stat>,
    worst_text: HashMap<&'static str, String>,
}

fn one(v: f64) -> String {
    format!("{v:.1}")
}

impl UiTimings {
    fn due(s: &mut Stat, now: f64) -> bool {
        if s.last_print <= 0.0 {
            s.last_print = now;
        }
        now - s.last_print >= 1000.0
    }

    /// A call of `what` took `ms`; a summary line when the second is up.
    pub fn time(
        &mut self,
        what: &'static str,
        ms: f64,
        threshold_ms: f64,
        now: f64,
    ) -> Option<String> {
        let s = self.stats.entry(what).or_default();
        s.calls += 1;
        s.total += ms;
        s.worst = s.worst.max(ms);
        if ms >= threshold_ms {
            s.slow += 1;
        }
        Self::due(s, now).then(|| {
            let line = format!(
                "[ui] {what}: {} calls, avg {} ms, worst {} ({} over {threshold_ms:.0} ms)",
                s.calls,
                one(s.total / f64::from(s.calls)),
                one(s.worst),
                s.slow
            );
            *s = Stat {
                last_print: now,
                ..Default::default()
            };
            line
        })
    }

    /// A number worth seeing beside the times, on the same once-a-second budget.
    pub fn note(&mut self, what: &'static str, text: &str, now: f64) -> Option<String> {
        let s = self.stats.entry(what).or_default();
        if now - s.last_print < 1000.0 && s.last_print > 0.0 {
            return None;
        }
        s.last_print = now;
        Some(format!("[ui] {what}: {text}"))
    }

    /// A measured number rather than a duration, aggregated the same way: two numbers taken at one
    /// tick separate a coarse follow from a blocked thread.
    pub fn sample(
        &mut self,
        what: &'static str,
        value: f64,
        unit: &str,
        now: f64,
    ) -> Option<String> {
        let s = self.stats.entry(what).or_default();
        s.calls += 1;
        s.total += value;
        s.worst = s.worst.max(value);
        Self::due(s, now).then(|| {
            let line = format!(
                "[ui] {what}: {} samples, avg {} {unit}, worst {} {unit}",
                s.calls,
                one(s.total / f64::from(s.calls)),
                one(s.worst)
            );
            *s = Stat {
                last_print: now,
                ..Default::default()
            };
            line
        })
    }

    /// The breakdown of the WORST call in the window, not of whichever came last: an average of
    /// 167 ms once came with a breakdown that added up to 17.
    pub fn worst_note(
        &mut self,
        what: &'static str,
        value: f64,
        text: &str,
        unit: &str,
        now: f64,
    ) -> Option<String> {
        let s = self.stats.entry(what).or_default();
        if s.last_print <= 0.0 {
            s.last_print = now;
        }
        s.calls += 1;
        if value > s.worst {
            s.worst = value;
            self.worst_text.insert(what, text.to_string());
        }
        (now - s.last_print >= 1000.0).then(|| {
            let line = format!(
                "[ui] {what}: worst of {} was {} {unit} -- {}",
                s.calls,
                one(s.worst),
                self.worst_text.remove(what).unwrap_or_default()
            );
            *s = Stat {
                last_print: now,
                ..Default::default()
            };
            line
        })
    }
}

/// Read once: the environment is walked, and this sits in a paint.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ZONUS_UI_TIME").is_some_and(|v| !v.is_empty()))
}

fn now_ms() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

thread_local! {
    static TIMINGS: RefCell<UiTimings> = RefCell::new(UiTimings::default());
}

fn emit(line: Option<String>) {
    if let Some(l) = line {
        eprintln!("{l}");
    }
}

/// Times the scope it lives in, when enabled.
pub struct ScopedUiTimer {
    what: &'static str,
    threshold_ms: f64,
    start: f64,
}

impl ScopedUiTimer {
    pub fn new(what: &'static str, threshold_ms: f64) -> Self {
        Self {
            what,
            threshold_ms,
            start: if enabled() { now_ms() } else { 0.0 },
        }
    }
}

impl Drop for ScopedUiTimer {
    fn drop(&mut self) {
        if enabled() {
            let now = now_ms();
            emit(
                TIMINGS.with_borrow_mut(|t| {
                    t.time(self.what, now - self.start, self.threshold_ms, now)
                }),
            );
        }
    }
}

pub fn note(what: &'static str, text: &str) {
    if enabled() {
        emit(TIMINGS.with_borrow_mut(|t| t.note(what, text, now_ms())));
    }
}

pub fn sample(what: &'static str, value: f64, unit: &str) {
    if enabled() {
        emit(TIMINGS.with_borrow_mut(|t| t.sample(what, value, unit, now_ms())));
    }
}

pub fn worst_note(what: &'static str, value: f64, text: &str, unit: &str) {
    if enabled() {
        emit(TIMINGS.with_borrow_mut(|t| t.worst_note(what, value, text, unit, now_ms())));
    }
}

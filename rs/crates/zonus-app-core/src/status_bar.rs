//! What the main window's status bar says (C++ `StatusBar`): the read-outs on the left -- the
//! selected track, the sample rate, the buffer and the CPU load --, and on the right a report that
//! stays a few seconds, the local agent endpoint, a macro being recorded, and the work running in
//! the background.
//!
//! A report goes at the first refresh after it expires; the app asks to be woken then
//! (`StatusBar::expires`) rather than run a timer of its own.

use std::time::{Duration, Instant};

/// How long a report stays (C++ `showMessage`'s default).
pub const MESSAGE_TIME: Duration = Duration::from_secs(6);

/// The read-outs' facts; None where there is nothing to say ("-").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readouts {
    pub track: Option<String>,
    /// The engine runs without an audio device: said in place of the rate and the buffer.
    pub unheard: bool,
    pub rate: Option<f64>,
    pub buffer: Option<u32>,
    /// 0..1 of the block's time the audio callback took.
    pub cpu: Option<f32>,
}

impl Readouts {
    /// "Track: Vox       SR: 48000 Hz       Buffer: 512       CPU: 3%", or
    /// "Track: Vox       No audio device       CPU: 3%".
    pub fn text(&self) -> String {
        let dash = || "-".to_string();
        let gap = "       ";
        let rate = (self.rate.filter(|r| *r > 0.0))
            .map_or_else(dash, |r| format!("{} Hz", r.round() as i64));
        let buffer = (self.buffer.filter(|b| *b > 0)).map_or_else(dash, |b| b.to_string());
        let device = if self.unheard {
            "No audio device".to_string()
        } else {
            format!("SR: {rate}{gap}Buffer: {buffer}")
        };
        format!(
            "Track: {}{gap}{device}{gap}CPU: {}",
            self.track.clone().unwrap_or_else(dash),
            self.cpu.map_or_else(dash, cpu_percent),
        )
    }
}

/// How often the CPU load shown is read again: faster, its last digit only flickers.
pub const CPU_INTERVAL: Duration = Duration::from_millis(500);

/// The callback's load as the status bar and the toolbar's CPU read-out say it: "3%", always three
/// digits wide, so nothing moves from 9 to 10 or from 99 to 100. The missing digits are figure
/// spaces, each as wide as a tabular digit.
pub fn cpu_percent(load: f32) -> String {
    let digits = ((load * 100.0).round() as i64).to_string();
    let blank = "\u{2007}".repeat(3usize.saturating_sub(digits.len()));
    format!("{blank}{digits}%")
}

/// The CPU load as it is shown: the engine's, read again every [`CPU_INTERVAL`].
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuReadout {
    shown: Option<f32>,
    read: Option<Instant>,
}

impl CpuReadout {
    /// `load` is the engine's now, None when it does not run: taken when the reading shown is
    /// old enough, and at once when the engine started or stopped.
    pub fn follow(&mut self, load: Option<f32>, now: Instant) {
        let due = self.read.is_none_or(|at| now >= at + CPU_INTERVAL);
        if due || load.is_some() != self.shown.is_some() {
            self.shown = load;
            self.read = Some(now);
        }
    }

    pub fn load(&self) -> Option<f32> {
        self.shown
    }

    /// When to read again, while the engine runs.
    pub fn next(&self) -> Option<Instant> {
        self.shown.and(self.read).map(|at| at + CPU_INTERVAL)
    }
}

/// The background work shown: a count and how far the work in hand is (None: not known).
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub label: String,
    pub fraction: Option<f64>,
}

fn clips(n: usize) -> String {
    format!("{n} {}", if n == 1 { "clip" } else { "clips" })
}

/// The work to show, or none: stretches first, because they change what is HEARD and the analysis
/// only what is seen. Analysis put off by playback says so, or a view that stopped filling in reads
/// as a fault.
pub fn work(
    stretches: usize,
    stretch_fraction: Option<f64>,
    analysis: usize,
    analysis_paused: bool,
    analysis_fraction: f64,
) -> Option<Work> {
    if stretches > 0 {
        return Some(Work {
            label: clips(stretches),
            fraction: stretch_fraction,
        });
    }
    (analysis > 0).then(|| Work {
        label: if analysis_paused {
            "Analysis paused".into()
        } else {
            format!("Analysing {}", clips(analysis))
        },
        fraction: Some(analysis_fraction),
    })
}

/// "Recording macro: 3 steps".
pub fn macro_text(steps: usize) -> String {
    format!(
        "Recording macro: {steps} {}",
        if steps == 1 { "step" } else { "steps" }
    )
}

/// How long after its last call an agent counts as active. The endpoint takes one connection per
/// call, so there is no lasting connection to watch; an MCP client between two tool calls is still
/// working with the project.
pub const AGENT_ACTIVE_TIME: Duration = Duration::from_secs(120);

/// The local agent endpoint as the bar shows it while it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentStatus {
    /// An authenticated call arrived within `AGENT_ACTIVE_TIME`.
    pub active: bool,
    /// Autonomous mode: undoable deletions run without a confirmation.
    pub autonomous: bool,
}

impl AgentStatus {
    /// "Agent endpoint on", "Agent active", each with " · deletions allowed" in autonomous mode.
    pub fn text(&self) -> String {
        let state = if self.active {
            "Agent active"
        } else {
            "Agent endpoint on"
        };
        if self.autonomous {
            format!("{state} \u{b7} deletions allowed")
        } else {
            state.to_string()
        }
    }

    /// Whether a call at `last_call` keeps the agent active at `now`.
    pub fn is_active(last_call: Option<Instant>, now: Instant) -> bool {
        last_call.is_some_and(|at| now < at + AGENT_ACTIVE_TIME)
    }

    /// When an agent seen at `last_call` stops counting as active: the app's next wake.
    pub fn expires(last_call: Option<Instant>, now: Instant) -> Option<Instant> {
        last_call
            .map(|at| at + AGENT_ACTIVE_TIME)
            .filter(|until| now < *until)
    }
}

/// Everything the bar draws now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatusScene {
    pub readouts: String,
    pub message: Option<String>,
    /// A macro being recorded: the indicator's words.
    pub recording: Option<String>,
    /// The local agent endpoint while it is on.
    pub agent: Option<AgentStatus>,
    pub work: Option<Work>,
}

/// The report the bar holds, until it expires.
#[derive(Clone, Debug, Default)]
pub struct StatusBar {
    message: Option<(String, Instant)>,
}

impl StatusBar {
    /// `text` shown from `now` for `MESSAGE_TIME`, in place of any earlier report.
    pub fn show_message(&mut self, text: &str, now: Instant) {
        self.message = Some((text.to_string(), now + MESSAGE_TIME));
    }

    /// The report shown at `now`, if it has not expired.
    pub fn message(&self, now: Instant) -> Option<&str> {
        (self.message.as_ref())
            .filter(|(_, until)| now < *until)
            .map(|(t, _)| t.as_str())
    }

    /// When the report goes: the app's next wake while one is shown.
    pub fn expires(&self, now: Instant) -> Option<Instant> {
        (self.message.as_ref())
            .map(|(_, until)| *until)
            .filter(|until| now < *until)
    }

    pub fn scene(
        &self,
        now: Instant,
        readouts: &Readouts,
        macro_steps: Option<usize>,
        agent: Option<AgentStatus>,
        work: Option<Work>,
    ) -> StatusScene {
        StatusScene {
            readouts: readouts.text(),
            message: self.message(now).map(str::to_string),
            recording: macro_steps.map(macro_text),
            agent,
            work,
        }
    }
}

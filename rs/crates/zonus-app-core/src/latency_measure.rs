//! The Measure Latency dialog (the C++ `LatencyMeasureComponent`), without its widgets: a cable
//! from an output of the main device to an input (its own, or a satellite's), a chirp played and
//! captured by the engine (lane A2's calibration), and the round trip found. What the driver
//! reports for that path is taken off, and the rest is the offset the recordings are moved by.
//!
//! The engine measures on the audio thread; the app asks for the result now and then while the
//! dialog says it is measuring ([`LatencyMeasure::POLL_MS`]), and gives up after
//! [`LatencyMeasure::TIMEOUT_POLLS`] asks (a device that stopped).

use zonus_engine::latency_calibrator::CalibrationResult;

use crate::audio_settings::AudioSettings;

/// One input channel the cable may come back on, in the combined space.
#[derive(Clone, Debug, PartialEq)]
pub struct InputChoice {
    /// "3: In 3" as the picker lists it.
    pub label: String,
    /// The device owning it.
    pub device: String,
    /// The latency the driver (and a satellite's bridge) reports for it, in samples.
    pub baseline: i64,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Ready,
    Measuring { polls: u32 },
    Measured { residual: i64, in_device: String },
    Applied,
}

/// What the app does for the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureRequest {
    /// Play the chirp on output `out`, capture combined input `input`.
    Start { out: usize, input: usize },
    /// Give up a run (the device stopped, the dialog closed).
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LatencyMeasure {
    pub device: String,
    pub sample_rate: f64,
    pub outputs: Vec<String>,
    pub inputs: Vec<InputChoice>,
    /// The driver's reported output latency of the main device, in samples.
    pub output_latency: i64,
    pub out: usize,
    pub input: usize,
    pub status: String,
    state: State,
}

impl LatencyMeasure {
    /// How often the app asks for the result while measuring.
    pub const POLL_MS: u64 = 50;
    /// A run finishes in about a second; after this many asks it is given up.
    pub const TIMEOUT_POLLS: u32 = 80;
    pub const SIZE: (f32, f32) = (470.0, 320.0);
    pub const TITLE: &'static str = "Measure Latency";

    /// The dialog for the main device `device` at `sample_rate`, its output channel names, the
    /// combined inputs and the reported output latency.
    pub fn new(
        device: &str,
        sample_rate: f64,
        output_names: &[String],
        inputs: Vec<InputChoice>,
        output_latency: i64,
    ) -> Self {
        let mut me = Self {
            device: device.to_string(),
            sample_rate,
            outputs: output_names
                .iter()
                .enumerate()
                .map(|(i, n)| format!("{}: {n}", i + 1))
                .collect(),
            inputs,
            output_latency,
            out: 0,
            input: 0,
            status: String::new(),
            state: State::Ready,
        };
        me.status = if me.ready() {
            "Ready.".into()
        } else {
            "The main device must expose both inputs and outputs to measure.".into()
        };
        me
    }

    /// What the dialog asks of the person.
    pub fn instruction(&self) -> String {
        format!(
            "Patch an output to an input with a cable (a loopback) on \"{}\", pick the two \
             channels, then Measure. Keep the output at a moderate level.",
            self.device
        )
    }

    fn ready(&self) -> bool {
        !self.outputs.is_empty() && !self.inputs.is_empty() && self.sample_rate > 0.0
    }

    pub fn measuring(&self) -> bool {
        matches!(self.state, State::Measuring { .. })
    }

    pub fn can_measure(&self) -> bool {
        self.ready() && !self.measuring()
    }

    pub fn can_apply(&self) -> bool {
        matches!(self.state, State::Measured { .. })
    }

    /// Measure pressed: what to start, or None when it cannot.
    pub fn measure(&mut self) -> Option<MeasureRequest> {
        if !self.can_measure() {
            return None;
        }
        self.state = State::Measuring { polls: 0 };
        self.status = "Measuring - playing a chirp and capturing the loopback...".into();
        Some(MeasureRequest::Start {
            out: self.out,
            input: self.input,
        })
    }

    /// The engine refused to start.
    pub fn refused(&mut self, why: &str) {
        self.state = State::Ready;
        self.status = why.to_string();
    }

    /// One ask for the result came back empty; Cancel once the run has taken too long.
    pub fn nothing_yet(&mut self) -> Option<MeasureRequest> {
        let State::Measuring { polls } = &mut self.state else {
            return None;
        };
        *polls += 1;
        if *polls > Self::TIMEOUT_POLLS {
            self.state = State::Ready;
            self.status = "Timed out - is the audio device running?".into();
            return Some(MeasureRequest::Cancel);
        }
        None
    }

    fn ms(&self, samples: i64) -> String {
        let ms = if self.sample_rate > 0.0 {
            samples as f64 * 1000.0 / self.sample_rate
        } else {
            0.0
        };
        format!("{ms:.2}")
    }

    /// The engine's answer (C++ `timerCallback`).
    pub fn result(&mut self, r: &CalibrationResult) {
        if !self.measuring() {
            return;
        }
        let confidence = (r.confidence * 100.0).round() as i32;
        if !r.ok() {
            self.state = State::Ready;
            self.status = format!(
                "No clear loopback detected (confidence {confidence}%).\n\
                 Check the cable, and that the output level is audible on the input."
            );
            return;
        }
        let input = self.inputs.get(self.input);
        let reported = self.output_latency + input.map_or(0, |i| i.baseline);
        let round_trip = r.latency_samples;
        let residual = round_trip - reported;
        self.status = format!(
            "Round-trip: {round_trip} smp ({} ms), confidence {confidence}%.\n\
             Reported out + input path: {reported} smp ({} ms).\n\
             Offset to apply: {residual} smp ({} ms).",
            self.ms(round_trip),
            self.ms(reported),
            self.ms(residual)
        );
        // The input's device is remembered now, so a change of the picker cannot mis-target Apply.
        self.state = State::Measured {
            residual,
            in_device: input.map(|i| i.device.clone()).unwrap_or_default(),
        };
    }

    /// Apply offset: the loopback measures the output and the input together and cannot split
    /// them, so the whole residual goes on the OUTPUT device and the input device's offset is
    /// zeroed; recording then sums to the measured round trip (C++ `applyResult`). True when the
    /// settings changed.
    pub fn apply(&mut self, settings: &mut AudioSettings) -> bool {
        let State::Measured {
            residual,
            in_device,
        } = &self.state
        else {
            return false;
        };
        let residual = *residual;
        settings.set_output_latency_offset_for(&self.device, residual as i32);
        if !in_device.is_empty() {
            settings.set_input_latency_offset_for(&in_device.clone(), 0);
        }
        self.status = format!(
            "Applied: \"{}\" output latency offset = {residual} smp. You can re-measure or close.",
            self.device
        );
        self.state = State::Applied;
        true
    }
}

//! The engine's side of the multi-clock bridge and of latency calibration (the satellite and
//! calibration parts of the C++ `AudioEngine`): the satellites' channels appended after the master
//! device's inputs, master outputs past the device's own handed to the satellite outputs, and the
//! measurement run that plays a chirp and captures it back. The streams themselves are
//! `device_pool.rs`; the chirp and the correlation `latency_calibrator.rs`.

use zonus_io_api::{AudioBackend, DeviceId, ProcessContext};

use crate::device_pool::SatelliteInfo;
use crate::engine::Engine;
use crate::latency_calibrator::{CalibrationResult, LatencyCalibrator};
use crate::live_callback::{Command, EngineHandle};

/// The chirp's length.
const CALIBRATION_REFERENCE: usize = 4096;

/// One measurement in flight: the chirp out, one second of capture in.
pub struct CalibrationRun {
    reference: Vec<f32>,
    capture: Vec<f32>,
    play_pos: usize,
    capture_pos: usize,
    out_channel: usize,
    /// A COMBINED input index, so an input on a satellite works too: a cable across a split pair.
    in_channel: usize,
    /// Which start it is, so a cancelled run coming back late answers for nothing.
    pub(crate) id: u64,
}

impl Engine {
    /// Audio thread: the satellites' channels after the device's `primary` inputs; the count of
    /// inputs the block has.
    pub(crate) fn pull_satellites(&mut self, primary: usize, n: usize) -> usize {
        let extra = match self.sat_in.as_deref_mut() {
            Some(s) => s.pull(&mut self.live_in, primary, n),
            None => 0,
        };
        self.live_in_count = primary + extra;
        self.live_in_count
    }

    /// Audio thread: hand what the routing put past the device's outputs to the satellites.
    pub(crate) fn push_satellites(&mut self, n: usize) {
        if let Some(s) = self.sat_out.as_deref_mut() {
            s.push(&self.sat_out_buf, n);
        }
    }

    /// Audio thread, before the render: a measurement in flight plays the chirp on its output and
    /// captures its input, and the render does not run (the transport does not move). The finished
    /// run is returned to be handed back. True when this block was the measurement's.
    pub(crate) fn calibrate(
        &mut self,
        ctx: &mut ProcessContext<'_>,
        n: usize,
    ) -> (bool, Option<Box<CalibrationRun>>) {
        let Some(run) = self.calibration.as_deref_mut() else {
            return (false, None);
        };
        ctx.clear_outputs();
        if run.out_channel < ctx.output_count() {
            let out = ctx.output(run.out_channel);
            for (i, o) in out[..n].iter_mut().enumerate() {
                *o = run.reference.get(run.play_pos + i).copied().unwrap_or(0.0);
            }
        }
        run.play_pos += n;
        let have_in = run.in_channel < self.live_in_count;
        let room = run.capture.len() - run.capture_pos;
        let k = n.min(room);
        let dst = &mut run.capture[run.capture_pos..run.capture_pos + k];
        if have_in {
            dst.copy_from_slice(&self.live_in.channel(run.in_channel)[..k]);
        } else {
            dst.fill(0.0);
        }
        run.capture_pos += k;
        let done = run.capture_pos >= run.capture.len();
        (true, if done { self.calibration.take() } else { None })
    }
}

impl EngineHandle {
    /// (Re)open the satellite inputs on `backend` (each with its buffer size, 0 for the device's
    /// default) and hand them to the audio thread. The devices that would not open, with why.
    pub fn open_satellite_inputs(
        &mut self,
        backend: &dyn AudioBackend,
        devices: &[(DeviceId, u32)],
    ) -> Result<Vec<String>, String> {
        self.pool.set_inputs(devices);
        self.reopen_satellites(backend)
    }

    /// (Re)open the satellite outputs; as `open_satellite_inputs`. Master output channels from the
    /// device's own count up reach them, in the order they are given.
    pub fn open_satellite_outputs(
        &mut self,
        backend: &dyn AudioBackend,
        devices: &[(DeviceId, u32)],
    ) -> Result<Vec<String>, String> {
        self.pool.set_outputs(devices);
        self.reopen_satellites(backend)
    }

    /// Every satellite opened again from both lists: a device in both runs as one duplex stream.
    fn reopen_satellites(&mut self, backend: &dyn AudioBackend) -> Result<Vec<String>, String> {
        let (rate, block) = (self.shape.sample_rate(), self.shape.max_frames());
        let (ins, outs, errors) = self.pool.open(backend, rate, block);
        self.send(Command::SatelliteInputs(ins))?;
        self.send(Command::SatelliteOutputs(outs))?;
        Ok(errors)
    }

    pub fn satellite_inputs(&self) -> impl Iterator<Item = &SatelliteInfo> {
        self.pool.inputs()
    }
    pub fn satellite_outputs(&self) -> impl Iterator<Item = &SatelliteInfo> {
        self.pool.outputs()
    }

    /// Every input a track can name: the device's, then the satellites'.
    pub fn total_inputs(&self) -> usize {
        self.shape.inputs() + self.pool.input_channels()
    }

    /// The input latency of combined input `channel`, before any manual offset: the device's
    /// figure, or the satellite's (its own plus the bridge's).
    pub fn input_latency_for(&self, channel: usize) -> i64 {
        let primary = self.shape.inputs();
        if channel < primary {
            return i64::from(self.shape.input_latency());
        }
        self.pool
            .input_for_channel(channel - primary)
            .map_or(0, |s| s.latency)
    }

    /// The satellite device combined input `channel` comes from, by name; None for the main
    /// device's own channels.
    pub fn satellite_input_name(&self, channel: usize) -> Option<&str> {
        let primary = self.shape.inputs();
        (channel >= primary)
            .then(|| self.pool.input_for_channel(channel - primary))
            .flatten()
            .map(|s| s.name.as_str())
    }

    /// Play the reference chirp on device output `out_channel` and capture combined input
    /// `in_channel` for a second; the result arrives with `latency_calibration_result`.
    pub fn start_latency_calibration(
        &mut self,
        out_channel: usize,
        in_channel: usize,
    ) -> Result<(), String> {
        if self.calibrator.is_some() {
            return Err("A latency measurement is already running.".into());
        }
        let rate = self.shape.sample_rate();
        if rate <= 0.0 {
            return Err("No valid sample rate for calibration.".into());
        }
        let cal = LatencyCalibrator::new(rate, CALIBRATION_REFERENCE);
        self.next_calibration_id += 1;
        let id = self.next_calibration_id;
        let run = CalibrationRun {
            id,
            reference: cal.reference().to_vec(),
            capture: vec![0.0; (rate.round() as usize).max(1)],
            play_pos: 0,
            capture_pos: 0,
            out_channel,
            in_channel,
        };
        self.send(Command::Calibrate(Box::new(run)))?;
        self.calibrator = Some(cal);
        self.calibration_id = Some(id);
        self.calibration_returned = None;
        Ok(())
    }

    /// Give up the measurement (C++ `cancelLatencyCalibration`: the dialog closed mid-run, or a
    /// device that stopped calling back): the next can start at once. The audio thread stops the
    /// chirp and the capture at its next block, and the run it hands back is dropped. Message
    /// thread.
    pub fn cancel_latency_calibration(&mut self) {
        self.calibrator = None;
        self.calibration_id = None;
        self.calibration_returned = None;
        // A full queue keeps the run going to its end; it is dropped all the same when it returns.
        let _ = self.send(Command::CancelCalibration);
    }

    pub fn is_calibrating(&self) -> bool {
        self.calibrator.is_some()
    }

    /// The measurement, once the audio thread has finished it (None until then): the round trip
    /// over lags up to half a second, -1 when nothing matched with confidence.
    pub fn latency_calibration_result(&mut self) -> Option<CalibrationResult> {
        self.collect();
        let run = self.calibration_returned.take()?;
        let cal = self.calibrator.take()?;
        self.calibration_id = None;
        let m = cal.reference().len();
        let max_lag = run
            .capture
            .len()
            .saturating_sub(m)
            .min((cal.sample_rate() * 0.5).round() as usize);
        Some(cal.estimate(&run.capture, max_lag, 0.30))
    }
}

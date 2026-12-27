//! The multi-clock bridge (the C++ `engine/AudioDevicePool`): extra ("satellite") devices, each on
//! its own clock, joined to the master device's channels.
//!
//! The master device drives the render. A satellite INPUT runs its own stream whose callback only
//! writes its input into a ring; on every master block the engine drains that ring, resamples it to
//! the master rate at a ratio the drift controller keeps nudging (so a second ring, on the master
//! side, holds near two master blocks), and appends its channels after the master's -- a track's
//! input bus can name any device's channel by one index. A satellite OUTPUT is the mirror: the
//! master pushes master-rate audio into a feed ring, and the satellite's own callback resamples it
//! to its clock and plays it.
//!
//! `DevicePool` opens and keeps the streams on the message thread; the master's halves
//! (`SatelliteInputs`, `SatelliteOutputs`) go to the audio thread through the engine's command ring.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use zonus_io_api::{
    ActiveConfig, AudioBackend, AudioCallback, AudioStream, DeviceId, ProcessContext, StreamConfig,
};
use zonus_media::resample::Resampler;

use crate::audio_ring::{RingReader, RingWriter, audio_ring};
use crate::buffer::AudioBuffer;
use crate::drift::DriftController;
use crate::live::MAX_IO_CHANNELS;
use crate::rt_guard::RtScope;

/// Frames each bridging ring holds, as C++'s.
pub const RING_FRAMES: usize = 32768;
/// The most input frames converted in one go.
const BRIDGE_MAX: usize = 8192;

/// One direction of conversion: a ring in, the resampler, and a ring out that the drift
/// controller holds near its target. Both halves of the output ring are on the converting thread.
struct Converter {
    from: RingReader,
    resampler: Resampler,
    drift: DriftController,
    to_w: RingWriter,
    to_r: RingReader,
    scratch_in: AudioBuffer,
    scratch_out: AudioBuffer,
    nominal: f64,
    /// The output ring's fill after each block, for the message thread to watch.
    fill: Arc<AtomicUsize>,
}

impl Converter {
    fn new(from: RingReader, nominal: f64, target_fill: usize) -> Self {
        let ch = from.channels();
        let (to_w, to_r) = audio_ring(ch, RING_FRAMES);
        let out_cap = (BRIDGE_MAX as f64 * nominal * 1.2).ceil() as usize + 1024;
        Self {
            from,
            resampler: Resampler::new(ch, BRIDGE_MAX, nominal),
            drift: DriftController::new(target_fill),
            to_w,
            to_r,
            scratch_in: AudioBuffer::new(ch, BRIDGE_MAX),
            scratch_out: AudioBuffer::new(ch, out_cap),
            nominal,
            fill: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Everything that arrived, converted into the output ring.
    fn convert(&mut self) {
        let k = self.from.ready().min(BRIDGE_MAX);
        if k == 0 {
            return;
        }
        let ch = self.from.channels();
        {
            let mut views: [&mut [f32]; MAX_IO_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
            for (v, c) in views.iter_mut().zip(self.scratch_in.channels_mut()) {
                *v = &mut c[..k];
            }
            self.from.read(&mut views[..ch], k);
        }
        // This side PRODUCES the output ring, so the consumer-oriented correction is inverted.
        let ratio = self.nominal * (2.0 - self.drift.update(self.to_r.ready()));
        let mut ins: [&[f32]; MAX_IO_CHANNELS] = [&[]; MAX_IO_CHANNELS];
        for (v, c) in ins.iter_mut().zip(self.scratch_in.channels()) {
            *v = &c[..k];
        }
        let (a, b) = (&ins[..ch], &mut self.scratch_out);
        let mut outs: [&mut [f32]; MAX_IO_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
        for (v, c) in outs.iter_mut().zip(b.channels_mut()) {
            *v = &mut c[..];
        }
        let (written, _) = self.resampler.process(ratio, a, &mut outs[..ch]);
        let mut done: [&[f32]; MAX_IO_CHANNELS] = [&[]; MAX_IO_CHANNELS];
        for (v, c) in done.iter_mut().zip(self.scratch_out.channels()) {
            *v = &c[..written];
        }
        self.to_w.write(&done[..ch], written);
    }

    /// The converter's delay in output frames: the drift target plus the filter's.
    fn latency(&self) -> i64 {
        self.drift.target() as i64 + self.resampler.latency_frames().round() as i64
    }
}

/// A satellite's own callback: its input into the ring, the master's feed converted to its clock
/// out, or both on one duplex stream (a device named in both lists).
struct SatelliteCallback {
    input: Option<RingWriter>,
    output: Option<OutputHalf>,
}

/// The output side: the converter and the block it plays from.
struct OutputHalf {
    conv: Converter,
    play: AudioBuffer,
}

impl AudioCallback for SatelliteCallback {
    fn prepare(&mut self, config: &ActiveConfig) {
        if let Some(o) = &mut self.output {
            let ch = o.conv.from.channels();
            o.play = AudioBuffer::new(ch, config.max_frames as usize);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) {
        let _rt = RtScope::enter();
        let n = ctx.frames();
        if let Some(ring) = &mut self.input {
            let mut ins: [&[f32]; MAX_IO_CHANNELS] = [&[]; MAX_IO_CHANNELS];
            let k = ctx.input_count().min(MAX_IO_CHANNELS);
            for (c, v) in ins.iter_mut().enumerate().take(k) {
                *v = ctx.input(c);
            }
            ring.write(&ins[..k], n);
        }
        ctx.clear_outputs();
        let Some(o) = &mut self.output else {
            return;
        };
        o.conv.convert();
        let n = n.min(o.play.num_samples());
        let ch = o.play.num_channels().min(ctx.output_count());
        let got = {
            let mut views: [&mut [f32]; MAX_IO_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
            for (v, c) in views.iter_mut().zip(o.play.channels_mut()) {
                *v = &mut c[..n];
            }
            o.conv.to_r.read(&mut views[..ch], n)
        };
        o.conv.fill.store(o.conv.to_r.ready(), Ordering::Relaxed);
        for c in 0..ch {
            ctx.output(c)[..got].copy_from_slice(&o.play.channel(c)[..got]);
        }
    }
}

/// The master side of the satellite inputs, owned by the audio thread.
#[derive(Default)]
pub struct SatelliteInputs {
    sats: Vec<Converter>,
    channels: usize,
}

impl SatelliteInputs {
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Audio thread: every satellite's channels, `n` frames at the master rate, into `dst` from
    /// channel `first` on, in the order they were opened; an underrun is silence. The channels
    /// written.
    pub(crate) fn pull(&mut self, dst: &mut AudioBuffer, first: usize, n: usize) -> usize {
        let mut at = first;
        for s in &mut self.sats {
            s.convert();
            let ch = s.to_r.channels();
            let end = (at + ch).min(dst.num_channels());
            let chans = &mut dst.channels_mut()[at..end];
            let mut views: [&mut [f32]; MAX_IO_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
            for (v, c) in views.iter_mut().zip(chans.iter_mut()) {
                *v = &mut c[..n];
            }
            let k = end - at;
            let got = s.to_r.read(&mut views[..k], n);
            for v in &mut views[..k] {
                v[got..].fill(0.0);
            }
            s.fill.store(s.to_r.ready(), Ordering::Relaxed);
            at = end;
        }
        at - first
    }
}

/// The master side of the satellite outputs, owned by the audio thread.
#[derive(Default)]
pub struct SatelliteOutputs {
    feeds: Vec<RingWriter>,
    channels: usize,
}

impl SatelliteOutputs {
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Audio thread: master-rate output for every satellite, its channels taken from `src` in the
    /// order they were opened.
    pub(crate) fn push(&mut self, src: &AudioBuffer, n: usize) {
        let mut at = 0;
        for f in &mut self.feeds {
            let ch = f.channels();
            let mut views: [&[f32]; MAX_IO_CHANNELS] = [&[]; MAX_IO_CHANNELS];
            for (k, v) in views.iter_mut().enumerate().take(ch) {
                if at + k < src.num_channels() {
                    *v = &src.channel(at + k)[..n];
                }
            }
            // A channel past the source's is silence: the ring writes a missing slice as zeros.
            let have = (src.num_channels().saturating_sub(at)).min(ch);
            f.write(&views[..have], n);
            at += ch;
        }
    }
}

/// What the message thread knows of an open satellite.
#[derive(Clone, Debug)]
pub struct SatelliteInfo {
    pub device: DeviceId,
    pub name: String,
    pub channels: usize,
    /// For an input: the device's reported input latency plus the bridge's, in master frames.
    pub latency: i64,
    fill: Arc<AtomicUsize>,
}

impl SatelliteInfo {
    /// How many converted frames wait in the bridge after the last block; the drift controller
    /// holds it near two master blocks.
    pub fn bridge_fill(&self) -> usize {
        self.fill.load(Ordering::Relaxed)
    }
}

/// The satellites' streams, kept on the message thread, and the two lists they were opened from.
#[derive(Default)]
pub struct DevicePool {
    inputs: Vec<SatelliteInfo>,
    outputs: Vec<SatelliteInfo>,
    /// One per device: a device in both lists has one duplex stream.
    streams: Vec<Box<dyn AudioStream>>,
    wanted_inputs: Vec<(DeviceId, u32)>,
    wanted_outputs: Vec<(DeviceId, u32)>,
}

fn device_info(
    backend: &dyn AudioBackend,
    id: &DeviceId,
) -> Result<zonus_io_api::DeviceInfo, String> {
    backend
        .devices()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|d| &d.id == id)
        .ok_or_else(|| format!("Could not find the audio device {}", id.0))
}

impl DevicePool {
    /// The satellite inputs from now on: each device at its own default rate and the buffer size
    /// given (0 for its default). Open them with `open`.
    pub fn set_inputs(&mut self, devices: &[(DeviceId, u32)]) {
        self.wanted_inputs = devices.to_vec();
    }

    /// The satellite outputs from now on; as `set_inputs`.
    pub fn set_outputs(&mut self, devices: &[(DeviceId, u32)]) {
        self.wanted_outputs = devices.to_vec();
    }

    /// (Re)open every satellite for a master at `master_rate` with blocks of `master_block`: one
    /// stream per device, duplex for a device in both lists (as C++'s pool opened it once -- a
    /// second stream on it is refused as busy). The old streams stop first, for the same reason. A
    /// device that does not open is left out, as C++ did; its error is in the list. Returns the
    /// master's halves for the engine. Slow: message thread.
    pub fn open(
        &mut self,
        backend: &dyn AudioBackend,
        master_rate: f64,
        master_block: usize,
    ) -> (Box<SatelliteInputs>, Box<SatelliteOutputs>, Vec<String>) {
        self.streams.clear(); // the old streams stop here
        self.inputs.clear();
        self.outputs.clear();
        let mut ins = SatelliteInputs::default();
        let mut outs = SatelliteOutputs::default();
        let mut errors = Vec::new();
        // Each device once, in the order it is first named; its halves kept for the lists' order.
        let mut devices: Vec<DeviceId> = Vec::new();
        for (id, _) in self.wanted_inputs.iter().chain(&self.wanted_outputs) {
            if !devices.contains(id) {
                devices.push(id.clone());
            }
        }
        let buffer_of = |id: &DeviceId| {
            let named = |l: &[(DeviceId, u32)]| l.iter().find(|(d, _)| d == id).map(|(_, b)| *b);
            named(&self.wanted_inputs)
                .or_else(|| named(&self.wanted_outputs))
                .unwrap_or(0)
        };
        let mut halves = Vec::new();
        for id in devices {
            let want_in = self.wanted_inputs.iter().any(|(d, _)| *d == id);
            let want_out = self.wanted_outputs.iter().any(|(d, _)| *d == id);
            match open_device(
                backend,
                &id,
                buffer_of(&id),
                want_in,
                want_out,
                master_rate,
                master_block,
            ) {
                Ok((stream, i, o)) => {
                    self.streams.push(stream);
                    halves.push((id, i, o));
                }
                Err(e) => errors.push(e),
            }
        }
        for (id, _) in &self.wanted_inputs {
            if let Some((info, conv)) = halves
                .iter_mut()
                .find(|h| h.0 == *id)
                .and_then(|h| h.1.take())
            {
                ins.channels += info.channels;
                ins.sats.push(conv);
                self.inputs.push(info);
            }
        }
        for (id, _) in &self.wanted_outputs {
            if let Some((info, feed)) = halves
                .iter_mut()
                .find(|h| h.0 == *id)
                .and_then(|h| h.2.take())
            {
                outs.channels += info.channels;
                outs.feeds.push(feed);
                self.outputs.push(info);
            }
        }
        (Box::new(ins), Box::new(outs), errors)
    }

    pub fn inputs(&self) -> impl Iterator<Item = &SatelliteInfo> {
        self.inputs.iter()
    }
    pub fn outputs(&self) -> impl Iterator<Item = &SatelliteInfo> {
        self.outputs.iter()
    }
    pub fn input_channels(&self) -> usize {
        self.inputs().map(|i| i.channels).sum()
    }
    pub fn output_channels(&self) -> usize {
        self.outputs().map(|i| i.channels).sum()
    }

    fn owner(list: &[SatelliteInfo], channel: usize) -> Option<&SatelliteInfo> {
        let mut start = 0;
        list.iter().find(|i| {
            let hit = channel < start + i.channels;
            start += i.channels;
            hit
        })
    }

    /// The satellite input owning satellite channel `channel` (0-based across the inputs).
    pub fn input_for_channel(&self, channel: usize) -> Option<&SatelliteInfo> {
        Self::owner(&self.inputs, channel)
    }
    /// The satellite output owning satellite channel `channel`.
    pub fn output_for_channel(&self, channel: usize) -> Option<&SatelliteInfo> {
        Self::owner(&self.outputs, channel)
    }
}

/// One device's stream and its input and output halves, as asked.
type Opened = (
    Box<dyn AudioStream>,
    Option<(SatelliteInfo, Converter)>,
    Option<(SatelliteInfo, RingWriter)>,
);

/// Opens `id` once with its inputs (`want_in`), its outputs (`want_out`) or both, at its default
/// rate and `buffer` (0 for its default), and starts it.
fn open_device(
    backend: &dyn AudioBackend,
    id: &DeviceId,
    buffer: u32,
    want_in: bool,
    want_out: bool,
    master_rate: f64,
    master_block: usize,
) -> Result<Opened, String> {
    let info = device_info(backend, id)?;
    let ins = if want_in {
        info.inputs.len().min(MAX_IO_CHANNELS)
    } else {
        0
    };
    let outs = if want_out {
        info.outputs.len().min(MAX_IO_CHANNELS)
    } else {
        0
    };
    if want_in && ins == 0 && !(want_out && outs > 0) {
        return Err(format!("{} has no inputs", info.name));
    }
    if want_out && outs == 0 && !(want_in && ins > 0) {
        return Err(format!("{} has no outputs", info.name));
    }
    let config = StreamConfig {
        sample_rate: info.default_sample_rate,
        buffer_frames: if buffer > 0 {
            buffer
        } else {
            info.default_buffer_frames
        },
        input_channels: (0..ins as u32).collect(),
        output_channels: (0..outs as u32).collect(),
    };
    let rate = f64::from(info.default_sample_rate);
    let target = master_block.max(1) * 2;
    let (in_ring, from_dev) = if ins > 0 {
        let (w, r) = audio_ring(ins, RING_FRAMES);
        (Some(w), Some(r))
    } else {
        (None, None)
    };
    let (feed, output) = if outs > 0 {
        let (w, r) = audio_ring(outs, RING_FRAMES);
        let half = OutputHalf {
            conv: Converter::new(r, rate / master_rate, target),
            play: AudioBuffer::default(),
        };
        (Some(w), Some(half))
    } else {
        (None, None)
    };
    let out_fill = output.as_ref().map(|o| Arc::clone(&o.conv.fill));
    let callback = SatelliteCallback {
        input: in_ring,
        output,
    };
    let mut stream = backend
        .open(id, &config, Box::new(callback))
        .map_err(|e| e.to_string())?;
    let active = stream.config();
    let input = from_dev.map(|r| {
        let conv = Converter::new(r, master_rate / f64::from(active.sample_rate), target);
        let sat = SatelliteInfo {
            device: id.clone(),
            name: info.name.clone(),
            channels: ins,
            latency: i64::from(active.latency.input_frames) + conv.latency(),
            fill: Arc::clone(&conv.fill),
        };
        (sat, conv)
    });
    let output = feed.zip(out_fill).map(|(w, fill)| {
        let sat = SatelliteInfo {
            device: id.clone(),
            name: info.name.clone(),
            channels: outs,
            latency: i64::from(active.latency.output_frames),
            fill,
        };
        (sat, w)
    });
    stream.start().map_err(|e| e.to_string())?;
    Ok((stream, input, output))
}

//! Measurements of the kept audio from an offline render. The analysis holds filter state and
//! FFT windows rather than the complete render, and never runs on the audio callback.

mod spectrum;
mod true_peak;

use std::collections::BTreeMap;
use std::ops::Range;

use zonus_agent_protocol::AnalysisReport;
use zonus_dsp::LoudnessMeter;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::engine::Engine;
use zonus_engine::offline_renderer::{BlockRender, Options, RenderSource};

use self::spectrum::Spectrum;
use self::true_peak::TruePeak;

/// Runs the same offline tap and keeps the same samples as an export. Finish or cancel the pass
/// on the engine that began it.
pub struct AnalysisRender {
    render: BlockRender,
    analysis: Analysis,
}

impl AnalysisRender {
    pub fn begin(
        engine: &mut Engine,
        options: &Options,
        source: RenderSource,
    ) -> Result<Self, String> {
        let render = BlockRender::begin(engine, options, source)?;
        match Analysis::new(engine.sample_rate(), render.channels()) {
            Ok(analysis) => Ok(Self { render, analysis }),
            Err(error) => {
                render.finish(engine);
                Err(error)
            }
        }
    }

    pub fn step(&mut self, engine: &mut Engine) -> Result<(), String> {
        let mut result = Ok(());
        self.render.step(engine, 1, |block, kept| {
            result = self.analysis.push(block, kept);
        })?;
        result
    }

    pub fn is_done(&self) -> bool {
        self.render.is_done()
    }

    pub fn finish(self, engine: &mut Engine) -> Result<AnalysisReport, String> {
        let done = self.render.is_done();
        self.render.finish(engine);
        if done {
            self.analysis.finish()
        } else {
            Err("The analysis render did not finish.".into())
        }
    }

    pub fn cancel(self, engine: &mut Engine) {
        self.render.finish(engine);
    }
}

/// Accumulate planar PCM, in order, at one sample rate and channel width.
pub struct Analysis {
    rate: f64,
    channels: usize,
    frames: u64,
    sample_peak: f64,
    energy: Vec<f64>,
    cross: f64,
    loudness: Option<Loudness>,
    true_peak: TruePeak,
    spectrum: Spectrum,
}

impl Analysis {
    pub fn new(rate: f64, channels: usize) -> Result<Self, String> {
        if !rate.is_finite() || rate <= 0.0 || channels == 0 {
            return Err(
                "Analysis requires a positive sample rate and at least one channel.".into(),
            );
        }
        Ok(Self {
            rate,
            channels,
            frames: 0,
            sample_peak: 0.0,
            energy: vec![0.0; channels],
            cross: 0.0,
            // The project describes channel widths, not surround speaker positions or LFE.
            loudness: (channels <= 2).then(|| Loudness::new(rate)),
            true_peak: TruePeak::new(channels),
            spectrum: Spectrum::new(rate, channels),
        })
    }

    pub fn push(&mut self, block: &AudioBuffer, kept: Range<usize>) -> Result<(), String> {
        if block.num_channels() != self.channels
            || kept.end > block.num_samples()
            || kept.start > kept.end
        {
            return Err("The audio block does not match the analysis format.".into());
        }
        if (0..self.channels).any(|ch| {
            block.channel(ch)[kept.clone()]
                .iter()
                .any(|sample| !sample.is_finite())
        }) {
            return Err("The render contains a non-finite audio sample.".into());
        }
        for (channel, energy) in self.energy.iter_mut().enumerate() {
            for &sample in &block.channel(channel)[kept.clone()] {
                let sample = f64::from(sample);
                self.sample_peak = self.sample_peak.max(sample.abs());
                *energy += sample * sample;
            }
        }
        if self.channels == 2 {
            self.cross += block.channel(0)[kept.clone()]
                .iter()
                .zip(&block.channel(1)[kept.clone()])
                .map(|(&left, &right)| f64::from(left) * f64::from(right))
                .sum::<f64>();
        }
        for frame in kept.clone() {
            self.true_peak
                .push((0..self.channels).map(|ch| f64::from(block.sample(ch, frame))));
        }
        if let Some(loudness) = &mut self.loudness {
            loudness.push(block, kept.clone());
        }
        self.frames += kept.len() as u64;
        self.spectrum.push(block, kept);
        Ok(())
    }

    pub fn finish(self) -> Result<AnalysisReport, String> {
        if self.frames == 0 {
            return Err("The range did not render any audio frames.".into());
        }
        let rms =
            (self.energy.iter().sum::<f64>() / self.frames as f64 / self.channels as f64).sqrt();
        let stereo_correlation = match self.energy.as_slice() {
            [left, right] if *left > 0.0 && *right > 0.0 => {
                Some((self.cross / (left.sqrt() * right.sqrt())).clamp(-1.0, 1.0))
            }
            _ => None,
        };
        Ok(AnalysisReport {
            sample_rate_hz: self.rate,
            channels: self.channels,
            frames: self.frames,
            integrated_lufs: self
                .loudness
                .as_ref()
                .and_then(|l| l.programme.integrated()),
            short_term_max_lufs: self.loudness.as_ref().and_then(|l| l.short_term_max),
            momentary_max_lufs: self.loudness.as_ref().and_then(|l| l.momentary_max),
            loudness_range_lu: self.loudness.as_ref().and_then(|l| l.short_term.range()),
            true_peak_dbtp: decibels(self.true_peak.finish().max(self.sample_peak)),
            sample_peak_dbfs: decibels(self.sample_peak),
            crest_factor_db: if rms > 0.0 {
                decibels(self.sample_peak / rms)
            } else {
                None
            },
            stereo_correlation,
            octave_bands: self.spectrum.finish(),
        })
    }
}

fn decibels(amplitude: f64) -> Option<f64> {
    (amplitude > 0.0).then(|| 20.0 * amplitude.log10())
}

struct Loudness {
    meter: LoudnessMeter,
    hop: usize,
    pending: usize,
    segments: usize,
    programme: Distribution,
    short_term: Distribution,
    momentary_max: Option<f64>,
    short_term_max: Option<f64>,
}

impl Loudness {
    fn new(rate: f64) -> Self {
        let mut meter = LoudnessMeter::new();
        meter.prepare(rate);
        let hop = ((rate * 0.1).round() as usize).max(1);
        Self {
            meter,
            hop,
            pending: hop,
            segments: 0,
            programme: Distribution::default(),
            short_term: Distribution::default(),
            momentary_max: None,
            short_term_max: None,
        }
    }

    fn push(&mut self, audio: &AudioBuffer, mut kept: Range<usize>) {
        // Read the SDK's BS.1770 K-weighted windows at every 100 ms boundary. For this
        // offline report, only complete 400 ms and 3 s windows count toward maxima and gates.
        while !kept.is_empty() {
            let count = kept.len().min(self.pending);
            let slice = kept.start..kept.start + count;
            let left = &audio.channel(0)[slice.clone()];
            let right = if audio.num_channels() == 2 {
                &audio.channel(1)[slice]
            } else {
                &[]
            };
            self.meter.process(&[left, right], count);
            self.pending -= count;
            kept.start += count;
            if self.pending == 0 {
                self.pending = self.hop;
                self.segments += 1;
                if self.segments >= 4 {
                    let level = self.meter.momentary_lufs();
                    self.programme.push(level);
                    update_max(&mut self.momentary_max, level);
                }
                if self.segments >= 30 {
                    let level = self.meter.short_term_lufs();
                    self.short_term.push(level);
                    update_max(&mut self.short_term_max, level);
                }
            }
        }
    }
}

fn update_max(current: &mut Option<f64>, level: f32) {
    if level.is_finite() && level != LoudnessMeter::SILENCE_FLOOR {
        let level = f64::from(level);
        *current = Some(current.map_or(level, |previous| previous.max(level)));
    }
}

/// A tenth-LU histogram of windows through the absolute gate. Its bins extend above full scale,
/// since an offline float render can exceed 0 dBFS.
#[derive(Default)]
struct Distribution(BTreeMap<i32, u64>);

impl Distribution {
    fn push(&mut self, level: f32) {
        if level.is_finite() && level >= -70.0 {
            *self.0.entry((level * 10.0).round() as i32).or_default() += 1;
        }
    }

    fn mean_lufs(&self, minimum: i32) -> Option<f64> {
        let mut power = 0.0;
        let mut count = 0;
        for (&bin, &weight) in self.0.range(minimum..) {
            // The common K-weighting calibration offset cancels when averaging LUFS in power.
            power += 10.0_f64.powf(f64::from(bin) / 100.0) * weight as f64;
            count += weight;
        }
        (count > 0).then(|| 10.0 * (power / count as f64).log10())
    }

    fn relative_gate(&self, offset_lu: f64) -> Option<i32> {
        self.mean_lufs(-700)
            .map(|ungated| ((ungated - offset_lu) * 10.0).ceil() as i32)
    }

    fn integrated(&self) -> Option<f64> {
        self.mean_lufs(self.relative_gate(10.0)?)
    }

    fn range(&self) -> Option<f64> {
        let gate = self.relative_gate(20.0)?;
        let last_rank = self
            .0
            .range(gate..)
            .map(|(_, &weight)| weight)
            .sum::<u64>()
            .checked_sub(1)?;
        let percentile = |p: f64| {
            let rank = (p * last_rank as f64).round() as u64 + 1;
            let mut seen = 0;
            self.0.range(gate..).find_map(|(&bin, &weight)| {
                seen += weight;
                (seen >= rank).then_some(bin)
            })
        };
        Some(f64::from(percentile(0.95)? - percentile(0.10)?) / 10.0)
    }
}

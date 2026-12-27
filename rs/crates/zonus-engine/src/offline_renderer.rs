//! A range of the timeline rendered through the engine, faster than real time (the C++
//! `engine/OfflineRenderer`). A pass can capture the master, a track output, or several stems.
//! Freeze captures one track just before its fader.
//! Both run the whole project, so folders, sends and sidechains behave as they do live, because
//! they ARE what runs live.
//!
//! It runs at the block size the engine is prepared for, always a full block (the overshoot is not
//! kept), from silence (every chain reset first), with the loop and punch off. Streamed media must
//! read blocking: the walk outruns any read-ahead. That is the SOURCES' (an offline build opens
//! its own, `StreamMedia::blocking_reads`), never the process's -- the live engine's sources keep
//! their asynchronous reads whatever renders beside them.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;
use zonus_wav::{SampleFormat, WavSpec, WavWriter};

use crate::buffer::AudioBuffer;
pub use crate::engine::RenderSource;
use crate::engine::{Engine, RenderTap};
use crate::types::SampleCount;

/// What to render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub from: SampleCount,
    /// Exclusive.
    pub to: SampleCount,
    /// Rendered past `to` and kept: a reverb is still sounding after the last clip ends.
    pub tail: SampleCount,
    /// Default tap for `begin` and `render`: -1 for the master mix, or the pre-fader freeze track.
    pub track_index: i32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            from: 0,
            to: 0,
            tail: 0,
            track_index: -1,
        }
    }
}

impl Options {
    fn source(&self) -> RenderSource {
        if self.track_index < 0 {
            RenderSource::Master
        } else {
            RenderSource::Freeze(self.track_index as usize)
        }
    }
}

impl RenderSource {
    fn channels(self, engine: &Engine) -> Result<usize, String> {
        match self {
            Self::Master => Ok(engine.width_of(-1)),
            Self::Freeze(i) | Self::Track(i) | Self::Stem(i) => {
                let track = engine
                    .tracks()
                    .get(i)
                    .ok_or("That track is not in the project any more.")?;
                if track.is_master() || track.is_vca() {
                    return Err("The requested track has no individual audio output.".into());
                }
                Ok(match self {
                    Self::Stem(_) => engine.width_of(-1),
                    _ => track.num_channels() as usize,
                })
            }
        }
    }
}

impl Engine {
    /// Every track's DSP back to silence (after an offline render, and before one).
    pub fn reset_engine_state(&mut self) {
        for t in &mut self.tracks {
            t.reset_dsp();
        }
    }
}

/// One render pass, a block at a time: validated, the transport saved and set, every chain reset;
/// then blocks into a sink; then everything put back. Every render here is one, so a render run in
/// one loop and one stepped by the app between redraws (`FileRender`, `MemoryRender`) are the same
/// audio.
struct Pass {
    from: SampleCount,
    end: SampleCount,
    start: SampleCount,
    cursor: SampleCount,
    block: usize,
    taps: Vec<RenderTap>,
    transport: std::sync::Arc<crate::transport::Transport>,
    saved: (SampleCount, bool, bool),
}

impl Pass {
    fn begin(
        engine: &mut Engine,
        opts: &Options,
        sources: &[RenderSource],
    ) -> Result<Self, String> {
        let block = engine.max_block();
        if block == 0 || engine.sample_rate() <= 0.0 {
            return Err(
                "Zonus has not started its audio engine yet, so there is no rate to render at."
                    .into(),
            );
        }
        let end = opts
            .to
            .max(opts.from)
            .checked_add(opts.tail.max(0))
            .filter(|&end| end > opts.from && end <= SampleCount::MAX - block as SampleCount)
            .ok_or("The render range is empty or outside the timeline.")?;
        if sources.len() != 1
            && sources
                .iter()
                .any(|source| matches!(source, RenderSource::Freeze(_)))
        {
            return Err("A freeze needs its own render pass.".into());
        }
        let start = if matches!(sources, [RenderSource::Freeze(_)]) {
            opts.from
        } else {
            opts.from.min(0)
        };
        if end.checked_sub(start).is_none() {
            return Err("The render range is outside the timeline.".into());
        }
        let taps = sources
            .iter()
            .map(|&source| {
                Ok(RenderTap {
                    source,
                    dest: AudioBuffer::new(source.channels(engine)?, block),
                    captured: false,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let transport = std::sync::Arc::clone(engine.transport());
        if transport.is_recording() {
            return Err("Zonus cannot render while it is recording or measuring latency.".into());
        }
        let saved = (
            transport.position(),
            transport.is_loop_enabled(),
            transport.is_punch_enabled(),
        );
        transport.stop();
        transport.set_loop_enabled(false);
        transport.set_punch_enabled(false);
        engine.reset_engine_state(); // a render starts from silence, so it is reproducible
        engine.was_playing = false;
        transport.set_position(start);
        transport.play();
        Ok(Self {
            from: opts.from,
            end,
            start,
            cursor: start,
            block,
            taps,
            transport,
            saved,
        })
    }

    fn is_done(&self) -> bool {
        self.cursor >= self.end
    }

    fn fraction(&self) -> f64 {
        (self.cursor - self.start) as f64 / (self.end - self.start) as f64
    }

    /// One block into `sink`, which takes its kept samples and says whether it could.
    fn step(
        &mut self,
        engine: &mut Engine,
        sink: &mut dyn FnMut(&[RenderTap], std::ops::Range<usize>) -> bool,
    ) -> Result<(), String> {
        for tap in &mut self.taps {
            tap.dest.clear();
        }
        engine.render_with_taps(self.block, &mut self.taps, &[]);
        if self.taps.iter().any(|tap| !tap.captured) {
            return Err("The render lost its tap on the audio; nothing was captured.".into());
        }
        let next = (self.cursor + self.block as SampleCount).min(self.end);
        let first = self.from.max(self.cursor);
        if first < next
            && !sink(
                &self.taps,
                (first - self.cursor) as usize..(next - self.cursor) as usize,
            )
        {
            return Err("Zonus could not write the rendered audio.".into());
        }
        self.cursor = next;
        Ok(())
    }

    /// The transport as it was, every chain back to silence.
    fn end(self, engine: &mut Engine) {
        self.transport.stop();
        self.transport.set_position(self.saved.0);
        self.transport.set_loop_enabled(self.saved.1);
        self.transport.set_punch_enabled(self.saved.2);
        engine.reset_engine_state();
        engine.was_playing = false;
    }
}

/// An offline pass that lends only the kept samples to the caller. It allocates a block-sized tap
/// and keeps no audio from earlier blocks. End a completed or abandoned pass with `finish`.
pub struct BlockRender {
    pass: Pass,
}

impl BlockRender {
    pub fn begin(
        engine: &mut Engine,
        opts: &Options,
        source: RenderSource,
    ) -> Result<Self, String> {
        Ok(Self {
            pass: Pass::begin(engine, opts, &[source])?,
        })
    }

    pub fn channels(&self) -> usize {
        self.pass.taps[0].dest.num_channels()
    }

    pub fn step(
        &mut self,
        engine: &mut Engine,
        max_blocks: usize,
        mut receive: impl FnMut(&AudioBuffer, std::ops::Range<usize>),
    ) -> Result<(), String> {
        for _ in 0..max_blocks {
            if self.pass.is_done() {
                break;
            }
            self.pass.step(engine, &mut |taps, kept| {
                receive(&taps[0].dest, kept);
                true
            })?;
        }
        Ok(())
    }

    pub fn is_done(&self) -> bool {
        self.pass.is_done()
    }

    pub fn finish(self, engine: &mut Engine) {
        self.pass.end(engine);
    }
}

/// A render into memory: the audio, and whether it was cancelled (then it holds what was rendered).
#[derive(Debug)]
pub struct Rendered {
    pub audio: AudioBuffer,
    pub cancelled: bool,
}

/// A render into memory as wide as what the tap reads, stepped by its caller a few blocks at a
/// time so a progress window can redraw and cancel between them (a freeze behind C++
/// `runWithProgress`). Always end it with `finish` or `cancel`: they put the transport back.
pub struct MemoryRender {
    pass: Pass,
    out: AudioBuffer,
    written: usize,
}

impl MemoryRender {
    /// Validates as every render does (a rate, a range, the track, not recording), saves and
    /// resets the transport and the DSP.
    pub fn begin(engine: &mut Engine, opts: &Options) -> Result<Self, String> {
        Self::begin_at(engine, opts, opts.source())
    }

    pub fn begin_at(
        engine: &mut Engine,
        opts: &Options,
        source: RenderSource,
    ) -> Result<Self, String> {
        let pass = Pass::begin(engine, opts, &[source])?;
        let out = AudioBuffer::new(
            pass.taps[0].dest.num_channels(),
            (pass.end - pass.from) as usize,
        );
        Ok(Self {
            pass,
            out,
            written: 0,
        })
    }

    /// Up to `max_blocks` more blocks; how much is done, 0..1. On an error the render is over:
    /// `cancel` it.
    pub fn step(&mut self, engine: &mut Engine, max_blocks: usize) -> Result<f64, String> {
        let (out, written) = (&mut self.out, &mut self.written);
        let mut sink = |taps: &[RenderTap], kept: std::ops::Range<usize>| {
            let b = &taps[0].dest;
            let n = kept.len();
            for ch in 0..out.num_channels() {
                out.channel_mut(ch)[*written..*written + n]
                    .copy_from_slice(&b.channel(ch)[kept.clone()]);
            }
            *written += n;
            true
        };
        for _ in 0..max_blocks {
            if self.pass.is_done() {
                break;
            }
            self.pass.step(engine, &mut sink)?;
        }
        Ok(self.pass.fraction())
    }

    pub fn is_done(&self) -> bool {
        self.pass.is_done()
    }

    /// The audio, the transport put back; `cancelled` when it was not finished, holding what was
    /// rendered.
    pub fn finish(self, engine: &mut Engine) -> Rendered {
        let done = self.pass.is_done();
        self.pass.end(engine);
        if done {
            return Rendered {
                audio: self.out,
                cancelled: false,
            };
        }
        let written = self.written.max(1);
        let audio = AudioBuffer::from_channels(
            (self.out.into_channels().into_iter())
                .map(|mut c| {
                    c.truncate(written);
                    c
                })
                .collect(),
        );
        Rendered {
            audio,
            cancelled: true,
        }
    }

    /// The transport put back, the audio dropped.
    pub fn cancel(self, engine: &mut Engine) {
        self.pass.end(engine);
    }
}

/// Render into memory in one go (`MemoryRender` stepped to the end): `progress` gets 0..1 and
/// returns false to cancel.
pub fn render(
    engine: &mut Engine,
    opts: &Options,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<Rendered, String> {
    let mut r = MemoryRender::begin(engine, opts)?;
    while !r.is_done() {
        match r.step(engine, 1) {
            Err(e) => {
                r.cancel(engine);
                return Err(e);
            }
            Ok(p) if !progress(p) => break,
            Ok(_) => {}
        }
    }
    Ok(r.finish(engine))
}

/// A render straight to a WAV (16, 24 or 32-bit float) as wide as the tap, stepped by its caller
/// a few blocks at a time so a progress window can redraw and cancel between them (C++
/// `ExportAudioDialog` on its `ProgressRunner`). It writes a temporary beside the target and moves
/// it into place only at `finish`: a cancelled or failed render never leaves a half file where a
/// good one was. Message thread, like the engine it renders (an offline build is not `Send`).
/// Always end it with `finish` or `cancel`: they put the transport back.
pub struct FileRender {
    pass: Pass,
    outputs: Vec<FileOutput>,
    replace: bool,
}

struct FileOutput {
    writer: WavWriter<BufWriter<std::fs::File>>,
    temp: NamedTempFile,
    path: PathBuf,
}

impl FileRender {
    pub fn begin(
        engine: &mut Engine,
        opts: &Options,
        path: &Path,
        bit_depth: u16,
    ) -> Result<Self, String> {
        Self::begin_outputs(
            engine,
            opts,
            &[(opts.source(), path.to_path_buf())],
            bit_depth,
            true,
        )
    }

    /// Write all targets from the same pass. With replacement disabled, any existing target
    /// makes the export fail and any files this render already published are removed.
    pub fn begin_outputs(
        engine: &mut Engine,
        opts: &Options,
        paths: &[(RenderSource, PathBuf)],
        bit_depth: u16,
        replace: bool,
    ) -> Result<Self, String> {
        if paths.is_empty()
            || (replace && paths.len() > 1)
            || paths
                .iter()
                .enumerate()
                .any(|(i, (_, path))| paths[..i].iter().any(|(_, previous)| previous == path))
        {
            return Err("The render needs distinct destinations.".into());
        }
        let format = match bit_depth {
            16 => SampleFormat::Int16,
            24 => SampleFormat::Int24,
            _ => SampleFormat::Float32,
        };
        let mut outputs = Vec::with_capacity(paths.len());
        let mut sources = Vec::with_capacity(paths.len());
        for (source, path) in paths {
            let spec = WavSpec {
                channels: source.channels(engine)? as u16,
                sample_rate: engine.sample_rate() as u32,
                format,
            };
            let dir = path
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            if !replace && path.symlink_metadata().is_ok() {
                return Err(format!("The file {} already exists.", path.display()));
            }
            let open_error = |error| format!("Zonus cannot write to {}: {error}", dir.display());
            let temp = tempfile::Builder::new()
                .prefix(".zonus-render-")
                .tempfile_in(dir)
                .map_err(open_error)?;
            let file = temp.reopen().map_err(open_error)?;
            let writer = WavWriter::new(BufWriter::new(file), spec, None)
                .map_err(|error| format!("Zonus cannot start the WAV: {error}"))?;
            outputs.push(FileOutput {
                writer,
                temp,
                path: path.clone(),
            });
            sources.push(*source);
        }
        let pass = Pass::begin(engine, opts, &sources)?;
        Ok(Self {
            pass,
            outputs,
            replace,
        })
    }

    /// Up to `max_blocks` more blocks. On an error, cancel to restore the transport.
    pub fn step(&mut self, engine: &mut Engine, max_blocks: usize) -> Result<f64, String> {
        let outputs = &mut self.outputs;
        let mut sink = |taps: &[RenderTap], kept: std::ops::Range<usize>| {
            for (output, tap) in outputs.iter_mut().zip(taps) {
                let b = &tap.dest;
                let views: Vec<&[f32]> = (0..b.num_channels())
                    .map(|c| &b.channel(c)[kept.clone()])
                    .collect();
                if output.writer.write_planar(&views).is_err() {
                    return false;
                }
            }
            true
        };
        for _ in 0..max_blocks {
            if self.pass.is_done() {
                break;
            }
            self.pass.step(engine, &mut sink)?;
        }
        Ok(self.pass.fraction())
    }

    pub fn is_done(&self) -> bool {
        self.pass.is_done()
    }

    /// Finalise every WAV before publishing the files.
    pub fn finish(self, engine: &mut Engine) -> Result<(), String> {
        let done = self.pass.is_done();
        self.pass.end(engine);
        if !done {
            return Err("The render was not finished.".into());
        }
        let mut finished = Vec::with_capacity(self.outputs.len());
        for FileOutput { writer, temp, path } in self.outputs {
            writer
                .finalize()
                .map_err(|error| format!("Zonus could not write the audio: {error}"))?;
            finished.push((temp, path));
        }
        let mut published = Vec::with_capacity(finished.len());
        for (temp, path) in finished {
            let result = if self.replace {
                temp.persist(&path)
            } else {
                temp.persist_noclobber(&path)
            };
            if let Err(error) = result {
                for file in published {
                    let _ = std::fs::remove_file(file);
                }
                return Err(format!(
                    "Zonus could not save {}: {}",
                    path.display(),
                    error.error
                ));
            }
            published.push(path);
        }
        Ok(())
    }

    /// Drop the temporaries and restore the transport.
    pub fn cancel(self, engine: &mut Engine) {
        self.pass.end(engine);
    }
}

/// Render straight to a WAV in one go (`FileRender` stepped to the end): `progress` gets 0..1 and
/// returns false to cancel. A cancel is Ok and writes nothing.
pub fn render_to_file(
    engine: &mut Engine,
    opts: &Options,
    path: &Path,
    bit_depth: u16,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<(), String> {
    let mut render = FileRender::begin(engine, opts, path, bit_depth)?;
    while !render.is_done() {
        let fraction = match render.step(engine, 1) {
            Ok(f) => f,
            Err(e) => {
                render.cancel(engine);
                return Err(e);
            }
        };
        if !progress(fraction) {
            render.cancel(engine);
            return Ok(());
        }
    }
    render.finish(engine)
}

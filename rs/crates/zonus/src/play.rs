//! `zonus play`: a project through the live engine on a real device, headless.

use std::path::Path;

use zonus_app_core::session::Session;
use zonus_io_api::{ActiveConfig, AudioBackend, DeviceInfo};

use crate::audio::Audio;
pub use crate::audio::pick_device;

/// A project playing on a device.
pub struct Playback {
    // Before the session: the engine lets go of the project's tracks before its files go.
    audio: Audio,
    session: Session,
    pub device: DeviceInfo,
    pub config: ActiveConfig,
    /// Where the content ends, in samples at the device's rate.
    pub end: i64,
}

/// How `zonus play` runs the engine, for measuring it as the app runs (Audio Settings' buffer,
/// Audio threads and Render ahead). The defaults are the device's buffer, one thread, no render
/// ahead, nothing measured and the mix on the device's first outputs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayOptions {
    /// The audio driver, by the name Audio Settings lists it under; the OS's preferred when none.
    pub driver: Option<String>,
    /// Frames per block; the device's own when none.
    pub buffer: Option<u32>,
    /// Threads rendering the tracks (0 Auto, as the setting); one when none.
    pub threads: Option<i32>,
    /// Render ahead, in ms (0 Off).
    pub ahead_ms: Option<i32>,
    /// The tracks, threads and devices measured, as with the Performance panel open.
    pub perf: bool,
    /// The master bus on no output: the engine renders everything and the device plays silence.
    pub silent: bool,
}

impl Playback {
    /// Opens `device` at its current rate and buffer size (so nothing changes for other
    /// applications), opens `project` at that rate, and starts the transport.
    #[cfg(test)]
    pub fn start(
        backend: &dyn AudioBackend,
        device: DeviceInfo,
        project: &Path,
    ) -> Result<Self, String> {
        Self::start_with(backend, device, project, &PlayOptions::default())
    }

    /// [`Playback::start`] as `options` say.
    pub fn start_with(
        backend: &dyn AudioBackend,
        device: DeviceInfo,
        project: &Path,
        options: &PlayOptions,
    ) -> Result<Self, String> {
        let mut session = Session::open(project)?;
        let mut audio = Audio::open(backend, device.clone(), options.buffer)?;
        audio.stream_media(zonus_app_core::ui_settings::UiSettings::default().stream_read_ahead_ms);
        if let Some(n) = options.threads {
            audio.set_render_threads(n)?;
        }
        if let Some(ms) = options.ahead_ms {
            audio.set_anticipation(ms)?;
        }
        let live = audio.handle.live();
        live.perf().set_enabled(options.perf);
        if options.silent {
            live.set_master_outputs(&[-1, -1]);
        }
        let end = audio.load(&mut session.project)?;
        audio.transport().play();
        let config = audio.config.clone().expect("an open device has a config");
        Ok(Self {
            audio,
            session,
            device,
            config,
            end,
        })
    }

    /// The transport's position, in samples.
    pub fn position(&self) -> i64 {
        self.audio.transport().position()
    }

    pub fn finished(&self) -> bool {
        self.position() >= self.end
    }

    /// The engine's figures since the last call (the Performance panel's), and every counter back
    /// to nothing.
    pub fn perf_snapshot(&self) -> zonus_engine::perf::PerfSnapshot {
        self.audio.handle.live().perf().snapshot()
    }

    /// The project's name for the track with box `id`.
    pub fn track_name(&self, id: zonus_box::Uuid) -> String {
        let project = &self.session.project;
        match project.track_box(id) {
            Some(_) => project.track_name(id),
            None => format!("{id}"),
        }
    }

    /// Reads of streamed media that found nothing in memory since the stream started.
    pub fn stream_misses(&self) -> u64 {
        self.audio.handle.stream_facts().misses
    }

    /// The blocks the device reported dropped or repeated since the stream started.
    pub fn xruns(&self) -> u64 {
        self.audio.handle.live().xruns()
    }

    /// Threads rendering the tracks, the device's own included.
    pub fn render_threads(&self) -> usize {
        self.audio.handle.render_threads()
    }

    /// Frees what the engine handed back (old tracks, finished takes). Message thread.
    pub fn collect(&mut self) {
        self.audio.collect();
    }
}

/// `zonus play --perf`'s running account: one line a second, and the whole run at the end.
#[derive(Debug, Default)]
pub struct PerfTally {
    seconds: u32,
    misses_seen: Option<u64>,
    /// Blocks of tracks rendered ahead that were not ready in time (played as silence).
    late: u64,
    xruns_seen: Option<u64>,
    xruns: u64,
    seconds_with_xruns: u32,
    worst_block_ns: u64,
    seconds_over_deadline: u32,
    deadline_ns: u64,
    block_sum_ns: u64,
    blocks: u64,
}

/// How many tracks and devices a `--perf` line names.
const TOP: usize = 5;

fn us(ns: u64) -> f64 {
    ns as f64 / 1000.0
}

impl PerfTally {
    /// The line for one second's `snap`, `xruns` the stream's count so far.
    /// The line for one second's `snap`, `xruns` the stream's count so far, `misses` the streamed
    /// reads that found nothing so far, `name_of` a track's name; below it the tracks and devices
    /// whose worst block took longest.
    pub fn second(
        &mut self,
        snap: &zonus_engine::perf::PerfSnapshot,
        xruns: u64,
        misses: u64,
        name_of: impl Fn(zonus_box::Uuid) -> String,
    ) -> String {
        let new = xruns - self.xruns_seen.unwrap_or(xruns);
        self.xruns_seen = Some(xruns);
        self.seconds += 1;
        self.xruns += new;
        self.seconds_with_xruns += u32::from(new > 0);
        self.deadline_ns = snap.deadline_ns;
        self.worst_block_ns = self.worst_block_ns.max(snap.block.worst_ns);
        self.seconds_over_deadline += u32::from(snap.block.worst_ns > snap.deadline_ns);
        self.block_sum_ns += snap.block.sum_ns;
        self.blocks += snap.block.count;
        let new_misses = misses - self.misses_seen.unwrap_or(misses);
        self.misses_seen = Some(misses);
        let mut tracks: Vec<_> = snap.tracks.iter().filter(|t| t.task.count > 0).collect();
        tracks.sort_by_key(|t| std::cmp::Reverse(t.task.worst_ns));
        let tracks: Vec<String> = tracks
            .iter()
            .take(TOP)
            .map(|t| {
                let name = if t.master {
                    "Master".to_string()
                } else {
                    name_of(t.box_id)
                };
                format!(
                    "{name:?} {:.0}/{:.0}",
                    us(t.task.average_ns()),
                    us(t.task.worst_ns)
                )
            })
            .collect();
        let mut devices: Vec<_> = snap
            .tracks
            .iter()
            .flat_map(|t| t.devices.iter())
            .filter(|d| d.process.count > 0)
            .collect();
        devices.sort_by_key(|d| std::cmp::Reverse(d.process.worst_ns));
        let devices: Vec<String> = devices
            .iter()
            .take(TOP)
            .map(|d| {
                format!(
                    "{:?} {:.0}/{:.0}",
                    d.name,
                    us(d.process.average_ns()),
                    us(d.process.worst_ns)
                )
            })
            .collect();
        let ahead = snap.tracks.iter().filter(|t| t.ahead).count();
        let late: u64 = snap.tracks.iter().map(|t| t.late).sum();
        self.late += late;
        let cpu: Vec<String> = snap
            .threads
            .iter()
            .map(|t| format!("{:.0}", us(t.cpu.worst_ns)))
            .collect();
        let threads: Vec<String> = snap
            .threads
            .iter()
            .map(|t| {
                format!(
                    "{:.0}/{:.0}{}",
                    us(t.busy.average_ns()),
                    us(t.busy.worst_ns),
                    match t.realtime {
                        zonus_engine::perf::RealtimeState::Refused => "!",
                        _ => "",
                    }
                )
            })
            .collect();
        format!(
            "xruns +{new:<3} block avg {:6.1} worst {:7.1} us (deadline {:6.1})  tracks worst {:7.1}  critical worst {:6.1}  work avg {:6.1}  threads busy avg/worst [{}]",
            us(snap.block.average_ns()),
            us(snap.block.worst_ns),
            us(snap.deadline_ns),
            us(snap.tracks_phase.worst_ns),
            us(snap.critical.worst_ns),
            us(snap.work.average_ns()),
            threads.join(" ")
        ) + &format!(
            "\n         stream misses +{new_misses}  rendered ahead {ahead} tracks, late blocks +{late}  thread cpu worst [{}]\n         tracks avg/worst: {}\n         devices avg/worst: {}",
            cpu.join(" "),
            tracks.join(", "),
            if devices.is_empty() {
                "-".to_string()
            } else {
                devices.join(", ")
            }
        )
    }

    /// The whole run in one line.
    pub fn summary(&self) -> String {
        format!(
            "summary: {} s, xruns {} in {} s, late blocks {}, block avg {:.1} us, worst {:.1} us, over the {:.1} us deadline in {} s",
            self.seconds,
            self.xruns,
            self.seconds_with_xruns,
            self.late,
            us(self.block_sum_ns.checked_div(self.blocks).unwrap_or(0)),
            us(self.worst_block_ns),
            us(self.deadline_ns),
            self.seconds_over_deadline
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Audio;

    use std::path::PathBuf;
    use zonus_io_api::DeviceId;
    use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};

    fn corpus(name: &str) -> Option<PathBuf> {
        let root = std::env::var_os("ZONUS_ORACLE_ROOT")
            .map(PathBuf::from)
            .or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .ancestors()
                    .map(|d| d.join("zonus-oracle-corpus-4"))
                    .find(|d| d.is_dir())
            })?;
        let p = root.join("2026-10-19").join(name);
        p.is_dir().then_some(p)
    }

    fn fake() -> FakeAudioBackend {
        let mut speakers = FakeDevice::interface("speakers", 0, 2);
        speakers.info.is_default_output = true;
        FakeAudioBackend::new(vec![FakeDevice::interface("mic", 1, 0), speakers])
    }

    #[test]
    fn the_default_output_is_picked_and_a_named_device_must_exist() {
        let backend = fake();
        assert_eq!(pick_device(&backend, None).unwrap().id.0, "speakers");
        let err = pick_device(&backend, Some(&DeviceId("nope".into()))).unwrap_err();
        assert!(err.contains("nope"), "{err}");
    }

    #[test]
    fn a_project_plays_to_its_end_on_the_device() {
        let Some(project) = corpus("audio-plain.zproj") else {
            println!("SKIPPED: no oracle corpus");
            return;
        };
        let backend = fake();
        let device = pick_device(&backend, None).unwrap();
        let mut play = Playback::start(&backend, device, &project).unwrap();
        let block = play.config.max_frames as usize;
        let blocks = (play.end as usize).div_ceil(block) + 1;
        assert_eq!(backend.pump(&play.device.id, blocks), blocks);
        play.collect();
        let out = backend.take_output(&play.device.id, 0);
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        println!(
            "{} at {} Hz, block {}: end {} samples, position {}, {} samples out, peak {peak}",
            project.display(),
            play.config.sample_rate,
            block,
            play.end,
            play.position(),
            out.len()
        );
        assert!(play.end > 0, "the project has content");
        assert!(play.finished(), "the transport reached the end");
        assert!(peak > 0.01, "audio reached the device: peak {peak}");
    }

    #[test]
    fn a_missing_project_says_which() {
        let backend = fake();
        let device = pick_device(&backend, None).unwrap();
        let err = Playback::start(&backend, device, Path::new("/nonexistent/x.zproj"))
            .err()
            .unwrap();
        assert!(err.contains("/nonexistent/x.zproj"), "{err}");
    }

    /// The 44.1 kHz project on the 48 kHz device: what streams from the media folder, converted a
    /// window at a time, sounds as what is read whole and converted at once. This engine's sources
    /// read blocking (`StreamMedia::blocking_reads`), as the device here runs faster than any
    /// read-ahead -- theirs alone, so nothing else in the process is touched.
    #[test]
    fn a_project_at_another_rate_streams_as_it_plays_from_ram() {
        let Some(project) = corpus("audio-plain-44k.zproj") else {
            println!("SKIPPED: no oracle corpus");
            return;
        };
        let render = |streamed: bool| {
            let backend = fake();
            let device = pick_device(&backend, None).unwrap();
            let mut audio = Audio::open(&backend, device.clone(), None).unwrap();
            if streamed {
                let window = zonus_app_core::import_flow::stream_window_samples(1000, audio.rate());
                audio
                    .handle
                    .set_stream_media(Some(zonus_engine::runtime_clips::StreamMedia {
                        read_ahead: std::sync::Arc::new(zonus_media::source::ReadAhead::start()),
                        window_frames: window.max(1) as usize,
                        blocking_reads: true,
                    }));
            }
            let mut session = Session::open(&project).unwrap();
            let end = audio.load(&mut session.project).unwrap();
            audio.transport().play();
            let block = audio.config.as_ref().unwrap().max_frames as usize;
            backend.pump(&device.id, (end as usize).div_ceil(block) + 1);
            audio.collect();
            backend.take_output(&device.id, 0)
        };
        let (ram, streamed) = (render(false), render(true));
        let rms = |v: &[f32]| {
            (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
        };
        let n = ram.len().min(streamed.len());
        let diff: Vec<f32> = ram[..n]
            .iter()
            .zip(&streamed[..n])
            .map(|(a, b)| a - b)
            .collect();
        let (level, error) = (rms(&ram[..n]), rms(&diff));
        let worst = diff.iter().fold(0.0f32, |m, d| m.max(d.abs()));
        println!(
            "{n} samples: RAM rms {level:.5}, streamed rms {:.5}, difference rms {error:.3e}, worst {worst:.3e}",
            rms(&streamed[..n])
        );
        assert!(level > 0.01, "the project sounds: rms {level}");
        assert!(
            error < level * 0.01,
            "the two conversions agree within 1 %: {error} against {level}"
        );
    }

    /// A locate then play, in real time with the read-ahead thread running: what is heard from the
    /// new place is what the RAM path plays there from its first block -- no silence while the
    /// windows fill, and no mix of the tracks that came back with the ones still silent (the
    /// person heard both). `EngineHandle::prime` reads the windows before the transport moves.
    #[test]
    fn a_locate_plays_its_new_place_at_once_and_whole() {
        let Some(project) = corpus("audio-plain-44k.zproj") else {
            println!("SKIPPED: no oracle corpus");
            return;
        };
        let render = |streamed: bool, prime: bool| {
            let backend = fake();
            let device = pick_device(&backend, None).unwrap();
            let mut audio = Audio::open(&backend, device.clone(), None).unwrap();
            if streamed {
                // Short windows, so the place jumped to is outside the ones read at open.
                audio.stream_media(100);
            }
            let mut session = Session::open(&project).unwrap();
            audio.load(&mut session.project).unwrap();
            let rate = audio.rate();
            let block = audio.config.as_ref().unwrap().max_frames as usize;
            let tick = std::time::Duration::from_secs_f64(block as f64 / rate);
            let at = (1.0 * rate) as i64;
            if prime {
                audio.handle.prime(at, rate as i64);
            }
            audio.transport().set_position(at);
            audio.transport().play();
            for _ in 0..(rate as usize / 2) / block {
                backend.pump(&device.id, 1);
                if streamed {
                    std::thread::sleep(tick);
                }
            }
            audio.collect();
            backend.take_output(&device.id, 0)
        };
        let ram = render(false, false);
        let report = |st: &[f32]| {
            let n = ram.len().min(st.len());
            let sound = |v: &[f32]| v.iter().position(|x| x.abs() > 1e-4).unwrap_or(n);
            let wrong = (0..n).filter(|&i| (st[i] - ram[i]).abs() > 1e-2).count();
            (sound(&ram[..n]), sound(&st[..n]), wrong)
        };
        let unprimed = report(&render(true, false));
        let primed = report(&render(true, true));
        println!(
            "from the locate (sound starts, streamed starts, wrong samples): unprimed {unprimed:?}, primed {primed:?}"
        );
        assert_eq!(primed.0, primed.1, "sound from the same sample as RAM");
        assert_eq!(primed.2, 0, "and the same audio");
    }
}

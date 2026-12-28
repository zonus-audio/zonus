//! The engine on an audio device: the stream, the engine's message-thread handle, and the project
//! handed to it. Shared by the app and `zonus play`.

use std::path::PathBuf;
use std::sync::Arc;

use zonus_app_core::import_flow::stream_window_samples;
use zonus_device_chain::{ChainedDeviceFactory, find_bundles};
use zonus_engine::engine::Engine;
use zonus_engine::live_callback::{EngineHandle, split};
use zonus_engine::runtime_clips::StreamMedia;
use zonus_engine::transport::Transport;
use zonus_io_api::{ActiveConfig, AudioBackend, AudioStream, DeviceId, DeviceInfo, StreamConfig};
use zonus_media::source::ReadAhead;
use zonus_model::project::Project;
use zonus_plugin_host::clap::ClapLibrary;

use crate::audio_silent::{HostClock, SilentStream};

/// The rate a project opens at when no device runs.
pub const FALLBACK_RATE: f64 = 48000.0;

/// The device named, or the default output, or the first device with outputs.
pub fn pick_device(
    backend: &dyn AudioBackend,
    id: Option<&DeviceId>,
) -> Result<DeviceInfo, String> {
    let devices = backend.devices().map_err(|e| e.to_string())?;
    let found = match id {
        Some(id) => devices.iter().find(|d| &d.id == id),
        None => devices
            .iter()
            .find(|d| d.is_default_output && !d.outputs.is_empty())
            .or_else(|| devices.iter().find(|d| !d.outputs.is_empty())),
    };
    found.cloned().ok_or_else(|| match id {
        Some(id) => format!("no device {:?} on {:?}", id.0, backend.kind()),
        None => format!("no output device on {:?}", backend.kind()),
    })
}

/// The output device the settings name (`settings.json`'s `outputDevice`, by its name), else the
/// default one.
pub fn device_named(backend: &dyn AudioBackend, name: &str) -> Result<DeviceInfo, String> {
    let named = backend
        .devices()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|d| !name.is_empty() && d.name == name && !d.outputs.is_empty());
    match named {
        Some(d) => Ok(d),
        None => pick_device(backend, None),
    }
}

/// Discover the native and optional per-user bundles for both the app and `zonus play`.
pub fn device_bundles() -> Vec<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.parent()
                .map(|dir| find_bundles(dir, &zonus_model::preset_file::app_data_dir()))
        })
        .unwrap_or_default()
}

/// How the app opens `device`: at `rate` when given, else its current rate (so nothing changes for
/// other applications), `buffer` frames when given, else the device's own, every input and output
/// open.
fn stream_config(device: &DeviceInfo, buffer: Option<u32>, rate: Option<u32>) -> StreamConfig {
    StreamConfig {
        sample_rate: rate.unwrap_or(device.default_sample_rate),
        buffer_frames: buffer.unwrap_or(device.default_buffer_frames),
        input_channels: (0..device.inputs.len() as u32).collect(),
        output_channels: (0..device.outputs.len() as u32).collect(),
    }
}

/// The engine, running on a device when one opened.
pub struct Audio {
    stream: Option<Box<dyn AudioStream>>,
    pub handle: EngineHandle,
    pub device: Option<DeviceInfo>,
    pub config: Option<ActiveConfig>,
    /// The built-in devices' bundles the engine makes its devices from, and their libraries (the
    /// devices' names are their descriptors'), the first winning a device both have; none without
    /// a bundle, and every device a stand-in.
    pub devices: Vec<(PathBuf, Arc<ClapLibrary>)>,
    bundle_failures: Vec<String>,
    /// The plug-ins a scan found, among which a project's hosted ones resolve (lane G's
    /// `gui_plugins`).
    known: Vec<zonus_plugin_api::PluginDescriptor>,
    /// The threads asked for the tracks (`set_render_threads`), kept so a new stream gets its own.
    render_threads: usize,
    /// How far ahead the chains are rendered (`set_anticipation`), kept for the next stream.
    anticipation_ms: u32,
    /// The app's theme as the built-in devices' editors read it (`theme/1`): one for every
    /// bundle and instance, set again whenever the app wears another (`set_device_theme`).
    device_theme: zonus_plugin_host::clap::HostTheme,
}

/// How many threads render the tracks when the setting is Auto: the performance cores less one
/// for the interface, at least one.
pub fn auto_render_threads() -> usize {
    performance_cores().saturating_sub(1).max(1)
}

/// The cores the real-time work is placed on: Apple silicon's performance cores, else every
/// core the OS offers this process.
fn performance_cores() -> usize {
    #[cfg(target_os = "macos")]
    {
        let mut n: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        // SAFETY: a NUL-terminated name and an out-buffer of the length given.
        let ok = unsafe {
            libc::sysctlbyname(
                c"hw.perflevel0.physicalcpu".as_ptr(),
                (&mut n as *mut libc::c_int).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        if ok && n > 0 {
            return n as usize;
        }
    }
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

impl Audio {
    /// The engine with no stream: its transport answers, nothing is built and nothing plays (a
    /// picture of the window needs no more; the app runs [`without_device`](Self::without_device)).
    pub fn silent() -> Self {
        let (_, handle) = split(Engine::new(Arc::new(Transport::new())));
        Self {
            stream: None,
            handle,
            device: None,
            config: None,
            devices: Vec::new(),
            bundle_failures: Vec::new(),
            known: Vec::new(),
            device_theme: default_device_theme(),
            render_threads: 1,
            anticipation_ms: 0,
        }
    }

    /// The engine with no device on a stream nobody hears ([`SilentStream`]), so the project's
    /// devices run, their editors open and the transport moves.
    pub fn without_device() -> Self {
        let mut audio = Self::silent();
        audio.run_silently();
        audio
    }

    /// The engine moved to the silent stream, no device open. The caller rebuilds the project.
    fn run_silently(&mut self) {
        self.device = None;
        self.config = None;
        let opened = self.handle.reopen_with(&mut self.stream, |callback| {
            let rate = FALLBACK_RATE as u32;
            Ok(Box::new(SilentStream::open(callback, rate, host_clock())))
        });
        if let Err(e) = opened.and_then(|_| self.apply_render_threads()) {
            eprintln!("zonus: the engine does not run without a device: {e}");
        }
    }

    /// The engine on `device`, at its current rate (so nothing changes for other applications)
    /// and `buffer` frames when given, else the device's own; every output open, so the master
    /// bus can be routed to any of them, and every input, so an armed track can record from its
    /// bus (on macOS the first open of an input asks for the microphone, as the C++ app did).
    pub fn open(
        backend: &dyn AudioBackend,
        device: DeviceInfo,
        buffer: Option<u32>,
    ) -> Result<Self, String> {
        let (callback, handle) = split(Engine::new(Arc::new(Transport::new())));
        let config = stream_config(&device, buffer, None);
        let mut stream = backend
            .open(&device.id, &config, Box::new(callback))
            .map_err(|e| format!("{}: {e}", device.name))?;
        let config = stream.config();
        stream
            .start()
            .map_err(|e| format!("{}: {e}", device.name))?;
        Ok(Self {
            stream: Some(stream),
            handle,
            device: Some(device),
            config: Some(config),
            devices: Vec::new(),
            bundle_failures: Vec::new(),
            known: Vec::new(),
            device_theme: default_device_theme(),
            render_threads: 1,
            anticipation_ms: 0,
        })
    }

    /// The tracks rendered on `threads` threads (`settings.json`'s `renderThreads`; 0 is Auto),
    /// the device's own among them, each worker in the stream's real-time context. Without a
    /// stream nothing plays, and the count is kept for the next one. Message thread.
    pub fn set_render_threads(&mut self, setting: i32) -> Result<(), String> {
        self.render_threads = match usize::try_from(setting) {
            Ok(n) if n > 0 => n,
            _ => auto_render_threads(),
        };
        self.apply_render_threads()
    }

    /// How many threads render the tracks, the device's own included.
    #[cfg(test)]
    pub fn render_threads(&self) -> usize {
        self.handle.render_threads()
    }

    /// The chains that can be rendered `ms` ahead (`settings.json`'s `anticipationMs`; 0 Off),
    /// on as many threads of their own as render the
    /// tracks, each in the stream's real-time context. The rings are made by the next build: the
    /// caller rebuilds the project. Message thread.
    pub fn set_anticipation(&mut self, ms: i32) -> Result<(), String> {
        self.anticipation_ms = u32::try_from(ms).unwrap_or(0);
        self.apply_render_threads()
    }

    /// How far ahead the chains are rendered, in ms; 0 off.
    #[cfg(test)]
    pub fn anticipation_ms(&self) -> u32 {
        self.handle.anticipation_ms()
    }

    /// The workers and the render-ahead side for the stream that runs, in its real-time context.
    fn apply_render_threads(&mut self) -> Result<(), String> {
        let Some(stream) = self.stream.as_ref() else {
            return Ok(());
        };
        let setup = self.handle.realtime_setup(stream.realtime_context());
        self.handle
            .set_render_threads(self.render_threads, Some(setup))?;
        let setup = self.handle.realtime_setup(stream.realtime_context());
        self.handle
            .set_anticipation(self.anticipation_ms, self.render_threads, Some(setup))
    }

    /// The running engine moved to `device` at `rate` (else its current one) and `buffer` frames
    /// (else its own), every channel open: the same engine, so the transport, the tracks and the
    /// devices stay (lane A2's `EngineHandle::reopen`). The caller rebuilds the project for the new
    /// block. When the new device will not open, the one before is opened again on `previous`, the
    /// backend it came from (another driver does not know it), as C++ fell back, and the reason is
    /// returned; when that will not open either, the engine runs with no device.
    pub fn reopen(
        &mut self,
        backend: &dyn AudioBackend,
        previous: &dyn AudioBackend,
        device: DeviceInfo,
        buffer: Option<u32>,
        rate: Option<u32>,
    ) -> Result<(), String> {
        let config = stream_config(&device, buffer, rate);
        match self
            .handle
            .reopen(&mut self.stream, backend, &device.id, &config)
        {
            Ok(active) => {
                self.device = Some(device);
                self.config = Some(active);
                // The workers join the new stream's context (its device's workgroup and period).
                self.apply_render_threads()
            }
            Err(e) => {
                let why = format!("{}: {e}", device.name);
                let again = self.device.clone().and_then(|before| {
                    let buffer = self.config.as_ref().map(|c| c.max_frames);
                    let rate = self.config.as_ref().map(|c| c.sample_rate);
                    let config = stream_config(&before, buffer, rate);
                    self.handle
                        .reopen(&mut self.stream, previous, &before.id, &config)
                        .ok()
                });
                match again {
                    Some(active) => {
                        self.config = Some(active);
                        let _ = self.apply_render_threads();
                    }
                    None => self.run_silently(),
                }
                Err(why)
            }
        }
    }

    /// The engine makes its devices from `bundle` from the next load on (C++ the device library
    /// loaded at start). The reason when it cannot be opened; the devices stay stand-ins.
    #[cfg(test)]
    pub fn use_device_bundle(&mut self, bundle: &std::path::Path) -> Result<(), String> {
        self.use_device_bundles(&[bundle.to_path_buf()])
    }

    /// The same from several bundles, a device from the first that has it.
    /// Hosted plug-ins are made whether or not any bundle opens; the reason when none of
    /// `bundles` did.
    pub fn use_device_bundles(&mut self, bundles: &[PathBuf]) -> Result<(), String> {
        let factory = ChainedDeviceFactory::open(bundles, &self.known, &self.device_theme);
        self.devices = factory.libraries();
        self.bundle_failures = factory.failures().to_vec();
        for message in factory.failures().iter().chain(factory.duplicates()) {
            eprintln!("zonus: {message}");
        }
        let why = self.bundle_failures.last().cloned();
        self.handle.set_device_factory(Some(Box::new(factory)));
        match why {
            Some(why) if self.devices.is_empty() => Err(why),
            _ => Ok(()),
        }
    }

    pub(crate) fn bundle_failures(&self) -> &[String] {
        &self.bundle_failures
    }

    /// The app now wears the theme of `json` (a resolved theme file, `Theme::to_json`): the
    /// devices' editors follow it at their next poll, as its revision moved.
    pub fn set_device_theme(&self, json: String) {
        self.device_theme.set(json);
    }

    /// The theme the devices get now, as its file (tests).
    #[cfg(test)]
    pub fn device_theme_json(&self) -> String {
        self.device_theme.json()
    }

    /// The plug-ins a scan found: hosted ones in a project are made from them, from the next load
    /// on (and now, through the factory made again).
    pub fn set_known_plugins(&mut self, known: Vec<zonus_plugin_api::PluginDescriptor>) {
        self.known = known;
        let factory = self.open_device_factory();
        self.devices = factory.libraries();
        self.handle.set_device_factory(Some(Box::new(factory)));
    }

    /// Another factory over the same devices and plug-ins as the engine's, for whoever makes a
    /// device to read it.
    pub(crate) fn open_device_factory(&self) -> ChainedDeviceFactory {
        let bundles: Vec<PathBuf> = self.devices.iter().map(|(b, _)| b.clone()).collect();
        ChainedDeviceFactory::open(&bundles, &self.known, &self.device_theme)
    }

    /// What `project` asks about its devices: the catalog of built-in ones (made from the bundle)
    /// and the playing instances, whose state a save and a freeze read.
    fn attach_devices(&self, project: &mut Project) {
        if !self.devices.is_empty() {
            let factory = self.open_device_factory();
            let catalog = zonus_engine::device_adapters::FactoryCatalog::new(Box::new(factory));
            project.set_device_catalog(Some(Box::new(catalog)));
        }
        project.set_device_runtime(Some(Box::new(self.handle.running_devices())));
    }

    /// "Speakers, 48000 Hz, 512 frames", for the status bar; None without a device.
    pub fn describe(&self) -> Option<String> {
        let (d, c) = (self.device.as_ref()?, self.config.as_ref()?);
        Some(format!(
            "{}, {} Hz, {} frames",
            d.name, c.sample_rate, c.max_frames
        ))
    }

    pub fn transport(&self) -> &Arc<Transport> {
        self.handle.transport()
    }

    /// Media streams from the project's folder from now on, through a read-ahead thread of its
    /// own, `read_ahead_ms` (the user's setting) a window (C++ `openProjectFile`'s
    /// `StreamOptions`). Without it every file is read whole and converted to the device's rate
    /// before the project plays: half a minute for a song at 44.1 kHz on a 48 kHz device.
    pub fn stream_media(&mut self, read_ahead_ms: i32) {
        let window = stream_window_samples(read_ahead_ms, self.rate());
        self.handle.set_stream_media(Some(StreamMedia {
            read_ahead: Arc::new(ReadAhead::start()),
            window_frames: window.max(1) as usize,
            blocking_reads: false,
        }));
    }

    /// A stream runs the engine: a device's, or the silent one.
    pub fn is_running(&self) -> bool {
        self.stream.is_some()
    }

    /// The engine runs, on no device: nothing it plays is heard.
    pub fn is_unheard(&self) -> bool {
        self.stream.is_some() && self.device.is_none()
    }

    /// The rate projects open at: the device's, or `FALLBACK_RATE` without one.
    pub fn rate(&self) -> f64 {
        self.config
            .as_ref()
            .map_or(FALLBACK_RATE, |c| f64::from(c.sample_rate))
    }

    /// `project` built into tracks and handed to the engine, with its maps; returns where its
    /// content ends, in samples. Without a stream only the transport's maps follow it.
    pub fn load(&mut self, project: &mut Project) -> Result<i64, String> {
        self.attach_devices(project);
        if self.stream.is_none() {
            let t = self.transport();
            t.prepare(FALLBACK_RATE);
            t.set_tempo_map(project.tempo_map());
            t.set_meter_map(project.meter_map());
            return Ok(0);
        }
        self.handle.rebuild(project)
    }

    /// One tick of the background stretch renders around `playhead`; how many landed (the project
    /// is then rebuilt). Nothing without a stream: nothing is built to stretch.
    pub fn pump_stretches(&mut self, project: &Project, playhead: i64) -> usize {
        if self.stream.is_none() {
            return 0;
        }
        self.handle.pump_stretches(project, playhead)
    }

    /// Frees what the engine handed back (old tracks, finished takes). Message thread.
    pub fn collect(&mut self) {
        self.handle.collect();
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.handle.transport().stop();
        if let Some(s) = &mut self.stream {
            s.stop();
        }
    }
}

/// The clock the MIDI ports stamp their events with, read through a backend of its own; where the
/// system has none, no event is stamped either, and the time since now serves.
fn host_clock() -> HostClock {
    match zonus_midi_io::backends().into_iter().next() {
        Some(midi) => Box::new(move || midi.host_time_ns()),
        None => {
            let started = std::time::Instant::now();
            Box::new(move || started.elapsed().as_nanos() as u64)
        }
    }
}

/// The theme devices get before the app has worn one: its default, Dark.
fn default_device_theme() -> zonus_plugin_host::clap::HostTheme {
    zonus_plugin_host::clap::HostTheme::new(
        zonus_app_ui::theme_set::app_themes()
            .default_theme()
            .to_json(),
    )
}

//! The plug-ins this machine has (C++ `PluginHost`'s known list and `PluginScan`): read from the
//! scan's cache in the settings folder at start, brought up to date by a catch-up scan of what is
//! new or changed, and rescanned whole by Plug-in > Scan for Plug-ins.... Every file is loaded in a
//! child process (this binary, `--one`), so a plug-in that crashes takes the child, not the app.
//! The list goes to the engine's device factory, so a project's hosted plug-ins are made, and to
//! the plug-in browser behind "+".

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::plugin_browser::HostedPlugin;
use zonus_box::Uuid;
use zonus_engine::plugin_refs::stored_ref_of;
use zonus_plugin_api::PluginDescriptor;
use zonus_plugin_host::scan::{ScanCache, ScanOptions, ScanReport, scan_out_of_process};
use zonus_ui::Ui;

use super::super::{Host, ZonusApp, settings_folder};

/// The cache the scans keep, in the settings folder (C++ `plugins.xml`'s place).
const CACHE: &str = "plugin-scan.json";
/// How often a running scan is asked whether it is done.
const POLL: Duration = Duration::from_millis(200);

/// The known plug-ins and a scan under way.
#[derive(Default)]
pub struct PluginsState {
    pub known: Vec<PluginDescriptor>,
    /// Read the cache and started the catch-up scan.
    started: bool,
    scan: Option<(Receiver<Result<ScanReport, String>>, bool)>,
}

fn cache_path() -> Option<PathBuf> {
    settings_folder().map(|d| d.join(CACHE))
}

/// The plug-ins `cache` knows.
pub fn read_known(cache: &std::path::Path) -> Vec<PluginDescriptor> {
    ScanCache::read(cache)
        .map(|c| c.plugins())
        .unwrap_or_default()
}

/// A format as the browser's groups name it.
pub(crate) fn format_name(f: zonus_plugin_api::Format) -> &'static str {
    use zonus_plugin_api::Format as F;
    match f {
        F::Clap => "CLAP",
        F::Vst3 => "VST3",
        F::Au => "AudioUnit",
        F::Lv2 => "LV2",
        F::Jsfx => "JSFX",
        F::Fake => "Fake",
    }
}

/// What the browser lists of a plug-in.
pub fn hosted(known: &[PluginDescriptor]) -> Vec<HostedPlugin> {
    known
        .iter()
        .map(|d| HostedPlugin {
            plugin: stored_ref_of(d),
            format: format_name(d.format).to_string(),
        })
        .collect()
}

impl ZonusApp {
    /// The known list read and handed on; then a scan of what is new or changed, in the
    /// background (C++ `startupScan`). Once.
    pub(crate) fn start_plugins(&mut self) {
        if std::mem::replace(&mut self.fx.plugins.started, true) {
            return;
        }
        let Some(cache) = cache_path() else {
            return;
        };
        let known = read_known(&cache);
        self.adopt_known_plugins(known);
        self.start_scan(false);
    }

    fn adopt_known_plugins(&mut self, known: Vec<PluginDescriptor>) {
        self.audio.set_known_plugins(known.clone());
        self.fx.plugins.known = known;
        self.refresh_plugin_menu();
    }

    /// The scan's list adopted, as a finished scan does (tests: the scan never runs there).
    #[cfg(test)]
    pub(crate) fn adopt_known_plugins_for_tests(&mut self, known: Vec<PluginDescriptor>) {
        self.adopt_known_plugins(known);
    }

    /// The Plug-in menu's lists made again: the device library's built-ins and the scanned
    /// plug-ins, instruments told apart by the scan's features.
    pub(crate) fn refresh_plugin_menu(&mut self) {
        use zonus_app_core::plugin_menu::{HostedEntry, PluginMenu};
        let hosted = (self
            .fx
            .plugins
            .known
            .iter()
            .zip(hosted(&self.fx.plugins.known)))
        .map(|(d, h)| HostedEntry {
            plugin: h.plugin,
            format: h.format,
            instrument: d.features.iter().any(|f| f == "instrument"),
        })
        .collect();
        self.model.plugin_menu = PluginMenu {
            built_in: self.fx.panel.registry().to_vec(),
            hosted,
        };
    }

    /// An item of the Plug-in menu's lists (C++ `addDeviceToSelectedTrack`,
    /// `addPluginToSelectedTrack`, `insertInstrumentOnNewTrack`): done, then its editor opened.
    fn plugin_menu_chosen(&mut self, host: &mut dyn Host, id: u32) {
        use zonus_app_core::plugin_menu::{PluginMenuChoice, choice_of, perform};
        let Some(choice) = choice_of(id, &self.model.plugin_menu) else {
            return;
        };
        let track = self.view.selected_track().unwrap_or(Uuid::nil());
        let new_track = matches!(choice, PluginMenuChoice::InstrumentOnNewTrack(_));
        if !new_track && track.is_nil() {
            if let Some(w) = self.main_window() {
                let alert = zonus_ui_winit::Alert::new(
                    zonus_ui_winit::AlertLevel::Info,
                    "No track selected",
                    "Click a track header first, then add a plug-in.",
                );
                host.alert(w, &alert);
            }
            return;
        }
        let device = perform(&mut self.session.project, track, &choice);
        if device.is_nil() {
            return;
        }
        if new_track {
            let t = self.session.project.track_of_device(device);
            self.view.select_track(t);
        }
        self.fx_edited(host.ui());
        // You picked it by name: the next thing anybody does is look at it.
        self.request_device_window(device);
    }

    /// A scan's list adopted, and the stand-ins made again from it (C++ `pluginsRescanned`):
    /// a plug-in the project uses and this machine had not scanned plays once it is found.
    /// Nothing in the graph changes, so the panels are told rather than following an edit.
    pub(crate) fn plugins_rescanned(&mut self, ui: &mut Ui, known: Vec<PluginDescriptor>) {
        self.adopt_known_plugins(known);
        let project = &mut self.session.project;
        match self.audio.handle.retry_missing_devices(project) {
            Ok(0) => {}
            Ok(back) => {
                eprintln!("zonus: {back} missing device(s) came back after a plug-in scan");
                self.fx.shown = None;
                self.fx.tracks_shown = None;
                self.follow_fx(ui);
                self.refresh_arrangement(ui);
                self.refresh_mixer(ui);
            }
            Err(e) => eprintln!("zonus: {e}"),
        }
    }

    /// The browser's hosted plug-ins.
    pub(crate) fn hosted_plugins(&self) -> Vec<HostedPlugin> {
        hosted(&self.fx.plugins.known)
    }

    /// A scan on a thread of its own: `full` forgets the cache and tries failed files again.
    fn start_scan(&mut self, full: bool) {
        // A test never scans: the cache is the user's, and the child would be the test binary.
        if cfg!(test) || self.fx.plugins.scan.is_some() {
            return;
        }
        let (Some(cache), Ok(scanner)) = (cache_path(), std::env::current_exe()) else {
            return;
        };
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            if full {
                let _ = std::fs::remove_file(&cache);
            }
            let options = ScanOptions {
                retry_failures: full,
                ..ScanOptions::default()
            };
            let r = scan_out_of_process(&scanner, &cache, &[], &options).map_err(|e| e.to_string());
            let _ = tx.send(r);
        });
        self.fx.plugins.scan = Some((rx, full));
    }

    /// A scan that finished: its list adopted, and said when it was asked for.
    pub(crate) fn poll_plugin_scan(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        let (rx, full) = self.fx.plugins.scan.as_ref()?;
        let full = *full;
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return Some(now + POLL),
            Err(_) => Err("the scan stopped".into()),
        };
        self.fx.plugins.scan = None;
        match result {
            Ok(report) => {
                if let Some(cache) = cache_path() {
                    self.plugins_rescanned(ui, read_known(&cache));
                }
                if full || !report.failed.is_empty() {
                    let mut said = format!(
                        "{} plug-in(s) known after scanning",
                        self.fx.plugins.known.len()
                    );
                    if !report.failed.is_empty() {
                        said += &format!(", {} file(s) failed", report.failed.len());
                    }
                    self.status(ui, &said);
                }
            }
            Err(e) => self.status(ui, &format!("The plug-in scan failed: {e}")),
        }
        None
    }

    /// Plug-in > Scan for Plug-ins...: everything scanned again, the failures retried.
    pub(crate) fn plugin_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        // The Plug-in menu's lists come back as commands of their own ids.
        if zonus_app_core::plugin_menu::is_plugin_menu_id(id.0) {
            self.plugin_menu_chosen(host, id.0);
            return true;
        }
        if id == commands::BROWSE_JSFX {
            self.request_jsfx_browser();
            self.open_requested_jsfx(host);
            return true;
        }
        if id != commands::SCAN_PLUGINS {
            return false;
        }
        self.scan_plugins(host.ui());
        true
    }

    /// Everything scanned again, the failures retried: the command, and a stand-in's strip.
    pub(crate) fn scan_plugins(&mut self, ui: &mut Ui) {
        if self.fx.plugins.scan.is_some() {
            self.status(ui, "A plug-in scan is already running");
            return;
        }
        self.start_scan(true);
        self.status(ui, "Scanning for plug-ins\u{2026}");
    }
}

impl ZonusApp {
    /// A scan of what is new or changed (what an install just added), in the background.
    pub(crate) fn scan_new_plugins(&mut self) {
        self.start_scan(false);
    }

    /// Lane G's background work asked whether it is done: a plug-in scan, a JSFX fetch or install,
    /// an audition loading or playing, a software view's frames, an export or a freeze rendering.
    pub(crate) fn poll_lane_g(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        self.take_forwarded_keys(host);
        let pump = self.pump_device_turn(host, now);
        let export = self.poll_export(host, now);
        let analysis = self.poll_agent_analysis(host, now);
        let freeze = self.poll_freeze(host, now);
        let jsfx = self.poll_jsfx(host, now);
        let ui = host.ui();
        let scan = self.poll_plugin_scan(ui, now);
        let audition = self.poll_audition(ui, now);
        let views = self.poll_software_views(ui, now);
        let rename = self.poll_preset_rename(ui, now);
        let listing = self.poll_folder_listing(ui, now);
        [
            scan, jsfx, audition, views, rename, listing, pump, export, freeze, analysis,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

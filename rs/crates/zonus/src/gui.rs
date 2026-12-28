//! The app's windows (P6 step 2, the shell; step 3a, the project): the layout's windows, each a
//! `ShellView`, the menus, toolbars and keys turned into commands, the dock's gestures applied to
//! the layout, and the open project on the engine (`gui_project.rs`).
//!
//! The settings are read from `ZONUS_SETTINGS_DIR` or the C++ app's folder: the two apps share
//! `ui.json` and `settings.json`. What this one changes is written back key by key over the file as
//! it is then (`UiSettings::update_file`), so a key the other app wrote is kept.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::audio_settings::{AudioSettings, SETTINGS_FILE};
use zonus_app_core::commands::{self, CommandId, NameContext};
use zonus_app_core::session::Session;
use zonus_app_core::shell_model::ShellModel;
use zonus_app_core::transport_commands as tc;
use zonus_app_core::view_state::ViewState;
use zonus_app_ui::shell_view::{ShellEvent, ShellView};
use zonus_ui::{
    Action, Container, DockAction, MenuAction, ShortcutMap, Size, Ui, WindowKey, tokens,
};
use zonus_ui_winit::{App, Shell};

use crate::audio::{Audio, device_named};

/// How often the readouts follow a running transport (C++'s 30 Hz frame timer).
const READOUT_INTERVAL: Duration = Duration::from_millis(33);

/// Where the settings are read from.
pub fn settings_folder() -> Option<PathBuf> {
    zonus_agent_protocol::settings_folder()
}

/// The machine's audio settings, read from the settings folder; the defaults without one.
pub fn audio_settings(dir: Option<&Path>) -> AudioSettings {
    let mut s = AudioSettings::default();
    if let Some(d) = dir {
        s.load_from(&d.join(SETTINGS_FILE));
    }
    s
}

/// The engine on a device ([`open_at_start`]) with the built-in devices, and what went wrong.
pub fn start_audio(settings: &AudioSettings) -> (Audio, Option<String>) {
    let backends: Vec<std::sync::Arc<dyn zonus_io_api::AudioBackend>> =
        (zonus_audio_io::backends().into_iter())
            .map(std::sync::Arc::from)
            .collect();
    let (mut audio, why) = open_at_start(&backends, settings);
    // The tracks on as many threads as the settings ask, each in the device's real-time context,
    // and the chains that can be rendered as far ahead as they ask (the build makes the rings).
    if let Err(e) = audio.set_render_threads(settings.render_threads) {
        eprintln!("zonus: the audio threads were not started: {e}");
    }
    if let Err(e) = audio.set_anticipation(settings.anticipation_ms) {
        eprintln!("zonus: rendering ahead was not started: {e}");
    }
    // The built-in devices, when the bundle ships beside the app: without it each is a stand-in.
    // Hosted plug-ins are made either way (the factory's scan list arrives with `start_plugins`).
    let bundles = crate::audio::device_bundles();
    if bundles.is_empty() {
        eprintln!("zonus: no device bundle beside the app: built-in devices are stand-ins");
    }
    let _ = audio.use_device_bundles(&bundles);
    (audio, why)
}

/// The engine on the device the settings name, else on another driver's (an ASIO driver whose
/// interface is unplugged or held by another program), else on none; and what the status bar says
/// when it is not the one named. The settings stay as they are: the next start tries it again.
pub(crate) fn open_at_start(
    backends: &[std::sync::Arc<dyn zonus_io_api::AudioBackend>],
    settings: &AudioSettings,
) -> (Audio, Option<String>) {
    let open = |backend: &dyn zonus_io_api::AudioBackend| {
        device_named(backend, &settings.output_device).and_then(|d| {
            let buffer = u32::try_from(settings.buffer_size_for(&d.name))
                .ok()
                .filter(|b| *b > 0);
            Audio::open(backend, d.clone(), buffer).or_else(|_| Audio::open(backend, d, None))
        })
    };
    // The driver the settings name (C++ `deviceType`), else the platform's first.
    let Some(chosen) = audio_settings::backend_for(backends, &settings.device_type) else {
        let why = "No audio backend on this system".into();
        return (Audio::without_device(), Some(why));
    };
    let why = match open(chosen.as_ref()) {
        Ok(audio) => return (audio, None),
        Err(e) => e,
    };
    // Never one that silences the other programs unasked.
    let others = backends.iter().filter(|b| {
        b.kind() != chosen.kind() && b.kind() != zonus_io_api::BackendKind::WasapiExclusive
    });
    for other in others {
        if let Ok(audio) = open(other.as_ref()) {
            let device = audio.device.as_ref().map_or("", |d| d.name.as_str());
            let driver = driver_name(other.as_ref());
            let why = format!("{why}. Playing through {device} ({driver}) instead.");
            return (audio, Some(why));
        }
    }
    let why = format!("No audio device: {why}");
    (Audio::without_device(), Some(why))
}

pub struct ZonusApp {
    model: ShellModel,
    ctx: NameContext,
    views: Vec<(WindowKey, ShellView)>,
    shortcuts: ShortcutMap<CommandId>,
    floats: u32,
    /// The panel whose tab menu is open (`gui_tab_menu`).
    tab_menu: Option<gui_tab_menu::TabMenuTarget>,
    // Before the session: the engine lets go of the project's tracks before its files go.
    pub(crate) audio: Audio,
    pub(crate) session: Session,
    pub(crate) audio_settings: AudioSettings,
    /// Whether the satellite inputs are open: only while a track wants input (`gui_input_need`).
    inputs_wanted: bool,
    /// The CPU load the status bar and the toolbar show.
    cpu: zonus_app_core::status_bar::CpuReadout,
    /// What the status bar says once the windows are open (the device that did not open).
    pending_status: Option<String>,
    pub(crate) view: ViewState,
    /// The arrangement following the playhead while it rolls.
    pub(crate) follow: zonus_app_core::playhead_follow::PlayheadFollow,
    /// A press on the ruler: a loop drag, or a click.
    pub(crate) ruler_gesture: Option<zonus_app_core::ruler_edit::RulerGesture>,
    /// The bar whose painted signature a plain press landed on: typed into if it stays a click.
    pub(crate) ruler_meter_press: Option<i32>,
    /// The pointer's viewport x over the lanes, or None: the mouse line and the "at Mouse Cursor"
    /// commands.
    pub(crate) mouse_x: Option<f32>,
    /// The bar whose meter menu is open on the ruler.
    pub(crate) ruler_menu_bar: Option<i32>,
    /// The strip pressed last, which Delete acts in.
    pub(crate) key_focus: zonus_app_core::clip_commands::KeyFocus,
    pub(crate) arrangement: Arrangement,
    /// A header control being dragged.
    pub(crate) header_drag: Option<arrangement::HeaderDrag>,
    /// The mixer's strips, and a fader or pan knob held in it.
    pub(crate) mixer: zonus_app_core::mixer::Mixer,
    pub(crate) mixer_drag: Option<mixer::MixerDrag>,
    pub(crate) mixer_press: Option<mixer::MixerPress>,
    /// The strip whose read-out is being typed, and which.
    pub(crate) mixer_typing: Option<(zonus_box::Uuid, zonus_app_core::mixer::MixerSlot)>,
    /// The strip a mixer menu was opened on (None inside: the mixer's own menu).
    pub(crate) mixer_menu_track: Option<Option<zonus_box::Uuid>>,
    /// The pad or send position a mixer menu was opened from.
    pub(crate) mixer_menu_for: Option<mixer_sends::MixerMenuFor>,
    pub(crate) routing_views: matrix::RoutingViews,
    /// Save Workspace's name prompt, while it is open.
    pub(crate) workspace_prompt: Option<zonus_ui::WidgetId>,
    /// The piano roll's state beside the document.
    pub(crate) piano_roll: piano_roll::RollState,
    pub(crate) event_list: event_list::ListState,
    pub(crate) performance: performance::PerfState,
    pub(crate) menu_defer: menu_defer::MenuDefer,
    /// A press on a header's body that may become a reorder drag: the track and where it began.
    pub(crate) header_body: Option<(zonus_box::Uuid, f32)>,
    /// The clip a context menu was opened on, until a choice or the next menu.
    pub(crate) menu_hit: Option<zonus_app_core::clip_hit::ClipHit>,
    /// The empty lane right-clicked, whose menu's commands act on it, and where it was clicked: a
    /// new clip's place (C++ `newClipAnchor`), taken by the next Add MIDI Clip.
    pub(crate) lane_menu_track: Option<zonus_box::Uuid>,
    /// The playhead's position for the tick being run (`playhead_seconds`); None between ticks.
    pub(crate) tick_playhead: Option<f64>,
    /// Where the last context menu opened (its owner, a point in the window): a picker chosen
    /// from it opens there.
    pub(crate) menu_anchor: Option<(zonus_ui::WidgetId, zonus_ui::Rect)>,
    /// The colour picker open, and what it colours.
    pub(crate) colour_pick: Option<zonus_app_core::colour_pick::ColourPick>,
    /// The open colour picker: a pick it closed without committing (Escape) is dropped by it.
    pub(crate) colour_popup: Option<zonus_ui::WidgetId>,
    /// The waveform colours editors open, and what each edits.
    /// The MIDI clips the open Fill with Click dialog fills.
    pub(crate) click_fill: Option<Vec<zonus_box::Uuid>>,
    pub(crate) colours_editors: Vec<(
        zonus_ui::WidgetId,
        zonus_app_core::waveform_colours::ColoursTarget,
    )>,
    pub(crate) new_clip_anchor: Option<i64>,
    /// The envelope band a lanes menu was opened in, and on what.
    pub(crate) envelope_menu: Option<(
        zonus_box::Uuid,
        zonus_app_core::envelope_menu::EnvelopeMenuKind,
    )>,
    /// The tempo lane's (None) or the marker lane's open menu: the marker it is on, and the x.
    pub(crate) timeline_menu: Option<Option<(Option<i32>, f32)>>,
    /// The take or comp chip a lanes menu was opened on.
    pub(crate) comp_menu: Option<zonus_app_core::comp_menus::CompMenuTarget>,
    /// What the header column's open menu is about.
    pub(crate) header_menu_target: Option<header_menus::HeaderMenuTarget>,
    /// The status bar's report, until it expires.
    pub(crate) status_bar: zonus_app_core::status_bar::StatusBar,
    /// Record Macro's commands, while it records.
    pub(crate) macro_recorder: zonus_app_core::macros::MacroRecorder,
    /// The paused Play button's pulse.
    pub(crate) paused_pulse: zonus_app_core::transport_pulse::PausedPulse,
    /// A refusal found where no host was at hand (a typed field), said on the next action.
    pub(crate) alert_due: Option<zonus_ui_winit::Alert>,
    /// Files being read for an import.
    pub(crate) import: Option<import::ImportJob>,
    /// The Import Audio dialog asking where several files go.
    pub(crate) import_dialog: import_destination::ImportDialogState,
    /// A REAPER project being imported, its media read.
    pub(crate) session_import: Option<import_session::SessionImport>,
    pub(crate) saving_ahead: Option<save_ahead::SaveAhead>,
    /// The open project's unsaved state kept on disk; None where the app keeps none (the tests,
    /// `zonus snapshot`).
    pub(crate) recovery: Option<zonus_app_core::recovery::Recovery>,
    /// A stopped recording pass waiting for its takes, with the transport as it was.
    pub(crate) record_stop: Option<zonus_app_core::record_placement::StopContext>,
    /// The S/R pad's open list: its popup and what it shows.
    pub(crate) send_list: Option<(zonus_ui::WidgetId, zonus_app_core::send_list::SendList)>,
    /// A track's or an envelope band's height being dragged by its grip.
    pub(crate) lane_resize: Option<zonus_app_core::lane_resize::LaneResize>,
    /// A second click on the selected track's name: its field opens on the release.
    pub(crate) header_name: Option<zonus_box::Uuid>,
    /// A press on a header's pan or dB number: a click opens its field on the release.
    pub(crate) header_value: Option<header_values::ValuePress>,
    /// The header column's right edge being dragged.
    pub(crate) column_resize: Option<zonus_app_core::header_width::Resize>,
    /// What the open name field names, and where that name was as the field opened.
    pub(crate) naming: Option<clips::NameTarget>,
    pub(crate) name_anchor: Option<name_anchor::NameAnchor>,
    /// The questions asked in the app's own dialog, waiting for their answers.
    pub(crate) questions: Vec<(zonus_ui::WidgetId, usize, questions::Then)>,
    /// What the last field committed named: where Tab goes on from.
    pub(crate) named: Option<clips::NameTarget>,
    /// What Copy and Cut took, for Paste.
    pub(crate) clipboard: Vec<zonus_model::project::Clipping>,
    /// The main window's title as last set, so an edit retitles it only when the dot appears.
    title_shown: String,
    /// The meters as the GUI shows them: read from the engine, decayed, held.
    pub(crate) metering: zonus_app_core::metering_state::MeteringState,
    /// The FX chain panel's model (lane G).
    pub(crate) fx: fx::FxState,
    /// The settings windows (lane I): Settings with the theme and the metronome, Audio Settings,
    /// Measure Latency.
    pub(crate) settings_ui: settings::SettingsState,
    agent_endpoint: Option<crate::agent_endpoint::Endpoint>,
    agent_wake: Option<crate::agent_endpoint::Wake>,
    agent_confirmation: Option<agent::Confirmation>,
    agent_analysis: Option<agent_analysis::AnalysisJob>,
    agent_session: Option<zonus_box::HistoryMark>,
    agent_project_generation: u64,
    /// When the endpoint last took an authenticated call: the status bar's "Agent active".
    agent_last_call: Option<Instant>,
    /// What the GUI tests over the real app ask (`ZONUS_TEST_PROBE`); None otherwise.
    probe: Option<probe::Probe>,
    /// The MIDI Keyboard panel's state.
    pub(crate) keyboard: midi_keyboard::KeyboardState,
    /// Explode to Tracks' last answer, for the selection and history it was asked at.
    explode_known: settings::ExplodeKnown,
}

impl ZonusApp {
    /// The app on `audio`, with an untitled project at the device's rate.
    pub fn new(model: ShellModel, mut audio: Audio, audio_settings: AudioSettings) -> Self {
        audio.stream_media(model.settings.stream_read_ahead_ms);
        let session = Session::untitled(audio.rate(), audio_settings.record_bit_depth);
        let ctx = NameContext {
            ripple_mode: model.settings.ripple_mode,
            count_in_bars: model.settings.metronome_count_in_bars,
            ..Default::default()
        };
        let mut app = Self {
            shortcuts: shortcuts(&model),
            model,
            ctx,
            views: Vec::new(),
            floats: 0,
            tab_menu: None,
            audio,
            session,
            audio_settings,
            inputs_wanted: false,
            cpu: Default::default(),
            pending_status: None,
            view: ViewState::default(),
            follow: Default::default(),
            ruler_gesture: None,
            ruler_meter_press: None,
            ruler_menu_bar: None,
            mouse_x: None,
            key_focus: Default::default(),
            arrangement: Arrangement::default(),
            header_drag: None,
            mixer: Default::default(),
            mixer_drag: None,
            mixer_press: None,
            mixer_typing: None,
            mixer_menu_track: None,
            mixer_menu_for: None,
            routing_views: Default::default(),
            workspace_prompt: None,
            piano_roll: Default::default(),
            event_list: Default::default(),
            performance: Default::default(),
            menu_defer: Default::default(),
            header_body: None,
            menu_hit: None,
            lane_menu_track: None,
            tick_playhead: None,
            menu_anchor: None,
            colour_pick: None,
            colour_popup: None,
            colours_editors: Vec::new(),
            click_fill: None,
            new_clip_anchor: None,
            header_name: None,
            header_value: None,
            column_resize: None,
            lane_resize: None,
            header_menu_target: None,
            status_bar: Default::default(),
            macro_recorder: Default::default(),
            paused_pulse: Default::default(),
            alert_due: None,
            send_list: None,
            import: None,
            import_dialog: Default::default(),
            session_import: None,
            saving_ahead: None,
            recovery: None,
            record_stop: None,
            envelope_menu: None,
            timeline_menu: None,
            comp_menu: None,
            naming: None,
            name_anchor: None,
            questions: Vec::new(),
            named: None,
            clipboard: Vec::new(),
            title_shown: String::new(),
            metering: Default::default(),
            fx: Default::default(),
            settings_ui: Default::default(),
            agent_endpoint: None,
            agent_wake: None,
            agent_confirmation: None,
            agent_analysis: None,
            agent_session: None,
            agent_project_generation: 0,
            agent_last_call: None,
            probe: None,
            keyboard: Default::default(),
            explode_known: Default::default(),
        };
        zonus_app_core::view_commands::view_from_settings(&app.model.settings, &mut app.view);
        app.ctx.snap_grid = app.view.snap_grid();
        app.audio
            .handle
            .metronome_settings()
            .set_enabled(app.model.settings.metronome_enabled);
        if let Err(e) = app.adopt_engine() {
            app.pending_status = Some(e);
        }
        app
    }

    /// The streamed media the playhead reads at `pos`, and over the next second, read into memory:
    /// now when the transport runs (it is about to read there), on a thread of its own when it is
    /// stopped, so a click on the ruler moves the playhead at once. A play waits for it either way
    /// (`prime_now`).
    pub(crate) fn prime(&self, pos: i64) {
        let ahead = self.audio.rate() as i64;
        if self.audio.transport().is_playing() {
            self.audio.handle.prime(pos, ahead);
        } else {
            let task = self.audio.handle.prime_task(pos, ahead);
            std::thread::spawn(move || task.run());
        }
    }

    /// The same, finished before this returns: what a play from here needs. A prime still running
    /// on its thread is waited for, window by window, by the sources' own locks.
    pub(crate) fn prime_now(&self, pos: i64) {
        self.audio.handle.prime(pos, self.audio.rate() as i64);
    }

    /// Whether `id` ticks now: a panel's command answers from the layout, the transport's here.
    fn ticked(&self) -> impl Fn(CommandId) -> Option<bool> + use<> {
        let t = self.audio.transport().clone();
        let click = self.audio.handle.metronome_settings().clone();
        let view = self.view_ticks();
        let tails = self.model.settings.fx_tails_after_stop;
        let toolbar = self.model.main_toolbar_shown();
        let state = self.state_ticks();
        move |id| {
            view.iter()
                .find(|(v, _)| *v == id)
                .map(|(_, on)| *on)
                .or_else(|| tc::ticked(id, &t, &click))
                .or_else(|| (id == commands::TOGGLE_FX_TAILS_AFTER_STOP).then_some(tails))
                .or_else(|| toolbar.filter(|_| id == commands::TOGGLE_TOOLBAR))
                .or_else(|| state.iter().find(|(c, _)| *c == id).map(|(_, on)| *on))
        }
    }

    /// The CPU load shown, measured while a stream runs the engine (lane A2's `cpu_load`).
    fn follow_cpu(&mut self, now: Instant) {
        let load = (self.audio.is_running()).then(|| self.audio.handle.cpu_load());
        self.cpu.follow(load, now);
    }

    /// The toolbars' readouts from the transport and the device, and the status bar's.
    fn refresh_readouts(&mut self, ui: &mut Ui) {
        let t = self.audio.transport().clone();
        let latency = self.audio.config.as_ref().map(|c| {
            tc::latency_text(
                c.latency.input_frames,
                c.latency.output_frames,
                f64::from(c.sample_rate),
            )
        });
        self.follow_cpu(Instant::now());
        let cpu = (self.cpu.load())
            .map(|load| format!("CPU {}", zonus_app_core::status_bar::cpu_percent(load)));
        let text = |w: &str| match w {
            "transport.position" => Some(tc::position_text(&t)),
            "transport.tempo" => Some(tc::tempo_text(&t)),
            "transport.latency" => latency.clone(),
            // C++ `MainComponentToolbarWidgets`' "CPU 3%"; "CPU --" stays without a device.
            "transport.cpu" => cpu.clone(),
            _ => None,
        };
        let (ticked, enabled) = (self.ticked(), self.enabled());
        let paused = t.is_paused();
        self.paused_pulse.step(paused, Instant::now());
        let play = self.paused_pulse.look(t.is_playing(), paused);
        for (_, v) in &mut self.views {
            v.set_readouts(ui, &text);
            v.set_button_states(ui, &ticked, &enabled);
            v.set_button_badges(ui, &|id| commands::badge(id, &self.ctx));
            v.set_play_look(ui, play);
        }
        self.show_toolbar_widgets(ui);
        self.show_status(ui);
    }

    /// Before the loop sleeps: the engine's leftovers freed, the readouts brought up to date, and
    /// while the transport runs a wake-up for the next reading (for the CPU load's while the engine
    /// does).
    pub fn idle(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        self.audio.collect();
        self.follow_cpu(now);
        self.refresh_readouts(ui);
        self.tick_playhead = None;
        self.tick_playhead = Some(self.playhead_seconds());
        self.follow_playhead(ui, now);
        self.show_playhead(ui);
        self.tick_playhead = None;
        self.pump_automation_writes(ui);
        let moving = self.update_meters(ui);
        // The toolbar's IN and OUT read what the metering has just taken.
        self.show_toolbar_widgets(ui);
        let readouts =
            (self.audio.transport().is_playing() || moving).then_some(now + READOUT_INTERVAL);
        // A report is taken off when it expires; a paused Play pulses.
        let paused = self.audio.transport().is_paused();
        let lamp = self.follow_midi_keyboard(ui, now);
        let perf = self.tick_performance(ui, now);
        (readouts.into_iter())
            .chain(lamp)
            .chain(perf)
            .chain(self.status_bar.expires(now))
            .chain(self.cpu.next())
            .chain(self.agent_activity_expires(now))
            .chain(self.paused_pulse.next_flip(paused))
            .min()
    }

    fn dock(&mut self, host: &mut dyn Host, view: usize, action: &DockAction) {
        let changed = match action {
            DockAction::TabMenu { panel, at } => {
                self.open_tab_menu(host, view, panel, *at);
                false
            }
            DockAction::Float { panel } => {
                let id = self.next_float_id();
                self.model
                    .layout
                    .toggle_panel_float(panel, &id, [80, 80, 480, 360])
            }
            DockAction::Pin { dock, on } => {
                if self.model.layout.set_window_pinned(dock, *on) {
                    let (win, v) = &self.views[view];
                    host.set_always_on_top(*win, *on);
                    host.ui().set_dock_pinned(v.dock, *on);
                }
                false
            }
            a => self.views[view].1.apply_dock(&mut self.model, a),
        };
        if changed {
            self.sync_windows(host);
        }
    }

    /// The id of the next floating window: fresh each time, so a closed one is never reused.
    pub(crate) fn next_float_id(&mut self) -> String {
        self.floats += 1;
        format!("float-{}", self.floats)
    }

    pub fn start(&mut self, host: &mut dyn Host) {
        self.start_theme(host);
        self.start_spectral();
        self.sync_windows(host);
        self.restore_main_window(host);
        self.refresh_arrangement(host.ui());
        self.show_title(host);
        self.refresh_readouts(host.ui());
        if let Some(s) = self.pending_status.take() {
            self.status(host.ui(), &s);
        }
        self.start_saved_agent_endpoint(host);
        // A project from the command line says what it is missing, as an opened one does.
        if self.session.opened_from().is_some() {
            self.report_missing(host);
        }
        self.offer_recovery(host);
    }

    /// The main window's key, for its title and the dialogs over it.
    pub(crate) fn main_window(&self) -> Option<WindowKey> {
        self.main_view().map(|i| self.views[i].0)
    }

    pub(crate) fn show_title(&mut self, host: &mut dyn Host) {
        let mut title = self.session.title();
        if self.agent_session.is_some() {
            title.push_str(" — Autonomous agent mode");
        }
        if title != self.title_shown
            && let Some(w) = self.main_window()
        {
            host.set_title(w, &title);
            self.title_shown = title;
        }
    }

    /// The view an action belongs to: its source's window's. A menu's choice comes from a row of
    /// a menu that has closed by now (the toolkit removes it before the app takes the actions), so
    /// it has no window any more; the menus are the main window's.
    fn view_of(&self, ui: &Ui, action: &Action) -> Option<usize> {
        match ui.window_of(action.source) {
            Some(win) => self.views.iter().position(|(w, _)| *w == win),
            None if action.get::<MenuAction>().is_some() => self.main_view(),
            // A popup's last word -- a colour kept, a fill confirmed, a prompt answered -- comes as it closes, from a
            // widget no longer in a window.
            None if action.get::<zonus_ui::ColourAction>().is_some()
                || action.get::<zonus_ui::PromptAction>().is_some()
                || action
                    .get::<zonus_app_ui::fill_click_popup::ClickAction>()
                    .is_some()
                || action
                    .get::<zonus_app_ui::tempo_point_popup::TempoPointAction>()
                    .is_some() =>
            {
                self.main_view()
            }
            None => None,
        }
    }

    fn main_view(&self) -> Option<usize> {
        self.views.iter().position(|(_, v)| {
            self.model
                .layout
                .windows
                .iter()
                .any(|w| w.id == v.window && w.is_main)
        })
    }

    pub fn key(&mut self, host: &mut dyn Host, event: &zonus_ui::KeyEvent) -> bool {
        self.key_event(host, event)
    }

    pub fn close_requested(&mut self, host: &mut dyn Host, window: WindowKey) {
        if self.settings_windows_close(host, window) || self.import_dialog_close(host, window) {
            return;
        }
        let Some((_, v)) = self.views.iter().find(|(w, _)| *w == window) else {
            host.close_window(window);
            return;
        };
        if self
            .model
            .layout
            .windows
            .iter()
            .any(|w| w.id == v.window && w.is_main)
        {
            self.confirm_save_then(host, |app, host| app.exit_app(host));
            return;
        }
        let id = v.window.clone();
        self.close_floating_window(host, &id);
    }
}

impl App for ZonusApp {
    fn start(&mut self, shell: &mut Shell) {
        match crate::icon::vector() {
            Ok(icon) => shell.set_app_icon(&icon),
            Err(e) => eprintln!("zonus: {e}"),
        }
        // The MIDI thread wakes the loop when a controller sends something (lane I).
        let waker = shell.waker();
        self.set_surface_waker(Box::new(move || waker.wake()));
        let waker = shell.waker();
        self.agent_wake = Some(std::sync::Arc::new(move || waker.wake()));
        self.probe = probe::Probe::from_env(shell.waker());
        ZonusApp::start(self, &mut ShellHost(shell));
    }

    fn actions(&mut self, shell: &mut Shell, actions: Vec<Action>) {
        let t0 = Instant::now();
        ZonusApp::actions(self, &mut ShellHost(shell), actions);
        self.performance.frames.busy(t0.elapsed());
    }

    fn frame(&mut self, _window: WindowKey, event: zonus_ui_winit::FrameEvent) {
        let now = Instant::now();
        match event {
            zonus_ui_winit::FrameEvent::Began => self.performance.frames.began(now),
            zonus_ui_winit::FrameEvent::Ended => self.performance.frames.ended(now),
            zonus_ui_winit::FrameEvent::Presented => {
                self.performance.frames.presented(now);
                self.menu_frame_presented();
            }
        }
    }

    fn key(&mut self, shell: &mut Shell, _window: WindowKey, event: &zonus_ui::KeyEvent) -> bool {
        ZonusApp::key(self, &mut ShellHost(shell), event)
    }

    fn close_requested(&mut self, shell: &mut Shell, window: WindowKey) {
        ZonusApp::close_requested(self, &mut ShellHost(shell), window);
    }

    fn quit_requested(&mut self, shell: &mut Shell) {
        self.quit(&mut ShellHost(shell));
    }

    fn appearance_changed(&mut self, shell: &mut Shell, appearance: zonus_ui::Appearance) {
        ZonusApp::appearance_changed(self, shell.ui, appearance);
    }

    fn native_placed(&mut self, shell: &mut Shell, place: &zonus_ui::NativePlace) {
        self.device_editor_placed(&mut ShellHost(shell), place);
    }

    fn idle(&mut self, shell: &mut Shell) -> Option<Instant> {
        let t0 = Instant::now();
        let wake = self.idle_turn(shell);
        self.performance.frames.busy(t0.elapsed());
        wake
    }
}

impl ZonusApp {
    /// Everything the idle turn does, timed by `App::idle` for the performance panel.
    fn idle_turn(&mut self, shell: &mut Shell) -> Option<Instant> {
        let now = shell.now;
        let menu = self.run_deferred_menu_choices(&mut ShellHost(shell), now);
        self.answer_probe(shell.ui);
        self.pump_agent(&mut ShellHost(shell));
        let import = self.poll_import(&mut ShellHost(shell), now);
        let rpp = self.poll_session_import(&mut ShellHost(shell), now);
        let save = self.poll_save_ahead(&mut ShellHost(shell), now);
        let record = self.poll_record(&mut ShellHost(shell), now);
        let recovery = self.pump_recovery(&mut ShellHost(shell), now);
        let stretch = self.pump_stretches(now);
        let spectral = self.poll_spectral(shell.ui, now);
        let detail = self.poll_wave_detail(shell.ui, now);
        let latency = self.poll_latency(shell.ui, now);
        let surface = self.settings_windows_idle(&mut ShellHost(shell), now);
        let plugins = self.poll_lane_g(&mut ShellHost(shell), now);
        self.follow_input_need();
        let next = ZonusApp::idle(self, shell.ui, now);
        // Whatever changed the project -- a command, a drag, a view property -- the title's dot
        // follows before the loop sleeps (C++ `markProjectDirty` updates it at once).
        self.show_title(&mut ShellHost(shell));
        [
            menu, import, rpp, save, record, stretch, spectral, detail, latency, surface, plugins,
            recovery, next,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

pub use snapshot::snapshot;

/// The app, with `project` open when given.
pub fn run(project: Option<&Path>) -> Result<(), String> {
    let dir = settings_folder();
    // Unpacked archives and unsaved imports a crash left behind (C++ `Main.cpp`), but for those a
    // state kept for recovery plays from.
    let keep = dir.as_deref().map_or_else(Vec::new, |d| {
        zonus_model::recovery::folders_in_use(&zonus_model::recovery::root_in(d), None)
    });
    zonus_model::bundle::cleanup_stale_working_dirs(&keep);
    let model = ShellModel::load(dir.as_deref());
    let settings = audio_settings(dir.as_deref());
    let (audio, failed) = start_audio(&settings);
    let mut app = ZonusApp::new(model, audio, settings);
    // A menu's choice waits until the menu is off the screen (`gui_menu_defer.rs`).
    app.menu_defer.on = true;
    app.open_devices_from_settings();
    app.start_plugins();
    app.start_recovery();
    app.pending_status = failed
        .or_else(|| app.audio.bundle_failures().first().cloned())
        .or_else(|| app.audio.describe());
    if let Some(p) = project {
        match app.open_path(p) {
            Ok(()) => app.remember_project(p),
            Err(e) => app.pending_status = Some(format!("Open failed: {e}")),
        }
    }
    zonus_ui_winit::run(app)
}

#[path = "gui_agent.rs"]
mod agent;
#[path = "gui_agent_analysis.rs"]
mod agent_analysis;
#[path = "gui_agent_devices.rs"]
mod agent_devices;
#[path = "gui_agent_edit.rs"]
mod agent_edit;
#[path = "gui_arrangement.rs"]
mod arrangement;
#[path = "gui_at_cursor.rs"]
mod at_cursor;
#[path = "gui_audio_settings.rs"]
mod audio_settings;
pub(crate) use audio_settings::driver_name;
#[path = "gui_automation_write.rs"]
mod automation_write;
#[path = "gui_cables.rs"]
mod cables;
#[path = "gui_click_fill.rs"]
mod click_fill;
#[path = "gui_clip_audio.rs"]
mod clip_audio;
#[path = "gui_clips.rs"]
mod clips;
#[path = "gui_colour.rs"]
mod colour;
#[path = "gui_comp_edit.rs"]
mod comp_edit;
#[path = "gui_comp_menus.rs"]
mod comp_menus;
#[path = "gui_dispatch.rs"]
mod dispatch;
#[path = "gui_envelope_menu.rs"]
mod envelope_menu;
#[path = "gui_export.rs"]
mod export;
#[path = "gui_freeze.rs"]
mod freeze;
#[path = "gui_fx.rs"]
mod fx;
#[path = "gui_tab_menu.rs"]
mod gui_tab_menu;
#[path = "gui_header_menus.rs"]
mod header_menus;
#[path = "gui_header_values.rs"]
mod header_values;
#[path = "gui_help.rs"]
mod help;
#[path = "gui_host.rs"]
pub(crate) mod host;
#[path = "gui_templates.rs"]
mod templates;
pub use host::Host;
pub(crate) use host::ShellHost;
#[path = "gui_import.rs"]
mod import;
#[path = "gui_import_destination.rs"]
mod import_destination;
#[path = "gui_import_session.rs"]
mod import_session;
#[path = "gui_keys.rs"]
mod keys;
pub(crate) use keys::shortcuts;
#[path = "gui_event_list.rs"]
mod event_list;
#[path = "gui_input_need.rs"]
mod input_need;
#[path = "gui_latency.rs"]
mod latency;
#[path = "gui_locate_media.rs"]
mod locate_media;
#[path = "gui_macros.rs"]
mod macros;
#[path = "gui_main_window.rs"]
mod main_window;
#[path = "gui_matrix.rs"]
mod matrix;
#[path = "gui_menu_defer.rs"]
mod menu_defer;
#[path = "gui_metronome.rs"]
mod metronome;
#[path = "gui_midi_files.rs"]
mod midi_files;
#[path = "gui_midi_keyboard.rs"]
mod midi_keyboard;
#[path = "gui_mixer.rs"]
mod mixer;
#[path = "gui_mixer_cue.rs"]
mod mixer_cue;
#[path = "gui_mixer_inserts.rs"]
mod mixer_inserts;
#[path = "gui_mixer_presets.rs"]
mod mixer_presets;
#[path = "gui_mixer_reorder.rs"]
mod mixer_reorder;
#[path = "gui_mixer_sends.rs"]
mod mixer_sends;
#[path = "gui_name_anchor.rs"]
mod name_anchor;
#[path = "gui_name_tab.rs"]
mod name_tab;
#[path = "gui_performance.rs"]
pub(crate) mod performance;
#[path = "gui_piano_roll.rs"]
mod piano_roll;
#[path = "gui_preset_drop.rs"]
mod preset_drop;
#[path = "gui_probe.rs"]
mod probe;
#[path = "gui_project.rs"]
mod project;
#[path = "gui_project_settings.rs"]
mod project_settings;
#[path = "gui_questions.rs"]
mod questions;
#[path = "gui_record.rs"]
mod record;
#[path = "gui_recovery.rs"]
mod recovery;
#[path = "gui_routing.rs"]
mod routing;
#[path = "gui_ruler.rs"]
mod ruler;
#[path = "gui_save_ahead.rs"]
mod save_ahead;
#[path = "gui_send_list.rs"]
mod send_list;
#[path = "gui_settings.rs"]
mod settings;
#[path = "gui_snapshot.rs"]
mod snapshot;
#[path = "gui_spectral.rs"]
mod spectral;
#[path = "gui_status.rs"]
mod status;
#[path = "gui_tempo_table.rs"]
mod tempo_table;
#[path = "gui_time_pitch.rs"]
mod time_pitch;
#[path = "gui_timeline.rs"]
mod timeline;
#[path = "gui_timeline_menus.rs"]
mod timeline_menus;
#[path = "gui_tracks_corner.rs"]
mod tracks_corner;
#[path = "gui_view.rs"]
mod view;
#[path = "gui_waveform_colours.rs"]
mod waveform_colours;
#[path = "gui_windows.rs"]
mod windows;
#[path = "gui_workspaces.rs"]
mod workspaces;

#[cfg(test)]
#[path = "gui_tests.rs"]
mod tests;

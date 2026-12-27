//! The Settings window (lane I, P6 steps 8 and 9): File > Settings... opens it (once; the command
//! again leaves it as it is), its pages report what the user did, and this carries it out. Step 8,
//! the theme: the theme worn at start and when the OS's appearance changes, the user's theme files
//! from the settings folder's `themes/`, and every change stored in `ui.json` over what is there
//! now (`theme_settings::store`), never in a test (no settings folder).

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::surface_page::Surface;
use zonus_app_core::theme_settings::{
    self, Appearance, ThemeCatalog, ThemePage, ThemeSettings, import_theme_file, themes_dir,
};
use zonus_app_ui::about_view::AboutView;
use zonus_app_ui::appearance_page::AppearanceAction;
use zonus_app_ui::settings_view::{
    self, MetronomeShown, SettingsAction, SettingsShown, SettingsView,
};
use zonus_app_ui::theme_set::app_themes;
use zonus_ui::{Action, Size, ThemeSet, Ui, WindowKey};
use zonus_ui_winit::{Alert, AlertLevel, FileDialog, WindowSpec};

use super::{Host, ZonusApp};

// The Settings window's tabs that list commands, MIDI Control and the picker they share.
#[path = "gui_command_picker.rs"]
pub(crate) mod command_picker;
#[path = "gui_control_surface.rs"]
mod control_surface;
#[path = "gui_general_settings.rs"]
mod general_settings;
#[path = "gui_shortcuts.rs"]
mod shortcuts;
#[path = "gui_surfaces.rs"]
mod surfaces;
#[path = "gui_toolbar_settings.rs"]
mod toolbar_settings;
// Not windows: Analyze's detections (the rest of P6, lane I's part), and whether a command can
// run now.
#[path = "gui_command_state.rs"]
mod command_state;
pub(crate) use command_state::ExplodeKnown;
#[path = "gui_tempo_detect.rs"]
mod tempo_detect;

/// The window, the themes on offer and the choice among them.
pub(crate) struct SettingsState {
    window: Option<(WindowKey, SettingsView)>,
    /// The Audio Settings window, the Measure Latency window, the metronome page's editor.
    pub audio: super::audio_settings::AudioSettingsState,
    pub latency: super::latency::LatencyState,
    /// About Zonus, while it is open.
    pub(crate) about: Option<(WindowKey, AboutView)>,
    pub metronome: super::metronome::MetronomeUi,
    pub project: super::project_settings::ProjectSettingsState,
    pub macros: super::macros::MacrosUi,
    pub surfaces: surfaces::SurfacesUi,
    pub toolbar: toolbar_settings::ToolbarUi,
    pub shortcuts: shortcuts::ShortcutsUi,
    pub surface: control_surface::SurfaceUi,
    /// Add Command's picker, while one is open.
    pub picker: Option<command_picker::OpenPicker>,
    /// Detect Tempo or Detect Bars, while one runs.
    pub detect: Option<tempo_detect::DetectJob>,
    themes: ThemeSet,
    catalog: ThemeCatalog,
    theme: ThemeSettings,
    /// The OS's appearance, once it has said.
    os: Option<Appearance>,
    /// The theme's name the windows wear now.
    worn: String,
}

impl Default for SettingsState {
    fn default() -> Self {
        let themes = app_themes();
        let catalog = ThemeCatalog::new(themes.names().map(str::to_owned).collect::<Vec<_>>());
        Self {
            window: None,
            audio: Default::default(),
            latency: Default::default(),
            about: None,
            metronome: Default::default(),
            project: Default::default(),
            macros: Default::default(),
            surfaces: Default::default(),
            toolbar: Default::default(),
            shortcuts: Default::default(),
            surface: Default::default(),
            picker: None,
            detect: None,
            themes,
            catalog,
            theme: ThemeSettings::default(),
            os: None,
            worn: String::new(),
        }
    }
}

pub(crate) fn appearance(a: zonus_ui::Appearance) -> Appearance {
    match a {
        zonus_ui::Appearance::Dark => Appearance::Dark,
        zonus_ui::Appearance::Light => Appearance::Light,
    }
}

impl SettingsState {
    /// The Settings window, while it is open.
    pub(crate) fn window(&self) -> Option<WindowKey> {
        self.window.as_ref().map(|(w, _)| *w)
    }

    pub(crate) fn view_mut(&mut self) -> Option<&mut SettingsView> {
        self.window.as_mut().map(|(_, v)| v)
    }
}

impl ZonusApp {
    /// A command one of lane I's windows opens (Settings, Audio Settings, Project Settings), a
    /// macro, a setting's own command (Let FX Tails Ring After Stop), or Analyze's detections and
    /// Align Bars.
    pub(crate) fn settings_windows_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        self.run_macro(host, id)
            || self.general_command(host, id)
            || self.tempo_detect_command(host, id)
            || self.settings_command(host, id)
            || self.audio_settings_command(host, id)
            || self.project_settings_command(host, id)
    }

    /// An action from one of lane I's windows; false for anyone else's.
    pub(crate) fn settings_windows_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        self.picker_action(host, action)
            || self.settings_action(host, action)
            || self.audio_settings_action(host, action)
            || self.latency_action(host, action)
            || self.about_action(host, action)
            || self.project_settings_action(host, action)
    }

    /// When the loop is idle: the control surface's queue drained, a window the project changed
    /// under shown again. When lane I wants the loop again.
    pub(crate) fn settings_windows_idle(
        &mut self,
        host: &mut dyn Host,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        self.refresh_stale_project_settings(host.ui());
        let detect = self.poll_tempo_detect(host, now);
        let surface = self.pump_control_surface(host, now);
        [detect, surface].into_iter().flatten().min()
    }

    /// The close button of one of lane I's windows; false for another window.
    pub(crate) fn settings_windows_close(
        &mut self,
        host: &mut dyn Host,
        window: WindowKey,
    ) -> bool {
        self.settings_close(host, window)
            || self.audio_settings_close(host, window)
            || self.latency_close(host, window)
            || self.about_close(host, window)
            || self.project_settings_close(host, window)
    }

    /// At start: the user's theme files, the choice `ui.json` holds, and the theme it gives.
    pub(crate) fn start_theme(&mut self, host: &mut dyn Host) {
        let s = &mut self.settings_ui;
        if let Some(dir) = &self.model.dir {
            for (path, loaded) in s.themes.load_dir(&themes_dir(dir)) {
                match loaded {
                    Ok(l) => s.catalog.add_user(&l.name, issues(&l.issues)),
                    Err(e) => eprintln!("zonus: theme {} not loaded: {e}", path.display()),
                }
            }
        }
        s.theme = ThemeSettings::read(&self.model.settings);
        s.os = host.appearance().map(appearance);
        s.worn.clear();
        self.wear_theme(host.ui());
        self.start_general_settings(host);
    }

    /// The OS turned dark or light.
    pub(crate) fn appearance_changed(&mut self, ui: &mut Ui, a: zonus_ui::Appearance) {
        self.settings_ui.os = Some(appearance(a));
        self.wear_theme(ui);
        self.show_theme_page(ui);
    }

    /// Every window in the theme the choice gives, when it is another.
    fn wear_theme(&mut self, ui: &mut Ui) {
        let s = &mut self.settings_ui;
        let name = s.theme.active(&s.catalog, s.os).to_owned();
        if name != s.worn
            && let Some(theme) = s.themes.get(&name)
        {
            ui.set_theme(theme.clone());
            // The built-in devices' editors wear what the app wears.
            self.audio.set_device_theme(theme.to_json());
            s.worn = name;
        }
    }

    pub(crate) fn theme_page(&self) -> ThemePage {
        let s = &self.settings_ui;
        ThemePage::new(&s.catalog, &s.theme, s.os)
    }

    fn show_theme_page(&mut self, ui: &mut Ui) {
        let page = self.theme_page();
        if let Some((_, view)) = &mut self.settings_ui.window {
            view.appearance.show(ui, &page);
        }
    }

    /// File > Settings...: the window, opened once.
    pub(crate) fn settings_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::SETTINGS {
            return false;
        }
        if self.settings_ui.window().is_some() {
            return true;
        }
        let (w, h) = settings_view::SIZE;
        let spec = WindowSpec::new(settings_view::TITLE, Size::new(w, h));
        let page = self.theme_page();
        let (view, patterns, add) = self.metronome_shown();
        let (macros, renaming) = self.macros_shown();
        let context_menus = self.surface_shown(Surface::ContextMenus);
        let menus = self.surface_shown(Surface::MenuBar);
        let toolbar = self.toolbar_shown();
        let shortcuts = self.shortcuts_shown();
        let playback = self.playback_shown();
        let editing = self.editing_shown();
        let agent = self.agent_settings_rows();
        let midi_control = self.midi_control_shown();
        let shown = SettingsShown {
            shortcuts: shortcuts.shown(),
            midi_control: midi_control.shown(),
            theme: &page,
            ui_scale: self.ui_scale_preset(),
            playback: &playback,
            editing: &editing,
            metronome: MetronomeShown {
                view: &view,
                patterns: &patterns,
                add,
            },
            toolbar: &toolbar,
            context_menus: context_menus.shown(),
            menus: menus.shown(),
            macros: (&macros, renaming),
            agent: &agent,
        };
        if let Some(win) = host.open_window(spec)
            && let Some(root) = host.ui().root(win)
        {
            match SettingsView::build(host.ui(), root, shown) {
                Some(view) => {
                    self.settings_ui.window = Some((win, view));
                    // The monitor names what the hardware sends while the window is open.
                    self.set_surface_monitoring(true);
                }
                None => host.close_window(win),
            }
        }
        true
    }

    /// An action from the Settings window; false for anyone else's.
    pub(crate) fn settings_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        let Some((win, view)) = &mut self.settings_ui.window else {
            return false;
        };
        if host.ui().window_of(action.source) != Some(*win) && !view.owns(action) {
            return false;
        }
        let win = *win;
        match view.on_action(host.ui(), action) {
            Some(SettingsAction::Appearance(a)) => self.appearance_action(host, win, a),
            Some(SettingsAction::Playback(a)) => self.playback_action(host, a),
            Some(SettingsAction::Metronome(a)) => self.metronome_action(host, win, a),
            Some(SettingsAction::Editing(a)) => self.editing_action(host, a),
            Some(SettingsAction::Shortcuts(a)) => self.shortcuts_action(host, win, a),
            Some(SettingsAction::MidiControl(a)) => self.midi_control_action(host, win, a),
            Some(SettingsAction::Toolbar(a)) => self.toolbar_action(host, a),
            Some(SettingsAction::ContextMenus(a)) => {
                self.surface_action(host, Surface::ContextMenus, a)
            }
            Some(SettingsAction::Menus(a)) => self.surface_action(host, Surface::MenuBar, a),
            Some(SettingsAction::Macros(a)) => self.macros_action(host, win, a),
            Some(SettingsAction::Agent(a)) => self.agent_settings_action(host, win, a),
            None => {}
        }
        true
    }

    fn appearance_action(&mut self, host: &mut dyn Host, win: WindowKey, a: AppearanceAction) {
        match a {
            AppearanceAction::Theme(t) => {
                let s = &mut self.settings_ui;
                if s.theme.apply(&s.catalog, t) {
                    self.theme_changed(host);
                }
            }
            AppearanceAction::LoadTheme => self.load_themes(host, win),
            AppearanceAction::RevealThemes => self.reveal_themes(host, win),
            AppearanceAction::UiScale(i) => self.general_edit(
                host,
                zonus_app_core::general_settings::SettingEdit::UiScale(i),
            ),
        }
    }

    /// The choice stored, worn and shown.
    fn theme_changed(&mut self, host: &mut dyn Host) {
        let s = &self.settings_ui;
        s.theme.write(&mut self.model.settings);
        if let Some(dir) = &self.model.dir
            && let Err(e) = theme_settings::store(dir, &s.theme)
        {
            eprintln!("zonus: the theme was not saved: {e}");
        }
        self.wear_theme(host.ui());
        self.show_theme_page(host.ui());
    }

    /// "Load Theme...": each file picked is put into the themes folder, loaded, and the last one
    /// worn; what one got wrong shows on the page, a file that is no theme in an alert.
    fn load_themes(&mut self, host: &mut dyn Host, win: WindowKey) {
        let dialog = FileDialog::new()
            .title("Load a theme")
            .filter("Theme", &["json"]);
        let mut worn = None;
        for picked in host.pick_files(win, &dialog) {
            let path = match &self.model.dir {
                Some(dir) => match import_theme_file(&themes_dir(dir), &picked) {
                    Ok(p) => p,
                    Err(e) => {
                        not_loaded(host, win, &picked, &e.to_string());
                        continue;
                    }
                },
                None => picked.clone(),
            };
            let s = &mut self.settings_ui;
            match s.themes.load_file(&path) {
                Ok(l) => {
                    s.catalog.add_user(&l.name, issues(&l.issues));
                    // Loaded again: the theme worn may be this one, changed.
                    if s.worn == l.name {
                        s.worn.clear();
                    }
                    worn = Some(l.name);
                }
                Err(e) => not_loaded(host, win, &picked, &e),
            }
        }
        if let Some(name) = worn {
            let s = &mut self.settings_ui;
            s.theme.choose(&s.catalog, &name);
            self.theme_changed(host);
        }
    }

    /// "Show Themes Folder": made if it is not there, and opened in the file manager; an alert
    /// says why when it cannot be.
    fn reveal_themes(&mut self, host: &mut dyn Host, win: WindowKey) {
        let Some(dir) = self.model.dir.as_ref().map(|d| themes_dir(d)) else {
            return;
        };
        let shown = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|()| host.reveal(&dir));
        if let Err(e) = shown {
            let alert = Alert::new(
                AlertLevel::Warning,
                "Themes folder not shown",
                format!("{}: {e}", dir.display()),
            );
            host.alert(win, &alert);
        }
    }

    /// The Settings window's close button; false for another window.
    pub(crate) fn settings_close(&mut self, host: &mut dyn Host, window: WindowKey) -> bool {
        if self.settings_ui.window() != Some(window) {
            return false;
        }
        self.close_picker(host.ui());
        self.set_surface_monitoring(false);
        self.settings_ui.window = None;
        host.close_window(window);
        true
    }
}

fn issues(issues: &[zonus_ui::ThemeIssue]) -> Vec<String> {
    issues.iter().map(ToString::to_string).collect()
}

fn not_loaded(host: &mut dyn Host, win: WindowKey, path: &std::path::Path, why: &str) {
    let alert = Alert::new(
        AlertLevel::Warning,
        "Theme not loaded",
        format!("{}: {why}", path.display()),
    );
    host.alert(win, &alert);
}

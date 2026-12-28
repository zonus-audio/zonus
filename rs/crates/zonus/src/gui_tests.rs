//! The app driven as a person drives it: windows opened by the app itself, clicks on what an
//! assistive technology names, the actions handed back to the app as the winit shell hands them.

use std::collections::VecDeque;

use zonus_app_core::dock_layout::{MIXER, ROUTING};
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
use zonus_ui::accesskit::Role;
use zonus_ui::{Size, Ui, WindowKey};
use zonus_ui_testkit::Harness;
use zonus_ui_winit::{Alert, FileDialog, WindowSpec};

use super::*;

#[derive(Default)]
struct Script {
    exited: bool,
    /// Every window the app asked for, as it asked.
    opened: Vec<WindowSpec>,
    /// Every live window put above the others, or let go.
    pinned: Vec<(WindowKey, bool)>,
    /// Every smallest size given a live window's edges.
    min_sizes: Vec<(WindowKey, Option<Size>)>,
    /// The screen's work area, when a test gives one.
    work_area: Option<zonus_ui::Rect>,
    /// Where the windows are, when a test says.
    frame: Option<zonus_ui_winit::WindowFrame>,
    /// Every window put back somewhere.
    placed: Vec<(WindowKey, zonus_ui_winit::WindowFrame)>,
    titles: Vec<String>,
    alerts: Vec<Alert>,
    /// What the dialogs answer, in order; an empty queue cancels.
    answers: VecDeque<Option<usize>>,
    folders: VecDeque<PathBuf>,
    saves: VecDeque<PathBuf>,
    /// What File > Import's chooser answers, one list per call.
    files: VecDeque<Vec<PathBuf>>,
    /// Every path shown in the file manager.
    revealed: Vec<PathBuf>,
    /// Every window brought to the front.
    raised: Vec<WindowKey>,
    /// Every Save dialog asked, as asked.
    save_dialogs: Vec<FileDialog>,
}

struct TestHost<'a> {
    h: &'a mut Harness,
    s: &'a mut Script,
}

impl Host for TestHost<'_> {
    fn ui(&mut self) -> &mut Ui {
        &mut self.h.ui
    }
    fn open_window(&mut self, spec: WindowSpec) -> Option<WindowKey> {
        self.s.opened.push(spec.clone());
        Some(
            self.h
                .ui
                .add_window(Container::with_background(tokens::PANEL), spec.size, 1.0),
        )
    }
    fn work_area_at(&mut self, _p: zonus_ui::Point) -> Option<zonus_ui::Rect> {
        self.s.work_area
    }
    fn set_always_on_top(&mut self, window: WindowKey, on: bool) {
        self.s.pinned.push((window, on));
    }
    fn set_min_window_size(&mut self, window: WindowKey, size: Option<Size>) {
        self.s.min_sizes.push((window, size));
    }
    fn window_frame(&mut self, _window: WindowKey) -> Option<zonus_ui_winit::WindowFrame> {
        self.s.frame
    }
    fn place_window(&mut self, window: WindowKey, frame: &zonus_ui_winit::WindowFrame) {
        self.s.placed.push((window, *frame));
    }
    fn close_window(&mut self, window: WindowKey) {
        self.h.ui.remove_window(window);
    }
    fn exit(&mut self) {
        self.s.exited = true;
    }
    fn set_title(&mut self, _window: WindowKey, title: &str) {
        self.s.titles.push(title.into());
    }
    fn alert(&mut self, _window: WindowKey, alert: &Alert) -> Option<usize> {
        self.s.alerts.push(alert.clone());
        self.s.answers.pop_front().flatten()
    }
    /// The app's own dialog, shown for real; `Fixture::answer_questions` answers it from the
    /// queue as a press on its button would.
    fn ask(&mut self, window: WindowKey, alert: &Alert) -> Option<zonus_ui::WidgetId> {
        self.s.alerts.push(alert.clone());
        self.h
            .ui
            .show_dialog(window, crate::gui::host::dialog_of(alert))
    }
    /// What the person picks, a folder or a file, from the same queue.
    fn pick_file_or_folder(&mut self, _window: WindowKey, _dialog: &FileDialog) -> Option<PathBuf> {
        self.s.folders.pop_front()
    }
    fn pick_folder(&mut self, _window: WindowKey, _dialog: &FileDialog) -> Option<PathBuf> {
        self.s.folders.pop_front()
    }
    fn pick_files(&mut self, _window: WindowKey, _dialog: &FileDialog) -> Vec<PathBuf> {
        self.s.files.pop_front().unwrap_or_default()
    }
    fn save_file(&mut self, _window: WindowKey, dialog: &FileDialog) -> Option<PathBuf> {
        self.s.save_dialogs.push(dialog.clone());
        self.s.saves.pop_front()
    }
    fn raise_window(&mut self, window: WindowKey) {
        self.s.raised.push(window);
    }
    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        self.s.revealed.push(path.to_path_buf());
        Ok(())
    }
}

/// The app on the defaults and a fake device, its main window open and aimed at.
struct Fixture {
    app: ZonusApp,
    h: Harness,
    s: Script,
    backend: FakeAudioBackend,
}

impl Fixture {
    fn new() -> Self {
        Self::with_device(FakeDevice::interface("speakers", 0, 2))
    }

    /// The same on `speakers`, a fake device named "speakers" (inputs, a signal on them).
    fn with_device(speakers: FakeDevice) -> Self {
        Self::with_device_and_model(speakers, ShellModel::load(None))
    }

    /// The app started on `model` (its settings as a `ui.json` gives them).
    fn with_model(model: ShellModel) -> Self {
        Self::with_device_and_model(FakeDevice::interface("speakers", 0, 2), model)
    }

    fn with_device_and_model(mut speakers: FakeDevice, model: ShellModel) -> Self {
        speakers.info.is_default_output = true;
        speakers.info.is_default_input = true;
        let backend = FakeAudioBackend::new(vec![speakers]);
        let device = crate::audio::pick_device(&backend, None).unwrap();
        let audio = Audio::open(&backend, device, None).unwrap();
        let mut h = Harness::new(Size::new(100.0, 100.0));
        let mut s = Script::default();
        let mut app = ZonusApp::new(model, audio, AudioSettings::default());
        app.start(&mut TestHost {
            h: &mut h,
            s: &mut s,
        });
        let main = app.main_window().expect("a main view");
        h.set_window(main);
        h.frame();
        Self { app, h, s, backend }
    }

    /// The app called with the host, as the shell calls it.
    fn with<R>(&mut self, f: impl FnOnce(&mut ZonusApp, &mut TestHost) -> R) -> R {
        let mut host = TestHost {
            h: &mut self.h,
            s: &mut self.s,
        };
        let r = f(&mut self.app, &mut host);
        self.answer_questions();
        r
    }

    /// The questions the app asked in its own dialogs, answered in turn from `answers` (the
    /// alert's button index; an empty queue dismisses), each dialog closed as its press closes it.
    fn answer_questions(&mut self) {
        while let Some(&(id, buttons, _)) = self.app.questions.first() {
            let answer = self.s.answers.pop_front().flatten();
            let n = buttons.clamp(1, 3);
            let shown = answer.filter(|&a| a < n).map(|a| n - 1 - a);
            self.h.ui.close_popup(id);
            let mut host = TestHost {
                h: &mut self.h,
                s: &mut self.s,
            };
            self.app.question_answered(&mut host, id, shown);
        }
    }

    /// What the clicks reported, handed to the app; then a frame.
    fn deliver(&mut self) {
        let actions = self.h.take_actions();
        let mut host = TestHost {
            h: &mut self.h,
            s: &mut self.s,
        };
        self.app.actions(&mut host, actions);
        self.answer_questions();
        self.h.frame();
    }

    fn key(&mut self, shortcut: &str) -> bool {
        let s: zonus_ui::Shortcut = shortcut.parse().unwrap();
        let mut host = TestHost {
            h: &mut self.h,
            s: &mut self.s,
        };
        let used = self.app.key(&mut host, &s.press());
        self.answer_questions();
        self.h.frame();
        used
    }

    fn command(&mut self, id: CommandId) {
        let mut host = TestHost {
            h: &mut self.h,
            s: &mut self.s,
        };
        self.app.command(&mut host, id);
        self.answer_questions();
        self.h.frame();
    }

    /// What the status bar says, as its accessibility node gives it: the report while there is
    /// one, else the read-outs.
    fn status(&mut self) -> String {
        (self.h.access().all(Role::Status).into_iter())
            .find_map(|n| n.node.value().map(str::to_string))
            .expect("the status bar")
    }

    /// The text of a toolbar's live control, by how it starts.
    fn readout(&mut self, prefix: &str) -> String {
        let texts: Vec<String> = self
            .h
            .access()
            .all(Role::Label)
            .into_iter()
            .filter_map(|n| n.node.value().map(str::to_string))
            .collect();
        texts
            .iter()
            .find(|t| t.starts_with(prefix))
            .cloned()
            .unwrap_or_else(|| panic!("no readout starting {prefix:?}: {texts:?}"))
    }
}

fn main_has_frame(f: &Fixture) -> bool {
    f.s.opened.first().is_some_and(|w| w.decorations)
}

/// A copy of a corpus project in a fresh folder, so nothing a test does can reach the corpus.
fn corpus_copy(name: &str, tag: &str) -> Option<(PathBuf, PathBuf)> {
    let root = std::env::var_os("ZONUS_ORACLE_CORPUS")
        .map(PathBuf::from)
        .or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .map(|d| d.join("zonus-oracle-corpus-4/2026-10-19"))
                .find(|d| d.is_dir())
        })?;
    let src = root.join(name);
    if !src.is_dir() {
        println!("SKIPPED: no oracle corpus");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("zonus-gui-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let copy = dir.join("song.zproj");
    copy_dir(&src, &copy);
    Some((dir, copy))
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().filter_map(Result::ok) {
        let (p, dest) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            std::fs::copy(&p, &dest).unwrap();
        }
    }
}

/// Whether the Transport menu ticks `name`, read as an assistive technology reads it.
fn transport_menu_ticks(f: &mut Fixture, name: &str) -> bool {
    f.h.click_on(Role::MenuItem, Some("Transport"));
    f.deliver();
    let item = f.h.access().get(Role::MenuItemCheckBox, Some(name));
    let on = item.node.toggled() == Some(zonus_ui::accesskit::Toggled::True);
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    on
}

/// Window `win` rendered at scale 2 into the PPM file the environment variable `var` names, with
/// `suffix` before its extension; nothing without it.
fn snapshot_window_into(f: &mut Fixture, win: WindowKey, var: &str, suffix: &str) {
    let Some(path) = std::env::var_os(var) else {
        return;
    };
    let path = PathBuf::from(path);
    let path = path.with_file_name(format!(
        "{}{suffix}.ppm",
        path.file_stem().unwrap_or_default().to_string_lossy()
    ));
    let gpu = zonus_ui_wgpu::Gpu::headless().expect("a GPU");
    let now = f.h.now();
    let bg = f.h.ui.theme().window_background();
    let shot = zonus_ui_wgpu::Snapshot::take(&gpu, &mut f.h.ui, win, now, bg);
    shot.write_ppm(std::path::Path::new(&path)).unwrap();
}

#[path = "gui_tests_clips.rs"]
mod clips;
#[path = "gui_tests_shell.rs"]
mod shell;

#[path = "gui_tests_headers.rs"]
mod headers;
#[path = "gui_tests_routing_pads.rs"]
mod routing_pads;
#[path = "gui_tests_silenced.rs"]
mod silenced;
#[path = "gui_tests_status.rs"]
mod status;
#[path = "gui_tests_time_pitch.rs"]
mod time_pitch;
#[path = "gui_tests_toolbar_widgets.rs"]
mod toolbar_widgets;
#[path = "gui_tests_tracks_corner.rs"]
mod tracks_corner;
#[path = "gui_tests_warp_edit.rs"]
mod warp_edit;

#[path = "gui_tests_comps.rs"]
mod comps;
#[path = "gui_tests_take_rows.rs"]
mod take_rows;

#[path = "gui_tests_names.rs"]
mod names;
#[path = "gui_tests_overlays.rs"]
mod overlays;

#[path = "gui_tests_scroll.rs"]
mod scroll;

#[path = "gui_tests_import.rs"]
mod import;

#[path = "gui_tests_record.rs"]
mod record;

#[path = "gui_tests_bundle.rs"]
mod bundle;

#[path = "gui_tests_save_opened.rs"]
mod save_opened;

#[path = "gui_tests_clip_copy.rs"]
mod clip_copy;
#[path = "gui_tests_clip_verbs.rs"]
mod clip_verbs;
#[path = "gui_tests_loop_marks.rs"]
mod loop_marks;
#[path = "gui_tests_loop_warp.rs"]
mod loop_warp;
#[path = "gui_tests_new_track_drop.rs"]
mod new_track_drop;
#[path = "gui_tests_snapping.rs"]
mod snapping;

#[path = "gui_tests_midi_clips.rs"]
mod midi_clips;

#[path = "gui_tests_clip_audio.rs"]
mod clip_audio;

#[path = "gui_tests_devices.rs"]
mod devices;
#[path = "gui_tests_no_device.rs"]
mod no_device;

#[path = "gui_tests_freeze_undo.rs"]
mod freeze_undo;

#[path = "gui_tests_matrix.rs"]
mod matrix;
#[path = "gui_tests_mixer.rs"]
mod mixer;
#[path = "gui_tests_mixer_cue.rs"]
mod mixer_cue;
#[path = "gui_tests_mixer_inserts.rs"]
mod mixer_inserts;
#[path = "gui_tests_mixer_minis.rs"]
mod mixer_minis;
#[path = "gui_tests_mixer_names.rs"]
mod mixer_names;
#[path = "gui_tests_mixer_sends.rs"]
mod mixer_sends;
#[path = "gui_tests_mixer_vca.rs"]
mod mixer_vca;
#[path = "gui_tests_piano_roll.rs"]
mod piano_roll;
#[path = "gui_tests_routing_panel.rs"]
mod routing_panel;

#[test]
fn the_app_icon_parses() {
    let icon = zonus_ui::Vector::from_svg(crate::icon::ICON);
    assert!(icon.is_ok(), "icon.svg: {:?}", icon.err());
}

#[path = "gui_tests_view.rs"]
mod view;
#[path = "gui_tests_windows.rs"]
mod windows;

#[path = "gui_tests_browser.rs"]
mod browser;
#[path = "gui_tests_fx.rs"]
mod fx;
#[path = "gui_tests_inspector.rs"]
mod inspector;
#[path = "gui_tests_plugins.rs"]
mod plugins;
#[path = "gui_tests_preset_bundles.rs"]
mod preset_bundles;
#[path = "gui_tests_tag_vocabulary.rs"]
mod tag_vocabulary;

#[path = "gui_tests_device_windows.rs"]
mod device_windows;

#[path = "gui_tests_spectral.rs"]
mod spectral;

#[path = "gui_tests_waveform_colours.rs"]
mod waveform_colours;

#[path = "gui_tests_command_state.rs"]
mod command_state;
#[path = "gui_tests_midi_control.rs"]
mod midi_control;
#[path = "gui_tests_midi_keyboard.rs"]
mod midi_keyboard;

#[path = "gui_tests_settings.rs"]
mod settings;

#[path = "gui_tests_settings_questions.rs"]
mod settings_questions;

#[path = "gui_tests_macros_presets_commands.rs"]
mod macros_presets_commands;

#[path = "gui_tests_tempo_detect.rs"]
mod tempo_detect;

#[path = "gui_tests_toolbar_strip.rs"]
mod toolbar_strip;

#[path = "gui_tests_view_persist.rs"]
mod view_persist;

#[path = "gui_tests_anticipation.rs"]
mod anticipation;
#[path = "gui_tests_audio_settings.rs"]
mod audio_settings;
#[path = "gui_tests_performance.rs"]
mod performance;

#[path = "gui_tests_command_ticks.rs"]
mod command_ticks;
#[path = "gui_tests_floating_windows.rs"]
mod floating_windows;
#[path = "gui_tests_header_values.rs"]
mod header_values;
#[path = "gui_tests_header_write.rs"]
mod header_write;
#[path = "gui_tests_help.rs"]
mod help;
#[path = "gui_tests_input_need.rs"]
mod input_need;
#[path = "gui_tests_main_window.rs"]
mod main_window;
#[path = "gui_tests_recent.rs"]
mod recent;
#[path = "gui_tests_recovery.rs"]
mod recovery;
#[path = "gui_tests_workspaces.rs"]
mod workspaces;

#[path = "gui_tests_click_fill.rs"]
mod click_fill;

#[path = "gui_tests_context_sections.rs"]
mod context_sections;

#[path = "gui_tests_ruler_meter.rs"]
mod ruler_meter;

#[path = "gui_tests_theme_switch.rs"]
mod theme_switch;

#[path = "gui_tests_at_cursor.rs"]
mod at_cursor;

#[path = "gui_tests_tempo_point.rs"]
mod tempo_point;

#[path = "gui_tests_event_list.rs"]
mod event_list;
#[path = "gui_tests_tempo_table.rs"]
mod tempo_table;

#[path = "gui_tests_export.rs"]
mod export;
#[path = "gui_tests_fx_blocks.rs"]
mod fx_blocks;
#[path = "gui_tests_import_destination.rs"]
mod import_destination;
#[path = "gui_tests_import_logic.rs"]
mod import_logic;
#[path = "gui_tests_missing_marks.rs"]
mod missing_marks;
#[path = "gui_tests_tab_menu.rs"]
mod tab_menu;
#[path = "gui_tests_templates.rs"]
mod templates;

#[path = "gui_tests_fx_dry.rs"]
mod fx_dry;
#[path = "gui_tests_level_meters.rs"]
mod level_meters;
#[path = "gui_tests_monitoring.rs"]
mod monitoring;
#[path = "gui_tests_preroll.rs"]
mod preroll;
#[path = "gui_tests_rig.rs"]
mod rig;

#[path = "gui_tests_native_package.rs"]
mod native_package;

#[path = "gui_tests_agent.rs"]
mod agent;

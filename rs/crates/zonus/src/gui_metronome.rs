//! Settings > Metronome (lane I, P6 step 9) and the one place the click is handed its settings (the
//! C++ `applyMetronomeSettings`): when it clicks, its rate, each accent's sound or sample, and the
//! accent patterns -- the user's, with the open project's overrides on top. On and off stay the
//! Transport's (Toggle Metronome); where the click goes is the busses' (`publish_bus_routing`).
//! Every edit is stored over `ui.json` as it is now and handed to the engine at once.

use std::path::PathBuf;

use zonus_app_core::metronome_accents::click_sample_folder;
use zonus_app_core::metronome_page::{self as page, MetronomeView};
use zonus_app_core::metronome_settings::{adopt_click_sample, click_config};
use zonus_app_core::pattern_editor::{
    DENOMINATORS, NUMERATORS, PatternEditor, PatternRow, UserPatterns,
};
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_ui::metronome_view::MetronomeAction;
use zonus_app_ui::pattern_editor_view::PatternAction;
use zonus_model::click_notes::{NUM_SOUNDING_ACCENTS, SOUNDING_ACCENTS};
use zonus_ui::WindowKey;
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use super::{Host, ZonusApp};

#[derive(Default)]
pub(crate) struct MetronomeUi {
    pub editor: Option<PatternEditor>,
    /// The sample files the engine was last given, so they are decoded only when they change.
    files: Option<[Option<PathBuf>; NUM_SOUNDING_ACCENTS]>,
}

impl ZonusApp {
    fn click_folder(&self) -> Option<PathBuf> {
        self.model.dir.as_deref().map(click_sample_folder)
    }

    /// The click handed its settings, the open project's overrides on top (C++
    /// `applyMetronomeSettings`); cheap enough for every rebuild, since a sample is decoded only
    /// when its file changed.
    pub(crate) fn apply_metronome(&mut self) {
        let p = &self.session.project;
        let (patterns, sounds) = (p.metronome_pattern_overrides(), p.metronome_overrides());
        let folder = self.click_folder();
        let c = click_config(
            &self.model.settings,
            Some((&patterns, &sounds)),
            folder.as_deref(),
        );
        let m = self.audio.handle.metronome_settings();
        m.set_run_during(c.during_playback, c.during_recording);
        m.set_subdivision(c.subdivision);
        m.set_stride(c.stride);
        m.set_patterns(&c.patterns);
        for (a, s) in SOUNDING_ACCENTS.iter().zip(c.sounds) {
            m.set_sound(*a, s);
        }
        if self.settings_ui.metronome.files.as_ref() != Some(&c.sample_files) {
            for e in m.set_sample_files(&c.sample_files) {
                if !e.is_empty() {
                    eprintln!("zonus: click sample: {e}");
                }
            }
            self.settings_ui.metronome.files = Some(c.sample_files);
        }
    }

    /// The page and the pattern rows as the settings and the open project hold them.
    pub(crate) fn metronome_shown(&mut self) -> (MetronomeView, Vec<PatternRow>, (i32, i32)) {
        let signatures = self
            .session
            .project
            .meter_map()
            .points()
            .iter()
            .map(|p| p.sig)
            .collect();
        let editor = self
            .settings_ui
            .metronome
            .editor
            .get_or_insert_with(|| PatternEditor::new(signatures));
        let overrides = self.session.project.metronome_pattern_overrides();
        let source = UserPatterns {
            table: &self.model.settings.metronome_patterns,
            overridden: overrides.signatures(),
        };
        let rows = editor.rows(&source);
        let add = (editor.add_numerator, editor.add_denominator);
        let view = page::view(&self.model.settings, self.click_folder().as_deref());
        (view, rows, add)
    }

    /// What the user did on the page, carried out.
    pub(crate) fn metronome_action(
        &mut self,
        host: &mut dyn Host,
        win: WindowKey,
        a: MetronomeAction,
    ) {
        use zonus_app_core::metronome_page::MetronomeEdit as E;
        let edit = match a {
            MetronomeAction::DuringPlayback(on) => E::DuringPlayback(on),
            MetronomeAction::DuringRecording(on) => E::DuringRecording(on),
            MetronomeAction::Subdivision(i) => E::Subdivision(i),
            MetronomeAction::Stride(i) => E::Stride(i),
            MetronomeAction::Cell(accent, column, v) => match column {
                0 => E::Level(accent, v),
                2 => E::Hz(accent, v),
                3 => E::Length(accent, v),
                4 => E::Note(accent, v),
                5 => E::Velocity(accent, v),
                _ => return,
            },
            MetronomeAction::MidiChannel(v) => E::MidiChannel(v),
            MetronomeAction::UseTone(accent) => E::Sample(accent, None),
            MetronomeAction::ChooseSample(accent) => match self.choose_click_sample(host, win) {
                Some(name) => E::Sample(accent, Some(name)),
                None => return,
            },
            MetronomeAction::Pattern(PatternAction::Cycle(sig, beat)) => {
                let editor = self
                    .settings_ui
                    .metronome
                    .editor
                    .get_or_insert_with(|| PatternEditor::new(vec![]));
                let source = UserPatterns {
                    table: &self.model.settings.metronome_patterns,
                    overridden: vec![],
                };
                E::Pattern(sig, Some(editor.cycled(&source, sig, beat)))
            }
            MetronomeAction::Pattern(PatternAction::Reset(sig)) => E::Pattern(sig, None),
            MetronomeAction::Pattern(PatternAction::AddNumerator(i)) => {
                if let Some(e) = &mut self.settings_ui.metronome.editor {
                    e.add_numerator = NUMERATORS.start() + i as i32;
                }
                return;
            }
            MetronomeAction::Pattern(PatternAction::AddDenominator(i)) => {
                if let Some(e) = &mut self.settings_ui.metronome.editor {
                    e.add_denominator = DENOMINATORS.get(i).copied().unwrap_or(4);
                }
                return;
            }
            MetronomeAction::Pattern(PatternAction::Add) => {
                // Listing a signature changes nothing about the click: no save.
                if let Some(e) = &mut self.settings_ui.metronome.editor {
                    e.add();
                }
                self.show_metronome_page(host.ui());
                return;
            }
        };
        if page::apply(&mut self.model.settings, edit) {
            self.store_metronome();
            self.apply_metronome();
        }
        self.show_metronome_page(host.ui());
    }

    /// A sound file picked, checked and copied into the click folder; its name, or None (an alert
    /// says why).
    fn choose_click_sample(&mut self, host: &mut dyn Host, win: WindowKey) -> Option<String> {
        let folder = self.click_folder()?;
        let dialog = FileDialog::new().title("Choose a click sound").filter(
            "Audio",
            &["wav", "aif", "aiff", "flac", "ogg", "mp3", "m4a"],
        );
        let picked = host.pick_files(win, &dialog).into_iter().next()?;
        match adopt_click_sample(&picked, &folder) {
            Ok(name) => Some(name),
            Err(e) => {
                host.alert(
                    win,
                    &Alert::new(AlertLevel::Warning, "This file cannot be the click", e),
                );
                None
            }
        }
    }

    /// The metronome's keys written over `ui.json` as it is now.
    fn store_metronome(&mut self) {
        let Some(dir) = &self.model.dir else {
            return;
        };
        let mine = self.model.settings.clone();
        if let Err(e) = UiSettings::update_file(dir, |d| page::take_metronome_keys(d, &mine)) {
            eprintln!("zonus: the metronome settings were not saved: {e}");
        }
    }

    pub(crate) fn show_metronome_page(&mut self, ui: &mut zonus_ui::Ui) {
        let (view, rows, add) = self.metronome_shown();
        if let Some(v) = self.settings_ui.view_mut() {
            v.metronome.show(ui, &view, &rows, add);
        }
    }
}

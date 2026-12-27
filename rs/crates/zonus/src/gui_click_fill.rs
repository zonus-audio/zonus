//! Edit > Clip > Fill with Click in the app (C++ `fillSelectedClipsWithClick`): its dialog over the
//! lanes, opened from the user's metronome, and the fill as one undo step -- the Metronome put on
//! the tracks that cannot play the click when the dialog says so.

use zonus_app_core::click_fill;
use zonus_app_ui::fill_click_popup::{ClickAction, FillClickPopup};
use zonus_ui::{Placement, Rect, Ui};

use super::ZonusApp;

impl ZonusApp {
    /// The dialog for the selected MIDI clips; nothing without one.
    pub(crate) fn fill_with_click(&mut self, ui: &mut Ui) {
        let clips = click_fill::selected_midi_clips(&self.session.project, &self.view);
        if clips.is_empty() {
            self.status(ui, "Select a MIDI clip to fill with a click");
            return;
        }
        let Some(lanes) = self.main_arrangement().map(|p| p.lanes) else {
            return;
        };
        let Some(r) = ui.rect(lanes) else {
            return;
        };
        let initial = click_fill::initial(&self.model.settings);
        let without = self.session.project.tracks_without_instrument(&clips).len();
        let at = Rect::new(r.x + (r.w / 2.0 - 230.0).max(0.0), r.y + 20.0, 1.0, 1.0);
        let popup = FillClickPopup::new(initial, clips.len(), without);
        if ui.open_popup(lanes, popup, at, Placement::At).is_some() {
            self.click_fill = Some(clips);
        }
    }

    /// The dialog's Fill: the clips it was opened for, filled.
    pub(crate) fn click_fill_event(&mut self, ui: &mut Ui, ClickAction(choice): ClickAction) {
        let Some(clips) = self.click_fill.take() else {
            return;
        };
        let patterns = self.audio.handle.metronome_settings().current_patterns();
        let had = click_fill::metronomes(&self.session.project);
        let wanted = choice.add_player
            && !self
                .session
                .project
                .tracks_without_instrument(&clips)
                .is_empty();
        let filled = self.session.project.fill_midi_clips_with_click(
            &clips,
            &choice.voice,
            choice.rate,
            patterns.as_ref(),
            choice.add_player,
        );
        // A Metronome may have come: the engine builds the tracks again.
        self.after_clip_edit(ui);
        let missing = wanted && click_fill::metronomes(&self.session.project) == had;
        self.status(ui, &click_fill::filled_text(filled, missing));
    }
}

impl ZonusApp {
    /// Track > Add Click Track (C++ `addClickTrack`): the Metronome device on a track of its own
    /// with a click clip over the song -- from the timeline's start to the end of the bar the
    /// content ends in, at the user's metronome rate and accents -- kept out of the master, and
    /// selected. Without the Metronome device there is nothing to play the click: it says so.
    pub(crate) fn add_click_track(&mut self, host: &mut dyn super::Host) {
        let t = self.audio.transport().clone();
        let p = &self.session.project;
        let end = zonus_app_core::arrangement::content_end_seconds(p, &p.tempo_map());
        // The transport's beat at the content's end places it, as every new clip.
        let end_samples = (end * t.sample_rate()).round() as i64;
        let end_tick = zonus_model::tempo_map::beats_to_ticks(t.timing_at(end_samples, 0, 0).ppq);
        let choice = click_fill::initial(&self.model.settings);
        let patterns = self.audio.handle.metronome_settings().current_patterns();
        let track = self.session.project.add_click_track(
            end_tick,
            &choice.voice,
            choice.rate,
            patterns.as_ref(),
        );
        if track.is_nil() {
            if let Some(w) = self.main_window() {
                let alert = zonus_ui_winit::Alert::new(
                    zonus_ui_winit::AlertLevel::Warning,
                    "No click track",
                    "The Metronome device is not available, so there is nothing to play the click.",
                );
                host.alert(w, &alert);
            }
            return;
        }
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        // Silent until its output is set: the in-ear bus.
        self.view.select_track(Some(track));
        self.refresh_arrangement(host.ui());
        self.show_title(host);
    }
}

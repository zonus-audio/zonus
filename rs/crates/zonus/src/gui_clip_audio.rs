//! The clip verbs that read a clip's audio (C++ `normalizeClip`, `explodeClipsToTracks`,
//! `glueClips`, `flattenSelectedTrackComps`): the engine measures, counts channels or renders,
//! the model makes the one undo step. Normalize from the menu reaches every selected audio clip, from the command the one.

use zonus_app_core::clip_commands::{glue_midi_selection, is_midi};
use zonus_app_core::commands::{self, CommandId};
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// Normalize, Explode to Tracks, Glue Clips, Flatten Comps; false for any other command.
    pub(crate) fn clip_audio_command(&mut self, ui: &mut Ui, id: CommandId) -> bool {
        match id {
            commands::NORMALIZE_CLIPS => {
                if let &[c] = self.view.selected_clips() {
                    self.normalize_clips(ui, &[c]);
                }
            }
            commands::EXPLODE_CLIP_TO_TRACKS => self.explode_selection(ui),
            commands::GLUE_CLIPS => self.glue_selection(ui),
            commands::FLATTEN_COMPS => self.flatten_selected_track(ui),
            _ => return false,
        }
        true
    }

    /// Each audio clip's gain set so it peaks at 0 dBFS, as one undo step.
    pub(crate) fn normalize_clips(&mut self, ui: &mut Ui, clips: &[Uuid]) {
        let mark = self.session.project.graph().history_mark();
        for &clip in clips {
            self.measure_and_normalize_clip(clip);
        }
        self.session.project.graph_mut().merge_history_since(mark);
        self.after_clip_edit(ui);
    }

    pub(super) fn measure_and_normalize_clip(&mut self, clip: Uuid) -> bool {
        let project = &mut self.session.project;
        if is_midi(project, clip) {
            return false;
        }
        let Some(peak) = self.audio.handle.clip_window_peak(project, clip) else {
            return false;
        };
        project.normalize_clip(clip, peak);
        true
    }

    /// The selected clips with a source of two channels or more, and how many each has.
    fn explodable(&mut self) -> Vec<(Uuid, usize)> {
        let p = &mut self.session.project;
        let mut out = Vec::new();
        for &c in self.view.selected_clips() {
            if let Some(n) = self.audio.handle.clip_source_channels(p, c)
                && p.can_explode_clip(c, n)
            {
                out.push((c, n));
            }
        }
        out
    }

    /// Whether Explode to Tracks has anything to act on (C++ `canExplodeSelection`), asked as a
    /// menu opens: the channels from the media file's header, never by building the clip, which
    /// reads its whole source (2.4 s for a long one).
    pub(crate) fn can_explode_selection(&self) -> bool {
        let p = &self.session.project;
        let Some(dir) = p.media_dir() else {
            return false;
        };
        self.view.selected_clips().iter().any(|&c| {
            let channels = p
                .graph()
                .get_box(c)
                .map(|b| b.get(zonus_model::schema::key::MEDIA).to_text())
                .filter(|m| !m.is_empty())
                .and_then(|m| zonus_wav::read_info(dir.join(m)).ok())
                .map(|i| usize::from(i.spec.channels));
            channels.is_some_and(|n| p.can_explode_clip(c, n))
        })
    }

    /// A track per channel of each multichannel clip selected; the new clips selected.
    fn explode_selection(&mut self, ui: &mut Ui) {
        let todo = self.explodable();
        let created = self.session.project.explode_clips_to_tracks(&todo);
        if !created.is_empty() {
            self.view.select_clips(created);
            self.after_clip_edit(ui);
        }
    }

    /// Glue Clips, one undo step: the selected audio clips on the first one's track rendered into
    /// one, its audio written into the project's media; the selected MIDI clips on the first one's
    /// track consolidated as they play (`clip_commands::glue_midi_selection`). What was glued is
    /// selected.
    fn glue_selection(&mut self, ui: &mut Ui) {
        let mark = self.session.project.graph().history_mark();
        let mut glued = Vec::new();
        glued.extend(self.glue_audio_selection(ui));
        let midi = glue_midi_selection(&mut self.session.project, &self.view);
        if !midi.is_nil() {
            glued.push(midi);
        }
        self.session.project.graph_mut().merge_history_since(mark);
        if !glued.is_empty() {
            self.view.select_clips(glued);
        }
        self.after_clip_edit(ui);
    }

    /// Glue's audio half; the glued clip, none when fewer than two audio clips share the first
    /// one's track or the render could not be written.
    fn glue_audio_selection(&mut self, ui: &mut Ui) -> Option<Uuid> {
        let p = &mut self.session.project;
        let clips: Vec<Uuid> = (self.view.selected_clips().iter())
            .copied()
            .filter(|c| !is_midi(p, *c))
            .collect();
        if clips.len() < 2 {
            return None;
        }
        let track = clips.first().and_then(|c| p.track_of_clip(*c))?;
        let render = self.audio.handle.render_clips(p, track, &clips)?;
        let rate = self.audio.rate();
        let (media, peaks) = self.import_folders();
        let file =
            match zonus_engine::clip_audio::write_media(&media, &peaks, &render.audio, rate, "") {
                Ok(f) => f,
                Err(e) => {
                    self.status(ui, &format!("Glue failed: {e}"));
                    return None;
                }
            };
        let glued = self
            .session
            .project
            .glue_clips(track, &clips, &file, render.start);
        (!glued.is_nil()).then_some(glued)
    }

    /// Every comp on the selected track rendered as it plays and put back as a clip, one undo step
    /// (C++ `flattenSelectedTrackComps`). Nothing on a track without comps.
    fn flatten_selected_track(&mut self, ui: &mut Ui) {
        let Some(track) = self.view.selected_track() else {
            return;
        };
        let p = &mut self.session.project;
        if p.comp_group_ids(track).is_empty() {
            return;
        }
        // Rendered first, while the takes are still there to render from.
        let renders = self.audio.handle.render_comp_groups(p, track);
        let rate = self.audio.rate();
        let (media, peaks) = self.import_folders();
        let mut baked = Vec::new();
        for r in renders {
            match zonus_engine::clip_audio::write_media(&media, &peaks, &r.audio, rate, "") {
                Ok(file) => baked.push((file, r.start)),
                Err(e) => {
                    self.status(ui, &format!("Flatten failed: {e}"));
                    return;
                }
            }
        }
        if baked.is_empty() {
            return;
        }
        let made = self.session.project.flatten_comp_groups(track, &baked);
        if !made.is_empty() {
            self.view.select_clips(made);
        }
        self.after_clip_edit(ui);
    }
}

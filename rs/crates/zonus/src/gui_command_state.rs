//! Whether a command can run now (lane I; C++ `getCommandInfo`'s `setActive`): the facts gathered
//! fresh from the session, the view and the clipboard each time they are asked for, and app-core's
//! `command_state` answering from them. The menus grey what cannot run, the toolbars dim it, and
//! `command` -- where keys, menus, toolbar buttons and macro steps all arrive -- refuses it.

use zonus_app_core::command_state::{self, CommandFacts, MouseFacts};
use zonus_app_core::commands::CommandId;
use zonus_app_core::{comp_edit, time_pitch, vca_coalesce};

use super::ZonusApp;

/// Explode to Tracks' last answer, with the selected clips and the history mark it was given for.
pub(crate) type ExplodeKnown =
    std::cell::RefCell<Option<((Vec<zonus_box::Uuid>, zonus_box::HistoryMark), bool)>>;

impl ZonusApp {
    /// What the commands' conditions read, as things are now.
    pub(crate) fn command_facts(&self) -> CommandFacts {
        let clipboard = !self.clipboard.is_empty();
        let mut facts =
            command_state::gather(&self.session.project, &self.view, clipboard, self.key_focus);
        facts.midi_editor = self
            .roll_has_focus()
            .then(|| self.piano_roll.roll.command_facts());
        // The docked FX panel's block clipboard (lane G).
        facts.fx_block = Some((self.fx.panel.can_copy(), self.fx.panel.can_paste()));
        facts.mouse = Some(self.mouse_facts());
        // The five the panels answered in C++ (`canExplodeSelection`, `coalesceReasonForSelection`,
        // `playheadOverSelectedClip`, `warpMarkerAtPlayhead`, `hasSelectedCompAtPlayhead`).
        let p = &self.session.project;
        let playhead = self.audio.transport().position();
        let (over, marker) =
            time_pitch::playhead_facts(p, &self.view, playhead, self.warp_tolerance());
        facts.can_explode = Some(self.can_explode_now());
        facts.coalesce_vca = Some(vca_coalesce::reason(p, self.view.selected_track()).is_none());
        facts.playhead_over_selected_clip = Some(over);
        facts.warp_marker_at_playhead = Some(marker);
        facts.comp_at_playhead =
            Some(comp_edit::selected_comp_at(p, &self.view, playhead).is_some());
        facts
    }

    /// Explode to Tracks' answer, kept while the selection and the history stay as they were:
    /// the facts are gathered on every idle turn, and the answer reads media file headers.
    fn can_explode_now(&self) -> bool {
        let key = (
            self.view.selected_clips().to_vec(),
            self.session.project.graph().history_mark(),
        );
        if let Some((k, known)) = &*self.explode_known.borrow()
            && *k == key
        {
            return *known;
        }
        let known = self.can_explode_selection();
        *self.explode_known.borrow_mut() = Some((key, known));
        known
    }

    /// The pointer over the lanes (lane A; C++ `hasMouseCursor`, `canAddRegionToPlayhead`,
    /// `clipUnderMouseCanWarp`, a marker within reach for Delete Warp Marker at Mouse).
    fn mouse_facts(&self) -> MouseFacts {
        let (clip, at) = self.warp_under_mouse();
        let p = &self.session.project;
        let warpable = clip.filter(|c| p.can_warp_clip(*c).is_ok());
        let marker = (warpable.zip(at)).is_some_and(|(c, a)| {
            time_pitch::marker_near(p, c, a, self.warp_tolerance()).is_some()
        });
        MouseFacts {
            has_cursor: at.is_some(),
            can_add_region_to_playhead: at.is_some_and(|a| a != self.audio.transport().position()),
            clip_can_warp: warpable.is_some(),
            warp_marker: marker,
        }
    }

    /// Which commands can run now, for a refresh of the menus and the toolbars.
    /// A macro when its first step can run (C++ `macroCommandInfo`).
    pub(crate) fn enabled(&self) -> impl Fn(CommandId) -> bool + use<> {
        let facts = self.command_facts();
        let macros = self.model.macros.clone();
        move |id| {
            let step = |c: CommandId| command_state::enabled(c, &facts);
            if zonus_app_core::macros::is_macro_id(id) {
                return macros.first_step(id).is_some_and(step);
            }
            step(id)
        }
    }

    /// Whether `id` can run now: gathered fresh, so a call right after an edit sees it.
    pub(crate) fn command_enabled(&self, id: CommandId) -> bool {
        let facts = self.command_facts();
        (self.model).command_enabled(id, &|c| command_state::enabled(c, &facts))
    }
}

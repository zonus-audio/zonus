//! Tab and ⇧Tab in the arrangement's name fields (`name_tab.rs`): the name typed is committed by
//! the field first; then the next name of the same kind is selected, as a click would, and opens.

use zonus_app_core::arrangement_naming as naming;
use zonus_app_core::comp_menus::CompMenuTarget;
use zonus_app_core::name_tab as tab;
use zonus_ui::Ui;

use super::ZonusApp;
use super::clips::NameTarget;

impl ZonusApp {
    /// Tab in the field that named `from`.
    pub(crate) fn name_tab(&mut self, ui: &mut Ui, from: NameTarget, forward: bool) {
        let p = &self.session.project;
        match from {
            NameTarget::Track(id) => {
                let Some(next) = tab::next_track(&self.arrangement, id, forward) else {
                    return;
                };
                self.view.clear_clip_selection();
                self.view.clear_comp_selection();
                self.view.select_track(Some(next));
                self.refresh_arrangement(ui);
                self.open_track_name(ui, next);
            }
            // Not selected: a number is typed without selecting its track, as in the mixer.
            NameTarget::TrackValue(id, v) => {
                if let Some(next) = self.arrangement.next_value(p, id, v, forward) {
                    self.open_header_value(ui, next, v);
                }
            }
            NameTarget::Lanes(t) if t.kind == naming::Kind::Clip => {
                let Some((clip, track)) = tab::next_clip(p, t.id, forward) else {
                    return;
                };
                self.view.select_clip(clip);
                self.view.select_track(Some(track));
                self.show_arrangement(ui);
                self.open_clip_name(ui, clip);
            }
            NameTarget::Lanes(t) if t.kind == naming::Kind::Take => {
                let (Some(take), Some(comp)) =
                    (tab::next_take(p, t.id, forward), p.comp_of_take(t.id))
                else {
                    return;
                };
                self.view.select_take(take);
                self.show_arrangement(ui);
                let target = CompMenuTarget::Take {
                    comp,
                    take,
                    zone: None,
                };
                self.open_comp_name(ui, target);
            }
            // Not selected: selecting a comp switches what plays, and naming one does not ask that.
            NameTarget::Lanes(t) if t.kind == naming::Kind::CompChip => {
                let Some(index) = t.index.and_then(|i| tab::next_chip(p, t.id, i, forward)) else {
                    return;
                };
                let target = CompMenuTarget::Chip {
                    comp: t.id,
                    index: index as i32,
                };
                self.open_comp_name(ui, target);
            }
            NameTarget::TempoBpm { index, .. } => {
                let len = p.tempo_map().points().len();
                if let Some(next) = tab::next_index(len, index, forward) {
                    self.open_tempo_bpm(ui, next);
                }
            }
            NameTarget::Marker { index, .. } => {
                let len = p.markers().markers().len();
                let next = usize::try_from(index)
                    .ok()
                    .and_then(|i| tab::next_index(len, i, forward));
                if let Some(next) = next {
                    self.open_marker_name(ui, next as i32);
                }
            }
            NameTarget::Lanes(_)
            | NameTarget::EnvelopeValue { .. }
            | NameTarget::Meter(_)
            | NameTarget::Layout { .. } => {}
        }
    }
}

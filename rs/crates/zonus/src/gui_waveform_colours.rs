//! The waveform colours editor in the app (C++ `launchWaveformColoursCallout` and
//! `launchProjectColoursCallout`): opened from a track's or a clip's menu where the menu was, or
//! from View > Waveforms > Waveform Colours... at the top of the lanes; every change written at
//! once and the lanes recoloured under it. View properties: no undo step.

use zonus_app_core::waveform_colours::{self as wc, ColoursTarget};
use zonus_app_ui::waveform_colours_popup::{ColoursAction, WaveformColoursPopup, show_colours};
use zonus_ui::{Placement, Rect, Ui, WidgetId};

use super::ZonusApp;

impl ZonusApp {
    /// The editor for `target`, where the menu it was chosen from opened.
    pub(crate) fn open_waveform_colours(&mut self, ui: &mut Ui, target: ColoursTarget) {
        let Some((owner, at)) = self.menu_anchor else {
            return;
        };
        self.open_colours_at(ui, owner, at, target);
    }

    /// The project's editor at the top of the lanes (View > Waveforms > Waveform Colours...).
    pub(crate) fn open_project_colours(&mut self, ui: &mut Ui) {
        let Some(lanes) = self.main_arrangement().map(|p| p.lanes) else {
            return;
        };
        let Some(r) = ui.rect(lanes) else {
            return;
        };
        let at = Rect::new(r.x + (r.w / 2.0 - 165.0).max(0.0), r.y + 20.0, 1.0, 1.0);
        self.open_colours_at(ui, lanes, at, ColoursTarget::Project);
    }

    pub(crate) fn open_colours_at(
        &mut self,
        ui: &mut Ui,
        owner: WidgetId,
        at: Rect,
        target: ColoursTarget,
    ) {
        let view = wc::view(&self.session.project, &target);
        let swap = self
            .main_view()
            .and_then(|i| self.views[i].1.icon(ui, "svg:arrow-left-right"));
        if let Some(popup) = ui.open_popup(
            owner,
            WaveformColoursPopup::new(view, swap),
            at,
            Placement::At,
        ) {
            self.colours_editors.push((popup, target));
        }
    }

    /// The editors that closed let go: a popup's last action, its close, comes from a widget no
    /// longer in a window, which no view takes.
    pub(crate) fn forget_closed_colours(&mut self, ui: &Ui) {
        self.colours_editors.retain(|(p, _)| ui.rect(*p).is_some());
    }

    /// What an open editor reported.
    pub(crate) fn waveform_colours_event(
        &mut self,
        ui: &mut Ui,
        popup: WidgetId,
        a: ColoursAction,
    ) {
        let Some(k) = self.colours_editors.iter().position(|(p, _)| *p == popup) else {
            return;
        };
        match a {
            ColoursAction::OpenProject => {
                // Beside the one it was opened from.
                let at = ui.rect(popup).map_or(Rect::new(0.0, 0.0, 1.0, 1.0), |r| {
                    Rect::new(r.x + r.w + 4.0, r.y, 1.0, 1.0)
                });
                self.open_colours_at(ui, popup, at, ColoursTarget::Project);
            }
            ColoursAction::Edit(edit) => {
                let target = self.colours_editors[k].1.clone();
                if wc::apply(&mut self.session.project, &target, edit) {
                    self.refresh_arrangement(ui);
                    // Every open editor follows: a track's shows the project's hues it follows.
                    for (p, t) in self.colours_editors.clone() {
                        show_colours(ui, p, wc::view(&self.session.project, &t));
                    }
                }
            }
        }
    }
}

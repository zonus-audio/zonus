//! Colour > Custom... from the clip's, the track's, the envelope lane's and the marker's menus
//! (C++ `launchColourCallout`): the toolkit's colour picker opened where the menu was, the
//! palette on it, the colour set live as it is picked and kept as one undo step
//! (`colour_pick`).

use zonus_app_core::colour_pick::{ColourPick, ColourTarget};
use zonus_ui::{ColourAction, ColourPopup, Placement, Rect, Ui, WidgetId};

use super::ZonusApp;

impl ZonusApp {
    /// A context menu opened at `widget`'s point (x, y): where a picker chosen from it opens.
    pub(crate) fn remember_menu_at(&mut self, ui: &Ui, widget: WidgetId, x: f32, y: f32) {
        self.menu_anchor = ui
            .rect(widget)
            .map(|r| (widget, Rect::new(r.x + x, r.y + y, 1.0, 1.0)));
    }

    /// The picker for `target`'s colour, where the menu it was chosen from opened.
    pub(crate) fn open_colour(&mut self, ui: &mut Ui, target: ColourTarget) {
        let Some((owner, at)) = self.menu_anchor else {
            return;
        };
        let pick = ColourPick::begin(&self.session.project, target, palette_first());
        let palette: Vec<_> = zonus_app_core::header_menu::PALETTE
            .iter()
            .map(|(argb, _)| zonus_app_ui::colours::from_argb(*argb))
            .collect();
        let initial = zonus_app_ui::colours::from_argb(pick.shown);
        let popup = ColourPopup::new(initial).with_palette(&palette);
        if let Some(id) = ui.open_popup(owner, popup, at, Placement::At) {
            self.colour_pick = Some(pick);
            self.colour_popup = Some(id);
        }
    }

    /// Forgets a pick whose picker closed without a commit (Escape, or unchanged).
    pub(crate) fn drop_closed_colour_pick(&mut self, ui: &Ui) {
        if self.colour_popup.is_some_and(|popup| !ui.contains(popup)) {
            self.colour_pick = None;
            self.colour_popup = None;
        }
    }

    /// The open picker's colour, live, or kept as it closes.
    pub(crate) fn colour_event(&mut self, ui: &mut Ui, action: ColourAction) {
        let Some(pick) = self.colour_pick else {
            return;
        };
        let (c, done) = match action {
            ColourAction::Changed(c) => (c, false),
            ColourAction::Committed(c) => (c, true),
        };
        let before = self.session.project.graph().history_mark();
        pick.changed(&mut self.session.project, zonus_app_ui::colours::to_argb(c));
        // Back on its first colour the picker undoes its own step, which must not cost the agent
        // session its checkpoint.
        self.agent_history_moved(before);
        if done {
            self.colour_pick = None;
            self.colour_popup = None;
        }
        self.refresh_arrangement(ui);
        self.show_mixer(ui);
    }
}

fn palette_first() -> u32 {
    zonus_app_core::header_menu::PALETTE[0].0
}

//! A name field stays over the name it names (C++ `keepNameEntryAnchored`): a scroll, a zoom or a
//! model change that moves the name ends the edit, keeping what was typed -- only Esc loses it.
//! The field is placed once, where it opened, so left open it would sit over the wrong pixels.

use zonus_app_core::arrangement_naming as naming;
use zonus_app_ui::name_field::NameAction;
use zonus_ui::Ui;

use super::ZonusApp;
use super::clips::NameTarget;

/// Where an open field's name was: the view's scroll and zoom, and the name's own rectangle where
/// the arrangement can say it (a clip's, a take's, a track's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NameAnchor {
    target: NameTarget,
    geometry: [f64; 4],
    rect: Option<(f32, f32, f32, f32)>,
}

impl ZonusApp {
    /// Opens naming `target`, and notes where its name is now.
    pub(crate) fn begin_naming(&mut self, target: NameTarget) {
        self.naming = Some(target);
        self.name_anchor = Some(self.anchor_of(target));
    }

    fn anchor_of(&mut self, target: NameTarget) -> NameAnchor {
        let a = &mut self.arrangement;
        let (p, v) = (&self.session.project, &self.view);
        let rect = match target {
            NameTarget::Lanes(t) => match t.kind {
                naming::Kind::Clip | naming::Kind::CompResult => a.clip_name_rect(p, v, t.id),
                naming::Kind::Take => a.take_name_rect(p, v, t.id),
                _ => None,
            },
            NameTarget::Track(id) => a.track_name_rect(id),
            NameTarget::TrackValue(id, v) => a.value_rect(id, v),
            _ => None,
        };
        NameAnchor {
            target,
            geometry: [a.scroll_x, a.scroll_y, v.pixels_per_beat(), v.zoom_y()],
            rect,
        }
    }

    /// After the arrangement is shown again: a field whose name has moved is closed, and what was
    /// typed is committed as Return would.
    pub(crate) fn keep_name_anchored(&mut self, ui: &mut Ui) {
        let (Some(target), Some(was)) = (self.naming, self.name_anchor) else {
            return;
        };
        let now = self.anchor_of(target);
        if was.target == target && now == was {
            return;
        }
        self.name_anchor = None;
        // A field that is not the lanes', the headers' or the marker lane's stays as it is.
        if let Some(text) = self
            .main_arrangement()
            .and_then(|panel| panel.dismiss_name(ui))
        {
            self.name_done(ui, NameAction::Committed(text));
        }
    }
}

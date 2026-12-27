//! The pointer over the header column (C++ `TrackHeaderColumn::mouseMove`): what a press there
//! would do, said before the button goes down -- a hand over what opens a menu or a list, a
//! holding hand over S/R (a click, and the start of a send cable), the resize arrows over a grip,
//! an I-beam over the name of THE selected track and over the pan's and the fader's numbers (a
//! click there types, `ClickToEdit.h`).

use crate::arrangement::Arrangement;
use crate::track_slots::Slot;
use crate::view_state::ViewState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderCursor {
    Normal,
    /// Opens a menu or a list.
    Hand,
    /// Can be held: S/R's send cable.
    Grab,
    /// A track's or an envelope lane's bottom edge.
    Resize,
    /// The selected track's name, or a control's number: a click types.
    Text,
}

impl Arrangement {
    /// The cursor at viewport (x, y) of the header column.
    pub fn header_cursor(&self, view: &ViewState, x: f32, y: f32) -> HeaderCursor {
        if self.on_add_button(x, y) {
            return HeaderCursor::Hand;
        }
        // Both grips look alike: an envelope lane's edge resizes it as a track's resizes the track.
        if self.grip_at(view, y).is_some() {
            return HeaderCursor::Resize;
        }
        // An envelope's header block opens its menu, and nothing else in that band does anything.
        if self.envelope_band_at(view, y).is_some() {
            return HeaderCursor::Hand;
        }
        match self.slot_at(x, y) {
            Some((_, Slot::SendsReceives, _)) => HeaderCursor::Grab,
            Some((_, Slot::Fx | Slot::Input | Slot::Output | Slot::Vca, _)) => HeaderCursor::Hand,
            Some((id, s @ (Slot::PanValue | Slot::GainValue), _))
                if !self.envelope_holds(id, s) =>
            {
                HeaderCursor::Text
            }
            Some((id, Slot::Name, _))
                if view.is_sole_selected_track(id)
                    && (self.rows.find(id))
                        .is_some_and(|i| self.rows.tracks[i].caps.can_be_renamed()) =>
            {
                HeaderCursor::Text
            }
            _ => HeaderCursor::Normal,
        }
    }
}

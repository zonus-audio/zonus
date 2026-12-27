//! The corner above the arrangement's header column (C++ `ArrangementPanel`'s
//! `paintHiddenTracksButton`, `showLayoutMenu`, `newLayoutTyped`, `beginRenameLayout`): the
//! arrangement's track layout named there -- "Tracks" for the default, which is also what says the
//! corner is clickable at all -- its layout menu on a right-click, a new layout's name or a rename
//! typed over it; and, when tracks are hidden, a control that counts them and peeks at them.

use zonus_model::project::{Project, TrackView};
use zonus_model::track_layouts::Scope;

use crate::menu_rows::MenuRow;
use crate::track_layout_menu::{self as tlm, Choice};
use crate::view_state::{View, ViewState};

/// The layout menu's ids (`track_layout_menu`'s, from here).
pub const BASE: u32 = 0xF600_0000;

/// What the corner shows: the layout's caption and whether it is a named one, and the hidden
/// control's text -- None when nothing is hidden and nobody is peeking (no control, no question
/// raised) -- and whether it is peeking.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Corner {
    pub layout: String,
    pub named: bool,
    pub hidden: Option<String>,
    pub peeking: bool,
}

pub fn corner(p: &Project, view: &ViewState) -> Corner {
    let (layout, named) = tlm::label(p, Scope::Arrangement);
    let n = p.num_hidden_tracks(TrackView::Arrangement);
    let peeking = view.is_showing_hidden(View::Arrangement);
    // Counted, so it answers "did I hide something?" without being clicked.
    let hidden = (n > 0 || peeking).then(|| {
        if peeking {
            format!("hiding {n}")
        } else {
            format!("{n} hidden")
        }
    });
    Corner {
        layout,
        named,
        hidden,
        peeking,
    }
}

/// The hidden control clicked: the hidden tracks shown in place, or put away again. False when
/// there is nothing to peek at.
pub fn toggle_peek(p: &Project, view: &mut ViewState) -> bool {
    let peeking = view.is_showing_hidden(View::Arrangement);
    if p.num_hidden_tracks(TrackView::Arrangement) == 0 && !peeking {
        return false;
    }
    view.set_showing_hidden(View::Arrangement, !peeking);
    true
}

/// The layout menu, under its heading.
pub fn layout_menu(p: &Project) -> Vec<MenuRow> {
    let mut rows = vec![MenuRow::Header("Track layout".into())];
    rows.extend(tlm::rows(p, Scope::Arrangement, BASE));
    rows
}

pub fn is_layout_item(id: u32) -> bool {
    (BASE..=BASE + tlm::DELETE).contains(&id)
}

/// A choice from the layout menu.
pub fn perform(p: &mut Project, id: u32) -> Choice {
    tlm::perform(p, Scope::Arrangement, BASE, id)
}

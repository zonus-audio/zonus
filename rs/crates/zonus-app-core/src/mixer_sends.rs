//! A strip's send positions answering the pointer (the C++ `MixerView::sendsMouseDown`,
//! `sendsMouseDrag`, `sendsMouseUp` and `showSendSlotMenu`): an empty position offers a send to
//! every track a cable could reach, the last position of a longer list opens the list, ⌘ puts a
//! send at 0 dB, a drag moves its level live and commits once on the release, a click that never
//! moved opens the list, and its menu sets the tap, mute and phase or removes it.
//!
//! Not yet: a cable pulled out of an empty position, the routing-matrix items (the cue mix's "Mix into" is `cue_mix`'s), the
//! write pass a level drag opens on an armed lane.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::sendedit;

use crate::menu_rows::{MenuRow, item, item_if, ticked};
use crate::mixer_send_layout::{Content, DRAG_PIXELS_FOR_FULL_RANGE, FINE_DRAG_FACTOR, content_at};
use crate::send_level::dragged;
use crate::send_list::{ListKind, SendList};

/// Pixels a press may wander before it is a drag rather than a click (`kDragSlack`).
pub const DRAG_SLACK: i32 = 4;

const BASE: u32 = 0xF310_0000;
pub const TAP_PRE_FX: u32 = BASE + 11;
pub const TAP_PRE_FADER: u32 = BASE + 12;
pub const TAP_POST_FADER: u32 = BASE + 13;
pub const MUTE: u32 = BASE + 2;
pub const PHASE: u32 = BASE + 3;
pub const RESET: u32 = BASE + 4;
pub const DETAILS: u32 = BASE + 5;
pub const REMOVE: u32 = BASE + 9;

/// Whether `id` is one of the slot menu's.
pub fn is_slot_item(id: u32) -> bool {
    (BASE..BASE + 0x100).contains(&id)
}

/// What a press on a position starts.
#[derive(Clone, Debug, PartialEq)]
pub enum SlotPress {
    /// An empty position: the tracks a send could go to (`add`'s ids).
    AddMenu(Vec<MenuRow>),
    /// The position standing for the sends that did not fit: the list has them all.
    OpenList,
    /// The project changed (⌘: 0 dB).
    Edited,
    /// A send's level, armed: a drag moves it, a click opens the list.
    Drag(SendDrag),
    Nothing,
}

/// A level drag on a send position: live while it moves, one commit on the release.
#[derive(Clone, Debug, PartialEq)]
pub struct SendDrag {
    pub track: Uuid,
    pub index: usize,
    /// The send's target, so a list edited mid-drag is noticed.
    pub target: Uuid,
    start_y: i32,
    start_gain: f32,
    /// The level shown and heard now.
    pub gain: f32,
    moved: bool,
    gone: bool,
}

/// How a drag ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    Committed,
    /// It never moved: open the list.
    Click,
    Nothing,
}

impl SendDrag {
    /// The press's y, where the travel is measured from.
    pub fn start_at(&mut self, y: i32) {
        self.start_y = y;
    }

    fn still_there(&self, p: &Project) -> bool {
        p.sends(self.track)
            .get(self.index)
            .is_some_and(|s| s.target == self.target)
    }

    /// The pointer at `y` (`fine`: a quarter of the change): the level to hear now, or None while
    /// the press is still a click, or once the list changed under it.
    pub fn drag_to(&mut self, p: &Project, y: i32, fine: bool) -> Option<f32> {
        if self.gone || !self.still_there(p) {
            self.gone = true;
            return None;
        }
        let dy = self.start_y - y;
        if !self.moved {
            if dy.abs() < DRAG_SLACK {
                return None;
            }
            self.moved = true;
        }
        let travel = DRAG_PIXELS_FOR_FULL_RANGE * if fine { FINE_DRAG_FACTOR } else { 1 };
        self.gain = dragged(self.start_gain, dy, travel);
        Some(self.gain)
    }

    /// The press let go: the level committed as one undo step, or the click it was.
    pub fn release(&mut self, p: &mut Project) -> Release {
        if self.gone || !self.still_there(p) {
            return Release::Nothing;
        }
        if !self.moved {
            return Release::Click;
        }
        sendedit::commit_gain(p, self.track, self.index as i32, self.gain);
        Release::Committed
    }

    pub fn moved(&self) -> bool {
        self.moved
    }
}

/// A press on `track`'s position `position` of `positions`; `reset` (`value.reset` held) puts a send at 0 dB.
pub fn press(
    project: &mut Project,
    track: Uuid,
    position: usize,
    positions: usize,
    reset: bool,
) -> SlotPress {
    let sends = project.sends(track);
    match content_at(position as i32, positions as i32, sends.len() as i32) {
        Content::Empty => {
            SlotPress::AddMenu(SendList::of(project, track, ListKind::Sends).add_menu(project))
        }
        Content::More(_) => SlotPress::OpenList,
        Content::Send(index) if reset => {
            if sendedit::commit_gain(project, track, index as i32, 1.0) {
                SlotPress::Edited
            } else {
                SlotPress::Nothing
            }
        }
        Content::Send(index) => SlotPress::Drag(SendDrag {
            track,
            index,
            target: sends[index].target,
            start_y: 0,
            start_gain: sends[index].gain,
            gain: sends[index].gain,
            moved: false,
            gone: false,
        }),
    }
}

/// A choice from the add menu: the send, checked again. True when one was added.
pub fn add(project: &mut Project, track: Uuid, id: u32) -> bool {
    SendList::of(project, track, ListKind::Sends).add(project, id)
}

/// The menu of `track`'s send `index`.
pub fn slot_menu(project: &Project, track: Uuid, index: usize) -> Vec<MenuRow> {
    let Some(s) = project.sends(track).get(index).cloned() else {
        return Vec::new();
    };
    let name = |id: Uuid| {
        project
            .track_box(id)
            .map(|b| b.get(zonus_model::schema::key::NAME).to_text())
    };
    let header = format!(
        "{} \u{2192} {}",
        name(track).unwrap_or_default(),
        name(s.target).unwrap_or_else(|| "(missing)".into())
    );
    vec![
        MenuRow::Header(header),
        // Downstream, the order the signal passes them.
        MenuRow::Submenu {
            title: "Tap".into(),
            rows: vec![
                ticked(TAP_PRE_FX, "Pre-FX", s.tap == 2),
                ticked(TAP_PRE_FADER, "Pre-fader", s.tap == 1),
                ticked(TAP_POST_FADER, "Post-fader", s.tap == 0),
            ],
        },
        ticked(MUTE, "Mute send", s.mute),
        ticked(PHASE, "Invert phase", s.phase),
        item_if(RESET, "Reset to 0 dB", (s.gain - 1.0).abs() > 1.0e-6),
        MenuRow::Separator,
        item(DETAILS, "Show send details..."),
        MenuRow::Separator,
        item(REMOVE, "Remove send"),
    ]
}

/// What a slot menu choice did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotMenu {
    Edited,
    OpenList,
    Nothing,
}

/// A choice `id` from send `index`'s menu, opened while it went to `target`: nothing when the list
/// has moved since, so an index naming another send is never edited in its place.
pub fn perform(
    project: &mut Project,
    track: Uuid,
    index: usize,
    target: Uuid,
    id: u32,
) -> SlotMenu {
    let Some(s) = project
        .sends(track)
        .get(index)
        .cloned()
        .filter(|s| s.target == target)
    else {
        return SlotMenu::Nothing;
    };
    let i = index as i32;
    match id {
        TAP_PRE_FX => project.set_send_tap(track, i, 2),
        TAP_PRE_FADER => project.set_send_tap(track, i, 1),
        TAP_POST_FADER => project.set_send_tap(track, i, 0),
        MUTE => {
            sendedit::commit_mute(project, track, i, !s.mute);
        }
        PHASE => project.set_send_phase(track, i, !s.phase),
        RESET => {
            sendedit::commit_gain(project, track, i, 1.0);
        }
        DETAILS => return SlotMenu::OpenList,
        REMOVE => project.remove_send(track, i),
        _ => return SlotMenu::Nothing,
    }
    SlotMenu::Edited
}

//! What the mixer's insert positions do (the C++ `MixerView::insertsMouseDown` and
//! `showInsertMenu`): a device's position opens its window, an empty one opens the plug-in browser,
//! and `+N more` opens the track's FX panel. A right-click on a device opens its menu: open, bypass,
//! the mini graph and its size, the channels it works on (a track wider than two), remove. Every
//! item is a `Project` verb, the FX panel's own.

use zonus_box::Uuid;
use zonus_model::channel_choices::{channel_pair_label, channel_range_label};
use zonus_model::project::{ALL_CHANNELS, Project};
use zonus_model::schema::key;

use crate::menu_rows::{MenuRow, item, item_if, ticked};
use crate::mixer_columns::InsertCell;

const BASE: u32 = 0xF350_0000;
pub const OPEN: u32 = BASE + 1;
pub const BYPASS: u32 = BASE + 2;
pub const REMOVE: u32 = BASE + 3;
pub const MINI_GRAPH: u32 = BASE + 4;
pub const RESET_GRAPH_SIZE: u32 = BASE + 6;
/// The channels the device works on: the whole track, or + the window's first channel.
pub const WHOLE_TRACK: u32 = BASE + 99;
pub const WINDOW: u32 = BASE + 100;

/// Whether an id is one of the insert menu's.
pub fn is_insert_item(id: u32) -> bool {
    (BASE..BASE + 0x1000).contains(&id)
}

/// What a press on a position asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertPress {
    /// The device's own window.
    OpenDevice(Uuid),
    /// The plug-in browser for an empty position.
    AddPlugin,
    /// The track's FX panel for `+N more`.
    OpenFx,
}

pub fn press(cell: &InsertCell) -> InsertPress {
    match cell {
        InsertCell::Device { device, .. } => InsertPress::OpenDevice(*device),
        InsertCell::Empty => InsertPress::AddPlugin,
        InsertCell::More(_) => InsertPress::OpenFx,
    }
}

/// A window a device on a track `width` wide can work on (C++ `model::WindowChoice`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowChoice {
    /// The window's first channel, 0-based.
    pub first: i32,
    /// 2/3, 4/5 ...: straddles two of the track's pairs.
    pub between: bool,
    /// Every channel of the track.
    pub all: bool,
}

/// The whole track first, then its pairs, then the windows between them; none on a track of two,
/// whose one window is the whole track (C++ `deviceWindowChoices`).
pub fn window_choices(width: i32) -> Vec<WindowChoice> {
    if width <= 2 {
        return Vec::new();
    }
    let mut out = vec![WindowChoice {
        first: 0,
        between: false,
        all: true,
    }];
    let pairs = |start: i32, between: bool| {
        (start..width - 1)
            .step_by(2)
            .map(move |first| WindowChoice {
                first,
                between,
                all: false,
            })
    };
    out.extend(pairs(0, false));
    out.extend(pairs(1, true));
    out
}

/// "All (1-6)", or the pair.
pub fn window_label(c: WindowChoice, width: i32) -> String {
    if c.all {
        format!("All ({})", channel_range_label(0, width))
    } else {
        channel_pair_label(c.first)
    }
}

fn bypassed(p: &Project, device: Uuid) -> bool {
    p.graph()
        .get_box(device)
        .is_some_and(|b| b.get(key::BYPASS).to_bool())
}

/// The menu of `device` on `track`, headed `name`. `can_draw_graph`: the running device draws a
/// mini view; `previews_shown`: the mixer's insert previews section is on.
pub fn menu(
    p: &Project,
    track: Uuid,
    device: Uuid,
    name: &str,
    can_draw_graph: bool,
    previews_shown: bool,
) -> Vec<MenuRow> {
    let (stored, _, graph_on) = p.effect_mixer_preview(device);
    let mut rows = vec![
        MenuRow::Header(name.to_string()),
        item(OPEN, "Open"),
        ticked(BYPASS, "Bypass", bypassed(p, device)),
        MenuRow::Separator,
        // Disabled rather than hidden when the device has no picture: a menu whose items move
        // about with what is in the slot is one nobody learns the shape of.
        MenuRow::Item {
            id: MINI_GRAPH,
            label: "Mini graph".into(),
            enabled: can_draw_graph && previews_shown,
            checked: Some(graph_on),
            decor: None,
        },
        item_if(
            RESET_GRAPH_SIZE,
            "Reset graph size",
            previews_shown && graph_on && stored,
        ),
    ];
    let width = p.track_channels(track);
    let windows = window_choices(width);
    if !windows.is_empty() && !p.effect_all_outputs(device) {
        let whole = p.effect_channel_count(device) == ALL_CHANNELS;
        let running =
            zonus_engine::types::channel_window_start(p.effect_channel_offset(device), width, 2);
        let mut sub = Vec::new();
        let mut separated = false;
        for w in &windows {
            if (w.between && !separated) || (!w.all && w.first == 0) {
                sub.push(MenuRow::Separator);
                separated = w.between;
            }
            let (id, on) = if w.all {
                (WHOLE_TRACK, whole)
            } else {
                (WINDOW + w.first as u32, !whole && w.first == running)
            };
            sub.push(ticked(id, &window_label(*w, width), on));
        }
        let title = if whole {
            "Channels All".to_string()
        } else {
            format!("Channels {}", channel_pair_label(running))
        };
        rows.push(MenuRow::Separator);
        rows.push(MenuRow::Submenu { title, rows: sub });
    }
    rows.push(MenuRow::Separator);
    rows.push(item(REMOVE, "Remove"));
    rows
}

/// What a choice from the menu did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertChoice {
    /// Open the device's window.
    Open,
    /// The project changed (one undo step).
    Edited,
    /// Only how the mixer shows it (the mini graph, its size: view state, no undo step).
    View,
    Nothing,
}

pub fn perform(p: &mut Project, track: Uuid, device: Uuid, id: u32) -> InsertChoice {
    let (_, height, graph_on) = p.effect_mixer_preview(device);
    match id {
        OPEN => return InsertChoice::Open,
        BYPASS => {
            let on = bypassed(p, device);
            p.set_effect_bypassed(device, !on);
        }
        REMOVE => p.remove_effect(track, device),
        MINI_GRAPH => {
            p.set_effect_mixer_preview(device, height_or_default(p, device, height), !graph_on);
            return InsertChoice::View;
        }
        RESET_GRAPH_SIZE => {
            p.clear_effect_mixer_preview(device);
            return InsertChoice::View;
        }
        WHOLE_TRACK => p.set_effect_window(device, 0, ALL_CHANNELS),
        x if (WINDOW..WINDOW + 64).contains(&x) => {
            p.set_effect_window(device, (x - WINDOW) as i32, 0)
        }
        _ => return InsertChoice::Nothing,
    }
    InsertChoice::Edited
}

/// The preview's height as it shows: the stored one, or the default where none was stored, so
/// switching a graph on stores the height it opens at (C++ passed `previewHeightOr`).
fn height_or_default(p: &Project, device: Uuid, height: i32) -> i32 {
    let (stored, ..) = p.effect_mixer_preview(device);
    crate::mixer_insert_layout::preview_height_or(stored.then_some(height))
}

//! The mixer's right-click menus, as data (the C++ `MixerView::mouseDown`'s strip menu and
//! `showContextMenu`): on a strip, hiding it from the mixer; elsewhere, the mixer's own -- the
//! hidden tracks peeked at, the skin, which rows the strips show, the meter's style, scale, mode and tap, the
//! master's side, and the project's pan law.
//!
//! The cue mix's items are `cue_mix`'s, the Layout submenu's `mixer_layouts`'; the user's command
//! section is appended by the app.

use zonus_box::Uuid;
use zonus_engine::pan_law::{NUM_PAN_LAWS, PanLaw};
use zonus_model::project::{Project, TrackView};

use crate::menu_rows::{MenuRow, item, ticked};
use crate::ui_settings::UiSettings;
use crate::view_state::{View, ViewState};

const BASE: u32 = 0xF300_0000;

/// Whether an id is one of the mixer menus' own items (else it is a command's).
pub fn is_mixer_item(id: u32) -> bool {
    id >= BASE
}

/// The command a choice from the mixer's menus runs: one of the command section's, or an item
/// that is a command ("Routing matrix…" shows the matrix's panel, as its command does).
pub fn command_of(id: u32) -> Option<crate::command_ids::CommandId> {
    match id {
        SEND_MATRIX => Some(crate::command_ids::SHOW_SEND_MATRIX),
        id if !is_mixer_item(id) => Some(crate::command_ids::CommandId(id)),
        _ => None,
    }
}
pub const HIDE: u32 = BASE + 2;
pub const SHOW_HIDDEN: u32 = BASE + 107;
/// Skin 11 + n, in `mixer_skin::available`'s order.
pub const SKIN: u32 = BASE + 11;
pub const SHOW_PAN: u32 = BASE + 101;
pub const SHOW_BUTTONS: u32 = BASE + 102;
pub const SHOW_READOUTS: u32 = BASE + 103;
pub const MASTER_ON_LEFT: u32 = BASE + 104;
pub const SHOW_WIDTH: u32 = BASE + 105;
pub const SHOW_ROUTING: u32 = BASE + 106;
pub const SHOW_INSERTS: u32 = BASE + 110;
pub const SHOW_INSERT_PREVIEWS: u32 = BASE + 111;
pub const SHOW_SENDS: u32 = BASE + 112;
/// Insert positions 120 + n, send positions 140 + n.
pub const INSERT_SLOTS: u32 = BASE + 120;
pub const SEND_SLOTS: u32 = BASE + 140;
/// The insert positions offered (C++: the numbers the edges drag, as exact values).
pub const INSERT_SLOT_CHOICES: [i32; 6] = [2, 3, 4, 6, 8, 12];
pub const SEND_MATRIX: u32 = BASE + 240;
pub const ADD_VCA_FOR_SELECTED: u32 = BASE + 501;
pub const ADD_EMPTY_VCA: u32 = BASE + 502;
/// A VCA strip's "Coalesce VCA Gain".
pub const COALESCE_VCA: u32 = BASE + 503;
/// Style 201 + n, scale 211 + n, mode 221 + n, tap 231 + n.
pub const METER_STYLE: u32 = BASE + 201;
pub const METER_SCALE: u32 = BASE + 211;
pub const METER_MODE: u32 = BASE + 221;
pub const METER_TAP: u32 = BASE + 231;
pub const PAN_LAW: u32 = BASE + 401;
/// The master's OUT pad: 0 the default, 1 + n the project's output bus n.
pub const MASTER_OUT: u32 = BASE + 600;

/// What a choice changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixerMenuOutcome {
    /// The project (an undo step, or a view property of it).
    Project,
    /// The settings: the strips are laid out again.
    Settings,
    /// The view: which strips show.
    View,
    /// A layout's name to type in the header, holding this text.
    TypeLayout(crate::mixer_layouts::LayoutTyping, String),
    /// Refused, and why (for the status line).
    Refused(String),
    Nothing,
}

/// The menu of `track`'s strip.
pub fn strip_menu(project: &Project, track: Uuid) -> Vec<MenuRow> {
    let name = project
        .track_box(track)
        .map(|b| b.get(zonus_model::schema::key::NAME).to_text())
        .unwrap_or_default();
    let hidden = project.is_track_hidden_in(track, TrackView::Mixer);
    let mut rows = vec![
        MenuRow::Header(name),
        // Says WHICH view: a track hidden here is still in the arrangement.
        item(
            HIDE,
            if hidden {
                "Show in Mixer"
            } else {
                "Hide in Mixer"
            },
        ),
    ];
    if project.caps(track).is_some_and(|c| c.is_vca()) {
        rows.push(MenuRow::Separator);
        rows.push(crate::menu_rows::item_if(
            COALESCE_VCA,
            "Coalesce VCA Gain",
            project.can_coalesce_vca(track).is_ok(),
        ));
    }
    rows
}

/// The mixer's own menu.
pub fn mixer_menu(project: &Project, view: &ViewState, st: &UiSettings) -> Vec<MenuRow> {
    let hidden = project.num_hidden_tracks(TrackView::Mixer);
    let peeking = view.is_showing_hidden(View::Mixer);
    let show_hidden = match hidden {
        0 => "Show hidden tracks".to_string(),
        1 => "Show 1 hidden track".to_string(),
        n => format!("Show {n} hidden tracks"),
    };
    let tick = |id: u32, label: &str, on: bool| ticked(id, label, on);
    let meter = vec![
        tick(METER_STYLE, "Bar", st.mixer_meter_style == 0),
        tick(METER_STYLE + 1, "LED", st.mixer_meter_style == 1),
        MenuRow::Separator,
        tick(METER_SCALE, "Digital  0..-60", st.mixer_meter_scale == 0),
        tick(
            METER_SCALE + 1,
            "Digital  0..-48",
            st.mixer_meter_scale == 1,
        ),
        tick(
            METER_SCALE + 2,
            "Analog  +6..-40",
            st.mixer_meter_scale == 2,
        ),
        MenuRow::Separator,
        tick(METER_MODE, "Peak", st.mixer_meter_mode == 0),
        tick(METER_MODE + 1, "RMS", st.mixer_meter_mode == 1),
        tick(METER_MODE + 2, "Peak + RMS", st.mixer_meter_mode == 2),
        MenuRow::Separator,
        tick(METER_TAP, "Post-fader", st.mixer_meter_tap == 0),
        tick(METER_TAP + 1, "Pre-fader", st.mixer_meter_tap == 1),
    ];
    let law = project.pan_law();
    let laws = (0..NUM_PAN_LAWS)
        .map(|i| tick(PAN_LAW + i as u32, PanLaw::from_i32(i).name(), i == law))
        .collect();
    // Counted: "Show 3 hidden tracks" answers "did I hide something?" without a click.
    let show = MenuRow::Item {
        id: SHOW_HIDDEN,
        label: show_hidden,
        enabled: hidden > 0 || peeking,
        checked: Some(peeking),
        decor: None,
    };
    vec![
        MenuRow::Header("Mixer".into()),
        crate::mixer_layouts::layout_menu(project),
        show,
        MenuRow::Separator,
        MenuRow::Submenu {
            title: "Skin".into(),
            rows: crate::mixer_skin::available()
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    tick(
                        SKIN + i as u32,
                        s.name,
                        crate::mixer_skin::by_id(&st.mixer_skin).id == s.id,
                    )
                })
                .collect(),
        },
        MenuRow::Submenu {
            title: "Sections".into(),
            rows: sections(st),
        },
        MenuRow::Submenu {
            title: "Meter".into(),
            rows: meter,
        },
        tick(MASTER_ON_LEFT, "Master on left", st.mixer_master_on_left),
        MenuRow::Separator,
        MenuRow::Submenu {
            title: "Pan law".into(),
            rows: laws,
        },
        item(SEND_MATRIX, "Routing matrix\u{2026}"),
        MenuRow::Separator,
        // The front door to a group: select strips, make a VCA.
        MenuRow::Item {
            id: ADD_VCA_FOR_SELECTED,
            label: match view.selected_tracks().len() {
                n if n > 1 => format!("Add VCA for {n} selected tracks"),
                _ => "Add VCA for selected track".into(),
            },
            enabled: !view.selected_tracks().is_empty(),
            checked: None,
            decor: None,
        },
        item(ADD_EMPTY_VCA, "Add empty VCA"),
    ]
}

/// The Sections submenu: which rows the strips show, and how many insert and send positions.
fn sections(st: &UiSettings) -> Vec<MenuRow> {
    let tick = |id: u32, label: &str, on: bool| ticked(id, label, on);
    let tick_if = |id: u32, label: &str, enabled: bool, on: bool| MenuRow::Item {
        id,
        label: label.into(),
        enabled,
        checked: Some(on),
        decor: None,
    };
    let inserts = st.mixer_show_inserts;
    let sends = st.mixer_show_sends;
    let slots = INSERT_SLOT_CHOICES
        .iter()
        .map(|&n| {
            let on = st.mixer_insert_slots == n;
            tick_if(INSERT_SLOTS + n as u32, &n.to_string(), inserts, on)
        })
        .collect();
    let send_slots = (1..=crate::mixer_send_layout::MAX_SLOTS)
        .map(|n| {
            let on = st.mixer_send_slots == n;
            tick_if(SEND_SLOTS + n as u32, &n.to_string(), sends, on)
        })
        .collect();
    vec![
        tick(
            SHOW_ROUTING,
            "Routing (S/R \u{b7} IN \u{b7} OUT)",
            st.mixer_show_routing,
        ),
        tick(SHOW_INSERTS, "Inserts", inserts),
        tick_if(
            SHOW_INSERT_PREVIEWS,
            "Insert mini graphs",
            inserts,
            st.mixer_show_insert_previews,
        ),
        MenuRow::Submenu {
            title: "Insert positions".into(),
            rows: slots,
        },
        tick(SHOW_SENDS, "Sends", sends),
        MenuRow::Submenu {
            title: "Send positions".into(),
            rows: send_slots,
        },
        tick(SHOW_PAN, "Pan", st.mixer_show_pan),
        tick(SHOW_WIDTH, "Width", st.mixer_show_width),
        tick(SHOW_BUTTONS, "Buttons (R I M S)", st.mixer_show_buttons),
        tick(SHOW_READOUTS, "Read-outs", st.mixer_show_readouts),
    ]
}

/// A choice from either menu; `track` is the strip it was opened on, if one.
pub fn perform(
    project: &mut Project,
    view: &mut ViewState,
    st: &mut UiSettings,
    track: Option<Uuid>,
    id: u32,
) -> MixerMenuOutcome {
    let flip = |b: &mut bool| *b = !*b;
    match id {
        HIDE => {
            let Some(t) = track else {
                return MixerMenuOutcome::Nothing;
            };
            let hidden = project.is_track_hidden_in(t, TrackView::Mixer);
            project.set_track_hidden(t, TrackView::Mixer, !hidden);
            return MixerMenuOutcome::Project;
        }
        // On the selection, as the command acts: the strip it was opened on becomes it.
        COALESCE_VCA => {
            let Some(t) = track else {
                return MixerMenuOutcome::Nothing;
            };
            view.select_track(Some(t));
            return match crate::vca_coalesce::coalesce(project, Some(t)) {
                Ok(()) => MixerMenuOutcome::Project,
                Err(why) => MixerMenuOutcome::Refused(why),
            };
        }
        SHOW_HIDDEN => {
            let on = view.is_showing_hidden(View::Mixer);
            view.set_showing_hidden(View::Mixer, !on);
            return MixerMenuOutcome::View;
        }
        x if (SKIN..SKIN + crate::mixer_skin::available().len() as u32).contains(&x) => {
            st.mixer_skin = crate::mixer_skin::available()[(x - SKIN) as usize]
                .id
                .into()
        }
        x if crate::mixer_layouts::is_layout_item(x) => {
            use crate::mixer_layouts::{LayoutChoice, perform};
            return match perform(project, x, view.selected_track()) {
                LayoutChoice::Done => MixerMenuOutcome::Project,
                LayoutChoice::Type(what, text) => MixerMenuOutcome::TypeLayout(what, text),
                LayoutChoice::Nothing => MixerMenuOutcome::Nothing,
            };
        }
        SHOW_PAN => flip(&mut st.mixer_show_pan),
        SHOW_WIDTH => flip(&mut st.mixer_show_width),
        SHOW_ROUTING => flip(&mut st.mixer_show_routing),
        SHOW_INSERTS => flip(&mut st.mixer_show_inserts),
        SHOW_INSERT_PREVIEWS => flip(&mut st.mixer_show_insert_previews),
        SHOW_SENDS => flip(&mut st.mixer_show_sends),
        x if INSERT_SLOT_CHOICES
            .iter()
            .any(|&n| x == INSERT_SLOTS + n as u32) =>
        {
            st.mixer_insert_slots = (x - INSERT_SLOTS) as i32
        }
        x if (SEND_SLOTS + 1..=SEND_SLOTS + crate::mixer_send_layout::MAX_SLOTS as u32)
            .contains(&x) =>
        {
            st.mixer_send_slots = (x - SEND_SLOTS) as i32
        }
        // A VCA, then each selected track assigned to it (refusals are the model's), as C++ does.
        ADD_VCA_FOR_SELECTED => {
            let members = view.selected_tracks().to_vec();
            if members.is_empty() {
                return MixerMenuOutcome::Nothing;
            }
            let vca = project.add_vca_track("");
            for t in members {
                project.assign_to_vca(t, vca);
            }
            return MixerMenuOutcome::Project;
        }
        ADD_EMPTY_VCA => {
            project.add_vca_track("");
            return MixerMenuOutcome::Project;
        }
        SHOW_BUTTONS => flip(&mut st.mixer_show_buttons),
        SHOW_READOUTS => flip(&mut st.mixer_show_readouts),
        MASTER_ON_LEFT => flip(&mut st.mixer_master_on_left),
        x if (METER_STYLE..METER_STYLE + 2).contains(&x) => {
            st.mixer_meter_style = (x - METER_STYLE) as i32
        }
        x if (METER_SCALE..METER_SCALE + 3).contains(&x) => {
            st.mixer_meter_scale = (x - METER_SCALE) as i32
        }
        x if (METER_MODE..METER_MODE + 3).contains(&x) => {
            st.mixer_meter_mode = (x - METER_MODE) as i32
        }
        x if (METER_TAP..METER_TAP + 2).contains(&x) => st.mixer_meter_tap = (x - METER_TAP) as i32,
        x if (PAN_LAW..PAN_LAW + NUM_PAN_LAWS as u32).contains(&x) => {
            project.set_pan_law((x - PAN_LAW) as i32);
            return MixerMenuOutcome::Project;
        }
        _ => return MixerMenuOutcome::Nothing,
    }
    MixerMenuOutcome::Settings
}

/// The master's OUT pad's menu: which bus the mix leaves on (C++ `showMasterOutMenu`).
pub fn master_out_menu(current: &str, busses: &[String]) -> Vec<MenuRow> {
    let mut rows = vec![
        MenuRow::Header("Master out".into()),
        ticked(MASTER_OUT, "Default (first channels)", current.is_empty()),
    ];
    rows.extend(
        busses
            .iter()
            .enumerate()
            .map(|(i, b)| ticked(MASTER_OUT + 1 + i as u32, b, b == current)),
    );
    if busses.is_empty() {
        rows.push(crate::menu_rows::item_if(
            0,
            "No output busses configured",
            false,
        ));
    }
    rows
}

/// A choice from `master_out_menu`: the bus, empty for the default.
pub fn master_out_choice(id: u32, busses: &[String]) -> Option<String> {
    if id == MASTER_OUT {
        return Some(String::new());
    }
    let i = id.checked_sub(MASTER_OUT + 1)? as usize;
    busses.get(i).cloned()
}

/// The mixer's own keys (its skin, sections, slots, meter and the master's side), the ones its
/// menu changes, copied from `from` onto `to`: what the app writes over `ui.json` after a choice,
/// so the next start opens the mixer as it was left. Show Hidden Tracks goes with the view's.
pub fn take_mixer_keys(to: &mut UiSettings, from: &UiSettings) {
    to.mixer_skin = from.mixer_skin.clone();
    to.mixer_show_pan = from.mixer_show_pan;
    to.mixer_show_inserts = from.mixer_show_inserts;
    to.mixer_show_insert_previews = from.mixer_show_insert_previews;
    to.mixer_insert_slots = from.mixer_insert_slots;
    to.mixer_show_sends = from.mixer_show_sends;
    to.mixer_send_slots = from.mixer_send_slots;
    to.mixer_show_buttons = from.mixer_show_buttons;
    to.mixer_show_readouts = from.mixer_show_readouts;
    to.mixer_show_width = from.mixer_show_width;
    to.mixer_show_routing = from.mixer_show_routing;
    to.mixer_master_on_left = from.mixer_master_on_left;
    to.mixer_meter_style = from.mixer_meter_style;
    to.mixer_meter_scale = from.mixer_meter_scale;
    to.mixer_meter_mode = from.mixer_meter_mode;
    to.mixer_meter_tap = from.mixer_meter_tap;
}

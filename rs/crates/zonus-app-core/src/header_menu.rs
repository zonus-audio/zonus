//! The header column's menus, as data (the C++ `TrackHeaderColumn::showTrackMenu` and
//! `showAutomationLaneMenu`): what a right-click on a track's header offers -- rename, colour,
//! duplicate, delete, move, freeze, Coalesce VCA Gain on a VCA, Save Track as Template, its
//! envelopes, hide, the waveform
//! colours -- and what a click on an envelope's header block offers -- bypass, mode, colour, over
//! the clips or in a band, hide, remove; and what a choice does. Colour, delete and hide reach the
//! whole selection when the track clicked is part of it.
//!
//! The Envelopes submenu offers what can be automated (`Project::can_automate`): the track's own
//! controls, each send's level, pan and mute, each device's mix and parameters (in a submenu named
//! after it, the parameters as its running instance declares them, folded by `param_menu_tree`),
//! and the 128 MIDI controllers folded by sixteens, each
//! ticked when its lane is on screen, dotted when it exists but is put away, a diamond when it is
//! drawn over the clips; and the way back, Move All Envelopes to Their Own Lanes.
//!
//! An envelope's menu also says which MIDI controller writes it ("Written by MIDI CC"): armed to
//! Touch, Latch or Write, the lane then records from that knob.
//!
//! The Channels submenu sets the track's width (C++ `trackWidthChoices`), Other... asks for a typed
//! one. Input... and Output... open the IN and OUT cells' menus, which a short lane does not show.

use zonus_box::Uuid;
use zonus_model::automation_target::AutoMode;
use zonus_model::project::{Project, TrackView};
use zonus_model::schema::key;

use crate::menu_rows::{MenuRow, item, item_if, swatch, ticked};
use crate::track_layout::TrackRows;
use crate::view_state::ViewState;

/// The ids this module's menus own.
const BASE: u32 = 0xD000_0000;
pub const RENAME: u32 = BASE + 1;
pub const DUPLICATE: u32 = BASE + 2;
pub const DELETE: u32 = BASE + 3;
pub const MOVE_UP: u32 = BASE + 4;
pub const MOVE_DOWN: u32 = BASE + 5;
pub const HIDE: u32 = BASE + 11;
/// A right-click on the fader or the pan: its value typed.
pub const SET_VOLUME: u32 = BASE + 12;
pub const SET_PAN: u32 = BASE + 13;
/// Waveform Colours: a frequency range preset (one per `colour_range_presets`), the track's own
/// range when it is none (shown, never chosen), the editor, the project's editor.
pub const WAVE_RANGE: u32 = BASE + 15;
pub const WAVE_RANGE_OWN: u32 = BASE + 19;
pub const WAVE_EDIT: u32 = BASE + 20;
pub const WAVE_PROJECT: u32 = BASE + 21;
/// The picker for a colour of one's own (C++ id 90).
pub const COLOUR_CUSTOM: u32 = BASE + 90;
pub const COLOUR_DEFAULT: u32 = BASE + 91;
pub const COLOUR: u32 = BASE + 100;
/// The IN and OUT cells' menus, from the track's menu (C++ items 9 and 10).
pub const INPUT_MENU: u32 = BASE + 30;
pub const OUTPUT_MENU: u32 = BASE + 31;
/// A width: `WIDTH + w`; Other... asks for a typed one.
pub const WIDTH: u32 = BASE + 0x300;
pub const WIDTH_OTHER: u32 = BASE + 0x3f0;
/// The track's own envelopes: volume, pan, width, mute.
pub const ENVELOPE: u32 = BASE + 200;
const ENVELOPE_KEYS: [(&str, &str); 4] = [
    (key::GAIN, "Volume"),
    (key::PAN, "Pan"),
    (key::WIDTH, "Width"),
    (key::MUTED, "Mute"),
];

/// A send's envelope: `ENVELOPE_SEND + 3 * send + k`, k = level, pan, mute.
pub const ENVELOPE_SEND: u32 = BASE + 0x400;
/// A MIDI controller's envelope: `ENVELOPE_CC + cc`.
pub const ENVELOPE_CC: u32 = BASE + 0x800;
pub const MOVE_ALL_ENVELOPES: u32 = BASE + 198;
const NOTHING_TO_AUTOMATE: u32 = BASE + 199;
const SEND_PARTS: [&str; 3] = ["Level", "Pan", "Mute"];

pub const LANE_BYPASS: u32 = BASE + 0x1001;
pub const LANE_HIDE: u32 = BASE + 0x1002;
pub const LANE_REMOVE: u32 = BASE + 0x1003;
pub const LANE_PLACE: u32 = BASE + 0x1004;
pub const LANE_MODE: u32 = BASE + 0x1010;
pub const LANE_COLOUR_CUSTOM: u32 = BASE + 0x1028;
pub const LANE_COLOUR_DEFAULT: u32 = BASE + 0x1029;
pub const LANE_COLOUR: u32 = BASE + 0x1030;
/// A device's envelope: `ENVELOPE_DEVICE + DEVICE_STRIDE * d + slot` for the track's `d`-th device
/// in chain order, slot 0 its mix and slot `1 + k` its `k`-th parameter.
pub const ENVELOPE_DEVICE: u32 = BASE + 0x10_0000;
const DEVICE_STRIDE: u32 = 0x1000;

/// A device on the track, for the Envelopes submenu: its box, its name, and its parameters as the
/// running instance declares them (stable id, name), in the device's own order. The app reads them
/// from the running set (C++ `getAutomatableParameters`); a device not running offers its mix.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceEnvelopes {
    pub device: Uuid,
    pub name: String,
    pub params: Vec<(String, String)>,
}

/// "Written by MIDI CC": none, or controller `cc` at `LANE_SOURCE_CC + cc`.
pub const LANE_SOURCE_NONE: u32 = BASE + 0x10ff;
pub const LANE_SOURCE_CC: u32 = BASE + 0x1100;

/// The colours offered (C++ `kColourPalette`), and their names.
pub const PALETTE: [(u32, &str); 8] = [
    (0xff5b_8def, "Blue"),
    (0xff43_c59e, "Green"),
    (0xffe6_b800, "Yellow"),
    (0xffe0_6c4f, "Red"),
    (0xffb5_6cd6, "Purple"),
    (0xff6c_c6e0, "Cyan"),
    (0xffd6_708f, "Pink"),
    (0xff8a_939b, "Grey"),
];

/// What a menu choice asks of the app beyond the edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    /// The project changed: the arrangement (and, for tracks, the engine) again.
    Edited,
    /// The track's name field.
    Rename,
    /// The waveform colours editor, for these.
    Colours(crate::waveform_colours::ColoursTarget),
    /// A width typed for these tracks (C++ `promptChannelCount`).
    AskWidth(Vec<Uuid>),
    /// The track's IN (`true`) or OUT routing menu, where this one was.
    Routing {
        input: bool,
    },
    Nothing,
}

/// The tracks a choice on `track` reaches: the selection when `track` is part of a larger one.
fn reach(view: &ViewState, track: Uuid) -> Vec<Uuid> {
    let sel = view.selected_tracks();
    if sel.len() > 1 && sel.contains(&track) {
        sel.to_vec()
    } else {
        vec![track]
    }
}

/// The palette as swatches, the current one ticked, then Custom... (the picker) and Default.
pub(crate) fn colours(base: u32, default: u32, custom: u32, current: u32) -> Vec<MenuRow> {
    let mut rows: Vec<MenuRow> = PALETTE
        .iter()
        .enumerate()
        .map(|(k, (argb, name))| swatch(base + k as u32, name, *argb, current == *argb))
        .collect();
    rows.push(MenuRow::Separator);
    rows.push(item(custom, "Custom..."));
    rows.push(item(default, "Default"));
    rows
}

/// The menu for a right-click on `track`'s header.
pub fn track_menu(
    project: &Project,
    view: &ViewState,
    rows: &TrackRows,
    track: Uuid,
    devices: &[DeviceEnvelopes],
) -> Vec<MenuRow> {
    let Some(i) = rows.find(track) else {
        return Vec::new();
    };
    let t = &rows.tracks[i];
    let multi = reach(view, track).len() > 1;
    let unique = !t.caps.can_be_deleted();
    let movable = t.caps.can_be_reordered();
    let index = project
        .tracks()
        .iter()
        .position(|x| *x == track)
        .unwrap_or(0);
    let above_moves = index
        .checked_sub(1)
        .and_then(|a| rows.tracks.get(a))
        .is_some_and(|a| a.caps.can_be_reordered());
    let frozen = project
        .track_box(track)
        .is_some_and(|b| b.get(key::FROZEN).to_bool());
    let mut out = vec![
        item_if(RENAME, "Rename", t.caps.can_be_renamed()),
        MenuRow::Submenu {
            title: if multi { "Colour (selected)" } else { "Colour" }.into(),
            rows: colours(COLOUR, COLOUR_DEFAULT, COLOUR_CUSTOM, t.colour),
        },
        MenuRow::Separator,
        item_if(DUPLICATE, "Duplicate Track", !unique),
        item_if(
            DELETE,
            if multi {
                "Delete Tracks"
            } else {
                "Delete Track"
            },
            multi || !unique,
        ),
        MenuRow::Separator,
        item_if(MOVE_UP, "Move Up", movable && above_moves),
        item_if(
            MOVE_DOWN,
            "Move Down",
            movable && index + 1 < project.tracks().len(),
        ),
        MenuRow::Separator,
        // Commands, run on this track: one implementation of each, reached from here too.
        item_if(
            crate::command_ids::FREEZE_SELECTED_TRACK.0,
            if frozen {
                "Unfreeze Track"
            } else {
                "Freeze Track"
            },
            !t.master,
        ),
    ];
    // What its devices are turned to heard at once: never rendered ahead (the master and a VCA
    // never are).
    if !t.master && !t.caps.is_vca() {
        out.push(ticked(
            crate::command_ids::ALWAYS_LIVE_TRACK.0,
            "Always Live (Never Render Ahead)",
            t.state.always_live,
        ));
    }
    // A VCA group's own item, and only on a VCA: greyed everywhere it would say an ordinary track
    // had a group fader to bake in. The command says why, when it refuses.
    if t.caps.is_vca() {
        out.push(item_if(
            crate::command_ids::COALESCE_VCA.0,
            "Coalesce VCA Gain",
            project.can_coalesce_vca(track).is_ok(),
        ));
    }
    out.extend([
        MenuRow::Separator,
        item_if(
            crate::command_ids::ADD_MIDI_CLIP.0,
            "Add MIDI Clip",
            t.caps.allows_clips(),
        ),
        item_if(
            crate::command_ids::SAVE_TRACK_AS_MIDI.0,
            "Save Track as MIDI File...",
            !project.midi_clip_ids(track).is_empty(),
        ),
    ]);
    // Only on a track whose instrument HAS more than one output (C++ `showTrackMenu`): greyed on
    // every other track it would say a plain synth could be split. Its label says why when it
    // cannot run.
    if project.instrument_outputs_of(track).buses.len() > 1 {
        let title = "Create Tracks for Instrument Outputs";
        let (label, can) = match project.can_create_tracks_for_instrument_outputs(track) {
            Ok(()) => (title.to_string(), true),
            Err(why) => (format!("{title}  ({})", why.trim_end_matches('.')), false),
        };
        out.push(item_if(
            crate::command_ids::CREATE_INSTRUMENT_OUTPUT_TRACKS.0,
            &label,
            can,
        ));
    }
    out.extend([
        // The selection when it holds several -- that is what is saved -- else this track.
        item_if(
            crate::command_ids::SAVE_TRACK_AS_TEMPLATE.0,
            if multi {
                "Save Tracks as Template..."
            } else {
                "Save Track as Template..."
            },
            multi || !unique,
        ),
        MenuRow::Separator,
    ]);
    out.push(MenuRow::Submenu {
        title: "Envelopes".into(),
        rows: envelope_rows(project, track, devices),
    });
    // The same two routing menus the IN / OUT cells open: those cells need a lane taller than the
    // default to appear, and a control that hides on a short lane must not become unreachable.
    let io = t.caps.allows_hardware_output();
    out.push(MenuRow::Separator);
    out.push(item_if(INPUT_MENU, "Input...", io));
    out.push(item_if(OUTPUT_MENU, "Output...", io));
    // How many channels it carries. A VCA carries no signal;
    // a frozen track is rendered at the width it has.
    if !t.caps.is_vca() {
        let locked = project.is_track_edit_locked(track);
        let current = project.track_channels(track);
        let mut rows: Vec<MenuRow> = crate::inspector::track_width_choices(current)
            .into_iter()
            .map(|w| {
                let mut r = ticked(
                    WIDTH + w as u32,
                    &crate::inspector::track_width_label(w),
                    w == current,
                );
                if let MenuRow::Item { enabled, .. } = &mut r {
                    *enabled = !locked;
                }
                r
            })
            .collect();
        rows.push(MenuRow::Separator);
        rows.push(item_if(WIDTH_OTHER, "Other\u{2026}", !locked));
        out.push(MenuRow::Separator);
        out.push(MenuRow::Submenu {
            title: if multi {
                "Channels (selected)"
            } else {
                "Channels"
            }
            .into(),
            rows,
        });
    }
    out.push(MenuRow::Separator);
    out.push(if t.master {
        item(HIDE, "Hide Master Track")
    } else if t.hidden {
        item(
            HIDE,
            if multi {
                "Show Tracks Here"
            } else {
                "Show Track Here"
            },
        )
    } else {
        item(HIDE, if multi { "Hide Tracks" } else { "Hide Track" })
    });
    // How its coloured waveforms are coloured: its frequency range as presets (low for a bass,
    // high for strings), a range that is no preset shown as itself, and everything, hues included,
    // in the editor. A clip may still choose its own.
    if t.caps.allows_clips() {
        let current = project.track_colour_range(track);
        let presets = zonus_model::project::colour_range_presets();
        let mut rows = vec![MenuRow::Header("Frequency range".into())];
        for (k, (name, r)) in presets.iter().enumerate().take(4) {
            rows.push(ticked(WAVE_RANGE + k as u32, name, current == *r));
        }
        if !presets.iter().any(|(_, r)| *r == current) {
            let mut own = ticked(
                WAVE_RANGE_OWN,
                &zonus_model::project::describe_colour_range(current),
                true,
            );
            if let MenuRow::Item { enabled, .. } = &mut own {
                *enabled = false;
            }
            rows.push(own);
        }
        rows.push(MenuRow::Separator);
        rows.push(item(WAVE_EDIT, "Edit Colours..."));
        rows.push(item(WAVE_PROJECT, "Project Colours..."));
        out.push(MenuRow::Submenu {
            title: if multi {
                "Waveform Colours (selected)"
            } else {
                "Waveform Colours"
            }
            .into(),
            rows,
        });
    }
    out
}

/// An envelope target's item, or None when it cannot be automated; and whether its envelope exists.
/// Ticked when its lane is on screen, "•" when it exists but is put away, "◇" when it is drawn over
/// the clips and so has no lane to tick.
fn envelope_item(
    project: &Project,
    owner: Uuid,
    key: &str,
    id: u32,
    label: &str,
) -> Option<(MenuRow, bool)> {
    project.can_automate(owner, key).ok()?;
    let lane = project.find_automation_lane(owner, key);
    let exists = !lane.is_nil();
    let shown = exists && project.is_automation_lane_shown(lane);
    let over = exists && project.is_automation_lane_in_track(lane);
    let mark = if over {
        "  \u{25c7}"
    } else if exists && !shown {
        "  \u{2022}"
    } else {
        ""
    };
    Some((
        ticked(id, &format!("{label}{mark}"), shown && !over),
        exists,
    ))
}

/// A submenu's title, dotted when anything in it has an envelope.
fn dotted(title: String, used: bool) -> String {
    if used {
        format!("{title}  \u{2022}")
    } else {
        title
    }
}

/// The Envelopes submenu (C++ `showTrackMenu`'s): the track's own, its sends', the MIDI
/// controllers', and Move All Envelopes to Their Own Lanes.
fn envelope_rows(project: &Project, track: Uuid, devices: &[DeviceEnvelopes]) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    let mut any = false;
    for (k, (key, name)) in ENVELOPE_KEYS.iter().enumerate() {
        if let Some((row, _)) = envelope_item(project, track, key, ENVELOPE + k as u32, name) {
            rows.push(row);
            any = true;
        }
    }
    // A send is a level, a pan and a mute, named after the track it feeds. Its tap is routing,
    // not a level, and stays out.
    let sends = project.sends(track);
    if !sends.is_empty() {
        rows.push(MenuRow::Separator);
    }
    for (i, s) in sends.iter().enumerate() {
        let keys = [
            zonus_model::automation_target::send_gain_key(s.target),
            zonus_model::automation_target::send_pan_key(s.target),
            zonus_model::automation_target::send_mute_key(s.target),
        ];
        let (mut sub, mut used) = (Vec::new(), false);
        for (k, (key, part)) in keys.iter().zip(SEND_PARTS).enumerate() {
            let id = ENVELOPE_SEND + 3 * i as u32 + k as u32;
            if let Some((row, exists)) = envelope_item(project, track, key, id, part) {
                sub.push(row);
                used |= exists;
                any = true;
            }
        }
        let name = (project.graph().get_box(s.target))
            .map(|b| b.get(key::NAME).to_text())
            .unwrap_or_else(|| "Send".into());
        rows.push(MenuRow::Submenu {
            title: dotted(format!("Send to {name}"), used),
            rows: sub,
        });
    }
    // One submenu per device, named after it, holding its mix and its parameters folded on the
    // words their names share (C++: a flat list was two hundred items on a guitar rig).
    for (d, dev) in devices.iter().enumerate() {
        let first = ENVELOPE_DEVICE + DEVICE_STRIDE * d as u32;
        let (mut sub, mut used) = (Vec::new(), false);
        if let Some((row, exists)) = envelope_item(project, dev.device, key::MIX, first, "Mix") {
            sub.push(row);
            used |= exists;
        }
        let tree =
            crate::param_menu_tree::build(&dev.params, crate::param_menu_tree::DEFAULT_MAX_FLAT);
        if !tree.items.is_empty() || !tree.groups.is_empty() {
            sub.push(MenuRow::Separator);
        }
        used |= pour_params(project, dev, first, &tree, &mut sub);
        if sub.is_empty() {
            continue;
        }
        if d == 0 {
            rows.push(MenuRow::Separator);
        }
        any = true;
        rows.push(MenuRow::Submenu {
            title: dotted(dev.name.clone(), used),
            rows: sub,
        });
    }
    // All 128 controllers, by sixteens: offered on every track, since an instrument or an output
    // may come later and an envelope drawn first is no mistake.
    let mut groups = Vec::new();
    for base in (0..128).step_by(16) {
        let (mut sub, mut used) = (Vec::new(), false);
        for cc in base..base + 16 {
            let key = zonus_model::automation_target::cc_key(cc);
            let label = crate::midi_lane::controller_name(cc);
            if let Some((row, exists)) =
                envelope_item(project, track, &key, ENVELOPE_CC + cc as u32, &label)
            {
                sub.push(row);
                used |= exists;
            }
        }
        if !sub.is_empty() {
            any = true;
            groups.push(MenuRow::Submenu {
                title: dotted(format!("CC {base}\u{2013}{}", base + 15), used),
                rows: sub,
            });
        }
    }
    if !groups.is_empty() {
        rows.push(MenuRow::Separator);
        rows.push(MenuRow::Submenu {
            title: "MIDI CC".into(),
            rows: groups,
        });
    }
    if any {
        // The way back out: a curve over the clips can be scrolled off or lost in a waveform.
        rows.push(MenuRow::Separator);
        rows.push(item(
            MOVE_ALL_ENVELOPES,
            "Move All Envelopes to Their Own Lanes",
        ));
    } else {
        rows.push(item_if(
            NOTHING_TO_AUTOMATE,
            "Nothing on this track can be automated",
            false,
        ));
    }
    rows
}

/// One folded level of a device's parameters into `into`; whether any has an envelope.
fn pour_params(
    project: &Project,
    dev: &DeviceEnvelopes,
    first: u32,
    g: &crate::param_menu_tree::Group,
    into: &mut Vec<MenuRow>,
) -> bool {
    let mut used = false;
    for it in &g.items {
        let Some(k) = dev.params.iter().position(|(id, _)| *id == it.id) else {
            continue;
        };
        let key = zonus_model::schema::param_key(&it.id);
        if let Some((row, exists)) =
            envelope_item(project, dev.device, &key, first + 1 + k as u32, &it.label)
        {
            into.push(row);
            used |= exists;
        }
    }
    for sub in &g.groups {
        let mut rows = Vec::new();
        let in_use = pour_params(project, dev, first, sub, &mut rows);
        used |= in_use;
        if !rows.is_empty() {
            into.push(MenuRow::Submenu {
                title: dotted(sub.label.clone(), in_use),
                rows,
            });
        }
    }
    used
}

/// What an Envelopes item automates: its owner (the track, or one of its devices) and its key.
fn envelope_target(
    project: &Project,
    track: Uuid,
    devices: &[DeviceEnvelopes],
    id: u32,
) -> Option<(Uuid, String)> {
    if id >= ENVELOPE_DEVICE {
        let (d, slot) = (
            ((id - ENVELOPE_DEVICE) / DEVICE_STRIDE) as usize,
            ((id - ENVELOPE_DEVICE) % DEVICE_STRIDE) as usize,
        );
        let dev = devices.get(d)?;
        let key = match slot {
            0 => key::MIX.to_string(),
            k => zonus_model::schema::param_key(&dev.params.get(k - 1)?.0),
        };
        return Some((dev.device, key));
    }
    envelope_key(project, track, id).map(|k| (track, k))
}

/// The automation key a track's own Envelopes item names, for `track`.
fn envelope_key(project: &Project, track: Uuid, id: u32) -> Option<String> {
    match id {
        x if (ENVELOPE..ENVELOPE + ENVELOPE_KEYS.len() as u32).contains(&x) => {
            Some(ENVELOPE_KEYS[(x - ENVELOPE) as usize].0.to_string())
        }
        x if (ENVELOPE_SEND..ENVELOPE_CC).contains(&x) => {
            let (i, k) = (((x - ENVELOPE_SEND) / 3) as usize, (x - ENVELOPE_SEND) % 3);
            let target = project.sends(track).get(i)?.target;
            Some(match k {
                0 => zonus_model::automation_target::send_gain_key(target),
                1 => zonus_model::automation_target::send_pan_key(target),
                _ => zonus_model::automation_target::send_mute_key(target),
            })
        }
        x if (ENVELOPE_CC..ENVELOPE_CC + 128).contains(&x) => Some(
            zonus_model::automation_target::cc_key((x - ENVELOPE_CC) as i32),
        ),
        _ => None,
    }
}

/// A choice from `track`'s menu.
pub fn perform_track(
    project: &mut Project,
    view: &ViewState,
    rows: &TrackRows,
    track: Uuid,
    id: u32,
    devices: &[DeviceEnvelopes],
) -> MenuOutcome {
    let sel = reach(view, track);
    let index = project
        .tracks()
        .iter()
        .position(|x| *x == track)
        .unwrap_or(0) as i64;
    match id {
        RENAME => return MenuOutcome::Rename,
        DUPLICATE => {
            project.duplicate_track(track);
        }
        DELETE => project.remove_tracks(&sel),
        MOVE_UP => project.move_track(track, index - 1),
        MOVE_DOWN => project.move_track(track, index + 1),
        x if (WAVE_RANGE..WAVE_RANGE_OWN).contains(&x) => {
            let presets = zonus_model::project::colour_range_presets();
            let Some((_, r)) = presets.get((x - WAVE_RANGE) as usize) else {
                return MenuOutcome::Nothing;
            };
            project.set_track_colour_range(&sel, *r);
        }
        WAVE_EDIT => {
            return MenuOutcome::Colours(crate::waveform_colours::ColoursTarget::Tracks(sel));
        }
        WAVE_PROJECT => {
            return MenuOutcome::Colours(crate::waveform_colours::ColoursTarget::Project);
        }
        COLOUR_DEFAULT => project.set_tracks_colour(&sel, 0),
        x if (COLOUR..COLOUR + PALETTE.len() as u32).contains(&x) => {
            project.set_tracks_colour(&sel, PALETTE[(x - COLOUR) as usize].0)
        }
        WIDTH_OTHER => return MenuOutcome::AskWidth(sel),
        INPUT_MENU => return MenuOutcome::Routing { input: true },
        OUTPUT_MENU => return MenuOutcome::Routing { input: false },
        x if (WIDTH + 2..=WIDTH + 64).contains(&x) => {
            project.set_tracks_channels(&sel, (x - WIDTH) as i32);
        }
        MOVE_ALL_ENVELOPES => {
            project.move_all_automation_lanes_to_own_lanes();
        }
        x if envelope_target(project, track, devices, x).is_some() => {
            // One item that toggles: made when it is missing, shown when it was put away, put away
            // when it is on screen.
            let (owner, k) = envelope_target(project, track, devices, x).unwrap_or_default();
            let lane = project.find_automation_lane(owner, &k);
            if lane.is_nil() {
                project.add_automation_lane(owner, &k);
            } else {
                let shown = project.is_automation_lane_shown(lane);
                project.set_automation_lane_shown(lane, !shown);
            }
        }
        HIDE => {
            let Some(t) = rows.find(track).map(|i| &rows.tracks[i]) else {
                return MenuOutcome::Nothing;
            };
            if t.master {
                project.set_show_master_lane(false);
            } else {
                project.set_tracks_hidden(&sel, TrackView::Arrangement, !t.hidden);
            }
        }
        _ => return MenuOutcome::Nothing,
    }
    MenuOutcome::Edited
}

/// The menu for a click on envelope `lane`'s header block.
pub fn envelope_menu(project: &Project, lane: Uuid) -> Vec<MenuRow> {
    let mode = project.automation_mode(lane);
    let modes = [
        AutoMode::Read,
        AutoMode::Touch,
        AutoMode::Latch,
        AutoMode::Write,
    ]
    .iter()
    .enumerate()
    .map(|(k, m)| ticked(LANE_MODE + k as u32, m.name(), *m == mode))
    .collect();
    vec![
        MenuRow::Header(crate::arrangement_envelopes::display_name(project, lane)),
        MenuRow::Submenu {
            title: format!("Mode ({})", mode.name()),
            rows: modes,
        },
        source_menu(project.automation_source_cc(lane)),
        MenuRow::Separator,
        item(
            LANE_BYPASS,
            if project.is_automation_enabled(lane) {
                "Bypass Envelope"
            } else {
                "Enable Envelope"
            },
        ),
        MenuRow::Submenu {
            title: "Colour".into(),
            rows: colours(
                LANE_COLOUR,
                LANE_COLOUR_DEFAULT,
                LANE_COLOUR_CUSTOM,
                project.automation_colour(lane),
            ),
        },
        MenuRow::Separator,
        item(
            LANE_PLACE,
            if project.is_automation_lane_in_track(lane) {
                "Move to Its Own Lane"
            } else {
                "Draw Over the Clips"
            },
        ),
        item(LANE_HIDE, "Hide Lane"),
        item(LANE_REMOVE, "Remove Envelope"),
    ]
}

/// Which knob writes the lane (C++ `showAutomationLaneMenu`'s "Written by"): the other half of a
/// control surface mapping -- the surface says which control sends CC X, this says what CC X writes
/// here. None, then the 128 controllers by sixteens, the one in force ticked.
fn source_menu(source: i32) -> MenuRow {
    let groups = (0..128).step_by(16).map(|base: i32| MenuRow::Submenu {
        title: format!("CC {base}\u{2013}{}", base + 15),
        rows: (base..base + 16)
            .map(|cc| {
                let name = crate::midi_lane::controller_name(cc);
                ticked(LANE_SOURCE_CC + cc as u32, &name, cc == source)
            })
            .collect(),
    });
    let mut rows = vec![
        ticked(LANE_SOURCE_NONE, "None", source < 0),
        MenuRow::Separator,
    ];
    rows.extend(groups);
    MenuRow::Submenu {
        title: if source >= 0 {
            format!("Written by {}", crate::midi_lane::controller_name(source))
        } else {
            "Written by MIDI CC".into()
        },
        rows,
    }
}

/// A choice from envelope `lane`'s menu. False when it was none of its items.
pub fn perform_envelope(project: &mut Project, lane: Uuid, id: u32) -> bool {
    match id {
        LANE_BYPASS => {
            let on = project.is_automation_enabled(lane);
            project.set_automation_enabled(lane, !on);
        }
        LANE_HIDE => project.set_automation_lane_shown(lane, false),
        LANE_REMOVE => {
            project.remove_automation_lane(lane);
        }
        LANE_PLACE => {
            let over = project.is_automation_lane_in_track(lane);
            project.set_automation_lane_in_track(lane, !over);
        }
        LANE_COLOUR_DEFAULT => project.set_automation_colour(lane, 0),
        LANE_SOURCE_NONE => project.set_automation_source_cc(lane, -1),
        x if (LANE_SOURCE_CC..LANE_SOURCE_CC + 128).contains(&x) => {
            project.set_automation_source_cc(lane, (x - LANE_SOURCE_CC) as i32)
        }
        x if (LANE_COLOUR..LANE_COLOUR + PALETTE.len() as u32).contains(&x) => {
            project.set_automation_colour(lane, PALETTE[(x - LANE_COLOUR) as usize].0)
        }
        x if (LANE_MODE..LANE_MODE + 4).contains(&x) => {
            project.set_automation_mode(lane, AutoMode::from_stored((x - LANE_MODE) as i32))
        }
        _ => return false,
    }
    true
}

/// Whether an id is one of these menus' own.
pub fn is_header_item(id: u32) -> bool {
    (BASE..BASE + 0x2000).contains(&id)
        || (ENVELOPE_DEVICE..ENVELOPE_DEVICE + 0x10_0000).contains(&id)
}

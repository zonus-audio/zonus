//! The header column's menus (C++ `showTrackMenu`, `showAutomationLaneMenu`): what they offer and
//! what a choice does to the project.

use zonus_app_core::header_menu::{self as hm, MenuOutcome};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::track_layout::TrackRows;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::automation_target::AutoMode;
use zonus_model::plugin::PluginRef;
use zonus_model::project::Project;
use zonus_model::schema::key;

fn fx() -> (Project, ViewState, Uuid, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    let a = p.add_track("One", Uuid::nil());
    let b = p.add_track("Two", Uuid::nil());
    (p, ViewState::default(), a, b)
}

fn labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter()
        .filter_map(|r| match r {
            MenuRow::Item { label, .. } => Some(label.clone()),
            MenuRow::Submenu { title, .. } => Some(format!("{title} >")),
            MenuRow::Header(h) => Some(format!("[{h}]")),
            MenuRow::Separator => None,
        })
        .collect()
}

#[test]
fn a_tracks_menu_offers_its_verbs_and_its_envelopes_toggle() {
    let (mut p, v, a, _) = fx();
    let rows = TrackRows::of(&p);
    let menu = hm::track_menu(&p, &v, &rows, a, &[]);
    assert_eq!(
        labels(&menu),
        [
            "Rename",
            "Colour >",
            "Duplicate Track",
            "Delete Track",
            "Move Up",
            "Move Down",
            "Freeze Track",
            "Always Live (Never Render Ahead)",
            "Add MIDI Clip",
            "Save Track as MIDI File...",
            "Save Track as Template...",
            "Envelopes >",
            "Input...",
            "Output...",
            "Channels >",
            "Hide Track",
            "Waveform Colours >"
        ]
    );
    // Volume: made, then put away, then shown again -- one item that toggles.
    let vol = hm::ENVELOPE;
    assert_eq!(
        hm::perform_track(&mut p, &v, &rows, a, vol, &[]),
        MenuOutcome::Edited
    );
    let lane = p.find_automation_lane(a, key::GAIN);
    assert!(!lane.is_nil() && p.is_automation_lane_shown(lane));
    hm::perform_track(&mut p, &v, &rows, a, vol, &[]);
    assert!(!p.is_automation_lane_shown(lane));
    hm::perform_track(&mut p, &v, &rows, a, vol, &[]);
    assert!(p.is_automation_lane_shown(lane));
    let menu = hm::track_menu(&p, &v, &TrackRows::of(&p), a, &[]);
    let Some(env) = menu.iter().find_map(|r| match r {
        MenuRow::Submenu { title, rows } if title == "Envelopes" => Some(rows),
        _ => None,
    }) else {
        panic!("{menu:?}")
    };
    assert_eq!(
        env[0],
        MenuRow::Item {
            id: vol,
            label: "Volume".into(),
            enabled: true,
            checked: Some(true),
            decor: None,
        },
        "ticked while it is on screen"
    );
    assert_eq!(
        hm::perform_track(&mut p, &v, &rows, a, hm::RENAME, &[]),
        MenuOutcome::Rename
    );
}

#[test]
fn colour_delete_and_hide_reach_the_selection_the_track_is_part_of() {
    let (mut p, mut v, a, b) = fx();
    v.set_selected_tracks(vec![a, b], Some(a));
    let rows = TrackRows::of(&p);
    assert_eq!(
        labels(&hm::track_menu(&p, &v, &rows, a, &[]))[3],
        "Delete Tracks"
    );
    hm::perform_track(&mut p, &v, &rows, a, hm::COLOUR + 3, &[]);
    let rows = TrackRows::of(&p);
    assert!(
        rows.tracks.iter().all(|t| t.colour == hm::PALETTE[3].0),
        "both"
    );
    hm::perform_track(&mut p, &v, &rows, a, hm::HIDE, &[]);
    let rows = TrackRows::of(&p);
    assert!(rows.tracks.iter().all(|t| t.hidden));
    hm::perform_track(&mut p, &v, &rows, b, hm::MOVE_UP, &[]);
    assert_eq!(p.tracks(), [b, a], "Move Up acts on the one clicked");
    hm::perform_track(&mut p, &v, &rows, a, hm::DELETE, &[]);
    assert!(p.tracks().is_empty());
}

#[test]
fn an_envelopes_menu_bypasses_moves_hides_and_removes_it() {
    let (mut p, _, a, _) = fx();
    let lane = p.add_automation_lane(a, key::PAN);
    let menu = hm::envelope_menu(&p, lane);
    assert_eq!(
        labels(&menu),
        [
            "[Pan]",
            "Mode (Read) >",
            "Written by MIDI CC >",
            "Bypass Envelope",
            "Colour >",
            "Draw Over the Clips",
            "Hide Lane",
            "Remove Envelope"
        ]
    );
    // Which knob writes it: CC 74, then none again; the title says the one in force.
    assert!(hm::perform_envelope(&mut p, lane, hm::LANE_SOURCE_CC + 74));
    assert_eq!(p.automation_source_cc(lane), 74);
    let titled = labels(&hm::envelope_menu(&p, lane));
    assert!(
        titled[2].starts_with("Written by ") && titled[2] != "Written by MIDI CC >",
        "{titled:?}"
    );
    assert!(hm::perform_envelope(&mut p, lane, hm::LANE_SOURCE_NONE));
    assert_eq!(p.automation_source_cc(lane), -1);
    assert!(hm::perform_envelope(&mut p, lane, hm::LANE_BYPASS));
    assert!(!p.is_automation_enabled(lane));
    hm::perform_envelope(&mut p, lane, hm::LANE_MODE + 2);
    assert_eq!(p.automation_mode(lane), AutoMode::Latch);
    hm::perform_envelope(&mut p, lane, hm::LANE_PLACE);
    assert!(p.is_automation_lane_in_track(lane));
    hm::perform_envelope(&mut p, lane, hm::LANE_HIDE);
    assert!(!p.is_automation_lane_shown(lane));
    hm::perform_envelope(&mut p, lane, hm::LANE_REMOVE);
    assert!(p.find_automation_lane(a, key::PAN).is_nil());
}

#[test]
fn a_vcas_menu_offers_coalesce_and_a_tracks_does_not() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let vca = p.add_vca_track("");
    p.assign_to_vca(a, vca);
    let v = ViewState::default();
    let item = |p: &Project, t| {
        hm::track_menu(p, &v, &TrackRows::of(p), t, &[])
            .into_iter()
            .find_map(|r| match r {
                MenuRow::Item { label, enabled, .. } if label == "Coalesce VCA Gain" => {
                    Some(enabled)
                }
                _ => None,
            })
    };
    assert_eq!(item(&p, a), None, "an ordinary track has none");
    assert_eq!(item(&p, vca), Some(false), "at unity: nothing to bake in");
    p.set_track_gain(vca, 0.5);
    assert_eq!(item(&p, vca), Some(true));
}

#[test]
fn envelopes_offer_each_sends_controls_the_controllers_and_the_way_back() {
    let (mut p, v, a, b) = fx();
    assert!(p.add_send(a, b, 1.0, false, 0.0, Default::default()) >= 0);
    let rows = TrackRows::of(&p);
    let env = |p: &Project| {
        let menu = hm::track_menu(p, &v, &TrackRows::of(p), a, &[]);
        menu.into_iter()
            .find_map(|r| match r {
                MenuRow::Submenu { title, rows } if title == "Envelopes" => Some(rows),
                _ => None,
            })
            .expect("an Envelopes submenu")
    };
    let l = labels(&env(&p));
    assert!(l.contains(&"Send to Two >".into()), "{l:?}");
    assert!(l.contains(&"MIDI CC >".into()), "{l:?}");
    assert!(
        l.contains(&"Move All Envelopes to Their Own Lanes".into()),
        "{l:?}"
    );
    // The send's level: made under the send's own key, and the send dotted once it exists.
    hm::perform_track(&mut p, &v, &rows, a, hm::ENVELOPE_SEND, &[]);
    let key = zonus_model::automation_target::send_gain_key(b);
    let lane = p.find_automation_lane(a, &key);
    assert!(!lane.is_nil(), "the send's level has a lane");
    p.set_automation_lane_shown(lane, false);
    let l = labels(&env(&p));
    assert!(
        l.iter().any(|t| t.starts_with("Send to Two  \u{2022}")),
        "{l:?}"
    );
    // A controller: CC 7 is volume, in the first group.
    hm::perform_track(&mut p, &v, &rows, a, hm::ENVELOPE_CC + 7, &[]);
    let cc = p.find_automation_lane(a, &zonus_model::automation_target::cc_key(7));
    assert!(!cc.is_nil(), "CC 7 has a lane");
    // Drawn over the clips, a diamond; Move All puts it back into a lane.
    p.set_automation_lane_in_track(cc, true);
    hm::perform_track(&mut p, &v, &rows, a, hm::MOVE_ALL_ENVELOPES, &[]);
    assert!(!p.is_automation_lane_in_track(cc), "back in its own lane");
}

/// C++ `showTrackMenu`'s Envelopes: one submenu per device, named after it, holding its mix and
/// the parameters its running instance declares; a choice makes the lane ON THE DEVICE, keyed on
/// the parameter -- what a knob then writes (CC -> a device parameter, the 0.9 way).
#[test]
fn the_envelopes_offer_each_devices_mix_and_parameters_and_make_its_lane() {
    let (mut p, v, a, _) = fx();
    let d = p.add_plugin_effect(a, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    assert!(!d.is_nil());
    let devices = [hm::DeviceEnvelopes {
        device: d,
        name: "Fake Gain".into(),
        params: vec![
            ("gain".into(), "Gain".into()),
            ("ceiling".into(), "Ceiling".into()),
        ],
    }];
    let rows = TrackRows::of(&p);
    let menu = hm::track_menu(&p, &v, &rows, a, &devices);
    let env = menu
        .iter()
        .find_map(|r| match r {
            MenuRow::Submenu { title, rows } if title == "Envelopes" => Some(rows.clone()),
            _ => None,
        })
        .expect("Envelopes");
    let dev = env
        .iter()
        .find_map(|r| match r {
            MenuRow::Submenu { title, rows } if title == "Fake Gain" => Some(rows.clone()),
            _ => None,
        })
        .expect("a submenu named after the device");
    assert_eq!(
        labels(&dev),
        ["Mix", "Gain", "Ceiling"],
        "its mix, then its parameters"
    );
    let ceiling = dev
        .iter()
        .find_map(|r| match r {
            MenuRow::Item { id, label, .. } if label == "Ceiling" => Some(*id),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        hm::perform_track(&mut p, &v, &rows, a, ceiling, &devices),
        MenuOutcome::Edited
    );
    let lane = p.find_automation_lane(d, &zonus_model::schema::param_key("ceiling"));
    assert!(
        !lane.is_nil() && p.is_automation_lane_shown(lane),
        "the lane is the device's, keyed on its parameter"
    );
    assert!(
        p.find_automation_lane(a, &zonus_model::schema::param_key("ceiling"))
            .is_nil(),
        "not the track's"
    );
}

/// C++ `showTrackMenu`'s Channels submenu: the usual widths with the track's own ticked, Other...
/// for a typed one; a choice reaches the selection the track is part of. A VCA has none.
#[test]
fn a_tracks_channels_submenu_sets_its_width_or_asks_for_one() {
    let (mut p, mut v, a, b) = fx();
    let rows = TrackRows::of(&p);
    let menu = hm::track_menu(&p, &v, &rows, a, &[]);
    let widths = menu
        .iter()
        .find_map(|r| match r {
            MenuRow::Submenu { title, rows } if title == "Channels" => Some(rows.clone()),
            _ => None,
        })
        .expect("the Channels submenu");
    assert_eq!(
        labels(&widths),
        [
            "2 (stereo)",
            "4",
            "6",
            "8",
            "12",
            "16",
            "24",
            "32",
            "48",
            "64",
            "Other\u{2026}"
        ]
    );
    v.set_selected_tracks(vec![a, b], Some(a));
    assert_eq!(
        hm::perform_track(&mut p, &v, &rows, a, hm::WIDTH + 6, &[]),
        MenuOutcome::Edited
    );
    assert_eq!(
        (p.track_channels(a), p.track_channels(b)),
        (6, 6),
        "both selected"
    );
    assert_eq!(
        hm::perform_track(&mut p, &v, &rows, a, hm::WIDTH_OTHER, &[]),
        MenuOutcome::AskWidth(vec![a, b])
    );
    let vca = p.add_vca_track("Group");
    let rows = TrackRows::of(&p);
    let menu = hm::track_menu(&p, &v, &rows, vca, &[]);
    assert!(
        !labels(&menu).iter().any(|l| l.starts_with("Channels")),
        "a VCA carries no signal"
    );
}

/// C++ items 9 and 10: Input... and Output... open the IN and OUT cells' menus, which a short lane
/// does not show; not on the master or a VCA, which have no such cells.
#[test]
fn input_and_output_open_the_routing_menus_where_a_lane_has_io() {
    let (mut p, v, a, _) = fx();
    let vca = p.add_vca_track("Group");
    let rows = TrackRows::of(&p);
    let enabled = |p: &Project, t: Uuid, id: u32| {
        hm::track_menu(p, &v, &TrackRows::of(p), t, &[])
            .into_iter()
            .find_map(|r| match r {
                MenuRow::Item { id: i, enabled, .. } if i == id => Some(enabled),
                _ => None,
            })
    };
    assert_eq!(enabled(&p, a, hm::INPUT_MENU), Some(true));
    assert_eq!(
        enabled(&p, vca, hm::OUTPUT_MENU),
        Some(false),
        "a VCA has no IN or OUT"
    );
    assert_eq!(
        hm::perform_track(&mut p, &v, &rows, a, hm::OUTPUT_MENU, &[]),
        MenuOutcome::Routing { input: false }
    );
}

#[test]
fn always_live_ticks_as_the_track_is_and_the_master_has_none() {
    let (mut p, v, a, _) = fx();
    let ticked = |p: &Project, t: Uuid| {
        hm::track_menu(p, &v, &TrackRows::of(p), t, &[])
            .into_iter()
            .find_map(|r| match r {
                MenuRow::Item { label, checked, .. } if label.starts_with("Always Live") => {
                    Some(checked)
                }
                _ => None,
            })
    };
    assert_eq!(ticked(&p, a), Some(Some(false)));
    p.set_track_always_live(a, true);
    assert_eq!(ticked(&p, a), Some(Some(true)), "ticked once set");
    p.ensure_master_track();
    let master = p.master_track().expect("made");
    assert_eq!(
        ticked(&p, master),
        None,
        "the master is never rendered ahead"
    );
}

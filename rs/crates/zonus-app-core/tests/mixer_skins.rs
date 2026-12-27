//! The mixer's skins (C++ `MixerSkin`, `MixerSkinFactory`, `ModernMixerSkin`, `AnalogMixerSkin`):
//! which exist, their metrics, and how an unknown id falls back.

use zonus_app_core::mixer_skin::{self as skin, MixerSkin, SkinLook, StripMetrics};

#[test]
fn the_factory_lists_the_four_skins_in_the_cpp_order() {
    let ids: Vec<(&str, &str)> = skin::available().iter().map(|s| (s.id, s.name)).collect();
    assert_eq!(
        ids,
        [
            ("modern", "Modern"),
            ("consoleE", "Console E"),
            ("vintage73", "Vintage 73"),
            ("punch", "Punch"),
        ]
    );
}

#[test]
fn modern_is_wider_than_the_struct_default_for_its_scale_and_gr_lane() {
    let m = skin::by_id("modern").metrics;
    println!("modern: {m:?}");
    assert_eq!(
        m,
        StripMetrics {
            strip_width: 104,
            header_h: 20,
            name_h: 16,
            pan_h: 40,
            btn_h: 20,
            gap: 10,
            readout_h: 30,
            meter_w: 38,
        }
    );
    assert_eq!(skin::by_id("modern").look, SkinLook::Modern);
}

#[test]
fn every_analog_skin_has_the_chunkier_console_module() {
    for id in ["consoleE", "vintage73", "punch"] {
        let s: &MixerSkin = skin::by_id(id);
        println!("{id}: {:?}", s.metrics);
        assert_eq!(s.id, id);
        assert_eq!(s.look, SkinLook::Analog);
        assert_eq!(
            s.metrics,
            StripMetrics {
                strip_width: 116,
                header_h: 22,
                name_h: 18,
                pan_h: 46,
                btn_h: 22,
                gap: 12,
                readout_h: 30,
                meter_w: 48,
            }
        );
    }
}

#[test]
fn an_unknown_or_empty_id_is_modern() {
    for id in ["", "neve", "Modern"] {
        assert_eq!(skin::by_id(id).id, "modern", "{id:?}");
    }
}

#[test]
fn the_header_names_the_analog_skin() {
    assert_eq!(skin::by_id("modern").header_label(), "  MIXER");
    assert_eq!(
        skin::by_id("vintage73").header_label(),
        "  MIXER  -  VINTAGE 73"
    );
}

#[test]
fn the_mixer_menu_offers_the_skins_ticked_and_a_pick_is_a_setting() {
    use zonus_app_core::menu_rows::MenuRow;
    use zonus_app_core::mixer_menu::{self as mm, MixerMenuOutcome};
    use zonus_app_core::ui_settings::UiSettings;
    use zonus_app_core::view_state::ViewState;
    let mut p = zonus_model::project::Project::new();
    let mut v = ViewState::default();
    let mut st = UiSettings::default();
    let rows = mm::mixer_menu(&p, &v, &st);
    let skins = rows
        .iter()
        .find_map(|r| match r {
            MenuRow::Submenu { title, rows } if title == "Skin" => Some(rows.clone()),
            _ => None,
        })
        .expect("a Skin submenu");
    let items: Vec<(u32, String, Option<bool>)> = skins
        .iter()
        .filter_map(|r| match r {
            MenuRow::Item {
                id, label, checked, ..
            } => Some((*id, label.clone(), *checked)),
            _ => None,
        })
        .collect();
    println!("{items:?}");
    assert_eq!(items.len(), 4);
    assert_eq!(items[0], (mm::SKIN, "Modern".into(), Some(true)));
    assert_eq!(items[3], (mm::SKIN + 3, "Punch".into(), Some(false)));
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::SKIN + 2),
        MixerMenuOutcome::Settings
    );
    assert_eq!(st.mixer_skin, "vintage73");
}

fn find(
    rows: &[zonus_app_core::menu_rows::MenuRow],
    label: &str,
) -> Option<(u32, bool, Option<bool>)> {
    use zonus_app_core::menu_rows::MenuRow;
    rows.iter().find_map(|r| match r {
        MenuRow::Item {
            id,
            label: l,
            enabled,
            checked,
            ..
        } if l == label => Some((*id, *enabled, *checked)),
        MenuRow::Submenu { rows, .. } => find(rows, label),
        _ => None,
    })
}

/// C++ `showContextMenu`'s Sections, "Routing matrix…" and the VCA items.
#[test]
fn the_mixer_menu_switches_every_section_and_makes_a_vca_for_the_selection() {
    use zonus_app_core::mixer_menu::{self as mm, MixerMenuOutcome as O};
    use zonus_app_core::ui_settings::UiSettings;
    use zonus_app_core::view_state::ViewState;
    let mut p = zonus_model::project::Project::new();
    let a = p.add_track("A", zonus_box::Uuid::nil());
    let b = p.add_track("B", zonus_box::Uuid::nil());
    let mut v = ViewState::default();
    let mut st = UiSettings::default();
    let rows = mm::mixer_menu(&p, &v, &st);
    assert_eq!(
        find(&rows, "Width"),
        Some((mm::SHOW_WIDTH, true, Some(false))),
        "off by default"
    );
    for (label, id) in [
        ("Width", mm::SHOW_WIDTH),
        ("Inserts", mm::SHOW_INSERTS),
        ("Sends", mm::SHOW_SENDS),
    ] {
        assert_eq!(find(&rows, label).map(|f| f.0), Some(id), "{label}");
        assert_eq!(mm::perform(&mut p, &mut v, &mut st, None, id), O::Settings);
    }
    assert!(st.mixer_show_width && !st.mixer_show_inserts && !st.mixer_show_sends);
    let rows = mm::mixer_menu(&p, &v, &st);
    assert_eq!(
        find(&rows, "Insert mini graphs").map(|f| f.1),
        Some(false),
        "greyed while the inserts are hidden"
    );
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::SEND_SLOTS + 5),
        O::Settings
    );
    assert_eq!(st.mixer_send_slots, 5);
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::INSERT_SLOTS + 8),
        O::Settings
    );
    assert_eq!(st.mixer_insert_slots, 8);
    assert_eq!(
        mm::command_of(mm::SEND_MATRIX),
        Some(zonus_app_core::commands::SHOW_SEND_MATRIX),
        "Routing matrix… is the matrix's command"
    );
    assert_eq!(mm::command_of(mm::SHOW_WIDTH), None);

    assert_eq!(
        find(&rows, "Add VCA for selected track").map(|f| f.1),
        Some(false),
        "nothing selected: greyed"
    );
    v.set_selected_tracks(vec![a, b], Some(b));
    let rows = mm::mixer_menu(&p, &v, &st);
    let (id, enabled, _) = find(&rows, "Add VCA for 2 selected tracks").unwrap();
    assert!(enabled);
    let before = p.tracks().len();
    assert_eq!(mm::perform(&mut p, &mut v, &mut st, None, id), O::Project);
    assert_eq!(p.tracks().len(), before + 1, "a VCA");
    let vca = p.vca_masters_of(a);
    assert_eq!(vca.len(), 1, "A is in it");
    assert_eq!(p.vca_masters_of(b), vca, "and B");
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::ADD_EMPTY_VCA),
        O::Project
    );
    assert_eq!(p.tracks().len(), before + 2);
}

/// A VCA strip's "Coalesce VCA Gain" (C++ `MixerViewMouse`'s VCA menu and the `coalesceVca`
/// command): greyed where the model refuses, the group baked in as one step, and refused past the
/// fader's +6 dB top with the number.
#[test]
fn a_vca_strips_menu_coalesces_its_gain_or_says_why_not() {
    use zonus_app_core::mixer_menu::{self as mm, MixerMenuOutcome as O};
    use zonus_app_core::ui_settings::UiSettings;
    use zonus_app_core::view_state::ViewState;
    let mut p = zonus_model::project::Project::new();
    let a = p.add_track("A", zonus_box::Uuid::nil());
    let vca = p.add_vca_track("");
    p.assign_to_vca(a, vca);
    let (mut v, mut st) = (ViewState::default(), UiSettings::default());
    let enabled = |p: &zonus_model::project::Project| {
        find(&mm::strip_menu(p, vca), "Coalesce VCA Gain").map(|f| f.1)
    };
    assert_eq!(enabled(&p), Some(false), "at unity: nothing to bake in");
    assert_eq!(
        find(&mm::strip_menu(&p, a), "Coalesce VCA Gain"),
        None,
        "a track has none"
    );
    p.set_track_gain(vca, 0.5);
    assert_eq!(enabled(&p), Some(true));
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, Some(vca), mm::COALESCE_VCA),
        O::Project
    );
    assert_eq!((p.track_gain(a), p.track_gain(vca)), (0.5, 1.0), "baked in");
    assert!(
        v.is_sole_selected_track(vca),
        "on the selection, as the command"
    );
    p.undo();
    assert_eq!(
        (p.track_gain(a), p.track_gain(vca)),
        (1.0, 0.5),
        "one undo step"
    );

    p.set_track_gain(vca, 2.0);
    p.set_track_gain(a, 1.5);
    let O::Refused(why) = mm::perform(&mut p, &mut v, &mut st, Some(vca), mm::COALESCE_VCA) else {
        panic!("past the fader's top")
    };
    assert!(why.contains("past the fader's +6.0 dB top"), "{why}");
    assert_eq!(p.track_gain(a), 1.5, "nothing changed");
}

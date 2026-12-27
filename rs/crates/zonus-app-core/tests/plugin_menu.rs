//! The Plug-in menu's lists and what a choice does (C++ `MainComponentMenu`'s sections,
//! `MainComponentFx`'s adds): built-ins under a header, the scanned plug-ins in "Third-party" with
//! instruments and effects headed apart, the instruments on new tracks; a choice placed by role.

use crate::fx_fixture::project;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::plugin_menu::{
    HostedEntry, PH_DEVICE_LIST, PH_INSTRUMENT_ON_NEW_TRACK, PH_PLUGIN_LIST, PluginMenu,
    PluginMenuChoice, choice_of, perform, placeholder_rows,
};
use zonus_app_core::preset_catalog::DeviceInfo;
use zonus_box::Uuid;
use zonus_model::plugin::PluginRef;

fn labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            MenuRow::Item { label, enabled, .. } => {
                format!("{label}{}", if *enabled { "" } else { " [off]" })
            }
            MenuRow::Header(h) => format!("# {h}"),
            MenuRow::Separator => "-".into(),
            MenuRow::Submenu { title, rows } => format!("{title} > {:?}", labels(rows)),
        })
        .collect()
}

fn menu() -> PluginMenu {
    let hosted = |name: &str, instrument| HostedEntry {
        plugin: PluginRef::new("vst3", name, name),
        format: "VST3".into(),
        instrument,
    };
    PluginMenu {
        built_in: vec![DeviceInfo {
            id: "compressor".into(),
            name: "Compressor".into(),
            category: "Dynamics".into(),
        }],
        hosted: vec![hosted("Verb", false), hosted("Synth", true)],
    }
}

#[test]
fn the_sections_list_what_there_is_and_say_why_when_empty() {
    let m = menu();
    assert_eq!(
        labels(&placeholder_rows(PH_DEVICE_LIST, &m).unwrap()),
        ["# Built-in", "Add Compressor to selected track"]
    );
    assert_eq!(
        labels(&placeholder_rows(PH_PLUGIN_LIST, &m).unwrap()),
        [r##"Third-party > ["# Instruments", "Synth (VST3)", "# Effects", "Verb (VST3)"]"##]
    );
    assert_eq!(
        labels(&placeholder_rows(PH_INSTRUMENT_ON_NEW_TRACK, &m).unwrap()),
        [r##"Insert Virtual Instrument on New Track > ["Synth (VST3)"]"##]
    );
    let none = PluginMenu::default();
    assert!(placeholder_rows(PH_DEVICE_LIST, &none).unwrap().is_empty());
    assert_eq!(
        labels(&placeholder_rows(PH_INSTRUMENT_ON_NEW_TRACK, &none).unwrap()),
        ["Insert Virtual Instrument on New Track (no instruments scanned) [off]"]
    );
    assert!(placeholder_rows("recentProjects", &m).is_none());
}

#[test]
fn a_choice_lands_where_its_role_puts_it() {
    let m = menu();
    let id_of = |key, label: &str| {
        fn find(rows: &[MenuRow], label: &str) -> Option<u32> {
            rows.iter().find_map(|r| match r {
                MenuRow::Item { id, label: l, .. } if l == label => Some(*id),
                MenuRow::Submenu { rows, .. } => find(rows, label),
                _ => None,
            })
        }
        find(&placeholder_rows(key, &m).unwrap(), label).unwrap()
    };
    let mut p = project();
    // As the app tells the model: the scan's word on which plug-ins are instruments.
    p.set_plugin_instrument_query(Some(Box::new(|p: &PluginRef| p.id == "Synth")));
    let t = p.add_track("Keys", Uuid::nil());
    let synth = id_of(PH_PLUGIN_LIST, "Synth (VST3)");
    let verb = id_of(PH_PLUGIN_LIST, "Verb (VST3)");
    // The effect first, then the instrument: the instrument still goes in front of it.
    let v = perform(&mut p, t, &choice_of(verb, &m).unwrap());
    let s = perform(&mut p, t, &choice_of(synth, &m).unwrap());
    assert!(!v.is_nil() && !s.is_nil());
    // Chain order, not insertion order (`effect_ids`).
    let order = p.fx_roles_of(t).devices;
    let pos = |d| order.iter().position(|x| *x == d).unwrap();
    assert!(
        pos(s) < pos(v),
        "the instrument in front of the reverb: {order:?}"
    );

    let dev = id_of(PH_DEVICE_LIST, "Add Compressor to selected track");
    assert_eq!(
        perform(&mut p, Uuid::nil(), &choice_of(dev, &m).unwrap()),
        Uuid::nil(),
        "no track selected, nothing made"
    );
    let c = perform(&mut p, t, &choice_of(dev, &m).unwrap());
    assert!(p.effect_ids(t).contains(&c));
    p.undo();
    assert!(!p.effect_ids(t).contains(&c), "one undo step");

    let before = p.tracks().len();
    let new = id_of(PH_INSTRUMENT_ON_NEW_TRACK, "Synth (VST3)");
    assert!(matches!(
        choice_of(new, &m),
        Some(PluginMenuChoice::InstrumentOnNewTrack(_))
    ));
    let inst = perform(&mut p, t, &choice_of(new, &m).unwrap());
    assert_eq!(p.tracks().len(), before + 1, "a track of its own");
    assert!(!inst.is_nil(), "with the instrument on it");
    assert!(choice_of(12345, &m).is_none());
}

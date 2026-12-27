//! The preset browser's model (C++ `PresetCatalog`, `PresetActions`; `Tests_PresetBrowser`'s app
//! half -- the project calls they make are `zonus-model`'s `tests/presets.rs` and `tests/fx.rs`).
//! Each case goes through the calls the browser, the FX panel and a drop make, and prints what it
//! found.

use std::collections::BTreeSet;

use zonus_app_core::gestures::Held;
use zonus_app_core::keymap::KeyMap;
use zonus_app_core::keymap_defaults::role;
use zonus_app_core::keys::Mods;
use zonus_app_core::preset_actions::{
    PresetActionKind, PresetDropPoint, perform_preset_action, preset_action_for_drop,
    preset_actions_for,
};
use zonus_app_core::preset_catalog::{
    DeviceInfo, ListedPreset, PresetCatalog, PresetEntry, PresetKind, PresetQuery, Scope, TagGroup,
    chain_preset_entries, device_preset_entries, track_template_entries,
};
use zonus_box::{Uuid, Value};
use zonus_model::{fx_preset, track_template};

use crate::fx_fixture;

use fx_fixture::{TempDir, project};

fn device(id: &str, name: &str) -> PresetEntry {
    PresetEntry {
        device_id: id.into(),
        device_name: name.into(),
        ..PresetEntry::default()
    }
}

fn names(list: &[&PresetEntry]) -> Vec<String> {
    list.iter().map(|e| e.name.clone()).collect()
}

#[test]
fn the_catalog_ors_within_a_group_ands_across_and_counts_the_chips() {
    let mut cat = PresetCatalog::default();
    let group = |id: &str, name: &str, tags: &[(&str, &str)]| TagGroup {
        id: id.into(),
        name: name.into(),
        tags: tags
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
    };
    cat.set_vocabulary(vec![
        group(
            "source",
            "Source",
            &[("guitar", "Guitar"), ("bass", "Bass"), ("vocal", "Vocal")],
        ),
        group(
            "character",
            "Character",
            &[("warm", "Warm"), ("bright", "Bright"), ("lofi", "Lo-fi")],
        ),
    ]);
    let dev = |device: &str, category: &str, name: &str, tags: &[&str], user: bool| PresetEntry {
        device_id: device.to_lowercase(),
        device_name: device.into(),
        category: category.into(),
        name: name.into(),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        user,
        ..PresetEntry::default()
    };
    let chain = PresetEntry {
        kind: PresetKind::Chain,
        name: "Vocal chain".into(),
        user: true,
        tags: vec!["vocal".into()],
        chain_device_ids: vec!["eq".into(), "compressor".into()],
        chain_device_names: vec!["Parametric EQ".into(), "Compressor".into()],
        ..PresetEntry::default()
    };
    cat.set_entries(vec![
        dev("Amp", "Colour", "Crunch", &["guitar"], false),
        dev("Amp", "Colour", "Warm lead", &["guitar", "warm"], false),
        dev("Amp", "Colour", "My rig", &["guitar", "warm"], true),
        dev("Compressor", "Dynamics", "Bass tighten", &["bass"], false),
        dev(
            "Compressor",
            "Dynamics",
            "Vocal smooth",
            &["vocal", "bright"],
            false,
        ),
        dev("Enhancer", "Colour", "Full fat", &["warm"], false),
        chain,
    ]);

    let mut q = PresetQuery::default();
    q.tags.insert(
        "source".into(),
        BTreeSet::from(["guitar".into(), "bass".into()]),
    );
    q.tags
        .insert("character".into(), BTreeSet::from(["warm".into()]));
    let found = names(&cat.filter(&q));
    assert_eq!(
        found,
        ["My rig", "Warm lead"],
        "guitar or bass, and warm: {found:?} (the user's own first in its device)"
    );
    let counts = cat.facet_counts(&q);
    let c = |t: &str| counts[t];
    assert!(
        c("guitar") == 2 && c("bass") == 0 && c("vocal") == 0 && c("warm") == 2 && c("bright") == 0,
        "each chip says what it would leave: guitar {}, bass {}, vocal {}, warm {}, bright {}",
        c("guitar"),
        c("bass"),
        c("vocal"),
        c("warm"),
        c("bright")
    );

    let by_text = PresetQuery {
        text: "compressor".into(),
        ..PresetQuery::default()
    };
    let chains = PresetQuery {
        kind: PresetKind::Chain,
        device_id: "compressor".into(),
        ..PresetQuery::default()
    };
    let user = PresetQuery {
        scope: Scope::User,
        ..PresetQuery::default()
    };
    let (t, ch, u) = (
        cat.filter(&by_text).len(),
        cat.filter(&chains).len(),
        cat.filter(&user).len(),
    );
    assert!(
        t == 2 && ch == 1 && u == 1,
        "searching a device's name finds its presets ({t}, 2), a device finds the chains that hold \
         it ({ch}, 1), and User lists the user's own ({u}, 1)"
    );
    let colour = PresetQuery {
        category: "Colour".into(),
        scope: Scope::Factory,
        ..PresetQuery::default()
    };
    assert_eq!(
        names(&cat.filter(&colour)),
        ["Crunch", "Warm lead", "Full fat"],
        "a category's factory presets, by device then name"
    );
    assert_eq!(cat.group_of("warm"), "character");
    assert_eq!(cat.tag_name("lofi"), "Lo-fi");
    assert_eq!(
        cat.tag_name("unknown"),
        "unknown",
        "a tag outside the vocabulary shows its id"
    );
}

#[test]
fn device_presets_are_listed_by_registry_id() {
    let registry = vec![
        DeviceInfo {
            id: "compressor".into(),
            name: "Compressor".into(),
            category: "Dynamics".into(),
        },
        DeviceInfo {
            id: "eq".into(),
            name: "Parametric EQ".into(),
            category: "EQ".into(),
        },
    ];
    let entries = device_preset_entries(&registry, |id| match id {
        "compressor" => vec![
            ListedPreset {
                name: "Gentle Glue".into(),
                tags: vec!["bus".into()],
                user: false,
            },
            ListedPreset {
                name: "Mine".into(),
                tags: vec![],
                user: true,
            },
        ],
        _ => vec![],
    });
    let got: Vec<(String, String, String, bool)> = entries
        .iter()
        .map(|e| {
            (
                e.device_id.clone(),
                e.device_name.clone(),
                e.name.clone(),
                e.user,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "compressor".into(),
                "Compressor".into(),
                "Gentle Glue".into(),
                false
            ),
            (
                "compressor".into(),
                "Compressor".into(),
                "Mine".into(),
                true
            ),
        ],
        "every preset of every device, with its device's name"
    );
    assert!(
        entries
            .iter()
            .all(|e| e.kind == PresetKind::Device && e.category == "Dynamics")
    );
}

#[test]
fn the_browser_offers_and_does_the_calls_a_button_and_a_double_click_make() {
    let mut p = project();
    let t = p.add_track("Vocal", Uuid::nil());
    p.add_effect(t, "compressor");
    let glue = PresetEntry {
        name: "Gentle Glue".into(),
        ..device("compressor", "Compressor")
    };
    let plate = PresetEntry {
        name: "Vocal Plate".into(),
        ..device("plate", "Plate")
    };

    let on_comp = preset_actions_for(&p, &glue, t, &[]);
    let on_plate = preset_actions_for(&p, &plate, t, &[]);
    let labels: Vec<&str> = on_comp
        .iter()
        .chain(&on_plate)
        .map(|a| a.label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "Load into Compressor on Vocal",
            "Insert new on Vocal",
            "Insert Plate on Vocal"
        ],
        "the browser offers"
    );
    let done = perform_preset_action(&mut p, &glue, &on_comp[0], t, Default::default()).said;
    let placed = perform_preset_action(&mut p, &plate, &on_plate[0], t, Default::default()).said;
    assert!(
        done == "Loaded \u{201C}Gentle Glue\u{201D} into Compressor on Vocal"
            && placed == "Inserted Plate set to \u{201C}Vocal Plate\u{201D} on Vocal"
            && p.effect_ids(t).len() == 2,
        "doing the first of each: {done:?}, {placed:?}; {} devices (2)",
        p.effect_ids(t).len()
    );
    assert!(
        preset_actions_for(&p, &glue, Uuid::nil(), &[]).is_empty(),
        "with no track selected it offers nothing"
    );
    let missing = PresetEntry {
        name: "No such".into(),
        ..device("compressor", "Compressor")
    };
    let offered = preset_actions_for(&p, &missing, t, &[]);
    assert_eq!(
        perform_preset_action(&mut p, &missing, &offered[0], t, Default::default()).said,
        "",
        "a preset no longer there does nothing and says nothing"
    );
}

#[test]
fn a_drop_does_what_the_place_it_lands_on_says() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let eq = p.add_effect(t, "eq");
    let glue = PresetEntry {
        name: "Gentle Glue".into(),
        ..device("compressor", "Compressor")
    };
    let chain = PresetEntry {
        kind: PresetKind::Chain,
        name: "Gtr chain".into(),
        ..PresetEntry::default()
    };
    let on_track = PresetDropPoint {
        track: t,
        ..PresetDropPoint::default()
    };
    // The append role held on release (⌥ by default), resolved from the keymap at the edge.
    let with_alt = PresetDropPoint {
        append: Held::new(&KeyMap::app_defaults(), Mods::ALT).is(role::PRESET_APPEND),
        ..on_track.clone()
    };
    let in_panel = PresetDropPoint {
        into_chain: true,
        ..on_track.clone()
    };
    let kind =
        |e: &PresetEntry, mut d: PresetDropPoint| preset_action_for_drop(&p, e, &mut d, &[]).kind;
    let (chain_track, chain_alt, chain_panel) = (
        kind(&chain, on_track.clone()),
        kind(&chain, with_alt),
        kind(&chain, in_panel.clone()),
    );
    let mut onto_comp = PresetDropPoint {
        onto_device: comp,
        ..in_panel.clone()
    };
    let same = preset_action_for_drop(&p, &glue, &mut onto_comp, &[]);
    let mut onto_eq = PresetDropPoint {
        onto_device: eq,
        ..in_panel.clone()
    };
    let other = preset_action_for_drop(&p, &glue, &mut onto_eq, &[]);
    assert!(
        chain_track == PresetActionKind::ReplaceChain
            && chain_alt == PresetActionKind::AppendChain
            && chain_panel == PresetActionKind::AppendChain,
        "a chain on a track replaces ({chain_track:?}), with alt ({chain_alt:?}) or in the FX \
         panel ({chain_panel:?}) appends"
    );
    assert!(
        same.kind == PresetActionKind::LoadInto && same.target == comp,
        "a preset on its own kind of device loads into it: {:?}",
        same.kind
    );
    assert!(
        other.kind == PresetActionKind::Insert && onto_eq.anchor == eq,
        "on another device it is inserted after it: {:?}, anchor is the EQ: {}",
        other.kind,
        onto_eq.anchor == eq
    );
    let done = perform_preset_action(&mut p, &glue, &other, t, onto_eq.insert()).said;
    let order = p.effect_ids(t);
    assert!(
        !done.is_empty() && order.len() == 3,
        "and doing it inserts: {done:?}, {} devices",
        order.len()
    );
}

#[test]
fn chains_and_templates_on_disk_as_their_views_list_them() {
    let mut p = project();
    let t = p.add_track("Vocal", Uuid::nil());
    p.add_effect(t, "eq");
    let dir = TempDir::new("chains");
    let chain = p.fx_chain_to_value(t, "Lead vocal", &["vocal".into()]);
    // A hosted plug-in in the chain, which this machine lacks.
    let mut trees = chain.get("trees").as_array().unwrap().to_vec();
    let first = trees[0].as_object().unwrap().clone();
    let mut devices = first.get("devices").unwrap().as_array().unwrap().to_vec();
    devices.push(
        zonus_box::json::parse(r#"{"plugin": {"format": "vst3", "id": "ghost"}, "name": "Ghost"}"#)
            .unwrap(),
    );
    trees[0] = first.with("devices", Value::from(devices)).into();
    let chain: Value = chain
        .as_object()
        .unwrap()
        .clone()
        .with("trees", Value::from(trees))
        .into();
    fx_preset::write_file(&dir.path().join("Lead.fxchain"), &chain).unwrap();
    std::fs::write(dir.path().join("Not a chain.fxchain"), "{}").unwrap();

    let registry = [DeviceInfo {
        id: "eq".into(),
        name: "Parametric EQ".into(),
        category: "EQ".into(),
    }];
    let entries = chain_preset_entries(
        dir.path(),
        Some(&registry),
        Some(&|p: &zonus_model::plugin::PluginRef| p.id != "ghost"),
    );
    assert_eq!(entries.len(), 1, "a file that is not a chain is skipped");
    let e = &entries[0];
    assert!(
        e.name == "Lead vocal"
            && e.tags == ["vocal"]
            && e.chain_device_ids == ["eq"]
            && e.chain_device_names == ["Parametric EQ", "Ghost"]
            && e.missing_plugins == ["Ghost"]
            && e.user
            && e.file.as_deref() == Some(dir.path().join("Lead.fxchain").as_path()),
        "the chain folder lists {} with devices {:?}, missing {:?}",
        e.name,
        e.chain_device_names,
        e.missing_plugins
    );

    // A template: a folder with a track inside, which sends to a track outside it.
    let folder = p.add_track("Drums", Uuid::nil());
    let kick = p.add_track("Kick", folder);
    p.add_effect(kick, "compressor");
    let reverb = p.add_track("Reverb", Uuid::nil());
    p.add_send(kick, reverb, 1.0, false, 0.0, Default::default());
    let tpl = p.track_template_to_value(&[folder], "Drum kit", &["drums".into()]);
    let tdir = TempDir::new("templates");
    track_template::write_file(&tdir.path().join("Kit.tracktemplate"), &tpl).unwrap();
    let listed = track_template_entries(tdir.path(), None, None);
    assert_eq!(listed.len(), 1);
    let e = &listed[0];
    let tracks: Vec<(usize, &str, Vec<String>)> = e
        .template_tracks
        .iter()
        .map(|t| (t.depth, t.name.as_str(), t.devices.clone()))
        .collect();
    assert!(
        e.kind == PresetKind::Track
            && e.name == "Drum kit"
            && tracks
                == [
                    (0, "Drums", vec![]),
                    (1, "Kick", vec!["compressor".to_string()])
                ]
            && e.outside_targets == ["Reverb"]
            && e.chain_device_ids == ["compressor"],
        "a template lists its tracks {tracks:?} and what it reaches outside {:?}",
        e.outside_targets
    );
}

#[test]
fn a_template_is_offered_after_the_track_and_at_the_end() {
    let mut p = project();
    let a = p.add_track("A", Uuid::nil());
    let _b = p.add_track("B", Uuid::nil());
    let tpl = p.track_template_to_value(&[a], "One", &[]);
    let dir = TempDir::new("template-insert");
    let file = dir.path().join("One.tracktemplate");
    track_template::write_file(&file, &tpl).unwrap();
    let entry = PresetEntry {
        kind: PresetKind::Track,
        name: "One".into(),
        user: true,
        file: Some(file),
        ..PresetEntry::default()
    };

    let offered = preset_actions_for(&p, &entry, a, &[]);
    let labels: Vec<&str> = offered.iter().map(|x| x.label.as_str()).collect();
    assert_eq!(labels, ["Insert after A", "Insert at end"]);
    assert_eq!(
        preset_actions_for(&p, &entry, Uuid::nil(), &[]).len(),
        1,
        "with no track, only at the end"
    );
    let master = p.tracks()[0];
    assert_eq!(
        preset_actions_for(&p, &entry, master, &[]).len(),
        1,
        "never after the master"
    );

    let said = perform_preset_action(&mut p, &entry, &offered[0], a, Default::default()).said;
    let order: Vec<String> = p.tracks().iter().map(|t| p.track_name(*t)).collect();
    assert!(
        said == "Inserted \u{201C}One\u{201D}: 1 track" && order == ["Master", "A", "A", "B"],
        "after A: {said:?}, the tracks {order:?}"
    );
    let mut at = PresetDropPoint {
        position: true,
        index: 1,
        ..PresetDropPoint::default()
    };
    let here = preset_action_for_drop(&p, &entry, &mut at, &[]);
    assert!(
        here.kind == PresetActionKind::InsertTracks
            && here.label == "Insert here"
            && here.index == 1,
        "dropped between tracks: {:?} {:?} at {}",
        here.kind,
        here.label,
        here.index
    );
}

/// Appending a dropped chain is the `preset.append` role, not ⌥ itself: moved to another modifier,
/// ⌥ no longer appends and the new one does.
#[test]
fn the_append_role_is_read_from_the_keymap() {
    let mut keys = KeyMap::app_defaults();
    let held = |k: &KeyMap, m: Mods| Held::new(k, m).is(role::PRESET_APPEND);
    assert!(
        held(&keys, Mods::ALT) && !held(&keys, Mods::NONE) && !held(&keys, Mods::SHIFT),
        "the default is option: option {}, none {}, shift {}",
        held(&keys, Mods::ALT),
        held(&keys, Mods::NONE),
        held(&keys, Mods::SHIFT)
    );
    keys.set_gesture(role::PRESET_APPEND, Mods::CTRL);
    assert!(
        held(&keys, Mods::CTRL) && !held(&keys, Mods::ALT),
        "moved to ctrl: ctrl {}, option {}",
        held(&keys, Mods::CTRL),
        held(&keys, Mods::ALT)
    );
}

#[test]
fn libraries_vocabularies_merge_with_the_first_ones_groups_kept() {
    use zonus_app_core::preset_catalog::{TagGroup, merge_vocabularies};
    let group = |id: &str, tags: &[&str]| TagGroup {
        id: id.into(),
        name: id.to_uppercase(),
        tags: tags
            .iter()
            .map(|t| (t.to_string(), t.to_uppercase()))
            .collect(),
    };
    let rust = vec![group("source", &["guitar", "bass"])];
    let cpp = vec![group("source", &["bass", "vocal"]), group("type", &["pad"])];
    let merged = merge_vocabularies([rust.clone(), cpp]);
    let shown: Vec<(String, Vec<String>)> = merged
        .iter()
        .map(|g| (g.id.clone(), g.tags.iter().map(|t| t.0.clone()).collect()))
        .collect();
    println!("{shown:?}");
    assert_eq!(
        shown,
        vec![
            (
                "source".to_string(),
                vec!["guitar".into(), "bass".into(), "vocal".into()]
            ),
            ("type".to_string(), vec!["pad".into()]),
        ]
    );
    assert_eq!(merge_vocabularies([rust.clone(), rust.clone()]), rust);
    assert!(merge_vocabularies(Vec::<Vec<TagGroup>>::new()).is_empty());
}

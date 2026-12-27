//! The Browser's Presets tab as a model (C++ `PresetsBrowser`, `PresetsBrowserRows`, `PresetDrag`):
//! its rows, filters, the selected entry's detail and actions,
//! a row's menu, renaming a chain, and what a drag carries. The C++ suite had no test of the tab;
//! these pin what its code does.

use crate::fx_fixture;

use std::collections::BTreeSet;

use fx_fixture::{TempDir, project};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::preset_catalog::{
    PresetCatalog, PresetEntry, PresetKind, Scope, TagGroup, TemplateTrack,
};
use zonus_app_core::preset_drag::PresetDrag;
use zonus_app_core::presets_browser::{PresetsBrowser, RowMenuChoice};
use zonus_box::Uuid;
use zonus_model::fx_preset;

fn dev(
    device: &str,
    name: &str,
    category: &str,
    preset: &str,
    tags: &[&str],
    user: bool,
) -> PresetEntry {
    PresetEntry {
        device_id: device.into(),
        device_name: name.into(),
        category: category.into(),
        name: preset.into(),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        user,
        ..PresetEntry::default()
    }
}

fn catalog(extra: Vec<PresetEntry>) -> PresetCatalog {
    let mut c = PresetCatalog::default();
    c.set_vocabulary(vec![TagGroup {
        id: "character".into(),
        name: "Character".into(),
        tags: vec![
            ("warm".into(), "Warm".into()),
            ("bright".into(), "Bright".into()),
            ("bus".into(), "Bus".into()),
        ],
    }]);
    let mut entries = vec![
        dev(
            "compressor",
            "Compressor",
            "Dynamics",
            "Gentle Glue",
            &["bus", "warm", "bright"],
            false,
        ),
        dev("compressor", "Compressor", "Dynamics", "Mine", &[], true),
        dev("eq", "Parametric EQ", "EQ", "Air", &["bright"], false),
    ];
    entries.extend(extra);
    c.set_entries(entries);
    c
}

fn chain(name: &str, devices: &[&str], trees: usize, missing: &[&str]) -> PresetEntry {
    PresetEntry {
        kind: PresetKind::Chain,
        name: name.into(),
        user: true,
        chain_device_names: devices.iter().map(|d| d.to_string()).collect(),
        trees,
        missing_plugins: missing.iter().map(|d| d.to_string()).collect(),
        ..PresetEntry::default()
    }
}

fn titles(b: &PresetsBrowser) -> Vec<String> {
    b.rows()
        .iter()
        .map(|r| {
            if r.header {
                format!("[{} · {} · {}]", r.title, r.detail, r.count)
            } else {
                format!("{} | {}", r.title, r.detail)
            }
        })
        .collect()
}

#[test]
fn device_presets_are_grouped_under_their_device_with_two_tag_names() {
    let mut b = PresetsBrowser::default();
    b.refresh(catalog(vec![]));
    assert_eq!(
        titles(&b),
        [
            "[Compressor · Dynamics · 2]",
            "Mine | ",
            "Gentle Glue | Bus, Warm",
            "[Parametric EQ · EQ · 1]",
            "Air | Bright",
        ],
        "the user's own first in its device, at most two tags, by their names"
    );
    assert!(b.rows()[1].user && !b.rows()[2].user);
    assert_eq!(b.count_text(), "3 presets \u{b7} 2 devices");
    assert_eq!(b.categories(), ["Dynamics", "EQ"]);
    assert!(b.empty_hint().is_none());

    b.set_scope(Scope::Factory);
    b.set_text("air");
    assert_eq!(titles(&b), ["[Parametric EQ · EQ · 1]", "Air | Bright"]);
    assert_eq!(b.count_text(), "1 preset \u{b7} 1 device");
    b.set_text("nothing like it");
    assert_eq!(
        b.empty_hint().as_deref(),
        Some("No preset matches every filter. Each chip says how many it would leave.")
    );
    b.clear_filters();
    assert_eq!(
        b.rows().len(),
        4,
        "Clear filters keeps the scope: the factory's two under their headers"
    );
}

#[test]
fn chains_and_templates_list_their_devices_and_tracks() {
    let tpl = PresetEntry {
        kind: PresetKind::Track,
        name: "Kit".into(),
        user: true,
        chain_device_names: vec!["Compressor".into()],
        template_tracks: vec![
            TemplateTrack {
                depth: 0,
                name: "Drums".into(),
                devices: vec![],
            },
            TemplateTrack {
                depth: 1,
                name: "Kick".into(),
                devices: vec!["Compressor".into()],
            },
        ],
        outside_targets: vec!["Reverb".into()],
        ..PresetEntry::default()
    };
    let mut b = PresetsBrowser::default();
    b.refresh(catalog(vec![
        chain("Vocal", &["EQ", "Compressor"], 2, &[]),
        chain("Synth", &["Ghost"], 1, &["Ghost"]),
        tpl,
    ]));
    b.set_scope(Scope::User);
    b.set_kind(PresetKind::Chain);
    assert_eq!(
        b.query().scope,
        Scope::All,
        "every chain is the user's own: the scope goes back to All"
    );
    assert_eq!(
        titles(&b),
        ["Synth | Ghost", "Vocal | EQ \u{2192} Compressor   +1 tree"]
    );
    assert!(
        b.rows()[0].missing,
        "a chain with a missing plug-in is marked"
    );
    assert_eq!(b.count_text(), "2 chains");

    b.set_kind(PresetKind::Track);
    assert_eq!(
        titles(&b),
        ["Kit | Drums \u{25b8} 2 tracks \u{b7} 1 device"]
    );
    assert!(b.select_row(0));
    let p = project();
    let d = b.detail(&p, Uuid::nil(), &[]);
    assert_eq!(
        d.info,
        ["Drums", "    Kick \u{2014} Compressor"],
        "the tracks as a tree"
    );
    assert_eq!(d.warn, ["Reaches outside by name: Reverb"]);
    assert_eq!(
        d.actions
            .iter()
            .map(|a| a.label.as_str())
            .collect::<Vec<_>>(),
        ["Insert at end"],
        "a template needs no track"
    );

    let mut empty = PresetsBrowser::default();
    empty.refresh(PresetCatalog::default());
    empty.set_kind(PresetKind::Chain);
    assert_eq!(
        empty.empty_hint().as_deref(),
        Some("No chains saved yet. Save one from the FX panel's Preset menu.")
    );
}

#[test]
fn the_detail_says_what_the_entry_is_and_offers_its_actions_on_the_track() {
    let mut p = project();
    let t = p.add_track("Vocal", Uuid::nil());
    p.add_effect(t, "compressor");
    let mut b = PresetsBrowser::default();
    b.refresh(catalog(vec![]));
    let none = b.detail(&p, t, &[]);
    assert!(none.name.is_empty() && none.actions.is_empty());
    assert!(none.info[0].starts_with("Select a preset."));

    assert!(!b.select_row(0), "a header is not selectable");
    assert!(b.select_row(2));
    let d = b.detail(&p, t, &[]);
    assert_eq!(d.name, "Gentle Glue");
    assert_eq!(
        d.info,
        ["Compressor \u{b7} Dynamics \u{b7} Factory \u{b7} Bus \u{b7} Warm \u{b7} Bright"]
    );
    let labels: Vec<&str> = d.actions.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Load into Compressor on Vocal", "Insert new on Vocal"]
    );

    let off = b.detail(&p, Uuid::nil(), &[]);
    assert_eq!(
        off.info.last().map(String::as_str),
        Some("Select a track to put it on."),
        "with no track it says why nothing is offered"
    );

    let said = b.perform(&mut p, t, &[], 1);
    assert_eq!(
        said,
        "Inserted Compressor set to \u{201c}Gentle Glue\u{201d} on Vocal"
    );
    assert_eq!(p.effect_ids(t).len(), 2);
    assert_eq!(
        b.detail(&p, t, &[]).done,
        said,
        "the done line stays until the selection changes"
    );
    assert!(b.select_row(1));
    assert!(b.detail(&p, t, &[]).done.is_empty());
    let failed = b.perform(&mut p, t, &[], 0);
    assert_eq!(
        failed, "Nothing was changed: the track is locked, or the preset is gone.",
        "a user preset this catalog does not hold values for"
    );
}

#[test]
fn a_refresh_keeps_the_filters_and_the_selection() {
    let mut b = PresetsBrowser::default();
    b.refresh(catalog(vec![]));
    b.set_category(Some("Dynamics".into()));
    b.set_tags("character", BTreeSet::from(["bus".to_string()]));
    assert!(b.select_row(1));
    let key = b.selected_entry().map(|e| e.name.clone());
    b.refresh(catalog(vec![dev(
        "plate",
        "Plate",
        "Reverb",
        "Hall",
        &[],
        false,
    )]));
    assert_eq!(b.query().category, "Dynamics");
    assert_eq!(
        b.selected_entry().map(|e| e.name.clone()),
        key,
        "the same entry stays selected"
    );
    assert_eq!(b.categories(), ["Dynamics", "EQ", "Reverb"]);
    assert_eq!(
        b.facet_counts()["bus"],
        1,
        "the chips' counts follow the filters"
    );

    // A category no longer there is dropped.
    let mut c = PresetCatalog::default();
    c.set_entries(vec![dev("eq", "Parametric EQ", "EQ", "Air", &[], false)]);
    b.refresh(c);
    assert_eq!(b.query().category, "");

    b.show_device("eq");
    assert_eq!(
        b.device_chip().as_deref(),
        Some("Device: Parametric EQ  \u{d7}")
    );
    b.show_device("");
    assert!(b.device_chip().is_none());
}

#[test]
fn a_rows_menu_offers_the_actions_and_what_its_kind_allows() {
    let mut p = project();
    let t = p.add_track("Bus", Uuid::nil());
    let mut b = PresetsBrowser::default();
    b.refresh(catalog(vec![chain("Vocal", &["EQ"], 1, &[])]));
    let ids = |rows: &[MenuRow]| -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                MenuRow::Item { label, .. } => label.clone(),
                MenuRow::Separator => "-".into(),
                _ => "?".into(),
            })
            .collect()
    };
    let factory = b.row_menu(&p, t, &[], 2);
    assert_eq!(
        ids(&factory),
        ["Insert Compressor on Bus"],
        "a factory preset: its actions only"
    );
    let user = b.row_menu(&p, t, &[], 1);
    assert_eq!(ids(&user), ["Insert Compressor on Bus", "-", "Delete"]);
    b.set_kind(PresetKind::Chain);
    let file = b.row_menu(&p, t, &[], 0);
    assert_eq!(
        ids(&file),
        [
            "Replace chain on Bus",
            "Append to Bus's chain",
            "-",
            "Rename",
            "Delete",
            "Reveal in Finder"
        ]
    );
    let choice = |rows: &[MenuRow], label: &str| {
        rows.iter()
            .find_map(|r| match r {
                MenuRow::Item { id, label: l, .. } if l == label => Some(*id),
                _ => None,
            })
            .map(PresetsBrowser::row_menu_choice)
            .unwrap()
    };
    assert_eq!(
        choice(&file, "Append to Bus's chain"),
        RowMenuChoice::Action(1)
    );
    assert_eq!(choice(&file, "Rename"), RowMenuChoice::Rename);
    assert_eq!(choice(&file, "Delete"), RowMenuChoice::DeleteFile);
    assert_eq!(choice(&user, "Delete"), RowMenuChoice::DeleteUserPreset);
    let (title, text) = PresetsBrowser::delete_question(&b.rows_entry(0).unwrap());
    assert_eq!(title, "Delete chain");
    assert_eq!(
        text,
        "Delete the chain \"Vocal\"? It is moved to the Trash."
    );
}

#[test]
fn a_chain_is_renamed_by_typing_and_the_next_one_follows_on_tab() {
    let mut p = project();
    let t = p.add_track("Vocal", Uuid::nil());
    p.add_effect(t, "eq");
    let dir = TempDir::new("browser-rename");
    for name in ["Alpha", "Beta"] {
        let chain = p.fx_chain_to_value(t, name, &[]);
        fx_preset::write_file(&fx_preset::file_for(dir.path(), name), &chain).unwrap();
    }
    let fill = |dir: &std::path::Path| {
        let mut c = PresetCatalog::default();
        c.set_entries(zonus_app_core::preset_catalog::chain_preset_entries(
            dir, None, None,
        ));
        c
    };
    let mut b = PresetsBrowser::default();
    b.refresh(fill(dir.path()));
    b.set_kind(PresetKind::Chain);
    assert_eq!(b.rename_next_row(0, true), Some(1));
    assert_eq!(b.rename_next_row(1, true), None);
    let alpha = b.rows_entry(0).unwrap();
    assert!(
        !PresetsBrowser::rename_file(&alpha, "   "),
        "an empty name is refused"
    );
    assert!(
        !PresetsBrowser::rename_file(&alpha, "Beta"),
        "never written over"
    );
    assert!(PresetsBrowser::rename_file(&alpha, " Gamma "));
    b.refresh(fill(dir.path()));
    let names: Vec<String> = b.rows().iter().map(|r| r.title.clone()).collect();
    assert_eq!(names, ["Beta", "Gamma"]);
}

#[test]
fn a_drag_carries_the_entry_and_says_whether_it_is_a_template() {
    let e = dev("compressor", "Compressor", "Dynamics", "Glue", &[], false);
    let d = PresetDrag::new(&e);
    assert_eq!(d.entry.name, "Glue");
    assert!(!d.is_track_template());
    let t = PresetEntry {
        kind: PresetKind::Track,
        ..PresetEntry::default()
    };
    assert!(
        PresetDrag::new(&t).is_track_template(),
        "a template lands between tracks"
    );
}

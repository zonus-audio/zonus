//! The FX panel's Preset button (C++ `FxChainPanelPresets`): the user's chains to apply, then Save
//! Chain..., Export Chain..., Import Chain...; saving, exporting and applying a chain file.

use crate::fx_fixture::{TempDir, project};
use zonus_app_core::chain_presets::{
    ChainPick, chain_files, chain_menu, chain_pick, save_hint, write_chain,
};
use zonus_app_core::menu_rows::MenuRow;
use zonus_box::Uuid;
use zonus_model::fx_preset;

fn labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            MenuRow::Item { label, .. } => label.clone(),
            MenuRow::Separator => "-".into(),
            MenuRow::Header(h) => format!("[{h}]"),
            MenuRow::Submenu { title, .. } => format!("{title} >"),
        })
        .collect()
}

fn id_of(rows: &[MenuRow], label: &str) -> u32 {
    rows.iter()
        .find_map(|r| match r {
            MenuRow::Item { id, label: l, .. } if l == label => Some(*id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(rows)))
}

#[test]
fn the_menu_lists_the_saved_chains_then_save_export_and_import() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    p.add_effect(t, "compressor");
    let dir = TempDir::new("chain-menu");
    let empty = chain_menu(&chain_files(dir.path()));
    assert_eq!(
        labels(&empty),
        [
            "Save Chain\u{2026}",
            "Export Chain\u{2026}",
            "Import Chain\u{2026}"
        ],
        "no chains: no list and no separator"
    );

    write_chain(
        &mut p,
        t,
        &fx_preset::file_for(dir.path(), "Warm"),
        "Warm",
        &[],
    )
    .unwrap();
    write_chain(
        &mut p,
        t,
        &fx_preset::file_for(dir.path(), "Bright"),
        "Bright",
        &["mix".into()],
    )
    .unwrap();
    let files = chain_files(dir.path());
    let rows = chain_menu(&files);
    assert_eq!(
        labels(&rows),
        [
            "Bright",
            "Warm",
            "-",
            "Save Chain\u{2026}",
            "Export Chain\u{2026}",
            "Import Chain\u{2026}"
        ]
    );
    assert_eq!(
        chain_pick(id_of(&rows, "Warm"), &files),
        Some(ChainPick::Apply(fx_preset::file_for(dir.path(), "Warm")))
    );
    assert_eq!(
        chain_pick(id_of(&rows, "Save Chain\u{2026}"), &files),
        Some(ChainPick::Save)
    );
    assert_eq!(
        chain_pick(id_of(&rows, "Export Chain\u{2026}"), &files),
        Some(ChainPick::Export)
    );
    assert_eq!(
        chain_pick(id_of(&rows, "Import Chain\u{2026}"), &files),
        Some(ChainPick::Import)
    );
    assert_eq!(chain_pick(1, &files), None);
}

#[test]
fn saving_says_whether_it_replaces_and_writes_the_tracks_chain_with_its_tags() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    p.add_effect(t, "compressor");
    p.add_effect(t, "eq");
    let dir = TempDir::new("chain-save");
    assert_eq!(
        save_hint(dir.path(), "Gtr"),
        "Saved with your chains, for the Browser's Presets tab."
    );
    let file = fx_preset::file_for(dir.path(), "Gtr");
    write_chain(&mut p, t, &file, "Gtr", &["dynamics".into()]).unwrap();
    assert_eq!(
        save_hint(dir.path(), "Gtr"),
        "A chain of this name is replaced."
    );
    let chain = fx_preset::read_file(&file);
    assert_eq!(fx_preset::name_of(&chain, Some(&file)), "Gtr");
    assert_eq!(fx_preset::tags_of(&chain), ["dynamics"]);

    // Applied to another track: its chain is the file's, one undo step.
    let other = p.add_track("Bass", Uuid::nil());
    assert!(p.apply_fx_chain(other, &chain));
    assert_eq!(p.effect_ids(other).len(), 2, "both devices");
    p.undo();
    assert!(p.effect_ids(other).is_empty(), "one undo step");
}

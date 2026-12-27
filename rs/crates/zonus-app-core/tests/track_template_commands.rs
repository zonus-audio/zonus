//! Save Track as Template and Insert Track from Template (C++ `MainComponentTemplates`): what is
//! saved, what the dialog says of it, the menu of templates, and what an insert reports.

use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::track_template_commands::{
    InfoTone, TEMPLATE_BASE, TEMPLATE_END_BASE, inserted_report, save_hint, save_info,
    template_choice, template_rows, tracks_to_save,
};
use zonus_box::Uuid;
use zonus_model::project::{Project, TemplateInsert};

fn folder_project() -> (Project, Uuid, Uuid, Uuid) {
    let mut p = Project::new();
    let bus = p.add_track("Drums", Uuid::nil());
    let kick = p.add_track("Kick", Uuid::nil());
    let snare = p.add_track("Snare", Uuid::nil());
    p.set_track_parent(kick, bus);
    p.set_track_parent(snare, bus);
    (p, bus, kick, snare)
}

#[test]
fn the_selection_is_saved_else_the_selected_track() {
    let (_, bus, kick, _) = folder_project();
    assert_eq!(tracks_to_save(&[bus, kick], Some(kick)), vec![bus, kick]);
    assert_eq!(tracks_to_save(&[], Some(kick)), vec![kick]);
    assert!(tracks_to_save(&[], None).is_empty());
}

#[test]
fn the_dialog_says_what_it_saves_and_what_it_does_not() {
    let (mut p, bus, kick, snare) = folder_project();
    let one = save_info(&mut p, &[kick]).unwrap();
    assert_eq!(one.initial, "Kick");
    assert_eq!(one.lines[0], ("Saves Kick".to_string(), InfoTone::Bright));
    assert_eq!(
        one.lines.last().unwrap(),
        &(
            "Not saved: clips, MIDI, automation, solo, freeze".to_string(),
            InfoTone::Muted
        )
    );

    let folder = save_info(&mut p, &[bus]).unwrap();
    assert_eq!(folder.initial, "Drums");
    assert_eq!(folder.lines[0].0, "Saves Drums and the 2 tracks in it");

    let other = p.add_track("Bass", Uuid::nil());
    let two = save_info(&mut p, &[snare, other]).unwrap();
    assert_eq!(two.lines[0].0, "Saves 2 tracks");

    assert!(
        save_info(&mut p, &[]).is_none(),
        "nothing chosen: no dialog"
    );
    let history = p.graph().history_mark();
    save_info(&mut p, &[bus]);
    assert_eq!(
        p.graph().history_mark(),
        history,
        "describing it changes nothing"
    );
}

#[test]
fn the_hint_says_whether_a_template_is_replaced() {
    let dir = std::env::temp_dir().join(format!("zonus-tpl-hint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(
        save_hint(&dir, "Drums"),
        "Saved with your templates, for the Browser's Presets tab."
    );
    let file = zonus_model::track_template::file_for(&dir, "Drums");
    std::fs::write(&file, "{}").unwrap();
    assert_eq!(
        save_hint(&dir, "Drums"),
        "A template of this name is replaced."
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_menu_lists_the_templates_or_says_there_are_none() {
    let none = template_rows(&[], false);
    match none.as_slice() {
        [MenuRow::Item { label, enabled, .. }] => {
            assert_eq!(label, "Insert Track from Template (none saved)");
            assert!(!enabled);
        }
        other => panic!("{other:?}"),
    }
    let names = vec!["Drums".to_string(), "Vocals".to_string()];
    match template_rows(&names, true).as_slice() {
        [MenuRow::Submenu { title, rows }] => {
            assert_eq!(title, "Insert Track from Template");
            assert_eq!(rows.len(), 2);
            assert!(
                matches!(&rows[1], MenuRow::Item { id, .. } if *id == TEMPLATE_END_BASE + 1),
                "the menu under the last lane inserts at the end"
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        template_choice(TEMPLATE_BASE + 1, names.len()),
        Some((1, false))
    );
    assert_eq!(
        template_choice(TEMPLATE_END_BASE, names.len()),
        Some((0, true))
    );
    assert_eq!(template_choice(TEMPLATE_BASE + 2, names.len()), None);
    assert_eq!(template_choice(7, names.len()), None);
}

#[test]
fn an_insert_reports_only_what_did_not_come_across() {
    let clean = TemplateInsert {
        tracks: vec![Uuid::from_u128(7)],
        ..TemplateInsert::default()
    };
    assert_eq!(inserted_report("Drums", &clean), None);
    let lossy = TemplateInsert {
        tracks: vec![Uuid::from_u128(7)],
        notes: vec![
            "Send to \"FX\": no such track".into(),
            "Input 3: not here".into(),
        ],
        reconnected: vec!["Sidechain from \"Kick\" reconnected".into()],
        ..TemplateInsert::default()
    };
    let (title, text) = inserted_report("Drums", &lossy).unwrap();
    assert_eq!(title, "Drums inserted - 2 things did not come across");
    assert_eq!(
        text,
        "Send to \"FX\": no such track\nInput 3: not here\n\nSidechain from \"Kick\" reconnected"
    );
    let one = TemplateInsert {
        notes: vec!["x".into()],
        ..lossy
    };
    assert!(
        inserted_report("D", &one)
            .unwrap()
            .0
            .ends_with("1 thing did not come across")
    );
}

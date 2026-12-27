//! Settings > Macros and the command-list editor it shares (the C++ `MacroSettingsTab`,
//! `CommandItemListEditor`, `CommandPicker`): the picker's search and Enter, picks landing in order
//! after the selection, moving and removing, a macro's steps refused when they would make it run
//! itself, the step notes, and New / Duplicate / Rename / Delete.

use zonus_app_core::command_list::*;
use zonus_app_core::command_surfaces::CommandItem;
use zonus_app_core::commands::NameContext;
use zonus_app_core::commands::{self as ids, CommandId};
use zonus_app_core::macros::MacroSet;
use zonus_app_core::macros_page::*;
use zonus_app_core::shell_model::ShellModel;

fn names(model: &ShellModel) -> impl Fn(CommandId) -> Option<String> + '_ {
    move |id| model.command_name(id, &NameContext::default()).map(|n| n.0)
}

#[test]
fn the_picker_finds_by_every_word_and_enter_takes_the_highlighted() {
    let model = ShellModel::load(None);
    let ctx = NameContext::default();
    let mut p = CommandPicker::new(picker_entries(&model, &ctx, &|id| id != ids::UNDO));
    println!("{} commands offered", p.entries.len());
    assert!(
        p.entries.iter().all(|e| e.id != ids::UNDO),
        "what the caller refuses is not offered"
    );
    p.set_query("norm clip");
    let found: Vec<&str> = p
        .shown
        .iter()
        .map(|&i| p.entries[i].name.as_str())
        .collect();
    println!("norm clip -> {found:?}");
    assert!(!found.is_empty() && found.iter().all(|n| n.to_lowercase().contains("norm")));
    assert_eq!(p.hint(), CommandPicker::HINT);
    assert_eq!(p.pick(None), Some(p.entries[p.shown[0]].id));
    p.step(-1);
    assert_eq!(p.highlighted, Some(0), "held at the top");
    p.set_query("zzzz nothing");
    assert_eq!((p.pick(None), p.hint()), (None, CommandPicker::NO_MATCH));
}

#[test]
fn picks_land_in_order_after_the_selection_and_rows_move() {
    let model = ShellModel::load(None);
    let mut list = CommandList::new(vec![CommandItem::Command(ids::UNDO.0 as i32)]);
    list.selected = Some(0);
    list.add_command(ids::SPLIT_CLIPS);
    list.add_command(ids::REDO);
    let rows = list.rows(ListOptions::SEQUENCE, &names(&model), &|_| String::new());
    for r in &rows {
        println!("{:?} {} {}", r.number, r.text, r.note);
    }
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].number, Some(3));
    assert_eq!(
        list.items[1],
        CommandItem::Command(ids::SPLIT_CLIPS.0 as i32)
    );
    assert!(list.move_selected(-1));
    assert_eq!(list.selected, Some(1));
    assert_eq!(list.items[1], CommandItem::Command(ids::REDO.0 as i32));
    assert!(
        !{
            list.selected = Some(0);
            list.move_selected(-1)
        },
        "held at the top"
    );
    assert!(list.remove());
    assert_eq!(list.items.len(), 2);
    let unknown = CommandList::new(vec![CommandItem::Command(0x7777), CommandItem::Separator]);
    let rows = unknown.rows(ListOptions::SEQUENCE, &names(&model), &|_| String::new());
    assert_eq!(rows[0].text, format!("(unknown command {})", 0x7777));
    assert_eq!(rows[1].text, "\u{2014}\u{2014}\u{2014} separator");
}

#[test]
fn a_macro_is_made_edited_renamed_duplicated_and_deleted() {
    let model = ShellModel::load(None);
    let mut set = MacroSet::default();
    let mut page = MacrosPage::new(&set, None);
    let v = page.view(&set, &model.keymap, &names(&model));
    assert_eq!((v.selected, v.names.len()), (None, 0));

    assert!(page.add(&mut set));
    let first = page.selected.unwrap();
    page.steps.add_command(ids::SPLIT_CLIPS);
    page.steps.add_command(ids::SETTINGS);
    assert!(page.store_steps(&mut set));
    let v = page.view(&set, &model.keymap, &names(&model));
    for r in &v.steps {
        println!("{:?} {} [{}]", r.number, r.text, r.note);
    }
    assert_eq!(v.names, ["Macro 1"]);
    assert_eq!(v.steps[1].note, "opens a dialog, not waited for");
    assert!(v.shortcut.starts_with("No shortcut."));
    assert!(!page.can_add(&set, ids::UNDO));
    assert!(!page.can_add(&set, first), "not itself");

    assert!(page.duplicate(&mut set));
    let copy = page.selected.unwrap();
    assert_eq!(set.find(copy).unwrap().name, "Macro 1 copy");
    // The copy runs the first; the first may not then run the copy.
    page.steps.add_command(first);
    assert!(page.store_steps(&mut set));
    page.select(&set, Some(first));
    assert!(!page.can_add(&set, copy), "it would run itself");
    page.steps.add_command(copy);
    assert!(!page.store_steps(&mut set), "refused");
    assert_eq!(
        page.steps.items.len(),
        2,
        "the editor shows what it still holds"
    );
    assert_eq!(step_note(copy, &names(&model)), "macro");

    assert!(page.rename(&mut set, "  Chop  "));
    assert_eq!(set.find(first).unwrap().name, "Chop");
    assert!(!page.rename(&mut set, "   "));
    let (title, _) = page.delete_question(&set).unwrap();
    assert_eq!(title, "Delete \"Chop\"?");
    assert!(page.remove(&mut set));
    assert_eq!(page.selected, Some(copy), "the next is edited");
    let left = &set.find(copy).unwrap().steps;
    println!("the copy now runs {left:?}");
    assert_eq!(
        left.len(),
        2,
        "its step that ran the deleted one is gone, the rest stay"
    );
    assert!(!left.contains(&first));
}

#[test]
fn a_run_stops_at_a_step_it_cannot_run_and_says_why() {
    use zonus_app_core::macros::macro_plan_message;
    let mut set = MacroSet::default();
    let id = set.add("Mine").unwrap();
    let unknown = CommandId(0x2FFF);
    assert!(set.set_steps(id, vec![ids::ADD_TRACK, ids::UNDO, ids::REDO]));
    let known = |c: CommandId| c != unknown;
    let plan = set.plan(id, &known);
    println!("{plan:?}");
    assert_eq!(plan.run, [ids::ADD_TRACK], "the steps before it run");
    assert_eq!(plan.stop, Some((1, ids::UNDO, "not allowed in a macro")));
    let text = macro_plan_message("Mine", &plan, 3, &|c| {
        (c == ids::UNDO).then(|| "Undo".to_string())
    });
    assert_eq!(
        text.as_deref(),
        Some("\"Mine\" stopped at step 2 of 3, Undo: not allowed in a macro")
    );

    assert!(set.set_steps(id, vec![ids::ADD_TRACK, unknown]));
    let plan = set.plan(id, &known);
    assert_eq!(
        plan.stop,
        Some((1, unknown, "a command this version does not have"))
    );
    let text = macro_plan_message("Mine", &plan, 2, &|_| None);
    assert_eq!(
        text.as_deref(),
        Some(
            "\"Mine\" stopped at step 2 of 2, command 12287: a command this version does not have"
        )
    );

    assert!(set.set_steps(id, vec![ids::ADD_TRACK]));
    assert!(
        macro_plan_message("Mine", &set.plan(id, &known), 1, &|_| None).is_none(),
        "ran whole"
    );

    // A step that cannot run when its turn comes (C++ `invokeDirectly` refused): the run stops
    // there, the steps before it done.
    assert!(set.set_steps(id, vec![ids::ADD_TRACK, ids::DETECT_TEMPO, ids::ADD_TRACK]));
    let plan = set.plan(id, &known).stopped_at(1);
    assert_eq!(plan.run, [ids::ADD_TRACK]);
    let text = macro_plan_message("Mine", &plan, 3, &|_| Some("Detect Tempo from Clip".into()));
    assert_eq!(
        text.as_deref(),
        Some("\"Mine\" stopped at step 2 of 3, Detect Tempo from Clip: not available now")
    );
}

/// C++ `kPhMacros` and `macroCommandInfo`: the Macros menu lists every macro as a command item,
/// enabled exactly when its first step can run, and says "No macros yet" when there is none.
#[test]
fn the_macros_menu_lists_each_macro_enabled_by_its_first_step() {
    use zonus_app_core::shell_model::MenuEntry;
    let mut model = ShellModel::load(None);
    let ctx = NameContext::default();
    let macros_menu = |model: &ShellModel, enabled: &dyn Fn(CommandId) -> bool| {
        fn find(entries: &[MenuEntry]) -> Option<Vec<MenuEntry>> {
            entries.iter().find_map(|e| match e {
                MenuEntry::Submenu { title, entries } if title == "Macros" => Some(entries.clone()),
                MenuEntry::Submenu { entries, .. } => find(entries),
                _ => None,
            })
        }
        let menus = model.menus_with(&ctx, &|_| None, enabled);
        let entries = (menus.iter())
            .find_map(|(t, e)| {
                if t == "Macros" {
                    Some(e.clone())
                } else {
                    find(e)
                }
            })
            .expect("the Macros menu");
        entries
            .into_iter()
            .filter_map(|e| match e {
                MenuEntry::Command { label, enabled, .. } => Some((label, enabled)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let none = macros_menu(&model, &|_| true);
    assert!(none.contains(&("No macros yet".into(), false)), "{none:?}");

    let mut set = MacroSet::default();
    let m = set.add("Split Then").unwrap();
    assert!(set.set_steps(m, vec![ids::SPLIT_CLIPS, ids::SETTINGS]));
    model.macros = set;
    assert_eq!(model.macros.first_step(m), Some(ids::SPLIT_CLIPS));
    let on = macros_menu(&model, &|_| true);
    assert!(on.contains(&("Split Then".into(), true)), "{on:?}");
    let off = macros_menu(&model, &|c| c != ids::SPLIT_CLIPS);
    assert!(
        off.contains(&("Split Then".into(), false)),
        "greyed while its first step cannot run: {off:?}"
    );
    assert!(!model.command_enabled(m, &|c| c != ids::SPLIT_CLIPS));
}

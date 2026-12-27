//! The MIDI event list panel (C++ `MidiEventListPanel`): it follows the selected MIDI clip, shows
//! its notes and events interleaved by tick, and every typed cell, Add, Insert and Delete is one
//! undoable write of the clip.

use zonus_app_core::event_list_panel::{DEFAULT_ADD_TYPE, EventListPanel, MENU_DELETE};
use zonus_app_core::menu_rows::MenuRow;
use zonus_box::Uuid;
use zonus_model::midi_clip::{ClipEvent, EventType, MidiClip, Note};
use zonus_model::project::Project;
use zonus_model::tempo_map::PPQN;

const PQ: i64 = PPQN as i64;

/// A clip at bar 2 (4 beats in) holding C4 at 0 and CC7=90 at 1 PQ.
fn fx() -> (Project, Uuid, EventListPanel) {
    let mut p = Project::new();
    let t = p.add_track("Keys", Uuid::nil());
    let mut c = MidiClip::default();
    c.window_length_ticks = 16 * PQ;
    c.timeline_start_tick = 4 * PQ;
    c.add_note(Note {
        start_tick: 0,
        length_ticks: PQ,
        note_number: 60,
        velocity: 100,
        channel: 1,
    });
    c.add_event(ClipEvent {
        tick: PQ,
        kind: EventType::Controller,
        channel: 1,
        a: 7,
        b: 90,
    });
    let clip = p.add_midi_clip_box(t, &c);
    let mut l = EventListPanel::new();
    assert!(l.follow(&p, &[clip]));
    (p, clip, l)
}

#[test]
fn it_follows_the_selected_midi_clip_and_names_what_it_holds() {
    let mut l = EventListPanel::new();
    let p = Project::new();
    assert_eq!(l.header(), "No MIDI clip selected");
    assert_eq!(l.add_type, DEFAULT_ADD_TYPE);
    assert!(!l.follow(&p, &[]));
    let (p, clip, mut l) = fx();
    assert_eq!(l.clip, clip);
    assert_eq!(l.header(), "1 notes, 1 events");
    assert!(!l.follow(&p, &[clip]), "the same clip again: nothing moved");
    assert!(!l.follow(&p, &[]), "nothing selected keeps the clip");
    assert_eq!(l.clip, clip);
    let cells = l.cells();
    assert_eq!(cells.len(), 2);
    assert_eq!(
        cells[0][0], "002:1:000",
        "the timeline's bar, through the clip's start"
    );
    assert_eq!(cells[0][1], "Note");
    assert_eq!(cells[1][1], "CC");
    assert_eq!(cells[1][0], "002:2:000");
}

#[test]
fn a_typed_cell_is_one_undo_step_and_a_bad_one_writes_nothing() {
    let (mut p, clip, mut l) = fx();
    // Data 1 of the note row: its pitch.
    assert!(l.editable(0, 3));
    assert!(l.edit_cell(&mut p, 0, 3, "E4"));
    assert_eq!(p.midi_clip(clip).unwrap().notes()[0].note_number, 64);
    assert_eq!(l.lists.notes[0].note_number, 64, "the panel read it back");
    p.undo();
    assert_eq!(
        p.midi_clip(clip).unwrap().notes()[0].note_number,
        60,
        "one step"
    );
    l.refresh(&p);
    assert!(!l.edit_cell(&mut p, 0, 3, "not a note"), "refused");
    assert_eq!(p.midi_clip(clip).unwrap().notes()[0].note_number, 60);
    // A CC has no length: read-only, refused.
    assert!(!l.editable(1, 5));
    assert!(!l.editable(9, 0), "past the rows");
}

#[test]
fn add_puts_the_combos_type_a_beat_after_the_last_row_and_selects_it() {
    let (mut p, clip, mut l) = fx();
    assert!(l.add(&mut p));
    let c = p.midi_clip(clip).unwrap();
    assert_eq!(c.events().len(), 2, "a CC, the default type");
    assert_eq!(l.rows.len(), 3);
    assert_eq!(l.rows[2].tick, 2 * PQ);
    assert_eq!(l.selection, [2]);
    p.undo();
    assert_eq!(p.midi_clip(clip).unwrap().events().len(), 1, "one step");
}

#[test]
fn delete_removes_the_selected_rows_together() {
    let (mut p, clip, mut l) = fx();
    assert!(!l.delete_selected(&mut p), "nothing selected");
    l.select(&[1, 0, 7]);
    assert_eq!(l.selection, [0, 1], "past the rows dropped");
    assert!(l.delete_selected(&mut p));
    let c = p.midi_clip(clip).unwrap();
    assert!(c.notes().is_empty() && c.events().is_empty());
    assert!(l.selection.is_empty());
    p.undo();
    let c = p.midi_clip(clip).unwrap();
    assert_eq!((c.notes().len(), c.events().len()), (1, 1), "one step");
}

fn submenu<'a>(m: &'a [MenuRow], title: &str) -> &'a [MenuRow] {
    m.iter()
        .find_map(|r| match r {
            MenuRow::Submenu { title: t, rows } if t == title => Some(rows.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {title:?} in {m:?}"))
}

fn id_of(rows: &[MenuRow], label: &str) -> u32 {
    rows.iter()
        .find_map(|r| match r {
            MenuRow::Item { id, label: l, .. } if l == label => Some(*id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {label:?} in {rows:?}"))
}

#[test]
fn the_row_menu_inserts_beside_the_row_and_deletes_the_selection() {
    let (mut p, clip, mut l) = fx();
    l.select(&[0, 1]);
    let m = l.context_menu(Some(0));
    assert_eq!(id_of(&m, "Delete 2 Events"), MENU_DELETE);
    // A note after row 0: half way to the CC at 1 PQ.
    let id = id_of(submenu(&m, "Insert After"), "Note");
    assert!(l.menu_choice(&mut p, Some(0), id));
    let c = p.midi_clip(clip).unwrap();
    assert_eq!(c.notes().len(), 2);
    assert_eq!(c.notes()[1].start_tick, PQ / 2);
    assert_eq!(l.selection, [1], "what it made, selected");
    // Before row 0, a pitch bend: a beat out, there being nothing before.
    let id = id_of(submenu(&m, "Insert Before"), "Pitch Bend");
    assert!(l.menu_choice(&mut p, Some(0), id));
    assert_eq!(l.rows.len(), 4);
    l.select(&[0]);
    assert_eq!(id_of(&l.context_menu(Some(0)), "Delete Event"), MENU_DELETE);
}

#[test]
fn below_the_rows_the_menu_adds_and_remembers_the_type() {
    let (mut p, clip, mut l) = fx();
    let m = l.context_menu(None);
    assert_eq!(m.len(), 1, "{m:?}");
    let id = id_of(submenu(&m, "Add"), "Program");
    assert!(l.menu_choice(&mut p, None, id));
    assert_eq!(l.add_type, 3, "the combo shows Program now");
    let c = p.midi_clip(clip).unwrap();
    assert_eq!(c.events().len(), 2);
    assert_eq!(c.events()[1].kind, EventType::ProgramChange);
    assert!(
        EventListPanel::new().context_menu(None).is_empty(),
        "no clip, no menu"
    );
}

#[test]
fn a_clip_removed_elsewhere_empties_the_panel() {
    let (mut p, clip, mut l) = fx();
    p.remove_midi_clip(clip, 0);
    l.refresh(&p);
    assert!(!l.has_clip());
    assert_eq!(l.header(), "No MIDI clip selected");
    assert!(l.rows.is_empty());
    assert!(!l.add(&mut p));
}

//! View > MIDI Events driven as the app is (lane J's K3, C++ `MidiEventListPanel`): the list
//! follows the selected MIDI clip as the roll does, Add makes a row of the combo's type, a cell
//! typed into writes the clip, Delete on the table removes the selected rows, and a right click
//! opens the row's menu whose Insert After lands beside it -- each one undo step.

use zonus_app_core::event_list_panel::MENU_DELETE;
use zonus_app_ui::event_list_view::EventListEvent;
use zonus_model::midi_clip::Note;
use zonus_ui::{Point, PointerButton};

use super::mixer::{snapshot_if_asked, tall};
use super::*;

/// The centre of row `row`, column `column` of the table: a 24 px header, 24 px rows, the
/// columns at C++'s widths.
fn cell(f: &Fixture, row: usize, column: usize) -> Point {
    use zonus_app_core::event_list_panel::column_width;
    use zonus_app_core::midi_event_list::Column;
    let table = f.app.views[0].1.event_list.as_ref().unwrap().table;
    let r = f.h.ui.rect(table).expect("the table is laid out");
    let left: f32 = Column::ALL[..column].iter().map(|&c| column_width(c)).sum();
    let x = r.x + left + column_width(Column::ALL[column]) / 2.0;
    Point::new(x, r.y + 24.0 + 24.0 * row as f32 + 12.0)
}

fn notes_and_events(f: &Fixture, clip: zonus_box::Uuid) -> (usize, usize) {
    let c = f.app.session.project.midi_clip(clip).unwrap();
    (c.notes().len(), c.events().len())
}

#[test]
fn the_event_list_adds_edits_deletes_and_inserts_on_the_selected_clip() {
    let mut f = Fixture::new();
    tall(&mut f);
    let track = (f.app.session.project).add_track("Keys", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.command(commands::ADD_MIDI_CLIP);
    f.deliver();
    let clip = *f.app.view.selected_clips().first().expect("the new clip");
    let p = &mut f.app.session.project;
    let mut c = p.midi_clip(clip).unwrap();
    for (i, pitch) in [60, 64].into_iter().enumerate() {
        c.add_note(Note {
            start_tick: i as i64 * 960,
            length_ticks: 480,
            note_number: pitch,
            velocity: 100,
            channel: 1,
        });
    }
    p.set_midi_clip_content(clip, &c);
    f.command(commands::SHOW_EVENT_LIST);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.h.frame();
    assert!(
        f.app.views[0].1.event_list.is_some(),
        "the panel is built, not a stand-in"
    );
    let l = &f.app.event_list.list;
    assert_eq!(
        (l.clip, l.rows.len(), l.header()),
        (clip, 2, "2 notes, 0 events".to_string()),
        "it follows the selected MIDI clip and reads its notes"
    );

    // Add: a CC (the combo's first choice) a beat after the last row.
    let add = f.app.views[0].1.event_list.as_ref().unwrap().add;
    let r = f.h.ui.rect(add).unwrap();
    let at = Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    f.h.click(at);
    f.deliver();
    assert_eq!(notes_and_events(&f, clip), (2, 1), "Add made one CC event");
    assert_eq!(f.app.event_list.list.rows.len(), 3, "and the table follows");
    f.h.frame();
    snapshot_if_asked(&mut f, "-eventlist");

    // The first note's pitch (Data 1) typed into: the field opens over the cell, its text chosen.
    f.h.double_click(cell(&f, 0, 3));
    f.deliver();
    f.h.frame();
    f.h.type_text("62");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let first = f.app.session.project.midi_clip(clip).unwrap().notes()[0].note_number;
    assert_eq!(first, 62, "the typed pitch is the note's");

    // Delete on the table removes the selected row: the `eventList` context's key, found before
    // the global Delete, which would take the clip.
    f.h.click(cell(&f, 1, 0));
    f.deliver();
    assert_eq!(f.app.event_list.list.selection, [1]);
    assert!(f.app.event_list_focused(&f.h.ui), "the table has the focus");
    assert!(f.key("Delete"), "the list's Delete");
    f.deliver();
    assert_eq!(
        notes_and_events(&f, clip),
        (1, 1),
        "Delete took the second note, not a clip"
    );
    assert!(
        f.app.session.project.midi_clip(clip).is_some(),
        "the clip itself is still there"
    );

    // A right click on a row opens its menu there; Insert After > Note lands beside it.
    f.h.press(PointerButton::Secondary, cell(&f, 0, 1));
    f.h.release(PointerButton::Secondary, cell(&f, 0, 1));
    f.deliver();
    assert_eq!(f.app.event_list.menu_row, Some(0), "the menu is the row's");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    let after_note = 0xF520_0200;
    f.app.event_list.menu_row = Some(0);
    f.with(|a, h| a.event_list_event(h.ui(), EventListEvent::Menu(after_note)));
    assert_eq!(
        notes_and_events(&f, clip),
        (2, 1),
        "Insert After made a note"
    );

    // And Delete from the menu, then one undo per step taken back.
    f.app.event_list.list.select(&[0]);
    f.app.event_list.menu_row = Some(0);
    f.with(|a, h| a.event_list_event(h.ui(), EventListEvent::Menu(MENU_DELETE)));
    assert_eq!(notes_and_events(&f, clip), (1, 1));
    f.command(commands::UNDO);
    f.deliver();
    assert_eq!(notes_and_events(&f, clip), (2, 1), "one undo, one step");
    assert_eq!(
        f.app.event_list.list.rows.len(),
        3,
        "and the list read the clip again"
    );
}

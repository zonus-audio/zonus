//! The piano roll driven as the app is (lane J, C++ `PianoRollPanel`): Add MIDI Clip selects the
//! clip and shows the roll, which follows it and draws its notes; the wheel moves the pitch, and
//! with the vertical-zoom role held makes the rows taller; the grid's choice is the roll's.

use super::*;

use super::mixer::{snapshot_if_asked, tall};

#[test]
fn add_midi_clip_shows_the_roll_on_the_new_clip_and_the_wheel_moves_it() {
    use zonus_model::midi_clip::Note;
    let mut f = Fixture::new();
    tall(&mut f);
    let track = f
        .app
        .session
        .project
        .add_track("Keys", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.command(commands::ADD_MIDI_CLIP);
    f.deliver();
    let clip = *f
        .app
        .view
        .selected_clips()
        .first()
        .expect("the new clip, selected");
    let p = &mut f.app.session.project;
    let mut c = p.midi_clip(clip).unwrap();
    for (i, pitch) in [60, 64, 67, 72].into_iter().enumerate() {
        c.add_note(Note {
            start_tick: i as i64 * 960,
            length_ticks: 480,
            note_number: pitch,
            velocity: 30 + i as i32 * 30,
            channel: 1,
        });
    }
    p.set_midi_clip_content(clip, &c);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let roll = &f.app.piano_roll.roll;
    assert_eq!(roll.clip, clip, "the roll follows the selected MIDI clip");
    assert_eq!(roll.notes().len(), 4, "and read its notes after the edit");
    let view_id = f.app.views[0]
        .1
        .piano_roll
        .as_ref()
        .expect("the roll's panel")
        .view;
    let o = f.h.ui.rect(view_id).expect("shown");
    assert!(
        roll.areas.grid.w > 0,
        "laid out at its size: {:?}",
        roll.areas
    );
    snapshot_if_asked(&mut f, "-pianoroll");
    if std::env::var_os("ZONUS_MIXER_SNAPSHOT").is_some() {
        let themes = zonus_app_ui::theme_set::app_themes();
        for (id, name) in [("light", "Light"), ("high-contrast", "High Contrast")] {
            if let Some(theme) = themes.get(name) {
                f.h.ui.set_theme(theme.clone());
                f.h.frame();
                snapshot_if_asked(&mut f, &format!("-pianoroll-{id}"));
            }
        }
        f.h.ui.set_theme(zonus_app_ui::theme::zonus_theme());
        f.h.frame();
    }

    // The wheel over the grid: the pitch moves; with ⌥ (wheel.zoomV) the rows grow.
    let g = f.app.piano_roll.roll.areas.grid;
    let at = zonus_ui::Point::new(o.x + (g.x + g.w / 2) as f32, o.y + (g.y + g.h / 2) as f32);
    let low = f.app.piano_roll.roll.view.lowest_note;
    f.h.wheel(at, 0.0, 2.0);
    f.deliver();
    assert_ne!(
        f.app.piano_roll.roll.view.lowest_note, low,
        "the pitch moved"
    );
    let rows = f.app.piano_roll.roll.view.visible_rows();
    f.h.hold(zonus_ui::Modifiers {
        alt: true,
        ..Default::default()
    });
    f.h.wheel(at, 0.0, 1.0);
    f.h.release_modifiers();
    f.deliver();
    assert!(
        f.app.piano_roll.roll.view.visible_rows() < rows,
        "taller rows"
    );

    // The grid's choice: 1/8.
    f.with(|a, h| a.piano_roll_event(h.ui(), zonus_app_ui::piano_roll_view::RollAction::Grid(1)));
    assert_eq!(f.app.piano_roll.roll.grid_ticks(), 480);
}

/// The roll edited as the app is: a note drawn by a press and a drag on empty grid is one undo
/// step; a click selects a note and the roll takes the focus, so Delete (the `pianoRoll` context's
/// key, ahead of the global Delete) removes it; the grid's menu transposes.
#[test]
fn a_note_drawn_by_its_drag_is_one_undo_step_and_delete_removes_the_selected_one() {
    let mut f = Fixture::new();
    tall(&mut f);
    let track = f
        .app
        .session
        .project
        .add_track("Keys", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.command(commands::ADD_MIDI_CLIP);
    f.deliver();
    let clip = *f.app.view.selected_clips().first().unwrap();
    let view_id = f.app.views[0].1.piano_roll.as_ref().unwrap().view;
    let o = f.h.ui.rect(view_id).expect("shown");
    let notes = |f: &Fixture| {
        f.app
            .session
            .project
            .midi_clip(clip)
            .unwrap()
            .notes()
            .to_vec()
    };
    assert!(notes(&f).is_empty());

    // Drawn: pressed at the clip's start on C4, dragged two grid steps right.
    let r = &f.app.piano_roll.roll;
    let g = r.areas.grid;
    let row = r.view.note_to_y(60) + r.view.note_height_px() / 2.0;
    let x0 = o.x + g.x as f32 + r.view.tick_to_x(0) as f32 + 2.0;
    let y0 = o.y + g.y as f32 + row as f32;
    let step = (r.grid_ticks() as f64 * r.view.px_per_tick()) as f32;
    f.h.press(
        zonus_ui::PointerButton::Primary,
        zonus_ui::Point::new(x0, y0),
    );
    f.deliver();
    f.h.move_to(zonus_ui::Point::new(x0 + 2.0 * step, y0));
    f.deliver();
    assert!(notes(&f).is_empty(), "held: nothing written yet");
    f.h.release(
        zonus_ui::PointerButton::Primary,
        zonus_ui::Point::new(x0 + 2.0 * step, y0),
    );
    f.deliver();
    let n = notes(&f);
    assert_eq!(n.len(), 1, "a note drawn");
    assert_eq!(n[0].note_number, 60);
    assert!(
        n[0].length_ticks >= 2 * f.app.piano_roll.roll.grid_ticks(),
        "{:?}",
        n[0]
    );
    f.command(commands::UNDO);
    assert!(notes(&f).is_empty(), "one undo step");
    f.command(commands::REDO);
    assert_eq!(notes(&f).len(), 1);

    // The grid's menu: an octave up.
    f.with(|a, h| {
        a.piano_roll_event(
            h.ui(),
            zonus_app_ui::piano_roll_view::RollAction::Menu(0xF510_0000 + 20),
        )
    });
    assert_eq!(notes(&f)[0].note_number, 72, "transposed");

    // A click on it selects it and focuses the roll; Delete removes it.
    let r = &f.app.piano_roll.roll;
    let row = r.view.note_to_y(72) + r.view.note_height_px() / 2.0;
    let x = o.x + g.x as f32 + r.view.tick_to_x(0) as f32 + step / 2.0;
    let y = o.y + g.y as f32 + row as f32;
    f.h.click(zonus_ui::Point::new(x, y));
    f.deliver();
    assert_eq!(f.app.piano_roll.roll.selection, [0]);
    snapshot_if_asked(&mut f, "-pianoroll-edit");
    assert!(
        f.with(|a, h| a.roll_focused(h.ui())),
        "the click focused the roll"
    );
    assert!(f.key("Delete"), "the roll's Delete");
    assert!(notes(&f).is_empty(), "Delete removed it");
}

/// The Edit verbs follow the focus (C++ `midiEditorHasFocus`, lane I's `MidiEditorFacts`): with the
/// roll focused, Copy, Duplicate and Split act on its notes and are enabled by them, and Split and
/// Quantize are named for notes; a press on the ruler takes the focus away and they are the clips'
/// again.
#[test]
fn the_edit_verbs_act_on_the_notes_while_the_roll_has_the_focus() {
    let mut f = Fixture::new();
    tall(&mut f);
    let track = f
        .app
        .session
        .project
        .add_track("Keys", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.command(commands::ADD_MIDI_CLIP);
    f.deliver();
    let clip = *f.app.view.selected_clips().first().unwrap();
    let p = &mut f.app.session.project;
    let mut c = p.midi_clip(clip).unwrap();
    c.add_note(zonus_model::midi_clip::Note {
        start_tick: 0,
        length_ticks: 960,
        note_number: 60,
        velocity: 100,
        channel: 1,
    });
    p.set_midi_clip_content(clip, &c);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let notes = |f: &Fixture| f.app.session.project.midi_clip(clip).unwrap().notes().len();
    let name = |f: &Fixture, id| f.app.model.command_name(id, &f.app.ctx).unwrap().0;
    assert!(
        f.app.command_facts().midi_editor.is_none(),
        "not focused yet"
    );
    assert_eq!(name(&f, commands::SPLIT_CLIPS), "Split at Playhead");

    // A click on the note: selected, and the roll has the focus.
    let view_id = f.app.views[0].1.piano_roll.as_ref().unwrap().view;
    let o = f.h.ui.rect(view_id).unwrap();
    let r = &f.app.piano_roll.roll;
    let (g, step) = (r.areas.grid, r.view.px_per_tick() as f32 * 240.0);
    let row = r.view.note_to_y(60) + r.view.note_height_px() / 2.0;
    let at = zonus_ui::Point::new(
        o.x + g.x as f32 + r.view.tick_to_x(0) as f32 + step,
        o.y + g.y as f32 + row as f32,
    );
    f.h.click(at);
    f.deliver();
    let facts = f.app.command_facts().midi_editor;
    assert!(
        facts.is_some_and(|m| m.has_selected_notes && !m.has_clipboard),
        "{facts:?}"
    );
    assert_eq!(name(&f, commands::SPLIT_CLIPS), "Split Notes at Cursor");
    assert!(name(&f, commands::QUANTIZE_STARTS).contains("Notes"));
    let cursor = f.app.piano_roll.roll.edit_cursor;
    assert!(
        f.app.command_enabled(commands::SPLIT_CLIPS),
        "the click put the edit cursor at {cursor}, inside the note"
    );
    f.command(commands::SPLIT_CLIPS);
    assert_eq!(notes(&f), 2, "split at {cursor}");
    f.command(commands::UNDO);
    assert_eq!(notes(&f), 1);

    f.command(commands::COPY_CLIPS);
    assert_eq!(f.app.piano_roll.roll.clipboard.len(), 1, "the notes copied");
    assert!(f.app.clipboard.is_empty(), "not the clip");
    f.command(commands::DUPLICATE_CLIPS);
    assert_eq!(notes(&f), 2, "the note duplicated, one clip still");
    f.command(commands::UNDO);
    assert_eq!(notes(&f), 1);

    // The in-window menu bar's Edit menu acts on the notes too (lane C's zonus-ui v0.49.0: a press
    // on the bar leaves the focus, the menu gives it back as it closes): the running app carries
    // a choice out once the menu is off the screen (`gui_menu_defer.rs`), by then the roll's again.
    f.app.menu_defer.on = true;
    f.h.click(at); // the note selected again: the undo let it go
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Edit"));
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItem, Some("Split Notes at Cursor"))
            .is_some(),
        "the Edit menu names the notes' verbs"
    );
    let duplicate = name(&f, commands::DUPLICATE_CLIPS);
    f.h.click_on(Role::MenuItem, Some(duplicate.as_str()));
    f.deliver();
    let wait = f.with(|a, h| a.run_deferred_menu_choices(h, std::time::Instant::now()));
    assert!(wait.is_some(), "held until the menu is gone");
    f.app.menu_frame_presented();
    f.with(|a, h| a.run_deferred_menu_choices(h, std::time::Instant::now()));
    f.deliver();
    assert!(
        f.with(|a, h| a.roll_focused(h.ui())),
        "the roll has the focus back"
    );
    assert_eq!(
        notes(&f),
        2,
        "Edit > Duplicate from the bar duplicated the note"
    );
    f.command(commands::UNDO);
    f.app.menu_defer.on = false;

    // A press on the ruler: the focus goes, and the verbs are the clips' again.
    let ruler = f.app.views[0].1.arrangement.as_ref().unwrap().ruler;
    let r = f.h.ui.rect(ruler).unwrap();
    f.h.click(zonus_ui::Point::new(r.x + 40.0, r.y + r.h / 2.0));
    f.deliver();
    assert!(
        f.app.command_facts().midi_editor.is_none(),
        "the focus left"
    );
    assert_eq!(name(&f, commands::SPLIT_CLIPS), "Split at Playhead");
}

/// The Velocity slider takes the colour of the new note's velocity, as C++ `tintVelocitySlider`
/// does: the thumb in the velocity's colour, the fill in the same colour at 55 per cent. Two
/// velocities through the path the app takes (the slider's `Velocity` action into the app) are
/// each drawn so, and the fill and thumb are read from the slider's own display list.
#[test]
fn the_velocity_slider_is_tinted_by_the_new_notes_velocity() {
    use zonus_app_ui::piano_roll_theme::velocity_colour;
    use zonus_app_ui::piano_roll_view::RollAction;
    use zonus_ui::{Colour, Paint, Primitive};

    let mut f = Fixture::new();
    tall(&mut f);
    let track = f
        .app
        .session
        .project
        .add_track("Keys", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.command(commands::ADD_MIDI_CLIP);
    f.deliver();
    let slider = f.app.views[0]
        .1
        .piano_roll
        .as_ref()
        .expect("the roll's panel")
        .velocity_slider()
        .expect("the Velocity slider");

    // The groove, the fill and the thumb, in the order the slider paints them.
    let drawn = |f: &mut Fixture| -> [Colour; 3] {
        f.h.frame();
        let list = f.h.ui.display_list(slider).expect("the slider is drawn");
        let rects: Vec<Colour> = list
            .items()
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    fill: Paint::Solid(c),
                    ..
                } => Some(*c),
                _ => None,
            })
            .collect();
        let [_, fill, thumb] = rects.as_slice() else {
            panic!("a groove, a fill and a thumb: {rects:?}");
        };
        [rects[0], *fill, *thumb]
    };

    // Built at the default velocity, 100: tinted from the start, not the theme's colour.
    let [_, built_fill, built_thumb] = drawn(&mut f);
    println!("built at 100: thumb {built_thumb:?}, fill {built_fill:?}");
    assert_eq!(built_thumb, velocity_colour(100), "tinted when built");

    let mut seen = Vec::new();
    for v in [40, 120] {
        f.with(|a, h| a.piano_roll_event(h.ui(), RollAction::Velocity(v)));
        assert_eq!(f.app.piano_roll.roll.new_velocity, v, "the note's velocity");
        let [_, fill, thumb] = drawn(&mut f);
        let want = velocity_colour(v);
        println!("velocity {v}: thumb {thumb:?} (want {want:?}), fill {fill:?}");
        assert_eq!(thumb, want, "the thumb in the velocity's colour");
        assert_eq!(
            (fill.r(), fill.g(), fill.b(), fill.alpha()),
            (want.r(), want.g(), want.b(), 140),
            "the fill in the same colour at 55 per cent (140 of 255)"
        );
        seen.push(thumb);
    }
    assert_ne!(seen[0], seen[1], "the two velocities draw in two colours");
}

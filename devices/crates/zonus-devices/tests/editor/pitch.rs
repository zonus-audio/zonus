//! Wave 2e: the octaver's editor, without a window: the C++ view's size, every parameter on a knob,
//! the read-out following what the device says it hears; the detune's and the whammy's knob panels
//! (the detune's QUALITY a list, as the C++ `KnobPanelView::choice`), and the harmoniser's editor
//! (C++ `HarmoniserView` and `Tests_HarmoniserView.cpp`); a snapshot of each.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::time::all_inside;
use super::time_more::{knob_targets, open_panel};
use super::*;
use zonus_device_sdk::DeviceDef;
use zonus_devices::fm::widgets::Segments;
use zonus_devices::harmoniser::editor::{HarmoniserApp, voice_label};
use zonus_devices::harmoniser::{self, panel::Ground};
use zonus_devices::knob_panel::PanelApp;
use zonus_devices::octaver::{self, editor::StateView};
use zonus_devices::{detune, whammy};
use zonus_ui::Combo;

#[test]
fn octaver_editor_is_the_cpp_views_size_with_every_parameter_on_a_knob() {
    let o = open_kit(&octaver::DEF, &octaver::editor::EDITOR);
    let size = octaver::DEF.editor.unwrap().size();
    println!("octaver: {size:?}");
    assert_eq!(size, (660, 300));
    assert_eq!(
        on_screen(&o, &octaver::DEF),
        all_but_mute_dry(&octaver::DEF)
    );
    all_inside(&o, "octaver", size);
}

#[test]
fn octaver_read_out_names_the_note_and_the_two_below_while_dividing() {
    let mut o = open_kit(&octaver::DEF, &octaver::editor::EDITOR);
    let pic = o.app.probe().unwrap().picture;
    let state = |o: &Open<_>| {
        let v = o.ui.widget::<StateView>(pic).unwrap();
        (v.heard(), v.dividing(), v.named())
    };
    let silent = state(&o);
    o.context.feed_meter(octaver::LEVEL_SLOT, 0.3);
    o.context.feed_meter(octaver::HZ_SLOT, 220.0);
    o.context.feed_meter(octaver::CLARITY_SLOT, 0.95);
    o.context.feed_meter(octaver::DIVIDING_SLOT, 1.0);
    o.frame(Duration::from_millis(16));
    let playing = state(&o);
    println!("silent {silent:?}; playing {playing:?}");
    assert!(!silent.0 && !silent.1);
    assert!(playing.0 && playing.1);
    assert_eq!(
        playing.2,
        ["A3".to_owned(), "A2".to_owned(), "A1".to_owned()]
    );
    snapshot(&mut o, "octaver", (660, 300));
}

// --- the detune's and the whammy's panels -------------------------------------------------------

/// The parameters the panel's knobs and lists edit, by key, sorted.
fn panel_keys(o: &Open<PanelApp>, def: &DeviceDef) -> Vec<&'static str> {
    let mut v: Vec<&str> = o.app.bound().iter().map(|i| def.params[*i].key).collect();
    v.sort();
    v
}

#[test]
fn detune_and_whammy_panels_are_the_cpp_size_with_every_parameter_on_screen() {
    for (def, panel) in [
        (&detune::DEF, detune::editor()),
        (&whammy::DEF, whammy::editor()),
    ] {
        let size = def.editor.unwrap().size();
        // `KnobPanelView`: five cells of 84 and 8 of margin; a row of 102 (79 in C++, the Rust
        // knob is taller).
        println!("{}: {size:?}", def.id);
        assert_eq!(size, (5 * 84 + 16, 102 + 16));
        let o = open_panel(def, panel);
        all_inside(&o, def.id, size);
        assert_eq!(panel_keys(&o, def), all_but_mute_dry(def));
    }
}

#[test]
fn detune_quality_is_a_list_and_its_knobs_each_edit_one_parameter() {
    let mut o = open_panel(&detune::DEF, detune::editor());
    let list = o.app.combo_of(detune::QUALITY).expect("QUALITY is a list");
    let shown = o.ui.widget::<Combo>(list).map(Combo::selected);
    let knobs = knob_targets(&mut o, &detune::DEF);
    println!("detune: QUALITY shows {shown:?}; the knobs edit {knobs:?}");
    assert_eq!(shown, Some(1));
    assert_eq!(knobs, ["cents", "mix", "output", "width"]);
    // The host moves it: the list follows.
    o.context.set(detune::QUALITY, 2.0);
    o.frame(Duration::from_millis(16));
    assert_eq!(o.ui.widget::<Combo>(list).map(Combo::selected), Some(2));
    snapshot(&mut o, "detune", detune::DEF.editor.unwrap().size());
}

#[test]
fn whammy_panel_drives_every_parameter_from_a_knob() {
    let mut o = open_panel(&whammy::DEF, whammy::editor());
    // MODE and QUALITY are knobs on choices, as in the C++: a short drag rounds back to the
    // value it left, so each knob is dragged a long way, up and then (MIX starts at its top) down.
    let knobs: Vec<zonus_ui::WidgetId> =
        o.ui.paint_order(o.key)
            .into_iter()
            .filter(|id| o.ui.widget::<Knob>(*id).is_some())
            .collect();
    let mut reached = Vec::new();
    for id in knobs {
        let before: Vec<f64> = (0..whammy::DEF.params.len())
            .map(|i| o.context.value(i))
            .collect();
        let r = o.ui.rect(id).unwrap();
        let from = Point::new(r.x + r.w / 2.0, r.y + 18.0 + 24.0);
        let mut moved: Vec<&str> = Vec::new();
        for dy in [-120.0, 120.0] {
            if moved.is_empty() {
                // A second press soon after the first at the same place is a double-click.
                o.frame(Duration::from_secs(1));
                drag(&mut o, from, Point::new(from.x, from.y + dy));
                moved = (0..before.len())
                    .filter(|i| o.context.value(*i) != before[*i])
                    .map(|i| whammy::DEF.params[i].key)
                    .collect();
            }
        }
        println!("the knob at {r:?} moved {moved:?}");
        assert_eq!(moved.len(), 1);
        reached.push(moved[0]);
    }
    reached.sort();
    assert_eq!(reached, all_but_mute_dry(&whammy::DEF));
    snapshot(&mut o, "whammy", whammy::DEF.editor.unwrap().size());
}

// --- the harmoniser -----------------------------------------------------------------------------

fn open_harmoniser() -> Open<HarmoniserApp> {
    let context = EditorContext::detached_for(&harmoniser::DEF);
    let (w, h) = harmoniser::DEF.editor.unwrap().size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = HarmoniserApp::new(context.clone());
    let key = app.build(&mut ui, Size::new(w as f32, h as f32), SCALE);
    let mut o = Open {
        ui,
        key,
        app,
        context,
        now,
    };
    o.frame(Duration::from_millis(16));
    o
}

/// Whether the control of parameter `index` is laid out (a hidden one has no area).
fn shown(o: &Open<HarmoniserApp>, index: usize) -> bool {
    let id = o.app.control_for(index).unwrap();
    o.ui.rect(id).is_some_and(|r| r.w > 0.0 && r.h > 0.0)
}

/// A click on segment `i` of the switch of parameter `index`.
fn press_segment(o: &mut Open<HarmoniserApp>, index: usize, i: usize, of: usize) {
    let r = o.ui.rect(o.app.control_for(index).unwrap()).unwrap();
    let at = Point::new(r.x + r.w * (i as f32 + 0.5) / of as f32, r.y + r.h / 2.0);
    click(o, at);
}

/// What voice `v`'s interval knob reads out.
fn voice_text(o: &Open<HarmoniserApp>, v: usize) -> String {
    let id = o.app.control_for(harmoniser::STEPS[v]).unwrap();
    o.ui.widget::<Knob>(id).unwrap().shown()
}

#[test]
fn harmoniser_editor_has_a_control_for_every_parameter_inside_and_clear_of_the_others() {
    let mut o = open_harmoniser();
    // Every voice's column in use: the update takes it, the next frame lays it out.
    o.context.set(harmoniser::VOICES, 4.0);
    o.frame(Duration::from_millis(16));
    o.frame(Duration::from_millis(16));
    let size = harmoniser::DEF.editor.unwrap().size();
    println!("harmoniser: {size:?}");
    // The C++ view's 680 wide; 412 high there, 56 more for the taller Rust knob.
    assert_eq!(size, (680, 468));
    all_inside(&o, "harmoniser", size);
    let mut placed = Vec::new();
    let mut rects: Vec<zonus_ui::Rect> = Vec::new();
    for (i, p) in harmoniser::DEF.params.iter().enumerate() {
        if p.key == "drymute" {
            continue;
        }
        assert!(shown(&o, i), "{} has a control on screen", p.key);
        let r = o.ui.rect(o.app.control_for(i).unwrap()).unwrap();
        for q in &rects {
            let apart =
                r.x >= q.x + q.w || q.x >= r.x + r.w || r.y >= q.y + q.h || q.y >= r.y + r.h;
            assert!(apart, "{} at {r:?} overlaps {q:?}", p.key);
        }
        rects.push(r);
        placed.push(p.key);
    }
    println!("placed {} controls: {placed:?}", placed.len());
    assert_eq!(placed.len(), 19);
    snapshot(&mut o, "harmoniser", size);
}

#[test]
fn harmoniser_the_mode_decides_what_a_voices_number_means() {
    let mut o = open_harmoniser();
    let enabled = |o: &Open<HarmoniserApp>| {
        let key = o.app.control_for(harmoniser::KEY).unwrap();
        let scale = o.app.control_for(harmoniser::SCALE).unwrap();
        (
            o.ui.widget::<Combo>(key).unwrap().is_enabled(),
            o.ui.widget::<Segments>(scale).unwrap().is_enabled(),
        )
    };
    let fixed = (voice_text(&o, 0), voice_text(&o, 1), enabled(&o));
    press_segment(&mut o, harmoniser::MODE, 1, 2);
    let mode_text =
        o.ui.widget::<Ground>(o.app.ground().unwrap())
            .unwrap()
            .shown()
            .mode_text
            .clone();
    let diatonic = (voice_text(&o, 0), voice_text(&o, 1), enabled(&o));
    println!("fixed {fixed:?}; diatonic {diatonic:?} -- {mode_text}");
    assert_eq!(fixed, ("+4 st".into(), "-12 st".into(), (false, false)));
    // The same -12 that is an octave down in Fixed is a thirteenth down as scale steps.
    assert_eq!(o.context.value(harmoniser::MODE), 1.0);
    assert_eq!(
        diatonic,
        ("5th up".into(), "13th down".into(), (true, true))
    );
    assert!(mode_text.contains("key"));
    // The mode moved from outside (a preset, undo) puts it back.
    o.context.set(harmoniser::MODE, 0.0);
    o.frame(Duration::from_millis(16));
    assert_eq!((voice_text(&o, 0), enabled(&o).0), ("+4 st".into(), false));
}

#[test]
fn harmoniser_voices_shows_as_many_columns_as_there_are_voices() {
    let mut o = open_harmoniser();
    let columns = |o: &Open<HarmoniserApp>| -> String {
        harmoniser::STEPS
            .iter()
            .map(|i| if shown(o, *i) { '1' } else { '0' })
            .collect()
    };
    let two = columns(&o);
    press_segment(&mut o, harmoniser::VOICES, 2, 4);
    let pressed = columns(&o);
    let counted = o.context.value(harmoniser::VOICES);
    o.context.set(harmoniser::VOICES, 1.0);
    o.frame(Duration::from_millis(16));
    o.frame(Duration::from_millis(16));
    let one = columns(&o);
    let readout = o.app.readout();
    println!(
        "{two} -> {pressed} ({counted} voices) -> {one}; voice 2 reads {:?}",
        readout[2]
    );
    assert_eq!(
        (two.as_str(), pressed.as_str(), one.as_str()),
        ("1100", "1110", "1000")
    );
    assert_eq!(counted, 3.0);
    assert!(readout[2].is_empty());
}

#[test]
fn harmoniser_scale_steps_are_named_as_intervals() {
    let got: Vec<String> = [
        (0.0, true),
        (1.0, true),
        (2.0, true),
        (-4.0, true),
        (7.0, true),
    ]
    .into_iter()
    .chain([(9.0, true), (14.0, true), (20.0, true), (0.0, false)])
    .map(|(v, d)| voice_label(v, d))
    .collect();
    println!("{got:?}");
    assert_eq!(
        got.join(", "),
        "unison, 2nd up, 3rd up, 5th down, octave up, 10th up, 2 octaves up, 21st up, 0 st"
    );
}

#[test]
fn harmoniser_read_out_names_the_note_heard_and_what_each_voice_makes_of_it() {
    let mut o = open_harmoniser();
    // The second voice on: an octave below.
    o.context.set(harmoniser::LEVELS[1], 0.0);
    o.frame(Duration::from_millis(16));
    let silent = o.app.readout();
    // What the device meters after half a second of an A3: the note, sure of it; in Fixed the
    // intervals are the settings.
    o.context.feed_meter(harmoniser::HZ_SLOT, 220.0);
    o.context.feed_meter(harmoniser::CLARITY_SLOT, 0.97);
    o.context.feed_meter(harmoniser::INTERVAL_SLOT, 4.0);
    o.context.feed_meter(harmoniser::INTERVAL_SLOT + 1, -12.0);
    assert!(o.app.poll(), "the tracker's note wakes the window");
    o.frame(Duration::from_millis(16));
    let fixed = o.app.readout();
    println!("before a note {silent:?}; Fixed over an A {fixed:?}");
    assert!(silent[0] == "-" && !silent[5].is_empty());
    assert!(fixed[0].starts_with("A3") && fixed[5].is_empty());
    assert_eq!(
        (fixed[1].as_str(), fixed[2].as_str()),
        ("C#4  +4 st", "A2  -12 st")
    );

    // Diatonic in C major, voice 1 two steps up (over A that is C, three semitones), voice 2
    // seven down (an octave): the intervals the device works out.
    o.context.set(harmoniser::MODE, 1.0);
    o.context.set(harmoniser::V1, 2.0);
    o.context.set(harmoniser::V2, -7.0);
    let midi = harmoniser::midi_of(220.0);
    let third = harmoniser::diatonic_interval(midi, 0, harmoniser::Scale::Major, 2);
    let octave = harmoniser::diatonic_interval(midi, 0, harmoniser::Scale::Major, -7);
    o.context
        .feed_meter(harmoniser::INTERVAL_SLOT, third as f32);
    o.context
        .feed_meter(harmoniser::INTERVAL_SLOT + 1, octave as f32);
    o.frame(Duration::from_millis(16));
    let diatonic = o.app.readout();
    println!("Diatonic in C major over an A ({third}, {octave}): {diatonic:?}");
    assert_eq!(
        (diatonic[1].as_str(), diatonic[2].as_str()),
        ("C4  +3 st", "A2  -12 st")
    );
    snapshot(
        &mut o,
        "harmoniser-diatonic",
        harmoniser::DEF.editor.unwrap().size(),
    );

    o.context.set(harmoniser::LEVELS[0], -60.0);
    o.frame(Duration::from_millis(16));
    assert_eq!(o.app.readout()[1], "off");
}

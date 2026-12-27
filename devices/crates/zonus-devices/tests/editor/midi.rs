//! Wave 2f: the metronome's and the arpeggiator's editors, without a window: each the C++ view's
//! size with its controls on screen, the metronome's controls of one source greyed while the other
//! is chosen, the arpeggiator's figure drawn from the chord the device holds; and a snapshot of each.

use super::modulation::{on_screen, open_kit, snapshot};
use super::*;
use zonus_devices::arp::{self, editor::ArpPicture};
use zonus_devices::editor_kit::KitApp;
use zonus_devices::knob_panel::PanelApp;
use zonus_devices::metronome;

fn open_metronome() -> Open<PanelApp> {
    let context = EditorContext::detached_for(&metronome::DEF);
    let (w, h) = metronome::DEF.editor.unwrap().size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = metronome::editor::EDITOR.app(context.clone());
    let key = app.build(&mut ui, Size::new(w as f32, h as f32), SCALE);
    app.update(&mut ui, key);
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

#[test]
fn metronome_editor_is_a_knob_panel_with_every_parameter_on_screen() {
    let o = open_metronome();
    let size = metronome::DEF.editor.unwrap().size();
    let mut bound: Vec<&str> = o
        .app
        .bound()
        .iter()
        .map(|&i| metronome::DEF.params[i].key)
        .collect();
    bound.sort();
    let mut all: Vec<&str> = metronome::DEF.params.iter().map(|p| p.key).collect();
    all.sort();
    println!("metronome: {size:?}, on screen {bound:?}");
    // Fourteen cells, five a row, three rows (the C++ `KnobPanelView`).
    assert_eq!(size, KnobPanel::panel_size(14));
    assert_eq!(bound, all);
    for list in [metronome::SOURCE, metronome::SUBDIV, metronome::STRIDE] {
        assert!(
            o.app.combo_of(list).is_some(),
            "{} is a list",
            metronome::DEF.params[list].key
        );
    }
}

#[test]
fn metronome_greys_the_controls_of_the_source_not_chosen() {
    let mut o = open_metronome();
    let subdiv = o.app.combo_of(metronome::SUBDIV).unwrap();
    let stride = o.app.combo_of(metronome::STRIDE).unwrap();
    let down_note = o.app.knob_of(metronome::DOWN_NOTE).unwrap();
    let accent_note = o.app.knob_of(metronome::ACCENT_NOTE).unwrap();
    let down_hz = o.app.knob_of(metronome::DOWN_HZ).unwrap();
    let state = |o: &Open<PanelApp>| {
        (
            o.ui.widget::<zonus_ui::Combo>(subdiv).unwrap().is_enabled(),
            o.ui.widget::<zonus_ui::Combo>(stride).unwrap().is_enabled(),
            o.ui.widget::<Knob>(down_note).unwrap().is_enabled(),
            o.ui.widget::<Knob>(accent_note).unwrap().is_enabled(),
            o.ui.widget::<Knob>(down_hz).unwrap().is_enabled(),
        )
    };
    println!("Tempo: {:?}", state(&o));
    assert_eq!(
        state(&o),
        (true, true, false, false, true),
        "Tempo: the notes greyed"
    );
    o.context.set(metronome::SOURCE, 1.0);
    o.frame(Duration::from_millis(16));
    println!("MIDI: {:?}", state(&o));
    assert_eq!(
        state(&o),
        (false, false, true, true, true),
        "MIDI: the grid greyed"
    );
    assert!(!o.app.is_enabled(subdiv) && o.app.is_enabled(down_note));
    snapshot(
        &mut o,
        "metronome-midi",
        metronome::DEF.editor.unwrap().size(),
    );
    o.context.set(metronome::SOURCE, 0.0);
    o.frame(Duration::from_millis(16));
    assert_eq!(state(&o), (true, true, false, false, true), "and back");
    snapshot(&mut o, "metronome", metronome::DEF.editor.unwrap().size());
}

fn picture(o: &Open<KitApp<ArpPicture>>) -> &ArpPicture {
    let id = o.app.probe().unwrap().picture;
    o.ui.widget::<ArpPicture>(id).unwrap()
}

#[test]
fn arp_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    let o = open_kit(&arp::DEF, &arp::editor::EDITOR);
    let size = arp::DEF.editor.unwrap().size();
    let shown = on_screen(&o, &arp::DEF);
    println!("arp: {size:?}, on screen {shown:?}");
    assert_eq!(size, (660, 430));
    // Every parameter, ROOT and RETRIG BEATS too, which the C++ view never showed.
    let mut all: Vec<&str> = arp::DEF.params.iter().map(|p| p.key).collect();
    all.sort();
    assert_eq!(shown, all);
    super::time::all_inside(&o, "arp", size);
}

#[test]
fn arp_greys_root_outside_a_scale_and_beats_outside_retrigger_beat() {
    let mut o = open_kit(&arp::DEF, &arp::editor::EDITOR);
    let root = o.app.combo_of(arp::TRANS_ROOT).unwrap();
    let beats = o.app.knob_of(arp::RETRIG_BEATS).unwrap();
    let state = |o: &Open<KitApp<ArpPicture>>| {
        (
            o.ui.widget::<zonus_ui::Combo>(root).unwrap().is_enabled(),
            o.ui.widget::<Knob>(beats).unwrap().is_enabled(),
        )
    };
    println!("defaults (transpose Off, retrigger Note): {:?}", state(&o));
    assert_eq!(state(&o), (false, false), "neither applies at the defaults");
    for (mode, expected) in [(1.0, false), (2.0, true), (3.0, true), (0.0, false)] {
        o.context.set(arp::TRANS_MODE, mode);
        o.frame(Duration::from_millis(16));
        assert_eq!(state(&o).0, expected, "ROOT under transpose {mode}");
    }
    for (retrig, expected) in [(0.0, false), (2.0, true), (1.0, false)] {
        o.context.set(arp::RETRIG, retrig);
        o.frame(Duration::from_millis(16));
        assert_eq!(state(&o).1, expected, "BEATS under retrigger {retrig}");
    }
}

#[test]
fn arp_draws_the_figure_of_the_chord_held_and_c_major_before_it() {
    let mut o = open_kit(&arp::DEF, &arp::editor::EDITOR);
    let p = picture(&o);
    println!("nothing held: {:?}, {}", p.pattern(), p.caption_text());
    assert_eq!(p.chord(), [60, 64, 67], "C major before a key is touched");
    assert_eq!(p.pattern(), [vec![60], vec![64], vec![67]]);
    // The range said is the one drawn, padded to an octave as the C++ view pads it (60..67 to
    // 57..70), middle C as C3.
    assert_eq!(p.caption_text(), "3 steps   A2 \u{2013} A#3");

    // The device holds D and A, played in that order; two octaves of Up-Down.
    o.context.feed_meter(arp::HELD_COUNT_SLOT, 2.0);
    o.context.feed_meter(1, 62.0);
    o.context.feed_meter(2, 69.0);
    o.context.set(arp::STYLE, 2.0);
    o.context.set(arp::OCTAVES, 2.0);
    o.frame(Duration::from_millis(16));
    let p = picture(&o);
    println!(
        "D A, Up-Down over two octaves: {:?}, {}",
        p.pattern(),
        p.caption_text()
    );
    assert_eq!(p.chord(), [62, 69]);
    // Up-Down of two notes has no middle to come back through; the octaves stack that shape.
    assert_eq!(p.pattern(), [vec![62], vec![69], vec![74], vec![81]]);

    // A Major transposition from the root ROOT says (the C++ view drew it from C whatever ROOT
    // said): two degrees up in D major is F# and C#, not the F and C of C major.
    o.context.set(arp::STYLE, 0.0);
    o.context.set(arp::OCTAVES, 1.0);
    o.context.set(arp::TRANS_MODE, 2.0);
    o.context.set(arp::TRANS_DIST, 2.0);
    o.context.set(arp::TRANS_STEPS, 2.0);
    o.context.set(arp::TRANS_ROOT, 2.0);
    o.frame(Duration::from_millis(16));
    let p = picture(&o);
    println!("in D major: {:?}", p.pattern());
    assert_eq!(p.pattern(), [vec![62], vec![69], vec![66], vec![73]]);
    snapshot(&mut o, "arp", (660, 430));

    // A figure longer than the window says so.
    o.context.set(arp::OCTAVES, 4.0);
    o.context.set(arp::TRANS_STEPS, 8.0);
    o.frame(Duration::from_millis(16));
    let caption = picture(&o).caption_text();
    println!("{caption}");
    assert!(
        caption.starts_with("64 steps  (first 32 shown)"),
        "{caption}"
    );

    // The longest style's name in the narrowed list (ROOT took its room): looked at by eye.
    o.context.set(arp::STYLE, 12.0);
    o.frame(Duration::from_millis(16));
    snapshot(&mut o, "arp-thumb-up-down", (660, 430));
}

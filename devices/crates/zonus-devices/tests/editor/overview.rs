//! The overview: all six operators on cards, the knobs that apply to the operator's frequency mode,
//! the browser folded away, the sound's name at the head, every operator's envelope.

use super::*;

#[test]
fn fm_six_cards_show_every_operator_and_a_click_chooses_one() {
    let mut o = open_fm();
    for (key, v) in [
        ("algo", 5.0),
        ("op4coarse", 14.0),
        ("op5fixed", 1.0),
        ("op5fixhz", 440.0),
    ] {
        o.context.set(o.context.index_of(key).unwrap(), v);
    }
    o.frame(Duration::from_millis(16));
    let probe = o.app.probe().unwrap();
    let cards =
        o.ui.widget::<fm::cards::OperatorCards>(probe.cards)
            .unwrap()
            .cards()
            .to_vec();
    let said: Vec<(bool, &str, &str)> = cards
        .iter()
        .map(|c| (c.carrier, c.role.as_str(), c.frequency.as_str()))
        .collect();
    println!("{said:?}");
    assert_eq!(cards.len(), 6);
    // Algorithm 5: three pairs, 2 on 1, 4 on 3, 6 on 5.
    assert_eq!(
        cards.iter().map(|c| c.carrier).collect::<Vec<_>>(),
        [true, false, true, false, true, false]
    );
    assert_eq!(cards[1].role, "to 1");
    assert_eq!(cards[3].frequency, "x 14.00");
    assert_eq!(cards[4].frequency, "440.0 Hz");

    let at = on_card(&o, 3, None);
    click(&mut o, at);
    assert_eq!(
        o.app.probe().unwrap().selected_operator,
        3,
        "a click on card 4 chooses operator 4"
    );
}

#[test]
fn fm_six_a_fixed_operator_shows_its_frequency_knob_and_hides_the_ratio() {
    let mut o = open_fm();
    // The operator knobs in the order they are built: LEVEL, COARSE, FINE, DETUNE, FIXED Hz, ...
    let knobs = o.app.probe().unwrap().operator_knobs;
    let (coarse, fixed_hz) = (knobs[1], knobs[4]);
    let shown = |o: &Open<FmSixApp>, id| o.ui.rect(id).is_some_and(|r| r.w > 0.0 && r.h > 0.0);
    assert!(
        shown(&o, coarse) && !shown(&o, fixed_hz),
        "on a ratio: the ratio knobs"
    );
    o.context.set(o.context.index_of("op1fixed").unwrap(), 1.0);
    o.frame(Duration::from_millis(16));
    o.frame(Duration::from_millis(16));
    assert!(
        !shown(&o, coarse) && shown(&o, fixed_hz),
        "fixed: the frequency knob"
    );
}

#[test]
fn fm_six_browser_folds_away_and_the_window_widens() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    let before = o.ui.rect(probe.cards).unwrap().w;
    let fold = button(&o, "Presets");
    click_on(&mut o, fold);
    o.frame(Duration::from_millis(16));
    let after = o.ui.rect(probe.cards).unwrap().w;
    println!("cards {before} px wide, {after} px with the browser folded");
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        let gpu = super::snapshot_gpu();
        Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D)
            .write_ppm(&std::path::Path::new(&dir).join("fmsix-editor-folded.ppm"))
            .expect("write the snapshot");
    }
    assert!(
        after > before + 200.0,
        "the operators take the browser's width"
    );
    click_on(&mut o, fold);
    o.frame(Duration::from_millis(16));
    assert_eq!(o.ui.rect(probe.cards).unwrap().w, before, "and back");
}

#[test]
fn fm_six_title_names_the_preset_and_its_family() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    let title = |o: &Open<FmSixApp>| {
        let (n, d) =
            o.ui.widget::<fm::title::PresetTitle>(probe.title)
                .unwrap()
                .shown();
        (n.to_string(), d.to_string())
    };
    assert_eq!(title(&o).0, "Unsaved sound");
    let next = button(&o, ">");
    click_on(&mut o, next);
    let (name, detail) = title(&o);
    println!("{name:?} / {detail:?}");
    assert!(
        !name.is_empty() && name != "Unsaved sound",
        "the preset's name"
    );
    assert!(!detail.is_empty(), "its family and character");
    let init = button(&o, "Init");
    click_on(&mut o, init);
    assert_eq!(title(&o).0, "Init");
}

#[test]
fn fm_six_envelope_shows_every_operator_and_its_stages_in_time() {
    let mut o = open_fm();
    o.context.set(o.context.index_of("op1r4").unwrap(), 40.0);
    o.frame(Duration::from_millis(16));
    let probe = o.app.probe().unwrap();
    let w =
        o.ui.widget::<fm::widgets::EnvelopeView>(probe.envelope)
            .unwrap();
    let (others, summary) = w.context();
    println!("{summary}");
    assert_eq!(
        others.len(),
        5,
        "the other five operators behind the chosen one"
    );
    assert!(
        summary.contains("atk") && summary.contains("rel"),
        "the stages in time"
    );
    assert!(summary.contains(" s") || summary.contains("ms"));
}

#[test]
fn fm_six_the_wave_picker_draws_twelve_waves_and_a_click_sets_the_chosen_operators() {
    let mut o = open_fm();
    let picker =
        o.ui.paint_order(o.key)
            .into_iter()
            .find(|id| o.ui.widget::<fm::waves::WavePicker>(*id).is_some())
            .expect("the wave picker");
    let r = o.ui.rect(picker).unwrap();
    let at = |w: usize| {
        let t = fm::waves::WavePicker::tile(w, Size::new(r.w, r.h));
        Point::new(r.x + t.x + t.w / 2.0, r.y + t.y + t.h / 2.0)
    };
    // The saw on operator 1: an extended wave, so `op1wavex`; the first round's is left.
    click(&mut o, at(8));
    let lit =
        o.ui.widget::<fm::waves::WavePicker>(picker)
            .unwrap()
            .selected();
    println!(
        "saw: op1wave {}, op1wavex {}, lit {lit}",
        value(&o, "op1wave"),
        value(&o, "op1wavex")
    );
    assert_eq!((value(&o, "op1wavex"), lit), (5.0, 8));
    // Back to the half sine: the first round's wave, and the extended one cleared.
    click(&mut o, at(1));
    assert_eq!((value(&o, "op1wave"), value(&o, "op1wavex")), (1.0, 0.0));
    // A host's change shows: operator 1 to the square from outside.
    o.context.set(o.context.index_of("op1wavex").unwrap(), 6.0);
    o.frame(Duration::from_millis(16));
    let lit =
        o.ui.widget::<fm::waves::WavePicker>(picker)
            .unwrap()
            .selected();
    assert_eq!(lit, 9, "the square is lit");
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        let gpu = super::snapshot_gpu();
        Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D)
            .write_ppm(&std::path::Path::new(&dir).join("fmsix-waves.ppm"))
            .expect("write the snapshot");
    }
}

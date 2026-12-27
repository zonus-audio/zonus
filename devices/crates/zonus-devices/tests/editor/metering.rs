//! Wave 2f: the metering devices' editors, without a window: each the C++ view's size with every
//! parameter on screen, the pictures following the device's metering and edited by pointer; and a
//! snapshot of each.

use super::modulation::{on_screen, open_kit, snapshot};
use super::time::{all_inside, picture_rect};
use super::*;
use zonus_devices::tone::{self, editor::ToneView};

fn all_keys(def: &zonus_device_sdk::DeviceDef) -> Vec<&'static str> {
    let mut v: Vec<&str> = def.params.iter().map(|p| p.key).collect();
    v.sort();
    v
}

#[test]
fn tone_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    let o = open_kit(&tone::DEF, &tone::editor::EDITOR);
    let size = tone::DEF.editor.unwrap().size();
    println!("tone: {size:?}, on screen {:?}", on_screen(&o, &tone::DEF));
    assert_eq!(size, (620, 326));
    assert_eq!(on_screen(&o, &tone::DEF), all_keys(&tone::DEF));
    all_inside(&o, "tone", size);
}

#[test]
fn tone_ruler_click_goes_there_and_a_string_mark_snaps_to_it() {
    let mut o = open_kit(&tone::DEF, &tone::editor::EDITOR);
    let (r, size) = picture_rect(&o);
    let axis = ToneView::axis(size);
    let (_, ruler) = ToneView::areas(size);
    // A click on the ruler's middle, above the strings, at 1 kHz.
    let x = axis.to_pixel(1000.0);
    click(&mut o, Point::new(r.x + x, r.y + ruler.y + 30.0));
    let hz = o.context.value(tone::FREQ);
    println!("clicked at 1 kHz's pixel: {hz:.1} Hz");
    assert!((hz - 1000.0).abs() < 1000.0 * 0.02);
    // The D string's mark, in the strip.
    let x = axis.to_pixel(146.83);
    click(
        &mut o,
        Point::new(r.x + x + 3.0, r.y + ruler.y + ruler.h - 8.0),
    );
    let hz = o.context.value(tone::FREQ);
    println!("clicked beside D3's mark: {hz:.2} Hz");
    assert!((hz - 146.83).abs() < 0.01);
}

#[test]
fn tone_catch_keeps_the_frequency_the_sweep_had_reached() {
    let mut o = open_kit(&tone::DEF, &tone::editor::EDITOR);
    let catch = o.app.action_of(tone::editor::CATCH).unwrap();
    // Parked, CATCH is disabled: a press changes nothing.
    o.context.feed_meter(tone::HZ_SLOT, 110.0);
    o.frame(Duration::from_millis(16));
    click_on(&mut o, catch);
    let parked = o.context.value(tone::FREQ);
    o.context.set(tone::SWEEP, 1.0);
    o.context.feed_meter(tone::HZ_SLOT, 173.5);
    o.frame(Duration::from_millis(16));
    click_on(&mut o, catch);
    let (hz, sweep) = (o.context.value(tone::FREQ), o.context.value(tone::SWEEP));
    println!("parked press: {parked:.2} Hz; sweeping press caught {hz:.2} Hz, sweep {sweep}");
    assert!((parked - 110.0).abs() < 0.01);
    assert!((hz - 173.5).abs() < 0.01 && sweep == 0.0);
}

#[test]
fn tone_noise_greys_the_frequency_controls_and_names_itself() {
    let mut o = open_kit(&tone::DEF, &tone::editor::EDITOR);
    let freq = o.app.knob_of(tone::FREQ).unwrap();
    let knob_on = |o: &Open<_>| o.ui.widget::<Knob>(freq).unwrap().is_enabled();
    let before = knob_on(&o);
    o.context.set(tone::WAVE, 3.0);
    o.frame(Duration::from_millis(16));
    let pic = o.app.probe().unwrap().picture;
    let lines = o.ui.widget::<ToneView>(pic).unwrap().readout_lines();
    // Its read-out is off too: a greyed knob's value cannot be clicked open and typed into (the
    // person, 2026-11-15; zonus-ui v0.63.0). The knob makes it again at the next layout.
    o.frame(Duration::from_millis(16));
    let entry = o
        .ui
        .children(freq)
        .iter()
        .copied()
        .find(|c| o.ui.widget::<zonus_ui::NumberEntry>(*c).is_some())
        .expect("the knob's read-out");
    let entry_on = o.ui.widget::<zonus_ui::NumberEntry>(entry).unwrap().is_enabled();
    let r = o.ui.rect(entry).unwrap();
    click(&mut o, Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    let opened = !o.ui.children(entry).is_empty();
    println!(
        "freq knob enabled: sine {before}, pink {}; its read-out {entry_on}, a click opened it \
         {opened}; read-out {lines:?}",
        knob_on(&o)
    );
    assert!(before && !knob_on(&o));
    assert!(!entry_on && !opened);
    assert_eq!(lines.0, "PINK NOISE");
}

#[test]
fn tone_read_out_names_the_string_and_warns_of_clipping() {
    let mut o = open_kit(&tone::DEF, &tone::editor::EDITOR);
    o.context.feed_meter(tone::HZ_SLOT, 330.0);
    o.context.set(tone::LEVEL, -3.0);
    o.context.set(tone::WAVE, 3.0);
    o.frame(Duration::from_millis(16));
    let pic = o.app.probe().unwrap().picture;
    snapshot(&mut o, "tone-pink-clipping", (620, 326));
    o.context.set(tone::WAVE, 0.0);
    o.context.set(tone::SWEEP, 1.0);
    o.frame(Duration::from_millis(16));
    let lines = o.ui.widget::<ToneView>(pic).unwrap().readout_lines();
    println!("330 Hz: {lines:?}");
    assert_eq!(lines.0, "330.0 Hz");
    // Exactly the A string's third harmonic, nearer than the open high E (329.63 Hz): the C++
    // header's own example.
    assert_eq!(lines.2, "\u{2248} 3\u{00D7} A2");
    snapshot(&mut o, "tone", (620, 326));
}

// --- the loudness meter ----------------------------------------------------------------------

use zonus_devices::editor_kit::KitApp;
use zonus_devices::loudness::{self, editor::LoudnessView};

fn feed_loudness(o: &Open<KitApp<LoudnessView>>, m: f32, s: f32, i: f32, tp: f32) {
    let c = &o.context;
    c.feed_meter(loudness::MOMENTARY_SLOT, m);
    c.feed_meter(loudness::SHORT_TERM_SLOT, s);
    c.feed_meter(loudness::INTEGRATED_SLOT, i);
    c.feed_meter(loudness::MAX_MOMENTARY_SLOT, m + 2.0);
    c.feed_meter(loudness::MAX_SHORT_TERM_SLOT, s + 1.0);
    c.feed_meter(loudness::RANGE_SLOT, 6.4);
    c.feed_meter(loudness::TRUE_PEAK_SLOT, tp);
}

#[test]
fn loudness_editor_is_the_cpp_views_size_with_the_target_on_a_slider() {
    let o = open_kit(&loudness::DEF, &loudness::editor::EDITOR);
    let size = loudness::DEF.editor.unwrap().size();
    println!("loudness: {size:?}, sliders {}", o.app.sliders.len());
    assert_eq!(size, (510, 322));
    assert_eq!(o.app.sliders.len(), 1);
    assert_eq!(o.app.sliders[0].index, loudness::TARGET);
    all_inside(&o, "loudness", size);
}

#[test]
fn loudness_presets_set_the_target_and_reset_forgets_the_history() {
    let mut o = open_kit(&loudness::DEF, &loudness::editor::EDITOR);
    let minus_23 = o.app.action_of(loudness::editor::MINUS_23).unwrap();
    click_on(&mut o, minus_23);
    let t23 = o.context.value(loudness::TARGET);
    let minus_14 = o.app.action_of(loudness::editor::MINUS_14).unwrap();
    click_on(&mut o, minus_14);
    let t14 = o.context.value(loudness::TARGET);
    println!("-23 then -14: {t23}, {t14}");
    assert_eq!((t23, t14), (-23.0, -14.0));

    // A second of loudness: twenty history entries, twenty in the distribution.
    let pic = o.app.probe().unwrap().picture;
    let before = o.ui.widget::<LoudnessView>(pic).unwrap().history_len();
    feed_loudness(&o, -12.0, -13.0, -13.5, -1.4);
    for _ in 0..20 {
        o.frame(Duration::from_millis(50));
    }
    let (len, counted) = {
        let v = o.ui.widget::<LoudnessView>(pic).unwrap();
        (
            v.history_len() - before,
            v.distribution().iter().sum::<u32>(),
        )
    };
    snapshot(&mut o, "loudness", (510, 322));
    let reset = o.app.action_of(loudness::editor::RESET_BUTTON).unwrap();
    click_on(&mut o, reset);
    let after = o.ui.widget::<LoudnessView>(pic).unwrap().history_len();
    println!("history +{len} (from {before}), distribution {counted}; after Reset {after}");
    assert!((19..=21).contains(&len) && (19..=21).contains(&counted));
    assert!(after <= 1);
}

// --- the realtime analyser -------------------------------------------------------------------

use zonus_devices::rta::{self, Source, Tap, editor::BarsView};

/// `seconds` of pink-ish programme (three tones) into the editor's tap, as the device writes it.
fn feed_rta(o: &mut Open<KitApp<BarsView>>, tap: &mut Tap, seconds: f64) {
    let sr = 48_000.0;
    let total = (seconds * sr) as usize;
    for start in (0..total).step_by(512) {
        for i in start..(start + 512).min(total) {
            let t = i as f64 / sr;
            let x = (0.4 * (std::f64::consts::TAU * 110.0 * t).sin()
                + 0.1 * (std::f64::consts::TAU * 1000.0 * t).sin()
                + 0.02 * (std::f64::consts::TAU * 6000.0 * t).sin()) as f32;
            tap.push_one(Source::Sum.reduce(x, x), |s, v| o.context.feed_meter(s, v));
        }
        tap.publish(|s, v| o.context.feed_meter(s, v));
        o.frame(Duration::from_millis(11));
    }
}

#[test]
fn rta_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    let o = open_kit(&rta::DEF, &rta::editor::EDITOR);
    let size = rta::DEF.editor.unwrap().size();
    println!("rta: {size:?}, on screen {:?}", on_screen(&o, &rta::DEF));
    assert_eq!(size, (680, 380));
    assert_eq!(on_screen(&o, &rta::DEF), all_keys(&rta::DEF));
    all_inside(&o, "rta", size);
}

#[test]
fn rta_bars_follow_the_tap_and_the_pointer_reads_a_band() {
    let mut o = open_kit(&rta::DEF, &rta::editor::EDITOR);
    o.context.set(rta::HOLD, 1.0);
    let mut tap = Tap::default();
    feed_rta(&mut o, &mut tap, 0.5);
    let pic = o.app.probe().unwrap().picture;
    let (at_110, at_away) = {
        let v = o.ui.widget::<BarsView>(pic).unwrap();
        let band = |hz: f32| {
            (0..64)
                .find(|&b| {
                    let (lo, hi) = rta::band_edges(64, b);
                    (lo..hi).contains(&hz)
                })
                .unwrap()
        };
        (v.band_db(band(110.0)), v.band_db(band(3000.0)))
    };
    println!("110 Hz band {at_110:.1} dB, 3 kHz band {at_away:.1} dB");
    assert!(at_110 > -12.0 && at_away < at_110 - 30.0);
    // The pointer over the 1 kHz band names it.
    let (r, size) = picture_rect(&o);
    let plot = BarsView::plot(size);
    let t = (1000f32.log10() - 20f32.log10()) / (20000f32.log10() - 20f32.log10());
    let at = Point::new(r.x + plot.x + t * plot.w, r.y + plot.y + plot.h * 0.5);
    o.pointer(PointerKind::Move, at);
    o.frame(Duration::from_millis(16));
    let text = o.ui.widget::<BarsView>(pic).unwrap().read_out();
    println!("over 1 kHz: {text}");
    assert!(text.contains("kHz") && text.contains("dBFS"));
    snapshot(&mut o, "rta", (680, 380));
}

// --- the tuner ------------------------------------------------------------------------------

use zonus_devices::tuner::{self, editor::TunerView, string_slot};

#[test]
fn tuner_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    let o = open_kit(&tuner::DEF, &tuner::editor::EDITOR);
    let size = tuner::DEF.editor.unwrap().size();
    println!("tuner: {size:?}, on screen {:?}", on_screen(&o, &tuner::DEF));
    assert_eq!(size, (420, 322));
    assert_eq!(on_screen(&o, &tuner::DEF), all_keys(&tuner::DEF));
    all_inside(&o, "tuner", size);
}

#[test]
fn tuner_single_names_the_note_and_eases_the_needle() {
    let mut o = open_kit(&tuner::DEF, &tuner::editor::EDITOR);
    // A2, eight cents sharp.
    o.context.feed_meter(tuner::HZ_SLOT, 110.0 * 2f32.powf(8.0 / 1200.0));
    o.context.feed_meter(tuner::CLARITY_SLOT, 0.97);
    for _ in 0..30 {
        o.frame(Duration::from_millis(33));
    }
    let pic = o.app.probe().unwrap().picture;
    let (note, shown) = {
        let v = o.ui.widget::<TunerView>(pic).unwrap();
        (v.note(), v.shown_cents())
    };
    println!("single: {note:?}, the needle at {shown:.2} cents");
    assert_eq!(note, Some(("A2".to_owned(), 8)));
    assert!((shown - 8.0).abs() < 0.1);
    snapshot(&mut o, "tuner-single", (420, 322));
}

#[test]
fn tuner_poly_shows_a_column_a_string_and_greys_tuning_in_single() {
    let mut o = open_kit(&tuner::DEF, &tuner::editor::EDITOR);
    let tuning = o.app.combo_of(tuner::TUNING).unwrap();
    let single_enabled = o.ui.widget::<zonus_ui::Combo>(tuning).unwrap().is_enabled();
    o.context.set(tuner::MODE, 1.0);
    o.context.feed_meter(tuner::STRINGS_SLOT, 6.0);
    let targets = [82.41f32, 110.0, 146.83, 196.0, 246.94, 329.63];
    let cents = [7.0f32, -4.0, 0.0, 12.0, -9.0, 2.0];
    for (s, (&t, &c)) in targets.iter().zip(&cents).enumerate() {
        o.context.feed_meter(string_slot(s, 0), if s == 5 { 0.0 } else { 1.0 });
        o.context.feed_meter(string_slot(s, 1), t * 2f32.powf(c / 1200.0));
        o.context.feed_meter(string_slot(s, 3), t);
        o.context.feed_meter(string_slot(s, 4), if s >= 4 { 1.0 } else { 0.0 });
    }
    o.frame(Duration::from_millis(33));
    let pic = o.app.probe().unwrap().picture;
    let (poly, low, status) = {
        let v = o.ui.widget::<TunerView>(pic).unwrap();
        (v.shows_poly(), v.shown_poly(0), v.poly_status())
    };
    let poly_enabled = o.ui.widget::<zonus_ui::Combo>(tuning).unwrap().is_enabled();
    println!("TUNING enabled: single {single_enabled}, poly {poly_enabled}; poly {poly}, low E {low:.2}; {status}");
    assert!(!single_enabled && poly_enabled && poly);
    assert!((low - 7.0).abs() < 0.01);
    assert!(status.starts_with('*'));
    snapshot(&mut o, "tuner-poly", (420, 322));
}

// --- the chord analyser ---------------------------------------------------------------------

use zonus_devices::chord::{self, editor::ChordView};

#[test]
fn chord_editor_is_the_cpp_views_size_and_names_what_the_device_found() {
    let mut o = open_kit(&chord::DEF, &chord::editor::EDITOR);
    let size = chord::DEF.editor.unwrap().size();
    assert_eq!(size, (440, 340));
    assert_eq!(on_screen(&o, &chord::DEF), all_keys(&chord::DEF));
    all_inside(&o, "chord", size);
    let pic = o.app.probe().unwrap().picture;
    let quiet = o.ui.widget::<ChordView>(pic).unwrap().placeholder();
    // C over E, a stray D heard, capo off then at 3.
    let c = &o.context;
    c.feed_meter(chord::ROOT_SLOT, 0.0);
    c.feed_meter(chord::QUALITY_SLOT, 3.0);
    c.feed_meter(chord::BASS_SLOT, 4.0);
    c.feed_meter(chord::CONFIDENCE_SLOT, 0.93);
    c.feed_meter(chord::EXPLAINED_SLOT, 0.88);
    c.feed_meter(chord::VOICES_SLOT, 5.0);
    c.feed_meter(chord::LEVEL_SLOT, 0.1);
    for (pc, v) in [(0, 1.0), (4, 0.8), (7, 0.7), (2, 0.3)] {
        c.feed_meter(chord::CHROMA_SLOT + pc, v);
    }
    o.frame(Duration::from_millis(33));
    let name = o.ui.widget::<ChordView>(pic).unwrap().name();
    snapshot(&mut o, "chord", size);
    o.context.set(chord::CAPO, 3.0);
    o.frame(Duration::from_millis(33));
    let capoed = o.ui.widget::<ChordView>(pic).unwrap().name();
    println!("quiet {quiet:?}; {name:?}; at capo 3 {capoed:?}");
    assert_eq!((quiet, name.as_str(), capoed.as_str()), ("play a chord", "C/E", "A/C#"));
}

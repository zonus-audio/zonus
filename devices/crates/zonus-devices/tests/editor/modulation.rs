//! The editors of Tremolo / Pan, the phaser, the flanger and the chorus (`editor_kit`), without a
//! window: each the C++ view's size, every parameter but MUTE DRY on screen, the pictures following
//! the device's metering, the tremolo's sync switching its rate knob to the period; and snapshots.

use super::*;
use zonus_device_sdk::DeviceDef;
use zonus_devices::chorus::editor::SweepView;
use zonus_devices::editor_kit::{KitApp, KitEditor, Picture, Readout};
use zonus_devices::phaser::editor::{NotchView, notches};
use zonus_devices::tremolo::editor::GainView;
use zonus_devices::{chorus, phaser, tremolo};
use zonus_ui::{Button, Combo, ComboAction, ToggleAction};

pub(super) fn open_kit<P: Picture>(
    def: &'static DeviceDef,
    editor: &'static KitEditor<P>,
) -> Open<KitApp<P>> {
    let context = EditorContext::detached_for(def);
    let (w, h) = def.editor.expect("an editor").size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = KitApp::new(context.clone(), editor.layout, editor.hook);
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

fn tremolo_open() -> Open<KitApp<GainView>> {
    open_kit(&tremolo::DEF, &tremolo::editor::EDITOR)
}

fn phaser_open() -> Open<KitApp<NotchView>> {
    open_kit(&phaser::DEF, &phaser::editor::EDITOR)
}

fn sweep_open(def: &'static DeviceDef) -> Open<KitApp<SweepView>> {
    let editor = if def.id == "flanger" {
        &chorus::editor::FLANGER_EDITOR
    } else {
        &chorus::editor::CHORUS_EDITOR
    };
    open_kit(def, editor)
}

pub(super) fn all_but_mute_dry(def: &DeviceDef) -> Vec<&'static str> {
    let mut v: Vec<&str> = def
        .params
        .iter()
        .map(|p| p.key)
        .filter(|k| *k != "drymute")
        .collect();
    v.sort();
    v
}

pub(super) fn on_screen<P: Picture>(o: &Open<KitApp<P>>, def: &DeviceDef) -> Vec<&'static str> {
    let mut v: Vec<&str> = o
        .app
        .knobs
        .iter()
        .chain(&o.app.combos)
        .chain(&o.app.switches)
        .map(|b| def.params[b.index].key)
        .collect();
    v.sort();
    v
}

pub(super) fn snapshot<A: EditorApp>(o: &mut Open<A>, name: &str, size: (u32, u32)) {
    let gpu = super::snapshot_gpu();
    let snap = Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D);
    assert_eq!((snap.width, snap.height), (size.0 * 2, size.1 * 2));
    let distinct: std::collections::HashSet<u32> = (0..snap.height)
        .flat_map(|y| (0..snap.width).map(move |x| (x, y)))
        .map(|(x, y)| snap.pixel(x, y))
        .collect();
    println!("{name}: {} distinct colours", distinct.len());
    assert!(distinct.len() > 30, "{name}: a picture, knobs and text");
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        snap.write_ppm(&std::path::Path::new(&dir).join(format!("{name}-editor.ppm")))
            .expect("write the snapshot");
    }
}

#[test]
fn modulation_editors_are_the_cpp_views_size_with_every_parameter_on_screen() {
    let sizes: Vec<(&str, (u32, u32))> = [
        &tremolo::DEF,
        &phaser::DEF,
        &chorus::FLANGER_DEF,
        &chorus::CHORUS_DEF,
    ]
    .iter()
    .map(|d| (d.id, d.editor.unwrap().size()))
    .collect();
    println!("{sizes:?}");
    assert_eq!(
        sizes,
        [
            ("tremolo", (600, 260)),
            ("phaser", (620, 206)),
            ("flanger", (520, 186)),
            ("chorus", (520, 186)),
        ]
    );
    let t = tremolo_open();
    assert_eq!(
        on_screen(&t, &tremolo::DEF),
        all_but_mute_dry(&tremolo::DEF)
    );
    let p = phaser_open();
    assert_eq!(on_screen(&p, &phaser::DEF), all_but_mute_dry(&phaser::DEF));
    let f = sweep_open(&chorus::FLANGER_DEF);
    assert_eq!(
        on_screen(&f, &chorus::FLANGER_DEF),
        all_but_mute_dry(&chorus::FLANGER_DEF)
    );
    let c = sweep_open(&chorus::CHORUS_DEF);
    assert_eq!(
        on_screen(&c, &chorus::CHORUS_DEF),
        all_but_mute_dry(&chorus::CHORUS_DEF)
    );
    // The knob rows centred, cells of 104 (the phaser's six fill 600 / 6 = 100).
    let cells = |o: &Open<KitApp<NotchView>>| {
        let r: Vec<_> = o
            .app
            .knobs
            .iter()
            .map(|k| o.ui.rect(k.id).unwrap())
            .collect();
        (r[1].x - r[0].x, r[0].x, 620.0 - (r[5].x + r[5].w))
    };
    println!("phaser cell, left and right margins: {:?}", cells(&p));
    assert_eq!(cells(&p).0, 100.0);
}

#[test]
fn chorus_and_flanger_sweep_bars_follow_the_delay_on_their_own_scale() {
    for (def, max) in [(&chorus::CHORUS_DEF, 30.0), (&chorus::FLANGER_DEF, 7.5)] {
        let mut o = sweep_open(def);
        let probe = o.app.probe().unwrap();
        assert!(!o.app.poll());
        o.context.feed_meter(chorus::DELAY_SLOT_L, 3.0);
        o.context.feed_meter(chorus::DELAY_SLOT_R, 5.5);
        assert!(o.app.poll(), "a moved delay wakes the window");
        o.frame(Duration::from_millis(16));
        let v = o.ui.widget::<SweepView>(probe.picture).unwrap();
        println!(
            "{}: scale {} ms, bars at {:?}",
            def.id,
            v.max_ms(),
            v.shown()
        );
        assert_eq!((v.max_ms(), v.shown()), (max, [3.0, 5.5]));
    }
}

#[test]
fn phaser_stage_list_sets_the_stages_and_the_picture_counts_the_notches() {
    let mut o = phaser_open();
    let probe = o.app.probe().unwrap();
    let list = probe.top[0];
    o.ui.with_widget::<Combo, _>(list, |c, ctx| {
        c.set_selected(ctx, 1);
        ctx.submit(ComboAction::Selected(1));
    });
    o.frame(Duration::from_millis(16));
    o.context.feed_meter(phaser::SWEEP_SLOT_L, 800.0);
    o.context.feed_meter(phaser::SWEEP_SLOT_R, 1200.0);
    o.frame(Duration::from_millis(16));
    let v = o.ui.widget::<NotchView>(probe.picture).unwrap();
    let n = notches(800.0, 6);
    println!(
        "stages {}; title {:?}; sweep {:?}; notches at 800 Hz {n:?}",
        o.context.value(phaser::STAGES),
        v.title(),
        v.shown()
    );
    assert_eq!(o.context.value(phaser::STAGES), 1.0);
    assert_eq!(v.title(), "3 notches  (L / R)");
    assert_eq!(v.shown(), [800.0, 1200.0]);
    // tan(pi/12), tan(3pi/12) = 1, tan(5pi/12).
    assert!((n[1] - 800.0).abs() < 0.01 && (n[0] - 214.36).abs() < 0.1);
}

#[test]
fn tremolo_sync_turns_the_rate_knob_into_the_period_and_says_when_the_tempo_is_missing() {
    let mut o = tremolo_open();
    let probe = o.app.probe().unwrap();
    let rate = o.app.knob_of(tremolo::RATE).unwrap();
    let div = o.app.combo_of(tremolo::DIV).unwrap();
    let readout = probe.readout.unwrap();
    let state = |o: &Open<KitApp<GainView>>| {
        let k = o.ui.widget::<Knob>(rate).unwrap();
        let r = o.ui.widget::<Readout>(readout).unwrap();
        (
            k.is_enabled(),
            k.shown(),
            o.ui.widget::<Combo>(div).unwrap().is_enabled(),
            r.text().to_string(),
            r.alert(),
        )
    };
    // Synced by default; an eighth at the assumed 120 bpm, which the device says it assumed.
    o.context.feed_meter(tremolo::HZ_SLOT, 4.0);
    o.context.feed_meter(tremolo::TEMPO_KNOWN_SLOT, 0.0);
    o.frame(Duration::from_millis(16));
    let synced = state(&o);
    println!("synced, no tempo: {synced:?}");
    assert_eq!(
        synced,
        (false, "250 ms".into(), true, "no host tempo".into(), true)
    );

    // SYNC off: the knob is the rate again, the note value is not.
    let switch = probe.top[1];
    assert_eq!(o.ui.widget::<Button>(switch).unwrap().label(), "SYNC");
    o.ui.with_widget::<Button, _>(switch, |b, ctx| {
        b.set_on(ctx, false);
        ctx.submit(ToggleAction::Changed(false));
    });
    o.context.feed_meter(tremolo::HZ_SLOT, 5.0);
    o.context.feed_meter(tremolo::TEMPO_KNOWN_SLOT, 1.0);
    o.frame(Duration::from_millis(16));
    let free = state(&o);
    println!("free: {free:?}");
    assert_eq!(o.context.value(tremolo::SYNC), 0.0);
    assert_eq!(
        free,
        (true, "5.00 Hz".into(), false, "5.00 Hz".into(), false)
    );
}

#[test]
fn tremolo_picture_rides_the_phase_and_draws_the_audios_shape() {
    let mut o = tremolo_open();
    let probe = o.app.probe().unwrap();
    o.context.feed_meter(tremolo::PHASE_SLOT, 0.4);
    o.context.feed_meter(tremolo::GAIN_SLOT_L, 0.7);
    o.context.feed_meter(tremolo::GAIN_SLOT_R, 0.9);
    assert!(o.app.poll());
    o.frame(Duration::from_millis(16));
    let v = o.ui.widget::<GainView>(probe.picture).unwrap();
    println!("phase {}, gains {:?}", v.phase(), v.gains());
    assert_eq!((v.phase(), v.gains()), (0.4, [0.7, 0.9]));
    let trace = GainView::trace(zonus_fx::tremolo::Shape::Sine, 0.6, 1.0, 1, 400.0);
    println!(
        "pan, right channel at 0 and 50 px: {:.3}, {:.3}",
        trace[0], trace[50]
    );
    // Half a cycle behind: the right starts at the sine's middle going down.
    assert!((trace[0] - 0.7).abs() < 1e-4 && trace[50] < 0.45);
}

#[test]
fn modulation_editors_render_and_can_be_looked_at() {
    let mut t = tremolo_open();
    t.context.feed_meter(tremolo::HZ_SLOT, 4.0);
    t.context.feed_meter(tremolo::TEMPO_KNOWN_SLOT, 1.0);
    t.context.feed_meter(tremolo::PHASE_SLOT, 0.3);
    t.context.feed_meter(tremolo::GAIN_SLOT_L, 0.55);
    t.context.feed_meter(tremolo::GAIN_SLOT_R, 0.55);
    t.frame(Duration::from_millis(16));
    snapshot(&mut t, "tremolo", (600, 260));

    let mut p = phaser_open();
    p.context.feed_meter(phaser::SWEEP_SLOT_L, 700.0);
    p.context.feed_meter(phaser::SWEEP_SLOT_R, 1100.0);
    p.frame(Duration::from_millis(16));
    snapshot(&mut p, "phaser", (620, 206));

    for def in [&chorus::FLANGER_DEF, &chorus::CHORUS_DEF] {
        let mut o = sweep_open(def);
        o.context.feed_meter(chorus::DELAY_SLOT_L, 4.0);
        o.context.feed_meter(chorus::DELAY_SLOT_R, 6.0);
        o.frame(Duration::from_millis(16));
        snapshot(&mut o, def.id, (520, 186));
    }
}

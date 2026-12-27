//! The editors, driven without a window: the content built into a `Ui`, pointer events into it, the
//! values read off the device's context; and rendered into memory, to look at.

use std::time::{Duration, Instant};

use zonus_device_sdk::EditorContext;
use zonus_devices::fm::{self, editor::FmSixApp, params as p};
use zonus_devices::gain;
use zonus_devices::knob_panel::KnobPanel;
use zonus_ui::{
    Knob, Modifiers, Point, PointerButton, PointerEvent, PointerKind, Size, Ui, WindowKey,
};
use zonus_ui_baseview::EditorApp;
use zonus_ui_wgpu::{Gpu, Snapshot};

// Reuse a single adapter and serialize snapshots. Concurrent headless GPU
// contexts can crash the Linux software Vulkan driver in a test process.
fn snapshot_gpu() -> std::sync::MutexGuard<'static, Gpu> {
    static GPU: std::sync::OnceLock<std::sync::Mutex<Gpu>> = std::sync::OnceLock::new();
    GPU.get_or_init(|| std::sync::Mutex::new(Gpu::headless().expect("a GPU")))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Phase B: the matrix page, dragging a source onto a knob, the rings.
mod matrix;

/// Phase C: the effects chain, moved, placed and chosen.
mod effects;

/// Phase D: the arpeggiator's lane, and the browser's locks.
mod arp;

/// Phase F: the custom algorithm's grid and the morph's pad.
mod depth;

/// The ring modulator's editor.
mod ringmod;

/// Tremolo / Pan, the phaser, the flanger and the chorus.
mod modulation;

/// The bit crusher, the enhancer and dimension.
mod colour;

/// The compressor's editor and mini view.
mod dynamics;

/// Wave 2c: the EQs, the filters, the crossover, the tone match and the vocoder.
mod eq_filters;

/// Wave 2e: the octaver.
mod pitch;

/// Wave 2f: the metering devices.
mod metering;

/// Wave 2f: the surround panner.
mod surround;

/// Wave 2f: the metronome and the arpeggiator.
mod midi;

/// Wave 2d: the delays, the reverbs, the doubler and the resonator.
mod time;

/// Wave 2d, the rest: the reverbs' panels, the shimmer, the doubler and the resonator.
mod time_more;

/// The overview of phase A: the operator cards, the frequency knobs, the browser's fold, the title,
/// the envelopes of all six.
mod overview;

/// Wave 2a's last: the rotary's cabinets and its draggable microphone.
mod rotary;

/// Wave 2g: the amp.
mod amp;

/// Wave 2g: the cab.
mod cab;

/// Wave 2g: the IR player.
mod irplayer;

const SCALE: f32 = 2.0;

struct Open<A: EditorApp> {
    ui: Ui,
    key: WindowKey,
    app: A,
    context: EditorContext,
    now: Instant,
}

fn open_gain() -> Open<zonus_devices::knob_panel::PanelApp> {
    let context = EditorContext::detached(gain::DEF.params);
    let panel = gain::DEF.editor.expect("Gain has an editor");
    let (w, h) = panel.size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = gain_panel().app(context.clone());
    let key = app.build(&mut ui, Size::new(w as f32, h as f32), SCALE);
    app.update(&mut ui, key);
    Open {
        ui,
        key,
        app,
        context,
        now,
    }
}

/// Gain's panel as the concrete type (the definition holds it behind the trait).
fn gain_panel() -> &'static KnobPanel {
    gain::editor()
}

impl<A: EditorApp> Open<A> {
    fn frame(&mut self, later: Duration) {
        self.now += later;
        self.ui.layout(self.key, self.now);
        self.ui.frame(self.key, self.now);
        self.app.update(&mut self.ui, self.key);
    }

    fn pointer(&mut self, kind: PointerKind, at: Point) {
        self.now += Duration::from_millis(16);
        self.ui.pointer_event(
            self.key,
            PointerEvent::new(kind, at, Modifiers::default()),
            self.now,
        );
        self.app.update(&mut self.ui, self.key);
    }

    fn knob_centre(&self) -> Point {
        let root = self.ui.root(self.key).unwrap();
        let knob = self.ui.children(root)[0];
        let r = self.ui.rect(knob).unwrap();
        // The knob's face is in the upper part of its cell, above the read-out.
        Point::new(r.x + r.w / 2.0, r.y + 18.0 + 24.0)
    }
}

#[test]
fn the_panel_is_as_large_as_the_cpp_one() {
    // `KnobPanelView`: one cell 84 wide and 8 of margin, never narrower than 240; 102 high, the
    // Rust knob's 94 and air (the C++ cell's 79 did not hold two rows of it).
    assert_eq!(KnobPanel::panel_size(1), (240, 118));
    assert_eq!(KnobPanel::panel_size(5), (5 * 84 + 16, 118));
    assert_eq!(KnobPanel::panel_size(6), (5 * 84 + 16, 2 * 102 + 16));
    assert_eq!(gain::DEF.editor.unwrap().size(), (240, 118));
}

#[test]
fn the_knob_starts_at_the_devices_value_and_follows_the_hosts() {
    let mut o = open_gain();
    let root = o.ui.root(o.key).unwrap();
    let knob = o.ui.children(root)[0];
    // Unity as a fresh C++ Gain holds it: its trip to the knob position and back, 0.99999994.
    assert_eq!(
        o.ui.widget::<Knob>(knob).map(Knob::value),
        Some(gain::DEF.params[0].default)
    );

    // The host's automation moves the device; the poll says a frame is due; the knob follows.
    o.context.set(0, 4.0);
    assert!(
        o.app.poll(),
        "the device's value is not the one the knob shows"
    );
    o.frame(Duration::from_millis(16));
    assert_eq!(o.ui.widget::<Knob>(knob).map(Knob::value), Some(4.0));
}

#[test]
fn dragging_the_knob_edits_the_device() {
    let mut o = open_gain();
    o.frame(Duration::from_millis(16));
    let from = o.knob_centre();
    o.pointer(PointerKind::Down(PointerButton::Primary), from);
    for step in 1..=10 {
        o.pointer(
            PointerKind::Move,
            Point::new(from.x, from.y - 4.0 * step as f32),
        );
    }
    o.pointer(
        PointerKind::Up(PointerButton::Primary),
        Point::new(from.x, from.y - 40.0),
    );
    let value = o.context.value(0);
    println!("after a drag of 40 px up: gain {value:.4}");
    assert!(
        value > 1.0 && value <= 15.8489,
        "an upward drag boosts: {value}"
    );
}

#[test]
fn the_editor_renders_and_can_be_looked_at() {
    let mut o = open_gain();
    o.frame(Duration::from_millis(16));
    let gpu = snapshot_gpu();
    let snap = Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D);
    assert_eq!((snap.width, snap.height), (480, 236), "240 x 118 at 2x");
    let distinct: std::collections::HashSet<u32> = (0..snap.height)
        .flat_map(|y| (0..snap.width).map(move |x| (x, y)))
        .map(|(x, y)| snap.pixel(x, y))
        .collect();
    println!("{} distinct colours", distinct.len());
    assert!(
        distinct.len() > 8,
        "a knob and its text are drawn, not a flat panel"
    );
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        snap.write_ppm(&std::path::Path::new(&dir).join("gain-editor.ppm"))
            .expect("write the snapshot");
    }
}

// --- FM Six --------------------------------------------------------------------------------------

fn open_fm() -> Open<FmSixApp> {
    let context = EditorContext::detached_for(&fm::device::DEF);
    let (w, h) = fm::device::DEF.editor.expect("FM Six has an editor").size();
    let now = Instant::now();
    let mut ui = Ui::new(now);
    let mut app = FmSixApp::new(context.clone());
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

fn centre<A: EditorApp>(o: &Open<A>, id: zonus_ui::WidgetId) -> Point {
    let r = o.ui.rect(id).unwrap();
    Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// A press and release at `at`.
fn click<A: EditorApp>(o: &mut Open<A>, at: Point) {
    o.pointer(PointerKind::Down(PointerButton::Primary), at);
    o.pointer(PointerKind::Up(PointerButton::Primary), at);
    o.frame(Duration::from_millis(16));
}

fn click_on<A: EditorApp>(o: &mut Open<A>, id: zonus_ui::WidgetId) {
    let at = centre(o, id);
    click(o, at);
}

/// A drag from `from` to `to` in ten steps.
fn drag<A: EditorApp>(o: &mut Open<A>, from: Point, to: Point) {
    o.pointer(PointerKind::Down(PointerButton::Primary), from);
    for step in 1..=10 {
        let t = step as f32 / 10.0;
        o.pointer(
            PointerKind::Move,
            Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
        );
    }
    o.pointer(PointerKind::Up(PointerButton::Primary), to);
    o.frame(Duration::from_millis(16));
}

/// The push button labelled `label`.
fn button<A: EditorApp>(o: &Open<A>, label: &str) -> zonus_ui::WidgetId {
    o.ui.paint_order(o.key)
        .into_iter()
        .find(|id| {
            o.ui.widget::<zonus_ui::Button>(*id)
                .is_some_and(|b| b.label() == label)
        })
        .unwrap_or_else(|| panic!("a button {label:?}"))
}

/// The switch labelled `label`.
fn switch<A: EditorApp>(o: &Open<A>, label: &str) -> zonus_ui::WidgetId {
    o.ui.paint_order(o.key)
        .into_iter()
        .find(|id| {
            o.ui.widget::<zonus_ui::Toggle>(*id)
                .is_some_and(|t| t.label() == label)
        })
        .unwrap_or_else(|| panic!("a switch {label:?}"))
}

fn value(o: &Open<FmSixApp>, key: &str) -> f64 {
    o.context.value(o.context.index_of(key).unwrap())
}

#[test]
fn fm_six_editor_is_the_size_it_asks_for() {
    assert_eq!(fm::device::DEF.editor.unwrap().size(), (1180, 850));
}

#[test]
fn fm_six_editor_renders_and_can_be_looked_at() {
    let mut o = open_fm();
    // A patch with something to look at: algorithm 5, several operators sounding, an envelope, a filter.
    for (key, v) in [
        ("algo", 5.0),
        ("op2level", 80.0),
        ("op3level", 99.0),
        ("op1r2", 55.0),
        ("op1l2", 70.0),
        ("op1l3", 40.0),
        ("fltmode", 1.0),
        ("reverbmix", 0.3),
    ] {
        o.context.set(o.context.index_of(key).unwrap(), v);
    }
    o.frame(Duration::from_millis(16));
    let gpu = snapshot_gpu();
    let snap = Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D);
    assert_eq!((snap.width, snap.height), (2360, 1700), "1180 x 850 at 2x");
    let distinct: std::collections::HashSet<u32> = (0..snap.height)
        .step_by(4)
        .flat_map(|y| (0..snap.width).step_by(4).map(move |x| (x, y)))
        .map(|(x, y)| snap.pixel(x, y))
        .collect();
    println!("{} distinct colours", distinct.len());
    assert!(distinct.len() > 60);
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        snap.write_ppm(&std::path::Path::new(&dir).join("fmsix-editor.ppm"))
            .expect("write the snapshot");
    }
}

#[test]
fn fm_six_algorithm_boxes_choose_the_operator_the_knobs_edit() {
    let mut o = open_fm();
    o.context.set(p::op(2, p::LEVEL), 33.0);
    o.frame(Duration::from_millis(16));
    let probe = o.app.probe().unwrap();
    let r = o.ui.rect(probe.diagram).unwrap();
    let local =
        o.ui.widget::<fm::widgets::AlgorithmView>(probe.diagram)
            .unwrap()
            .box_for(2, Size::new(r.w, r.h));
    click(
        &mut o,
        Point::new(r.x + local.x + local.w / 2.0, r.y + local.y + local.h / 2.0),
    );
    let probe = o.app.probe().unwrap();
    assert_eq!(probe.selected_operator, 2, "operator 3 is chosen");
    assert_eq!(
        o.ui.widget::<Knob>(probe.operator_knobs[0])
            .and_then(zonus_ui::Widget::tooltip)
            .as_deref(),
        Some("OP3 Level"),
        "the tooltip names the chosen operator's parameter"
    );
    assert_eq!(
        o.ui.widget::<Knob>(probe.operator_knobs[0])
            .map(Knob::value),
        Some(33.0),
        "the LEVEL knob shows operator 3's level"
    );
}

#[test]
fn fm_six_knob_drag_edits_the_chosen_operators_parameter() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    let r = o.ui.rect(probe.operator_knobs[0]).unwrap();
    let from = Point::new(r.x + r.w / 2.0, r.y + 42.0);
    drag(&mut o, from, Point::new(from.x, from.y + 60.0));
    let level = o.context.value(p::op(0, p::LEVEL));
    println!("OP1 level after a drag of 60 px down: {level}");
    assert!(
        level < 99.0 && level.fract() == 0.0,
        "the level fell and is a whole number: {level}"
    );
}

#[test]
fn fm_six_envelope_points_can_be_dragged() {
    let mut o = open_fm();
    // An envelope whose four points are apart, so each can be taken.
    for (n, (rate, level)) in [(80.0, 99.0), (60.0, 70.0), (45.0, 50.0), (50.0, 0.0)]
        .into_iter()
        .enumerate()
    {
        o.context.set(p::op(0, p::EG + 2 * n), rate);
        o.context.set(p::op(0, p::EG + 2 * n + 1), level);
    }
    o.frame(Duration::from_millis(16));
    let probe = o.app.probe().unwrap();
    let values: Vec<f64> = (0..p::COUNT).map(|i| o.context.value(i)).collect();
    let cfg = fm::device::build_config(&values);
    let op = &cfg.op[0];
    let speed = fm::envelope::rate_scaling_factor(60, op.rate_scaling);
    let frame = fm::envelope_edit::Frame {
        span_seconds: fm::envelope::envelope_span_seconds(&op.eg, speed) / 0.66,
        speed,
        ceiling: fm::voice::Voice::ceiling_for(op, 60, 127),
        release_at: 0.66,
    };
    let pts = fm::envelope_edit::points(&op.eg, &frame);
    let r = o.ui.rect(probe.envelope).unwrap();
    // The picture's plot area is inset by (14, 20) with a margin of 14 and 40 around it.
    let at = |pt: &fm::envelope_edit::Point| {
        Point::new(
            r.x + 14.0 + (r.w - 28.0) * pt.x,
            r.y + 20.0 + (r.h - 40.0) * (1.0 - pt.loud),
        )
    };
    let before = (value(&o, "op1r2"), value(&o, "op1l2"));
    // Stage 2's point: drag it right (a slower segment) and down (a lower level).
    let from = at(&pts[1]);
    drag(&mut o, from, Point::new(from.x + 50.0, from.y + 25.0));
    let after = (value(&o, "op1r2"), value(&o, "op1l2"));
    println!("R2/L2 {before:?} -> {after:?}");
    assert!(after.0 < before.0, "dragged right: slower");
    assert!(after.1 < before.1, "dragged down: quieter");
}

#[test]
fn fm_six_macros_are_parameters_the_knobs_set() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    assert_eq!(probe.macro_knobs.len(), 4);
    let first = probe.macro_knobs[0];
    let r = o.ui.rect(first).unwrap();
    let from = Point::new(r.x + r.w / 2.0, r.y + 42.0);
    drag(&mut o, from, Point::new(from.x, from.y - 80.0));
    let m1 = value(&o, "macro1");
    println!("macro 1 after a drag up: {m1}");
    assert!(
        m1 > 0.2,
        "the knob moves the parameter, which stays where it was put"
    );
    o.frame(Duration::from_millis(16));
    let shown = o.ui.widget::<Knob>(first).map(Knob::value).unwrap();
    assert!(
        (shown - m1).abs() < 1e-6,
        "the knob shows what the device holds: {shown}"
    );
}

#[test]
fn fm_six_browser_steps_through_the_factory_bank_and_applies_a_preset() {
    let mut o = open_fm();
    let first = o.context.factory_presets();
    assert!(first.len() >= 32);
    let next = button(&o, ">");
    click_on(&mut o, next);
    // The first preset applied is the bank's first; a sparse preset sets its keys over the defaults.
    let want = &first[0];
    for (k, v) in want.values.iter().take(6) {
        assert_eq!(
            value(&o, k),
            o.context.params()[o.context.index_of(k).unwrap()].sanitise(*v),
            "{k} of {:?}",
            want.name
        );
    }
    let again = button(&o, ">");
    click_on(&mut o, again);
    let second = &first[1];
    assert!(
        second.values.iter().any(|(k, v)| value(&o, k)
            == o.context.params()[o.context.index_of(k).unwrap()].sanitise(*v)),
        "the second preset is in"
    );
    // Init puts everything back to its default.
    let init = button(&o, "Init");
    click_on(&mut o, init);
    assert!(
        o.context
            .params()
            .iter()
            .enumerate()
            .all(|(i, s)| o.context.value(i) == s.sanitise(s.default))
    );
}

#[test]
fn fm_six_saves_and_deletes_a_user_preset() {
    let root = std::env::temp_dir().join(format!("zonus-editor-user-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // SAFETY: this test is the only one here that reads the user folder.
    unsafe { std::env::set_var("ZONUS_USER_PRESET_ROOT", &root) };
    let mut o = open_fm();
    o.context.set(p::ALGO, 9.0);
    let probe = o.app.probe().unwrap();
    o.ui.with_widget::<zonus_ui::TextField, _>(probe.name_field, |f, ctx| {
        f.set_text(ctx, "Bell for the test")
    });
    let save = button(&o, "Save");
    click_on(&mut o, save);
    let saved = o.context.user_presets();
    println!(
        "user presets after Save: {:?}",
        saved.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    assert_eq!(saved.len(), 1);
    assert!(
        saved[0]
            .values
            .iter()
            .any(|(k, v)| k == "algo" && *v == 9.0)
    );
    let del = button(&o, "Delete");
    click_on(&mut o, del);
    assert!(
        o.context.user_presets().is_empty(),
        "the saved preset is deleted (it was the current one)"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The middle of operator `op`'s card, or of its mute or solo.
fn on_card(o: &Open<FmSixApp>, op: usize, what: Option<bool>) -> Point {
    let cards = o.app.probe().unwrap().cards;
    let r = o.ui.rect(cards).unwrap();
    let size = Size::new(r.w, r.h);
    let local = match what {
        None => fm::cards::OperatorCards::card_for(op, size),
        Some(solo) => fm::cards::OperatorCards::toggle_for(op, solo, size),
    };
    Point::new(r.x + local.x + local.w / 2.0, r.y + local.y + local.h - 4.0)
}

fn mutes(o: &Open<FmSixApp>) -> Vec<f64> {
    (0..6)
        .map(|n| value(o, &format!("op{}mute", n + 1)))
        .collect()
}

#[test]
fn fm_six_mutes_solos_copies_and_pastes_an_operator() {
    let mut o = open_fm();
    let m = on_card(&o, 2, Some(false));
    click(&mut o, m);
    assert_eq!(
        mutes(&o),
        [0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        "M on card 3 mutes operator 3"
    );
    click(&mut o, m);
    assert_eq!(mutes(&o), [0.0; 6]);
    assert_eq!(
        o.app.probe().unwrap().selected_operator,
        0,
        "a mute does not choose the operator"
    );

    let s = on_card(&o, 1, Some(true));
    click(&mut o, s);
    assert_eq!(
        mutes(&o),
        [1.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        "S on card 2 leaves only operator 2 sounding"
    );
    let s5 = on_card(&o, 4, Some(true));
    click(&mut o, s5);
    assert_eq!(
        mutes(&o),
        [1.0, 1.0, 1.0, 1.0, 0.0, 1.0],
        "another card's S moves the solo"
    );
    click(&mut o, s5);
    assert_eq!(
        mutes(&o),
        [0.0; 6],
        "and pressed again puts the mutes back as they were"
    );

    o.context.set(p::op(0, p::COARSE), 7.0);
    o.context.set(p::op(0, p::FINE), 12.0);
    o.frame(Duration::from_millis(16));
    let copy = button(&o, "Copy");
    click_on(&mut o, copy);
    // Choose operator 4 and paste onto it.
    let probe = o.app.probe().unwrap();
    let r = o.ui.rect(probe.diagram).unwrap();
    let local =
        o.ui.widget::<fm::widgets::AlgorithmView>(probe.diagram)
            .unwrap()
            .box_for(3, Size::new(r.w, r.h));
    click(
        &mut o,
        Point::new(r.x + local.x + local.w / 2.0, r.y + local.y + local.h / 2.0),
    );
    let paste = button(&o, "Paste");
    click_on(&mut o, paste);
    assert_eq!(
        (value(&o, "op4coarse"), value(&o, "op4fine")),
        (7.0, 12.0),
        "operator 4 has operator 1's ratio now"
    );
}

#[test]
fn fm_six_tabs_show_their_own_pages() {
    let mut o = open_fm();
    let tabs =
        o.ui.paint_order(o.key)
            .into_iter()
            .find(|id| o.ui.widget::<zonus_ui::Tabs>(*id).is_some())
            .expect("the tab strip");
    let gpu = snapshot_gpu();
    // The strip holds the tabs as children, in order.
    let strip = o.ui.children(tabs)[0];
    let buttons: Vec<_> = o.ui.children(strip).to_vec();
    assert!(
        buttons.len() >= 7,
        "seven tabs ({} children)",
        buttons.len()
    );
    let mut chosen = Vec::new();
    for (n, name) in [
        "operator",
        "modulation",
        "filter",
        "effects",
        "play",
        "matrix",
        "arp",
        "morph",
    ]
    .into_iter()
    .enumerate()
    {
        click_on(&mut o, buttons[n]);
        chosen.push(o.app.probe().unwrap().tab);
        let snap = Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D);
        if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
            snap.write_ppm(&std::path::Path::new(&dir).join(format!("fmsix-{name}.ppm")))
                .unwrap();
        }
    }
    println!("tabs chosen by the clicks: {chosen:?}");
    assert_eq!(chosen, [0, 1, 2, 3, 4, 5, 6, 7]);
}

fn press(o: &mut Open<FmSixApp>, named: zonus_ui::NamedKey, shift: bool) {
    let modifiers = zonus_ui::Modifiers {
        shift,
        ..Default::default()
    };
    let e = zonus_ui::KeyEvent::press(zonus_ui::Key::Named(named), modifiers);
    o.ui.key_event(o.key, e, o.now);
    o.frame(Duration::from_millis(16));
}

#[test]
fn fm_six_knobs_explain_themselves_and_the_keyboard_reaches_the_diagram_and_the_envelope() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    // A tooltip names the parameter the short caption abbreviates.
    let knob = o.ui.widget::<Knob>(probe.operator_knobs[0]).unwrap();
    let tip = zonus_ui::Widget::tooltip(knob).expect("a knob has a tooltip");
    println!("tooltip: {tip:?}");
    assert!(tip.contains("OP1") || tip.contains("OP"), "{tip}");

    // The envelope of operator 1: right picks the second point, down lowers its level (one drag, so
    // one undo step), shift and an arrow moves it in time.
    let probe = o.app.probe().unwrap();
    o.ui.focus(probe.envelope);
    let (r2, l2) = (value(&o, "op1r2"), value(&o, "op1l2"));
    press(&mut o, zonus_ui::NamedKey::ArrowRight, false);
    press(&mut o, zonus_ui::NamedKey::ArrowDown, false);
    println!("op1 l2 {l2} -> {}", value(&o, "op1l2"));
    assert!(value(&o, "op1l2") < l2, "down lowers the point's level");
    let r2_after = value(&o, "op1r2");
    press(&mut o, zonus_ui::NamedKey::ArrowRight, true);
    println!("op1 r2 {r2} -> {}", value(&o, "op1r2"));
    assert!(
        value(&o, "op1r2") < r2_after,
        "shift and right makes the stage longer"
    );

    // The arrows walk along the operators of the diagram.
    o.ui.focus(probe.diagram);
    press(&mut o, zonus_ui::NamedKey::ArrowRight, false);
    assert_eq!(o.app.probe().unwrap().selected_operator, 1);
    press(&mut o, zonus_ui::NamedKey::ArrowLeft, false);
    press(&mut o, zonus_ui::NamedKey::ArrowLeft, false);
    assert_eq!(
        o.app.probe().unwrap().selected_operator,
        5,
        "and wrap round"
    );
}

// --- the audit: every parameter reachable, the pictures live -------------------------------------

#[test]
fn fm_six_every_parameter_has_a_control_in_the_editor() {
    let o = open_fm();
    let on = o.app.probe().unwrap().params_on_screen;
    let missing: Vec<&str> = (0..p::COUNT)
        .filter(|i| on.binary_search(i).is_err())
        .map(|i| p::PARAMS[i].key)
        .collect();
    println!("{} of {} parameters on screen", on.len(), p::COUNT);
    assert!(missing.is_empty(), "no control for {missing:?}");
}

#[test]
fn fm_six_all_operators_attack_and_release_knobs_edit_their_parameters_and_redraw_the_envelope() {
    let mut o = open_fm();
    // A slow attack and release, so a stretch shows.
    o.context.set(p::op(0, p::EG), 50.0);
    o.context.set(p::op(0, p::EG + 6), 50.0);
    o.frame(Duration::from_millis(16));
    let probe = o.app.probe().unwrap();
    let knob_for = |o: &Open<FmSixApp>, key: &str| {
        let index = o.context.index_of(key).unwrap();
        probe.tab_controls[0]
            .iter()
            .copied()
            .find(|id| {
                o.ui.widget::<Knob>(*id)
                    .and_then(zonus_ui::Widget::tooltip)
                    .is_some_and(|t| t == p::PARAMS[index].name)
            })
            .unwrap_or_else(|| panic!("a knob for {key}"))
    };
    let handles = |o: &Open<FmSixApp>| {
        o.ui.widget::<fm::widgets::EnvelopeView>(probe.envelope)
            .unwrap()
            .shown()
            .1
            .to_vec()
    };
    let before = handles(&o);
    for (key, up) in [("egattack", true), ("egrelease", false)] {
        let id = knob_for(&o, key);
        let r = o.ui.rect(id).unwrap();
        let from = Point::new(r.x + r.w / 2.0, r.y + 42.0);
        // Pressed and moved, not let go yet: the device has the value, the picture follows now.
        o.pointer(PointerKind::Down(PointerButton::Primary), from);
        let to_y = if up { from.y - 50.0 } else { from.y + 50.0 };
        for step in 1..=10 {
            let y = from.y + (to_y - from.y) * step as f32 / 10.0;
            o.pointer(PointerKind::Move, Point::new(from.x, y));
        }
        let mid_drag = handles(&o);
        let v = value(&o, key);
        println!("{key} during the drag: {v:.2}; points {mid_drag:?}");
        assert!(if up { v > 1.0 } else { v < 1.0 }, "{key} moved: {v}");
        assert_ne!(mid_drag, before, "the envelope is redrawn during the drag");
        o.pointer(
            PointerKind::Up(PointerButton::Primary),
            Point::new(from.x, to_y),
        );
        o.frame(Duration::from_millis(16));
    }
    let after = handles(&o);
    // A longer attack: the first point later in the picture relative to the second.
    println!("points before {before:?}\n       after  {after:?}");
    assert!(after[0].0 > before[0].0, "the attack ends later");
}

#[test]
fn fm_six_scope_shows_what_the_device_plays_and_says_silent_when_it_stops() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    let scope = |o: &Open<FmSixApp>| {
        let w = o.ui.widget::<fm::scope::ScopeView>(probe.scope).unwrap();
        (w.wave().to_vec(), w.title().to_string())
    };
    assert_eq!(scope(&o).1, "OUTPUT   silent", "nothing played yet");
    assert!(!o.app.poll(), "nothing new to draw");

    // A 440 Hz tone at half scale arrives from the audio thread.
    let tone: Vec<f32> = (0..4096)
        .map(|i| 0.5 * (i as f32 * 440.0 / 48_000.0 * std::f32::consts::TAU).sin())
        .collect();
    o.context
        .feed_output(&[tone.clone(), tone.clone()], tone.len(), 48_000.0);
    assert!(o.app.poll(), "the poll sees the new output");
    o.frame(Duration::from_millis(16));
    let (wave, title) = scope(&o);
    println!("{title}; {} frames shown", wave.len());
    assert_eq!(wave.len(), fm::scope::SHOWN_FRAMES);
    assert!(title.contains("-6.0 dBFS"), "{title}");
    assert!(
        wave[0] >= 0.0 && wave[1] > wave[0],
        "held on a rising crossing"
    );

    let silence = vec![0.0f32; 4096];
    o.context
        .feed_output(&[silence.clone(), silence], 4096, 48_000.0);
    o.frame(Duration::from_millis(16));
    assert_eq!(scope(&o).1, "OUTPUT   silent");
}

#[test]
fn fm_six_a_choice_lights_the_segment_clicked() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    // The Filter page's mode row, LP12 then Off then LP12 (the person's report was on a row like it:
    // it did not switch).
    let tabs =
        o.ui.paint_order(o.key)
            .into_iter()
            .find(|id| o.ui.widget::<zonus_ui::Tabs>(*id).is_some())
            .unwrap();
    let strip = o.ui.children(tabs)[0];
    let filter = o.ui.children(strip)[2];
    click_on(&mut o, filter);
    let seg = probe.tab_controls[2]
        .iter()
        .copied()
        .find(|id| o.ui.widget::<fm::widgets::Segments>(*id).is_some())
        .expect("FILTER");
    let r = o.ui.rect(seg).unwrap();
    for (n, want) in [(1usize, 1usize), (0, 0), (1, 1)] {
        click(
            &mut o,
            Point::new(r.x + r.w * (n as f32 + 0.5) / 5.0, r.y + r.h * 0.72),
        );
        let lit =
            o.ui.widget::<fm::widgets::Segments>(seg)
                .unwrap()
                .selected();
        println!(
            "clicked segment {n}: fltmode {}, lit {lit}",
            value(&o, "fltmode")
        );
        assert_eq!(value(&o, "fltmode"), want as f64);
        assert_eq!(lit, want, "the row lights what was chosen");
    }
}

#[test]
fn fm_six_dragging_an_envelope_point_leaves_the_others_where_they_are() {
    let mut o = open_fm();
    for (n, (rate, level)) in [(80.0, 99.0), (60.0, 70.0), (45.0, 50.0), (50.0, 0.0)]
        .into_iter()
        .enumerate()
    {
        o.context.set(p::op(0, p::EG + 2 * n), rate);
        o.context.set(p::op(0, p::EG + 2 * n + 1), level);
    }
    o.frame(Duration::from_millis(16));
    let probe = o.app.probe().unwrap();
    let handles = |o: &Open<FmSixApp>| {
        o.ui.widget::<fm::widgets::EnvelopeView>(probe.envelope)
            .unwrap()
            .shown()
            .1
            .to_vec()
    };
    let r = o.ui.rect(probe.envelope).unwrap();
    let at = |h: (f32, f32)| {
        Point::new(
            r.x + 14.0 + (r.w - 28.0) * h.0,
            r.y + 20.0 + (r.h - 40.0) * (1.0 - h.1),
        )
    };
    let before = handles(&o);
    assert!(
        before.iter().all(|h| h.0 <= 1.0),
        "every point is in the picture: {before:?}"
    );
    // Point 2: left a little and down.
    let from = at(before[1]);
    let to = Point::new(from.x - 12.0, from.y + 20.0);
    o.pointer(PointerKind::Down(PointerButton::Primary), from);
    for step in 1..=10 {
        let f = step as f32 / 10.0;
        o.pointer(
            PointerKind::Move,
            Point::new(from.x + (to.x - from.x) * f, from.y + (to.y - from.y) * f),
        );
        o.frame(Duration::from_millis(16));
        let now = handles(&o);
        for other in [0, 2, 3] {
            assert!(
                (now[other].0 - before[other].0).abs() < 0.02
                    && (now[other].1 - before[other].1).abs() < 1e-4,
                "during the drag point {} moved: {:?} -> {:?}",
                other + 1,
                before[other],
                now[other]
            );
        }
    }
    o.pointer(PointerKind::Up(PointerButton::Primary), to);
    o.frame(Duration::from_millis(16));
    let after = handles(&o);
    println!("before {before:?}\nafter  {after:?}");
    assert!(after[1].1 < before[1].1, "the dragged point went down");
    for other in [0, 2, 3] {
        assert!(
            (after[other].0 - before[other].0).abs() < 0.02,
            "after the drag point {} moved: {:?} -> {:?}",
            other + 1,
            before[other],
            after[other]
        );
    }
}

/// A bank file chosen in the import dialog lands in the browser as it did with the blocking
/// dialog: the dialog's answer goes through `import_bank_file`, which a test can call with a file.
#[test]
fn fm_six_imports_a_dx7_bank_file() {
    use zonus_devices::fm::sysex;
    let mut o = open_fm();
    let mut dump = vec![0xf0, 0x43, 0x00, 0x09, 0x20, 0x00];
    let voice = sysex::unpack_voice(&[0u8; sysex::VOICE_BYTES]);
    for _ in 0..sysex::NUM_VOICES {
        let mut b = [0u8; sysex::VOICE_BYTES];
        sysex::pack_voice(&voice, &mut b);
        dump.extend_from_slice(&b);
    }
    dump.push(sysex::checksum_of(&dump[6..]));
    dump.push(0xf7);
    let dir = std::env::temp_dir().join(format!("zonus-fm-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bank.syx");
    std::fs::write(&path, &dump).unwrap();
    o.app.import_bank_file(&mut o.ui, &path);
    o.frame(Duration::from_millis(16));
    println!("status after the import: {:?}", o.app.status());
    assert_eq!(o.app.status(), "bank.syx: 32 voices");
    o.app.import_bank_file(&mut o.ui, &dir.join("missing.syx"));
    println!("a file that is not there: {:?}", o.app.status());
    assert!(o.app.status().contains("could not read missing.syx"));
    std::fs::remove_dir_all(&dir).ok();
}

/// Inside Zonus the editor wears the host's theme and follows its changes; the poll wakes the window
/// for one.
#[test]
fn the_editor_wears_the_hosts_theme_and_follows_it() {
    let mut o = open_gain();
    println!("with no host theme: {:?}", o.ui.theme().name);
    // Outside Zonus: the person's own choice (Dark unless they saved another on this machine).
    assert_eq!(o.ui.theme().name, zonus_device_ui::theme::own_choice());
    o.context
        .feed_host_theme(zonus_theme::built_in("Light").unwrap());
    assert!(o.app.poll(), "a new host theme wakes the window");
    o.frame(Duration::from_millis(16));
    println!("after the host's Light: {:?}", o.ui.theme().name);
    assert_eq!(o.ui.theme().name, "Light");
    assert!(!o.app.poll(), "nothing more to wear");
    o.context
        .feed_host_theme(zonus_theme::built_in("High Contrast").unwrap());
    o.frame(Duration::from_millis(16));
    assert_eq!(o.ui.theme().name, "High Contrast");
}

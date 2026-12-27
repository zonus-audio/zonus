//! The editors of wave 2d without a window: the delays here (the delay, the multitap, the plex
//! delay), the reverbs, the shimmer, the doubler and the resonator in `time_more`. Each the C++
//! view's size, every parameter reachable on screen, the pictures' gestures editing the device as
//! the C++ view's mouse handlers do; and snapshots.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::*;
use zonus_device_sdk::DeviceDef;
use zonus_devices::delay::editor::{Handle, PatternView};
use zonus_devices::editor_kit::{KitApp, Picture};
use zonus_devices::multitap::editor::TapsView;
use zonus_devices::{delay, doubler, multitap, plate, plexdelay, resonator, reverb, shimmer};

#[test]
fn wave_2d_editors_are_the_cpp_views_sizes() {
    let s: Vec<(&str, (u32, u32))> = [
        &delay::DEF,
        &multitap::DEF,
        &plexdelay::DEF,
        &reverb::DEF,
        &plate::DEF,
        &shimmer::DEF,
        &doubler::DEF,
        &resonator::DEF,
    ]
    .iter()
    .map(|d: &&DeviceDef| (d.id, d.editor.unwrap().size()))
    .collect();
    println!("{s:?}");
    assert_eq!(
        s,
        [
            ("delay", (580, 330)),
            ("multitap", (760, 408)),
            ("plexdelay", (700, 470)),
            // `KnobPanelView`: five knobs a row of 84, 8 of margin; rows of 102 (79 in C++, the
            // Rust knob is taller).
            ("reverb", (5 * 84 + 16, 102 + 16)),
            // Ten knobs: two rows.
            ("plate", (5 * 84 + 16, 2 * 102 + 16)),
            // 286 in C++: the knob rows are taller, the ladder keeps its height.
            ("shimmer", (620, 332)),
            ("doubler", (580, 316)),
            ("resonator", (700, 400)),
        ]
    );
}

// --- shared helpers -----------------------------------------------------------------------------

/// Every widget of the window inside it: nothing laid out off the edge.
pub(super) fn all_inside<A: EditorApp>(o: &Open<A>, name: &str, size: (u32, u32)) {
    let (w, h) = (size.0 as f32 + 0.5, size.1 as f32 + 0.5);
    for id in o.ui.paint_order(o.key) {
        let Some(r) = o.ui.rect(id) else { continue };
        assert!(
            r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w && r.y + r.h <= h,
            "{name}: a widget at {r:?} leaves the {size:?} window"
        );
    }
}

/// The picture's rect and size.
pub(super) fn picture_rect<P: Picture>(o: &Open<KitApp<P>>) -> (zonus_ui::Rect, Size) {
    let r = o.ui.rect(o.app.probe().unwrap().picture).unwrap();
    (r, Size::new(r.w, r.h))
}

/// A press and release at `at` with the platform's command modifier (and Ctrl, which the C++ took
/// as well).
pub(super) fn cmd_click<A: EditorApp>(o: &mut Open<A>, at: Point) {
    let m = Modifiers {
        meta: true,
        ctrl: true,
        ..Modifiers::default()
    };
    for kind in [
        PointerKind::Down(PointerButton::Primary),
        PointerKind::Up(PointerButton::Primary),
    ] {
        o.now += Duration::from_millis(16);
        o.ui.pointer_event(o.key, PointerEvent::new(kind, at, m), o.now);
        o.app.update(&mut o.ui, o.key);
    }
    o.frame(Duration::from_millis(16));
}

pub(super) fn key_value<A: EditorApp>(o: &Open<A>, key: &str) -> f64 {
    o.context.value(o.context.index_of(key).unwrap())
}

// --- the delay ----------------------------------------------------------------------------------

fn open_delay() -> Open<KitApp<PatternView>> {
    open_kit(&delay::DEF, &delay::editor::EDITOR)
}

#[test]
fn delay_multitap_and_plex_delay_put_every_parameter_on_screen() {
    let d = open_delay();
    assert_eq!(on_screen(&d, &delay::DEF), all_but_mute_dry(&delay::DEF));
    all_inside(&d, "delay", (580, 330));
    let p = open_kit(&plexdelay::DEF, &plexdelay::editor::EDITOR);
    assert_eq!(
        on_screen(&p, &plexdelay::DEF),
        all_but_mute_dry(&plexdelay::DEF)
    );
    all_inside(&p, "plexdelay", (700, 470));
    // The multitap's first three knobs belong to the chosen tap (tap 1 when opened): the rest of
    // each tap is reached through the picture (`multitap_*` below).
    let m = open_kit(&multitap::DEF, &multitap::editor::EDITOR);
    all_inside(&m, "multitap", (760, 408));
    let globals: Vec<&str> = all_but_mute_dry(&multitap::DEF)
        .into_iter()
        .filter(|k| !k.starts_with('t') || *k == "time")
        .collect();
    let mut shown = on_screen(&m, &multitap::DEF);
    println!("multitap on screen: {shown:?}");
    shown.retain(|k| !["t1pos", "t1lvl", "t1pan"].contains(k));
    assert_eq!(shown, globals);
}

#[test]
fn delay_handles_drag_the_time_and_the_feedback_as_the_cpp_view() {
    let mut o = open_delay();
    o.context.set(delay::FEEDBACK, 0.4);
    o.context.set(delay::MIX, 0.5);
    o.frame(Duration::from_millis(16));
    let (r, size) = picture_rect(&o);
    let interior_h = size.h - 4.0;

    // The second bar's height against the first is the feedback: |y - centre| / half / mix.
    let at =
        o.ui.widget::<PatternView>(o.app.probe().unwrap().picture)
            .unwrap()
            .handle_pos(size, Handle::Feedback);
    let from = Point::new(r.x + at.x, r.y + at.y);
    let to_y = 2.0 + interior_h / 2.0 - interior_h / 2.0 * 0.5 * 0.3;
    drag(&mut o, from, Point::new(from.x, r.y + to_y));
    let fb = o.context.value(delay::FEEDBACK);
    println!(
        "feedback handle from {:.1} to y {:.1}: feedback {fb:.4} (want 0.3)",
        at.y, to_y
    );
    assert!((fb - 0.3).abs() < 0.002);
    // Dragged past the top: the C++ caps it at 0.95.
    let at =
        o.ui.widget::<PatternView>(o.app.probe().unwrap().picture)
            .unwrap()
            .handle_pos(size, Handle::Feedback);
    drag(
        &mut o,
        Point::new(r.x + at.x, r.y + at.y),
        Point::new(r.x + at.x, r.y + 1.0),
    );
    let fb = o.context.value(delay::FEEDBACK);
    println!("feedback handle to the top: {fb:.4}");
    assert!((fb - 0.95).abs() < 1e-6);

    // The first repeat sideways is the time (C++ `timeAxis().toValue`); the feedback stays. The
    // axis spans the audible repeats, so it scales with the time and the handle sits at the same x
    // whatever the time: each move multiplies the time by x / handle x, in the C++ as here. One
    // move of 10 px, then.
    o.context.set(delay::FEEDBACK, 0.4);
    o.frame(Duration::from_millis(16));
    let before = o.context.value(delay::TIME);
    let at =
        o.ui.widget::<PatternView>(o.app.probe().unwrap().picture)
            .unwrap()
            .handle_pos(size, Handle::Time);
    let from = Point::new(r.x + at.x, r.y + at.y);
    let to = Point::new(from.x + 10.0, from.y);
    o.pointer(PointerKind::Down(PointerButton::Primary), from);
    o.pointer(PointerKind::Move, to);
    o.pointer(PointerKind::Up(PointerButton::Primary), to);
    o.frame(Duration::from_millis(16));
    let after = o.context.value(delay::TIME);
    let want = before * f64::from((at.x + 10.0 - 2.0) / (at.x - 2.0));
    let moved =
        o.ui.widget::<PatternView>(o.app.probe().unwrap().picture)
            .unwrap()
            .handle_pos(size, Handle::Time);
    println!(
        "time handle at x {:.1} moved 10 px right: {before:.1} -> {after:.2} ms (want {want:.2}); \
         the handle now at x {:.1}; feedback {:.3}",
        at.x,
        moved.x,
        o.context.value(delay::FEEDBACK)
    );
    assert!((after - want).abs() < 0.2);
    assert!((moved.x - at.x).abs() < 0.01);
    assert!((o.context.value(delay::FEEDBACK) - 0.4).abs() < 1e-6);

    // Synced, the tempo owns the time: its handle is gone and a press there does nothing.
    o.context.set(delay::SYNC, 1.0);
    o.frame(Duration::from_millis(16));
    let at =
        o.ui.widget::<PatternView>(o.app.probe().unwrap().picture)
            .unwrap()
            .handle_pos(size, Handle::Time);
    let from = Point::new(r.x + at.x, r.y + at.y);
    drag(&mut o, from, Point::new(from.x + 60.0, from.y));
    assert_eq!(
        o.context.value(delay::TIME),
        after,
        "synced: no time handle"
    );
}

#[test]
fn delay_sync_disables_the_time_knob_and_enables_the_note_value() {
    let mut o = open_delay();
    let state = |o: &Open<KitApp<PatternView>>| {
        let k =
            o.ui.widget::<Knob>(o.app.knob_of(delay::TIME).unwrap())
                .unwrap();
        let c =
            o.ui.widget::<zonus_ui::Combo>(o.app.combo_of(delay::DIV).unwrap())
                .unwrap();
        (k.is_enabled(), c.is_enabled())
    };
    let free = state(&o);
    let sync = button(&o, "SYNC");
    click_on(&mut o, sync);
    o.context.feed_meter(delay::MS_SLOT, 375.0);
    o.frame(Duration::from_millis(16));
    let synced = state(&o);
    let shown =
        o.ui.widget::<Knob>(o.app.knob_of(delay::TIME).unwrap())
            .unwrap()
            .shown();
    println!("free {free:?}; synced {synced:?}, the time knob reads {shown:?}");
    assert_eq!(o.context.value(delay::SYNC), 1.0);
    assert_eq!((free, synced), ((true, false), (false, true)));
    assert_eq!(shown, "375 ms");
}

#[test]
fn delay_mini_view_draws_more_repeats_for_more_feedback() {
    let device = EditorContext::detached_for(&delay::DEF);
    let (w, h) = (120u32, 40u32);
    let lit = |fb: f64| {
        device.set(delay::FEEDBACK, fb);
        let mut m = delay::mini::make();
        let mut buf = vec![0u8; (w * h * 4) as usize];
        assert!(m.render(&device, &mut buf, w, h, (w * 4) as usize, 0xff18_191d));
        buf.chunks(4).filter(|p| p[2] > 0x80).count()
    };
    let (dry, wet) = (lit(0.0), lit(0.7));
    println!("lit pixels: feedback 0 -> {dry}, 0.7 -> {wet}");
    assert!(dry > 20 && wet > dry);
}

#[test]
fn delay_mode_and_doubler_lock_sit_at_the_right_edge_as_the_cpp() {
    // C++ `controls.removeFromRight`: the right edge of the controls row, 8 in from the window's.
    let d = open_delay();
    let mode = d.ui.rect(d.app.combo_of(delay::MODE).unwrap()).unwrap();
    let o = open_kit(&doubler::DEF, &doubler::editor::EDITOR);
    let lock = o.ui.rect(o.app.switches[0].id).unwrap();
    println!(
        "delay MODE ends at {}, doubler LOCK at {}",
        mode.x + mode.w,
        lock.x + lock.w
    );
    assert_eq!((mode.x + mode.w, lock.x + lock.w), (572.0, 572.0));
}

// --- the multitap -------------------------------------------------------------------------------

fn open_multitap() -> Open<KitApp<TapsView>> {
    open_kit(&multitap::DEF, &multitap::editor::EDITOR)
}

fn tap_dots(o: &Open<KitApp<TapsView>>, t: usize) -> (Point, Point) {
    let (r, size) = picture_rect(o);
    let (f, p) =
        o.ui.widget::<TapsView>(o.app.probe().unwrap().picture)
            .unwrap()
            .dots(size, t);
    (
        Point::new(r.x + f.x, r.y + f.y),
        Point::new(r.x + p.x, r.y + p.y),
    )
}

#[test]
fn multitap_drags_a_tap_for_position_and_level_and_its_dot_below_for_pan() {
    use multitap::{LEVEL, PAN, POS, param};
    let mut o = open_multitap();
    let (r, size) = picture_rect(&o);
    let a = TapsView::areas(size);
    let (field, pan) = (a.field, a.pan);

    // Tap 3 dragged: it is chosen, the tap knobs follow it, the position and level follow the
    // pointer (C++ `posForX`, `levelForY`).
    let (from, _) = tap_dots(&o, 2);
    let to = Point::new(r.x + field.w * 0.6, r.y + field.y + field.h * 0.25);
    drag(&mut o, from, to);
    let (pos, lvl) = (
        o.context.value(param(2, POS)),
        o.context.value(param(2, LEVEL)),
    );
    let bound: Vec<usize> = o.app.knobs.iter().take(3).map(|k| k.index).collect();
    println!(
        "tap 3 dragged to 60 % across, 25 % down: pos {pos:.3}, level {lvl:.3}; tap knobs {bound:?}"
    );
    assert!((pos - 2.4).abs() < 0.01 && (lvl - 0.75).abs() < 0.01);
    assert_eq!(bound, [param(2, POS), param(2, LEVEL), param(2, PAN)]);

    // Its dot in the lane under it: the pan, top left, bottom right.
    let (_, dot) = tap_dots(&o, 2);
    drag(&mut o, dot, Point::new(dot.x, r.y + pan.y + pan.h * 0.75));
    let p = o.context.value(param(2, PAN));
    println!("tap 3's pan dot dragged to 75 % down the lane: pan {p:.3}");
    assert!((p - 0.5).abs() < 0.01);

    // A click on another tap chooses it.
    let (at, _) = tap_dots(&o, 0);
    click(&mut o, at);
    let bound: Vec<usize> = o.app.knobs.iter().take(3).map(|k| k.index).collect();
    assert_eq!(bound, [param(0, POS), param(0, LEVEL), param(0, PAN)]);
}

#[test]
fn multitap_cmd_click_adds_a_tap_where_it_lands_and_removes_one() {
    use multitap::{LEVEL, MAX_TAPS, ON, PAN, POS, param};
    let mut o = open_multitap();
    let (r, size) = picture_rect(&o);
    let field = TapsView::areas(size).field;
    let at = Point::new(r.x + field.w * 0.875, r.y + field.y + field.h * 0.5);
    cmd_click(&mut o, at);
    let on: Vec<usize> = (0..MAX_TAPS)
        .filter(|t| o.context.value(param(*t, ON)) > 0.5)
        .collect();
    let (pos, lvl, pan) = (
        o.context.value(param(4, POS)),
        o.context.value(param(4, LEVEL)),
        o.context.value(param(4, PAN)),
    );
    let bound = o.app.knobs[0].index;
    println!(
        "after a cmd-click at 87.5 %, 50 %: taps on {on:?}; tap 5 pos {pos:.3} level {lvl:.3} pan {pan}"
    );
    assert_eq!(on, [0, 1, 2, 3, 4]);
    assert!((pos - 3.5).abs() < 0.01 && (lvl - 0.5).abs() < 0.01 && pan.abs() < 1e-6);
    assert_eq!(bound, param(4, POS), "the new tap is chosen");

    // Every tap's ON is one cmd-click away: fill all eight, then take tap 2 out.
    for k in 0..3 {
        let x = r.x + field.w * (0.3 + 0.05 * k as f32);
        cmd_click(&mut o, Point::new(x, r.y + field.y + field.h * 0.9));
    }
    let on = (0..MAX_TAPS)
        .filter(|t| o.context.value(param(*t, ON)) > 0.5)
        .count();
    assert_eq!(on, MAX_TAPS);
    let (dot, _) = tap_dots(&o, 1);
    cmd_click(&mut o, dot);
    let on: Vec<usize> = (0..MAX_TAPS)
        .filter(|t| o.context.value(param(*t, ON)) > 0.5)
        .collect();
    println!("tap 2 cmd-clicked: taps on {on:?}");
    assert_eq!(on, [0, 2, 3, 4, 5, 6, 7]);
}

// --- the plex delay -----------------------------------------------------------------------------

#[test]
fn plex_delay_redraws_its_pattern_from_the_settings_and_hold_and_sync_switch() {
    use zonus_devices::plexdelay::editor::PatternView as PlexView;
    let mut o = open_kit(&plexdelay::DEF, &plexdelay::editor::EDITOR);
    let pic = o.app.probe().unwrap().picture;
    let energy = |o: &Open<KitApp<PlexView>>| -> f32 {
        o.ui.widget::<PlexView>(pic)
            .unwrap()
            .envelope()
            .iter()
            .sum()
    };
    let before = energy(&o);
    o.context.set(plexdelay::DECAY, 8.0);
    o.frame(Duration::from_millis(16));
    let longer = energy(&o);
    println!("the pattern's sum: {before:.3}, with an 8 s decay {longer:.3}");
    assert!(before > 0.0 && longer > before);

    let (sync, hold) = (button(&o, "SYNC"), button(&o, "HOLD"));
    click_on(&mut o, sync);
    click_on(&mut o, hold);
    let time_on =
        o.ui.widget::<Knob>(o.app.knob_of(plexdelay::TIME).unwrap())
            .unwrap()
            .is_enabled();
    println!(
        "SYNC {} HOLD {}; time knob enabled {time_on}",
        o.context.value(plexdelay::SYNC),
        o.context.value(plexdelay::HOLD)
    );
    assert_eq!(
        (
            o.context.value(plexdelay::SYNC),
            o.context.value(plexdelay::HOLD)
        ),
        (1.0, 1.0)
    );
    assert!(!time_on);
}

// --- snapshots ----------------------------------------------------------------------------------

#[test]
fn wave_2d_delays_render_and_can_be_looked_at() {
    let mut d = open_delay();
    d.context.set(delay::FEEDBACK, 0.55);
    d.context.set(delay::MIX, 0.6);
    d.context.set(delay::MODE, 1.0);
    d.context.set(delay::OFFSET, 12.0);
    d.context.set(delay::HIGH_CUT, 6000.0);
    d.frame(Duration::from_millis(50));
    snapshot(&mut d, "delay", (580, 330));

    let mut m = open_multitap();
    m.context.set(multitap::FEEDBACK, 0.3);
    m.frame(Duration::from_millis(50));
    snapshot(&mut m, "multitap", (760, 408));

    let mut p = open_kit(&plexdelay::DEF, &plexdelay::editor::EDITOR);
    p.context.set(plexdelay::SHIFT, 5.0);
    p.context.set(plexdelay::DETUNE, 8.0);
    p.context.feed_meter(plexdelay::INPUT_SLOT, 0.3);
    p.context.feed_meter(plexdelay::TAIL_SLOT, 0.1);
    p.frame(Duration::from_millis(50));
    snapshot(&mut p, "plexdelay", (700, 470));
}

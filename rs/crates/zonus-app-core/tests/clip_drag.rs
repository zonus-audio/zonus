//! The smart tool on clips (C++ `clipAtXY`, `mouseDrag`, `commitClipDrag`): which zone a point is
//! in, what a press selects, and what a drag does to the project -- through the same calls the app
//! makes, from viewport pixels to one undo step.

use zonus_app_core::arrangement::{Arrangement, ClipKind};
use zonus_app_core::clip_drag::{ClipDrag, Release};
use zonus_app_core::clip_hit::ClipZone;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::{ClipInput, Project};
use zonus_model::tempo_map::PPQN;

const SR: i64 = 48000;

/// Two tracks at 120 BPM (28 px a beat, so 56 px a second), an audio clip on the first from 1 s
/// to 3 s, a MIDI clip of one bar on the second at bar 3 (4 s).
struct Fx {
    p: Project,
    v: ViewState,
    a: Arrangement,
    first: Uuid,
    second: Uuid,
    clip: Uuid,
    midi: Uuid,
}

fn fx() -> Fx {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let first = p.add_track("One", Uuid::nil());
    let second = p.add_track("Two", Uuid::nil());
    let clip = p.add_clip(
        first,
        &ClipInput {
            name: "take".into(),
            start: SR,
            length: 2 * SR,
            ..Default::default()
        },
        "take.wav",
    );
    let mut m = MidiClip::default();
    m.timeline_start_tick = 8 * i64::from(PPQN);
    m.window_length_ticks = 4 * i64::from(PPQN);
    let midi = p.add_midi_clip_box(second, &m);
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    v.set_snap_enabled(false);
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 400.0);
    Fx {
        p,
        v,
        a,
        first,
        second,
        clip,
        midi,
    }
}

fn start_of(p: &Project, id: Uuid) -> i64 {
    boxtime::start(p.graph().get_box(id).unwrap(), &p.time_conv())
}

impl Fx {
    /// A press at (x0, y0), a drag to (x1, y1) and the release, as the app sends them.
    fn drag(&mut self, from: (f32, f32), to: (f32, f32), add: bool) -> Release {
        let hit = self
            .a
            .clip_at(&self.p, &self.v, from.0, from.1)
            .expect("a clip there");
        let mut d = ClipDrag::press(&self.a, &self.p, &mut self.v, hit, from.0, from.1, add);
        d.drag_to(&self.a, &self.p, &self.v, to.0, to.1, false, None);
        let r = d.release(&self.a, &mut self.p, &mut self.v, false);
        self.a.refresh(&self.p, &self.v);
        r
    }
}

#[test]
fn the_zones_of_a_clip_are_its_body_its_edges_and_its_upper_corners() {
    let f = fx();
    let lane = f.a.lanes()[0];
    // The clip spans x 56..168, y 4..78 of an 84 px lane.
    assert_eq!((lane.top, lane.base), (0, 84), "{lane:?}");
    let zone = |x, y| f.a.clip_at(&f.p, &f.v, x, y).map(|h| (h.zone, h.kind));
    let audio = |z| Some((z, ClipKind::Audio));
    assert_eq!(zone(100.0, 50.0), audio(ClipZone::Body));
    assert_eq!(zone(58.0, 50.0), audio(ClipZone::TrimLeft));
    assert_eq!(zone(166.0, 50.0), audio(ClipZone::TrimRight));
    assert_eq!(
        zone(60.0, 10.0),
        audio(ClipZone::FadeIn),
        "the upper left corner"
    );
    assert_eq!(
        zone(164.0, 10.0),
        audio(ClipZone::FadeOut),
        "the upper right corner"
    );
    assert_eq!(zone(100.0, 2.0), None, "above the clip's band");
    assert_eq!(zone(300.0, 50.0), None, "past its end");
    // The MIDI clip at 4 s, x 224..336, on the second lane; its edges straddle the boundary.
    let midi = |z| Some((z, ClipKind::Midi));
    assert_eq!(zone(280.0, 84.0 + 50.0), midi(ClipZone::Body));
    assert_eq!(
        zone(221.0, 84.0 + 50.0),
        midi(ClipZone::TrimLeft),
        "just outside its left edge"
    );
    assert_eq!(f.a.clip_at(&f.p, &f.v, 280.0, 134.0).unwrap().track, 1);
}

#[test]
fn a_drag_moves_the_selection_across_lanes_in_one_undo_step() {
    let mut f = fx();
    // One second right and one lane down.
    let r = f.drag((100.0, 50.0), (156.0, 84.0 + 50.0), false);
    assert_eq!(r, Release::Edited);
    assert_eq!(f.v.selected_clips(), [f.clip], "the press selected it");
    assert_eq!(start_of(&f.p, f.clip), 2 * SR, "one second later");
    assert_eq!(
        f.p.track_of_clip(f.clip),
        Some(f.second),
        "on the lane below"
    );
    f.p.undo();
    assert_eq!(
        (start_of(&f.p, f.clip), f.p.track_of_clip(f.clip)),
        (SR, Some(f.first)),
        "one undo takes the whole move back"
    );
}

#[test]
fn the_snap_takes_the_nearest_beat_and_a_click_only_locates() {
    let mut f = fx();
    f.v.set_snap_enabled(true);
    // 60 px is 1.07 s: the start lands near beat 4.14, and the beat grid takes it to beat 4 = 2 s.
    f.drag((100.0, 50.0), (160.0, 50.0), false);
    assert_eq!(start_of(&f.p, f.clip), 2 * SR);

    let hit = f.a.clip_at(&f.p, &f.v, 150.0, 50.0).unwrap();
    let d = ClipDrag::press(&f.a, &f.p, &mut f.v, hit, 150.0, 50.0, false);
    assert_eq!(
        d.release(&f.a, &mut f.p, &mut f.v, false),
        Release::Click { at: 5 * SR / 2 },
        "150 px is beat 5.36: a click locates to the nearest beat, 5, at 2.5 s"
    );
}

#[test]
fn edges_trim_and_corners_fade_within_the_clip() {
    let mut f = fx();
    // Half a second off the front: the window follows, so the audio stays where it was.
    f.drag((58.0, 50.0), (86.0, 50.0), false);
    let tc = f.p.time_conv();
    let b = f.p.graph().get_box(f.clip).unwrap();
    assert_eq!(
        (
            boxtime::start(b, &tc),
            boxtime::offset(b, &tc),
            boxtime::length(b, &tc)
        ),
        (SR + SR / 2, SR / 2, SR + SR / 2)
    );
    // A fade-in half a second long, from the corner the trimmed clip now starts at.
    f.drag((86.0 + 4.0, 10.0), (86.0 + 4.0 + 28.0, 10.0), false);
    let b = f.p.graph().get_box(f.clip).unwrap();
    assert_eq!(boxtime::fade_in(b, &tc), SR / 2);
    // Dragging an edge past the other keeps the shortest clip, never a negative one.
    f.drag((166.0, 50.0), (0.0, 50.0), false);
    let b = f.p.graph().get_box(f.clip).unwrap();
    assert_eq!(boxtime::length(b, &tc), 64, "the minimum length");
}

#[test]
fn command_takes_a_selected_clip_out_only_when_it_did_not_drag() {
    let mut f = fx();
    f.v.select_clip(f.clip);
    f.v.add_clip_to_selection(f.midi);
    let hit = f.a.clip_at(&f.p, &f.v, 100.0, 50.0).unwrap();
    let d = ClipDrag::press(&f.a, &f.p, &mut f.v, hit, 100.0, 50.0, true);
    assert!(
        f.v.is_clip_selected(f.clip),
        "kept while it may still drag the group"
    );
    d.release(&f.a, &mut f.p, &mut f.v, false);
    assert!(!f.v.is_clip_selected(f.clip) && f.v.is_clip_selected(f.midi));

    // ⌘ on the selected MIDI clip and a drag: the group moves, nothing is taken out.
    f.v.add_clip_to_selection(f.clip);
    let r = f.drag((280.0, 134.0), (336.0, 134.0), true);
    assert_eq!(r, Release::Edited);
    assert!(f.v.is_clip_selected(f.midi) && f.v.is_clip_selected(f.clip));
    assert_eq!(
        start_of(&f.p, f.clip),
        2 * SR,
        "the audio clip moved with the MIDI one"
    );
    let c = f.p.midi_clip(f.midi).unwrap();
    assert_eq!(
        c.timeline_start_tick,
        10 * i64::from(PPQN),
        "a second is two beats"
    );
}

#[test]
fn the_lanes_draw_the_drag_where_it_will_land_before_the_release() {
    let mut f = fx();
    let hit = f.a.clip_at(&f.p, &f.v, 100.0, 50.0).unwrap();
    let mut d = ClipDrag::press(&f.a, &f.p, &mut f.v, hit, 100.0, 50.0, false);
    assert!(d.drag_to(&f.a, &f.p, &f.v, 156.0, 134.0, false, None));
    f.a.clip_drag = Some(d);
    let scene = f.a.lanes_scene(&f.p, &f.v);
    let c = scene.clips.iter().find(|c| c.id == f.clip).unwrap();
    assert_eq!(
        (c.x, c.y),
        (112.0, 84.0 + 4.0),
        "a second later, on the lane below"
    );
    assert_eq!(start_of(&f.p, f.clip), SR, "nothing written yet");
}

#[test]
fn the_boundary_of_two_butted_clips_rolls_and_both_keep_their_audio() {
    let mut f = fx();
    // A second clip butted at 3 s, its window 1 s into its source.
    let right = f.p.add_clip(
        f.first,
        &ClipInput {
            name: "next".into(),
            start: 3 * SR,
            offset: SR,
            length: 2 * SR,
            ..Default::default()
        },
        "next.wav",
    );
    f.a.refresh(&f.p, &f.v);
    let hit = f.a.clip_at(&f.p, &f.v, 166.0, 50.0).unwrap();
    assert_eq!(
        (hit.zone, hit.id, hit.neighbor),
        (ClipZone::Roll, f.clip, Some(right)),
        "the very edge of two butted clips rolls"
    );
    assert_eq!(
        f.a.clip_at(&f.p, &f.v, 158.0, 50.0).map(|h| h.zone),
        Some(ClipZone::TrimRight),
        "further in, the wider butted edge still trims"
    );
    // Half a second left.
    assert_eq!(f.drag((166.0, 50.0), (138.0, 50.0), false), Release::Edited);
    let tc = f.p.time_conv();
    let win = |id| {
        let b = f.p.graph().get_box(id).unwrap();
        (
            boxtime::start(b, &tc),
            boxtime::offset(b, &tc),
            boxtime::length(b, &tc),
        )
    };
    assert_eq!(
        win(f.clip),
        (SR, 0, 3 * SR / 2),
        "the left clip ends at 2.5 s"
    );
    assert_eq!(
        win(right),
        (5 * SR / 2, SR / 2, 5 * SR / 2),
        "the right one starts there, its window moved so its audio stays put"
    );
}

#[test]
fn the_gain_line_drags_the_clips_level_on_a_db_scale() {
    let mut f = fx();
    // The clip spans y 4..78; the line moves in 24..78, +12 dB at the top, -24 at the bottom, so
    // unity sits a third of the way down: y 42.
    assert_eq!(zonus_app_core::clip_hit::gain_line_y(1.0, 4, 78), 42);
    assert_eq!(
        f.a.clip_at(&f.p, &f.v, 100.0, 42.0).map(|h| h.zone),
        Some(ClipZone::Gain)
    );
    assert_eq!(f.drag((100.0, 42.0), (100.0, 24.0), false), Release::Edited);
    let g = zonus_app_core::clip_hit::gain_of(f.p.graph().get_box(f.clip).unwrap());
    assert!(
        (f64::from(g) - 10f64.powf(12.0 / 20.0)).abs() < 1.0e-4,
        "the top of the band is +12 dB: {g}"
    );
    let scene = f.a.lanes_scene(&f.p, &f.v);
    let c = scene.clips.iter().find(|c| c.id == f.clip).unwrap();
    assert_eq!(
        c.gain_line,
        (24.0, 0.40),
        "drawn at its level, plainly off unity"
    );
}

#[test]
fn a_rubber_band_selects_what_it_touches_and_a_click_on_nothing_locates() {
    use zonus_app_core::clip_marquee::Marquee;
    let mut f = fx();
    // From the right of everything on the first lane, down and left over both clips.
    let mut m = Marquee::press(&f.a, &f.p, &mut f.v, 400.0, 30.0, false);
    assert!(m.drag_to(&f.a, &f.p, &mut f.v, 60.0, 150.0));
    assert_eq!(m.rect(&f.a), Some((60.0, 30.0, 340.0, 120.0)));
    let mut got = f.v.selected_clips().to_vec();
    got.sort();
    let mut want = vec![f.clip, f.midi];
    want.sort();
    assert_eq!(got, want, "the audio clip and the MIDI clip below it");
    assert_eq!(m.release(&f.a, &f.p, &mut f.v, false), None);

    // ⌘: the box adds to what was selected; a box over nothing keeps it.
    f.v.select_clip(f.clip);
    let mut m = Marquee::press(&f.a, &f.p, &mut f.v, 500.0, 100.0, true);
    m.drag_to(&f.a, &f.p, &mut f.v, 600.0, 140.0);
    assert_eq!(f.v.selected_clips(), [f.clip]);

    // A click on an empty lane lets the clips go and locates, snapped as the view snaps.
    let m = Marquee::press(&f.a, &f.p, &mut f.v, 400.0, 30.0, false);
    assert_eq!(m.release(&f.a, &f.p, &mut f.v, false), Some(400 * SR / 56));
    assert!(f.v.selected_clips().is_empty());
}

#[test]
fn letting_go_of_command_before_the_button_keeps_a_free_placement() {
    let mut f = fx();
    f.v.set_snap_enabled(true);
    let hit = f.a.clip_at(&f.p, &f.v, 100.0, 50.0).unwrap();
    let mut d = ClipDrag::press(&f.a, &f.p, &mut f.v, hit, 100.0, 50.0, false);
    // ⌘ held: free, 60 px is 1.07 s.
    assert!(d.drag_to(&f.a, &f.p, &f.v, 160.0, 50.0, true, None));
    let free = d.delta;
    assert_ne!(free, SR, "not on the beat");
    // ⌘ let go, the pointer still (or trembling under a pixel): the placement stays.
    assert!(!d.drag_to(&f.a, &f.p, &f.v, 160.0, 50.0, false, None));
    assert!(!d.drag_to(&f.a, &f.p, &f.v, 160.4, 50.3, false, None));
    assert_eq!(d.delta, free);
    // A real move afterwards snaps again.
    assert!(d.drag_to(&f.a, &f.p, &f.v, 161.0, 50.0, false, None));
    assert_eq!(d.delta, SR, "beat 4");
}

#[test]
fn a_second_plain_click_on_the_name_of_the_selected_clip_names_it() {
    let mut f = fx();
    // The name strip is the body's top 15 px: y 4..19 on the first lane.
    let at = (100.0, 10.0);
    let press = |f: &mut Fx, add| {
        let hit = f.a.clip_at(&f.p, &f.v, at.0, at.1).unwrap();
        ClipDrag::press(&f.a, &f.p, &mut f.v, hit, at.0, at.1, add)
    };
    let d = press(&mut f, false);
    assert!(
        matches!(
            d.release(&f.a, &mut f.p, &mut f.v, false),
            Release::Click { .. }
        ),
        "the first click selects (and locates)"
    );
    let d = press(&mut f, false);
    assert_eq!(
        d.release(&f.a, &mut f.p, &mut f.v, false),
        Release::Rename(f.clip),
        "the second opens the name"
    );
    let d = press(&mut f, true);
    assert_ne!(
        d.release(&f.a, &mut f.p, &mut f.v, false),
        Release::Rename(f.clip),
        "not with a modifier"
    );
    let r = f.a.clip_name_rect(&f.p, &f.v, f.clip).unwrap();
    assert_eq!(
        r,
        (58.0, 4.0, 108.0, 16.0),
        "over the name strip, inside the clip's edges"
    );
}

/// C++ "live crossfade preview": while a clip is moved over its neighbour, the lanes draw the
/// crossfade the release will set -- the same one, measured -- and pulling it away again draws it
/// cleared, before anything is written.
#[test]
fn a_moved_clip_shows_the_crossfade_its_release_sets_and_pulled_away_shows_it_cleared() {
    let mut f = fx();
    let right = f.p.add_clip(
        f.first,
        &ClipInput {
            name: "next".into(),
            start: 4 * SR,
            length: 2 * SR,
            ..Default::default()
        },
        "next.wav",
    );
    f.a.refresh(&f.p, &f.v);
    let tc = f.p.time_conv();
    let fades = |p: &Project, id| {
        let b = p.graph().get_box(id).unwrap();
        (boxtime::fade_in(b, &tc), boxtime::fade_out(b, &tc))
    };
    // The scene's fades, in px: the left clip's fade-out and the right one's fade-in.
    let drawn = |f: &mut Fx, d: ClipDrag| {
        f.a.clip_drag = Some(d);
        let scene = f.a.lanes_scene(&f.p, &f.v);
        f.a.clip_drag = None;
        let fade = |id| scene.clips.iter().find(|c| c.id == id).unwrap().fades;
        (fade(f.clip).1, fade(right).0)
    };
    // 56 px a second: 1.5 s to the left puts its head half a second over the left clip's tail.
    let hit = f.a.clip_at(&f.p, &f.v, 280.0, 50.0).unwrap();
    let mut d = ClipDrag::press(&f.a, &f.p, &mut f.v, hit, 280.0, 50.0, false);
    assert!(d.drag_to(&f.a, &f.p, &f.v, 196.0, 50.0, false, None));
    let over = drawn(&mut f, d.clone());
    assert_eq!(
        (fades(&f.p, f.clip), fades(&f.p, right)),
        ((0, 0), (0, 0)),
        "nothing written while it drags"
    );
    d.release(&f.a, &mut f.p, &mut f.v, false);
    f.a.refresh(&f.p, &f.v);
    let set = (fades(&f.p, f.clip).1, fades(&f.p, right).0);
    assert_eq!(
        set,
        (SR / 2, SR / 2),
        "the release crossfades half a second"
    );
    assert!(
        (over.0 - 28.0).abs() < 0.5 && (over.1 - 28.0).abs() < 0.5,
        "drawn while dragging as the half second it sets (28 px): {over:?}"
    );

    // Pulled clear again: the crossfade drawn gone before the release takes it away.
    let hit = f.a.clip_at(&f.p, &f.v, 224.0, 50.0).unwrap();
    let mut d = ClipDrag::press(&f.a, &f.p, &mut f.v, hit, 224.0, 50.0, false);
    assert!(d.drag_to(&f.a, &f.p, &f.v, 336.0, 50.0, false, None));
    assert_eq!(drawn(&mut f, d.clone()), (0.0, 0.0), "drawn cleared");
    d.release(&f.a, &mut f.p, &mut f.v, false);
    assert_eq!(
        (fades(&f.p, f.clip).1, fades(&f.p, right).0),
        (0, 0),
        "and the release clears them"
    );
}

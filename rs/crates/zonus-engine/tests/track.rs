//! A track's channel path (`Tests_PanLaw`, the "[stereo width]" section of `Tests_Buffers`, the
//! record-channel rule of `Tests_MidiInput`), and what the VCA resolve and the gain stage do with a
//! group (the track-level half of `Tests_TrackGroupsEngine`; its render half needs the engine loop).

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::comp_group::CompGroup;
use zonus_engine::pan_law::{NUM_PAN_LAWS, PanLaw, pan_gains};
use zonus_engine::track::{PathPoint, SendTap, Track, point_of_send_tap};
use zonus_engine::track_params::{NO_INPUT, record_channels_for};
use zonus_engine::vca::{MAX_VCA_DEPTH, resolve_vca_contribution};
use zonus_media::source::make_ram_source;
use zonus_plugin_api::EventList;

const EPS: f32 = 1.0e-5;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < EPS
}

fn filled(ch: usize, n: usize, v: f32) -> AudioBuffer {
    AudioBuffer::from_channels(vec![vec![v; n]; ch])
}

#[test]
fn pan_laws() {
    for p in [-1.0f32, -0.6, -0.25, 0.0, 0.25, 0.6, 1.0] {
        let g = pan_gains(p, PanLaw::Balance0dB);
        let (rl, rr) = (
            if p > 0.0 { 1.0 - p } else { 1.0 },
            if p < 0.0 { 1.0 + p } else { 1.0 },
        );
        assert!(
            g.l.to_bits() == rl.to_bits() && g.r.to_bits() == rr.to_bits(),
            "bit-exact at {p}"
        );
    }
    for (law, centre) in [
        (PanLaw::Balance0dB, 1.0),
        (PanLaw::SinCos3dB, 0.707_106_77),
        (PanLaw::Compromise45dB, 0.594_603_54),
        (PanLaw::Linear6dB, 0.5),
    ] {
        let g = pan_gains(0.0, law);
        assert!(
            close(g.l, centre) && close(g.l, g.r),
            "{law:?} centre {} {}",
            g.l,
            g.r
        );
    }
    for law in (0..NUM_PAN_LAWS).map(PanLaw::from_i32) {
        let (l, r) = (pan_gains(-1.0, law), pan_gains(1.0, law));
        assert!(
            close(l.l, 1.0) && close(l.r, 0.0) && close(r.l, 0.0) && close(r.r, 1.0),
            "{law:?}"
        );
    }
    for p in [-1.0f32, -0.5, -0.1, 0.0, 0.3, 0.7, 1.0] {
        let g = pan_gains(p, PanLaw::SinCos3dB);
        assert!(close(g.l * g.l + g.r * g.r, 1.0), "constant power at {p}");
    }
    assert_eq!(PanLaw::from_i32(-1), PanLaw::Balance0dB);
    assert_eq!(PanLaw::from_i32(99), PanLaw::Balance0dB);
    assert_eq!(PanLaw::from_i32(2), PanLaw::Compromise45dB);
    assert!(!PanLaw::SinCos3dB.name().is_empty());
}

#[test]
fn the_fader_is_pan_then_gain_and_mute_sits_in_the_gain_stage() {
    let mut t = Track::new(1, "t");
    t.params().set_gain(0.5);
    t.params().set_pan(-0.5);
    let (mut whole, mut halves) = (filled(2, 8, 1.0), filled(2, 8, 1.0));
    t.apply_fader(&mut whole, 8, PanLaw::SinCos3dB);
    let mut u = Track::new(2, "u");
    u.params().set_gain(0.5);
    u.params().set_pan(-0.5);
    u.apply_width_and_pan(&mut halves, 8, PanLaw::SinCos3dB);
    let after_pan = halves.sample(0, 0);
    u.apply_gain_stage(&mut halves, 8);
    assert!(
        close(whole.sample(0, 0), halves.sample(0, 0))
            && close(whole.sample(1, 0), halves.sample(1, 0))
    );
    let pg = pan_gains(-0.5, PanLaw::SinCos3dB);
    assert!(
        close(after_pan, pg.l),
        "post-pan carries pan, not the fader"
    );
    assert!(
        close(whole.sample(0, 0), 0.5 * pg.l),
        "the far end carries both"
    );

    let mut m = Track::new(3, "muted");
    m.params().set_muted(true);
    let mut b = filled(2, 4, 1.0);
    m.apply_width_and_pan(&mut b, 4, PanLaw::Balance0dB);
    assert!(b.sample(0, 0) > 0.0, "audible at the post-pan point");
    m.apply_gain_stage(&mut b, 4);
    assert_eq!(b.sample(0, 0), 0.0, "silent after the gain stage");

    assert!(PathPoint::PrePan < PathPoint::PostPan && PathPoint::PostPan < PathPoint::PostFader);
    assert_eq!(point_of_send_tap(SendTap::PostFader), PathPoint::PostFader);
    assert_eq!(point_of_send_tap(SendTap::PreFader), PathPoint::PrePan);
    assert_eq!(point_of_send_tap(SendTap::PreFx), PathPoint::PrePan);
}

#[test]
fn stereo_width() {
    let render = |width: f32, l0: f32, r0: f32| {
        let mut t = Track::new(1, "W");
        t.prepare(44100.0, 8);
        t.params().set_width(width);
        let mut b = AudioBuffer::from_channels(vec![vec![l0], vec![r0]]);
        t.apply_fader(&mut b, 1, PanLaw::Balance0dB);
        (b.sample(0, 0), b.sample(1, 0))
    };
    assert_eq!(render(1.0, 1.0, -1.0), (1.0, -1.0), "identity");
    assert_eq!(render(0.0, 1.0, -1.0), (0.0, 0.0), "a pure side collapses");
    assert_eq!(render(2.0, 1.0, -1.0), (2.0, -2.0), "the side doubles");
    assert_eq!(render(0.0, 0.5, 0.5), (0.5, 0.5), "a pure mid is untouched");
    assert_eq!(render(2.0, 0.5, 0.5), (0.5, 0.5));
    let t = Track::new(2, "C");
    t.params().set_width(5.0);
    assert_eq!(t.params().width(), 2.0);
    t.params().set_width(-1.0);
    assert_eq!(t.params().width(), 0.0);
}

#[test]
fn a_fader_move_ramps_from_where_the_last_block_left_it() {
    let mut t = Track::new(1, "r");
    let mut b = filled(1, 4, 1.0);
    t.apply_gain_stage(&mut b, 4);
    assert_eq!(
        b.channel(0),
        [1.0; 4],
        "the first block has nothing to come from"
    );
    t.params().set_gain(0.0);
    let mut b = filled(1, 4, 1.0);
    t.apply_gain_stage(&mut b, 4);
    assert_eq!(
        b.channel(0),
        [1.0, 0.75, 0.5, 0.25],
        "the ramp: one step short of the target"
    );
    let mut b = filled(1, 4, 1.0);
    t.apply_gain_stage(&mut b, 4);
    assert_eq!(b.channel(0), [0.0; 4]);

    t.params().set_gain(1.0);
    t.params().set_phase_invert(true);
    t.params().auto_gain.set(true, 0.5, 0.5);
    let mut b = filled(1, 2, 1.0);
    t.apply_gain_stage(&mut b, 2);
    assert_eq!(
        b.channel(0),
        [-0.5, -0.5],
        "an envelope's own ends, with the polarity"
    );
    assert!(
        close(t.params().effective_gain(), 0.5) && t.params().gain() == 1.0,
        "the manual value stays"
    );
}

#[test]
fn solo_outranks_the_tracks_own_mute_but_not_a_vcas() {
    let mut t = Track::new(1, "s");
    t.params().set_muted(true);
    t.params().set_soloed(true);
    let mut b = filled(1, 2, 1.0);
    t.apply_gain_stage(&mut b, 2);
    assert_eq!(
        b.channel(0),
        [1.0, 1.0],
        "a soloed muted track plays (REAPER's rule)"
    );
    t.params().set_vca_contribution(1.0, true, false);
    let mut b = filled(1, 2, 1.0);
    t.apply_gain_stage(&mut b, 2);
    assert_eq!(
        b.channel(0),
        [0.0, 0.0],
        "a VCA master's mute still silences it"
    );
    t.params().auto_mute.set(true, 0.0, 0.0);
    assert!(
        t.params().effective_muted(),
        "a mute envelope reads as muted"
    );
}

#[test]
fn the_vca_resolve_multiplies_ors_and_nests() {
    let mut tracks: Vec<Track> = (0..5).map(|i| Track::new(i, format!("t{i}"))).collect();
    for (i, t) in tracks.iter_mut().enumerate() {
        t.set_box_id(Uuid::from_u128(i as u128 + 1));
    }
    let id = |i: usize| Uuid::from_u128(i as u128 + 1);
    // 1 and 2 are VCAs, 2 nested under 1; 0 is in both; 3 is not a VCA; a stale id too.
    tracks[1].set_vca(true);
    tracks[2].set_vca(true);
    tracks[1].params().set_gain(0.5);
    tracks[2].params().set_gain(0.5);
    tracks[2].set_vca_masters(vec![id(1)]);
    tracks[0].set_vca_masters(vec![id(1), id(2), id(3), Uuid::from_u128(99)]);
    let find = |u: Uuid| tracks.iter().find(|t| t.box_id() == u);
    let c = resolve_vca_contribution(&tracks[0], &find, 0);
    assert!(close(c.gain, 0.125), "0.5 x (0.5 x 0.5): {}", c.gain);
    assert!(!c.muted && !c.soloed);
    tracks[1].params().set_muted(true);
    let find = |u: Uuid| tracks.iter().find(|t| t.box_id() == u);
    let c = resolve_vca_contribution(&tracks[0], &find, 0);
    assert!(c.muted, "a mute above, through the nesting, mutes");
    assert_eq!(
        resolve_vca_contribution(&tracks[0], &find, MAX_VCA_DEPTH).gain,
        1.0
    );
}

#[test]
fn inputs_and_midi_routing() {
    assert_eq!(record_channels_for(1, 8), 1);
    assert_eq!(record_channels_for(2, 8), 2);
    assert_eq!(record_channels_for(8, 2), 8);
    assert_eq!(record_channels_for(NO_INPUT, 8), 0);
    assert_eq!(record_channels_for(0, 8), 2);
    assert_eq!(record_channels_for(0, 1), 1);

    let t = Track::new(1, "in");
    let p = t.params();
    assert!(
        p.input_source_for(0) == 0 && p.input_source_for(1) == 1,
        "the default first channels"
    );
    p.set_input_channels(&[2]);
    assert!(p.input_source_for(0) == 2 && p.input_source_for(1) == -1);
    p.set_input_none();
    assert!(!p.has_audio_input() && p.input_source_for(0) == -1);

    assert!(!t.wants_midi_from(0), "neither armed nor monitoring");
    p.set_monitoring(true);
    assert!(t.wants_midi_from(3));
    p.set_midi_source_index(1);
    assert!(!t.wants_midi_from(3) && t.wants_midi_from(1) && t.listens_to_midi_from(1));
    let mut master = Track::new(0, "Master");
    master.set_master(true);
    master.params().set_monitoring(true);
    assert!(!master.wants_midi_from(1) && !master.caps().allows_clips());
}

#[test]
fn clips_comps_and_the_freeze_render_into_the_track() {
    let mut t = Track::new(1, "r");
    let mut midi = EventList::with_capacity(16);
    t.prepare(48000.0, 64);
    t.add_clip(AudioClip::from_channels("c", vec![vec![0.25; 100]], 10));
    let mut cg = CompGroup::new();
    cg.set_region(0, 100);
    cg.add_lane(Some(AudioClip::from_channels("t", vec![vec![0.5; 100]], 0)));
    cg.set_gain(0.5); // the scaled path, through the track's scratch
    t.add_comp_group(cg);
    let mut b = AudioBuffer::new(2, 64);
    t.process_pre_fader(&mut b, 64, &mut midi, 0, true, true);
    assert_eq!(
        (b.sample(0, 0), b.sample(1, 20)),
        (0.25, 0.5),
        "a mono clip and comp fill both sides"
    );
    assert_eq!(t.pre_fx_buffer().sample(1, 20), 0.5, "the pre-FX snapshot");
    let mut stopped = AudioBuffer::new(2, 64);
    t.process_pre_fader(&mut stopped, 64, &mut midi, 0, false, true);
    assert_eq!(stopped.sample(0, 20), 0.0, "stopped, nothing plays");

    let frozen = make_ram_source(vec![vec![0.75; 32]]);
    t.set_frozen_audio(Some(Arc::clone(&frozen)), 40);
    t.params().set_frozen_enabled(true);
    assert!(t.is_frozen() && t.frozen_end() == 72);
    let mut b = AudioBuffer::new(2, 64);
    t.process_pre_fader(&mut b, 64, &mut midi, 0, true, true);
    assert_eq!(
        (b.sample(0, 39), b.sample(0, 40), b.sample(1, 63)),
        (0.0, 0.75, 0.75),
        "the capture from its start, not the clips"
    );
    let mut b = AudioBuffer::new(2, 64);
    t.process_pre_fader(&mut b, 64, &mut midi, 64, true, true);
    assert_eq!((b.sample(0, 7), b.sample(0, 8)), (0.75, 0.0), "and it ends");

    let mut out = filled(2, 16, 0.5);
    t.apply_fader(&mut out, 16, PanLaw::Balance0dB);
    assert_eq!(t.params().meter.read_peak(0), 0.5);
    assert_eq!(t.params().pre_meter.read_rms(1), 0.5);
}

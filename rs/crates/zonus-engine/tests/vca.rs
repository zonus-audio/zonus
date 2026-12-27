//! VCA groups heard through the whole engine (the render half of C++ `Tests_TrackGroupsEngine`):
//! a project built from its boxes, rendered offline, as the app plays it. A post-fader send
//! follows its VCA and a pre-fader one does not; a VCA's solo keeps its members and a member's
//! does not solo its siblings; a frozen member still answers to its VCA; a VCA controlling nothing
//! adds nothing.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::engine::Engine;
use zonus_engine::runtime::build_with_devices;
use zonus_engine::runtime_devices::NoDevices;
use zonus_engine::transport::Transport;
use zonus_model::project::{ClipInput, Project, SendChannels};

use crate::devices_fixture::{LEN, SR, dc_wav, dry, opts};

/// A track holding a DC clip of `v` (its own file, named `name`).
fn dc_track(p: &mut Project, name: &str, v: f32) -> Uuid {
    let t = p.add_track(name, Uuid::nil());
    let wav = dc_wav(&format!("vca-{name}"), v);
    let input = ClipInput {
        name: name.into(),
        length: LEN as i64,
        source_rate: SR,
        media: wav.to_string_lossy().into_owned(),
        ..ClipInput::default()
    };
    assert!(
        !p.add_clip(t, &input, "").is_nil(),
        "{name}'s clip is placed"
    );
    t
}

fn fresh() -> Project {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.ensure_master_track();
    p
}

/// The master mix's level, channel 0, in the middle of the clips.
fn level(p: &mut Project) -> f32 {
    dry(p)[LEN / 2]
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-5 * b.abs().max(1.0)
}

/// THE test (C++ "a post-fader send follows the VCA, a pre-fader send does not"): the source's
/// own path to the master is off, so all the master hears is what its one send delivers.
#[test]
fn a_post_fader_send_follows_the_vca_and_a_pre_fader_one_does_not() {
    let mut heard = Vec::new();
    for pre_fader in [false, true] {
        let mut p = fresh();
        let src = dc_track(&mut p, if pre_fader { "pre" } else { "post" }, 0.5);
        let ret = p.add_track("Return", Uuid::nil());
        p.set_master_send(src, false);
        let send = p.add_send(src, ret, 1.0, pre_fader, 0.0, SendChannels::default());
        assert!(send >= 0, "the send is made");
        let vca = p.add_vca_track("Group");
        p.assign_to_vca(src, vca);
        let unity = level(&mut p);
        p.set_track_gain(vca, 0.5);
        heard.push((pre_fader, unity, level(&mut p)));
    }
    for (pre_fader, unity, half) in &heard {
        assert!(*unity > 0.1, "the send arrives (pre {pre_fader}): {unity}");
        let want = if *pre_fader { *unity } else { unity * 0.5 };
        assert!(
            near(*half, want),
            "pre {pre_fader}: {unity} at unity, {half} with the VCA at 0.5, want {want}"
        );
    }
}

/// C++ "solo, which is deliberately asymmetric": soloing a VCA solos what it controls; soloing a
/// member solos that member alone; a solo-safe track outlives a VCA's solo.
#[test]
fn a_vcas_solo_keeps_its_members_a_members_does_not_solo_its_siblings() {
    let mut p = fresh();
    let kick = dc_track(&mut p, "kick", 0.25);
    let snare = dc_track(&mut p, "snare", 0.125);
    let gtr = dc_track(&mut p, "gtr", 0.0625);
    let drums = p.add_vca_track("Drums");
    p.assign_to_vca(kick, drums);
    p.assign_to_vca(snare, drums);
    let all = level(&mut p);
    let unit = all / (0.25 + 0.125 + 0.0625);

    p.set_track_soloed(drums, true);
    let drums_only = level(&mut p);
    p.set_track_soloed(drums, false);
    let cleared = level(&mut p);
    p.set_track_soloed(kick, true);
    let kick_only = level(&mut p);
    p.set_track_soloed(kick, false);
    p.set_track_solo_safe(gtr, true);
    p.set_track_soloed(drums, true);
    let safe = level(&mut p);

    let got = [
        drums_only / unit,
        cleared / unit,
        kick_only / unit,
        safe / unit,
    ];
    let want = [0.375, 0.4375, 0.25, 0.4375];
    assert!(
        got.iter().zip(want).all(|(g, w)| near(*g, w)),
        "in units of a clip's level (kick 0.25, snare 0.125, guitar 0.0625): the VCA soloed, \
         cleared, the kick soloed, the guitar solo-safe under the VCA's solo: {got:?}, want {want:?}"
    );
}

/// C++ "freeze is content, a VCA is mixing": a member renders while in a VCA, plays frozen as it
/// played live, and its VCA still turns it down.
#[test]
fn a_frozen_member_plays_as_live_and_still_answers_to_its_vca() {
    let mut p = fresh();
    let gtr = dc_track(&mut p, "frozen", 0.5);
    let vca = p.add_vca_track("Group");
    p.assign_to_vca(gtr, vca);
    let live = level(&mut p);

    let dir = std::env::temp_dir().join(format!("zonus-vca-freeze-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    p.set_freeze_dir(Some(&dir));
    let mut e = Engine::new(Arc::new(Transport::new()));
    build_with_devices(&mut p, &mut e, &opts(), &mut NoDevices).expect("builds");
    let index = (e.tracks().iter())
        .position(|t| t.box_id() == gtr)
        .expect("the member is built");
    let (audio, start) =
        zonus_engine::freeze::render_freeze(&mut e, index, 0, LEN as i64, 0, &mut |_| true)
            .expect("the track renders while in a VCA")
            .expect("and it sounds");
    drop(e);
    let file = zonus_model::freeze_files::file_for(p.project_id(), gtr, p.freeze_dir());
    zonus_engine::freeze_store::write(&file, &audio, SR, start).expect("the capture is kept");
    // The clip's file gone: live it is silent, so what a frozen track plays is the capture.
    std::fs::remove_file(dc_wav("vca-frozen", 0.5)).unwrap();
    let unfrozen = level(&mut p);
    p.set_track_frozen(gtr, true);

    let frozen = level(&mut p);
    p.set_track_gain(vca, 0.5);
    let turned_down = level(&mut p);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        unfrozen.abs() < 1e-6 && near(frozen, live) && near(turned_down, live * 0.5),
        "live {live}; its file gone: {unfrozen} unfrozen, {frozen} frozen, {turned_down} frozen \
         with the VCA at 0.5"
    );
}

/// C++ "a VCA is not in the mix": one controlling nothing, turned up, adds nothing.
#[test]
fn a_vca_controlling_nothing_contributes_nothing() {
    let mut p = fresh();
    dc_track(&mut p, "alone", 0.5);
    let before = level(&mut p);
    let lonely = p.add_vca_track("Lonely");
    p.set_track_gain(lonely, 1.0);
    let after = level(&mut p);
    assert!(near(after, before), "{before} without it, {after} with it");
}

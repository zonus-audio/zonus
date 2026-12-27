//! The cue mix (C++ `MixerViewCue.cpp`, `Tests_CueMix`'s view cases): a strip's fader, pan, M and Ø
//! edit its send into the bus; a track with none joins at the release, pre-fader; the menus enter,
//! leave and convert the mix.

use zonus_app_core::cue_mix::{self as cm, CueMix, CueOutcome};
use zonus_app_core::menu_rows::MenuRow;
use zonus_box::Uuid;
use zonus_model::project::{Project, SendChannels};

struct Fx {
    p: Project,
    vox: Uuid,
    gtr: Uuid,
    mon: Uuid,
    cue: CueMix,
}

fn fx() -> Fx {
    let mut p = Project::new();
    p.ensure_master_track();
    let vox = p.add_track("Vox", Uuid::nil());
    let gtr = p.add_track("Gtr", Uuid::nil());
    let mon = p.add_track("Monitors", Uuid::nil());
    let mut cue = CueMix::default();
    cue.set_bus(&p, Some(mon));
    Fx {
        p,
        vox,
        gtr,
        mon,
        cue,
    }
}

#[test]
fn a_fader_let_go_makes_a_pre_fader_send_at_its_level_and_then_moves_it() {
    let mut f = fx();
    assert!(f.cue.send_of(&f.p, f.vox).is_none(), "not in the mix: -inf");
    assert!(f.cue.commit_gain(&mut f.p, f.vox, 0.5));
    let s = f.cue.send_of(&f.p, f.vox).expect("joined");
    assert_eq!((s.gain, s.tap), (0.5, 1), "at the level let go, pre-fader");
    assert!(f.cue.commit_gain(&mut f.p, f.vox, 0.25));
    assert_eq!(f.p.sends(f.vox).len(), 1, "moved, not made again");
    f.p.undo();
    assert_eq!(
        f.cue.send_of(&f.p, f.vox).unwrap().gain,
        0.5,
        "one step each"
    );
    f.p.undo();
    assert!(f.cue.send_of(&f.p, f.vox).is_none(), "joining was one step");
}

#[test]
fn pan_mute_and_phase_follow_only_a_send_that_exists_and_a_loop_is_refused() {
    let mut f = fx();
    assert!(
        !f.cue.commit_pan(&mut f.p, f.vox, 0.5),
        "no silent send from a pan"
    );
    assert!(f.p.sends(f.vox).is_empty());
    f.cue.commit_gain(&mut f.p, f.vox, 1.0);
    assert!(f.cue.commit_pan(&mut f.p, f.vox, -0.5));
    assert!(f.cue.set_muted(&mut f.p, f.vox, true));
    assert!(f.cue.set_phase(&mut f.p, f.vox, true));
    let s = f.cue.send_of(&f.p, f.vox).unwrap();
    assert_eq!((s.pan, s.mute, s.phase), (-0.5, true, true));
    // The bus already reaches Gtr: Gtr into the bus would close a loop.
    f.p.add_send(f.mon, f.gtr, 1.0, false, 0.0, SendChannels::default());
    assert!(!f.cue.commit_gain(&mut f.p, f.gtr, 1.0), "refused");
    assert!(
        !f.cue.commit_gain(&mut f.p, f.mon, 1.0),
        "the bus is not its own send"
    );
}

#[test]
fn only_tracks_in_the_mix_show_and_the_bus_is_the_master_column() {
    let mut f = fx();
    f.cue.commit_gain(&mut f.p, f.vox, 1.0);
    assert!(!f.cue.shows(&f.p, f.mon), "the bus has no strip");
    assert!(f.cue.shows(&f.p, f.gtr));
    f.cue.perform(&mut f.p, None, cm::ONLY_IN_MIX);
    assert!(f.cue.shows(&f.p, f.vox) && !f.cue.shows(&f.p, f.gtr));
    // The master is the main mix: asking for it leaves the cue mix.
    let master = f.p.master_track().unwrap();
    f.cue.set_bus(&f.p, Some(master));
    assert_eq!(f.cue.bus, None);
}

fn ids(rows: &[MenuRow]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for r in rows {
        match r {
            MenuRow::Item { id, label, .. } => out.push((*id, label.clone())),
            MenuRow::Submenu { title, rows } => {
                out.push((0, title.clone()));
                out.extend(ids(rows));
            }
            _ => {}
        }
    }
    out
}

#[test]
fn the_menus_enter_leave_set_every_tap_and_a_strips_tap() {
    let mut f = fx();
    f.cue.bus = None;
    let strip = ids(&f.cue.strip_items(&f.p, f.mon));
    assert_eq!(strip, [(cm::MIX_INTO, "Mix into Monitors".to_string())]);
    assert_eq!(
        f.cue.perform(&mut f.p, Some(f.mon), cm::MIX_INTO),
        CueOutcome::View
    );
    assert_eq!(f.cue.bus, Some(f.mon));
    f.cue.commit_gain(&mut f.p, f.vox, 1.0);
    f.p.add_send(f.gtr, f.mon, 1.0, false, 0.0, SendChannels::default());
    let section = ids(&f.cue.section(&f.p));
    println!("{section:?}");
    assert!(
        section
            .iter()
            .any(|(_, l)| l == "Tap for all 2 sends into this bus")
    );
    assert_eq!(
        f.cue.perform(&mut f.p, None, cm::TAP_ALL + 1),
        CueOutcome::Project
    );
    assert!(
        f.p.sends(f.vox)[0].tap == 0 && f.p.sends(f.gtr)[0].tap == 0,
        "all post"
    );
    let tap = ids(&f.cue.tap_menu(&f.p, f.vox).unwrap());
    assert_eq!(tap[0].1, "Pre-FX", "in signal order");
    f.cue.perform(&mut f.p, Some(f.vox), cm::TAP + 2);
    assert_eq!(f.p.sends(f.vox)[0].tap, 2);
    assert!(f.cue.tap_menu(&f.p, f.mon).is_none(), "the bus has no tap");
    f.cue.perform(&mut f.p, None, cm::BACK_TO_MAIN);
    assert_eq!(f.cue.bus, None);
    assert!(f.cue.section(&f.p).is_empty());
}

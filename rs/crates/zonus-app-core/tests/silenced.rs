//! Which tracks mute or solo greys (`silenced.rs`): what the engine keeps silent, and nothing a
//! heard track sounds through.

use zonus_app_core::silenced::SilenceNodes;
use zonus_app_core::track_layout::Automated;
use zonus_box::Uuid;
use zonus_model::project::Project;

struct Fx {
    p: Project,
    drums: Uuid,
    kick: Uuid,
    snare: Uuid,
    bass: Uuid,
    verb: Uuid,
}

/// Drums holds Kick and Snare; Bass and Verb stand alone, and Kick sends to Verb.
fn fx() -> Fx {
    let mut p = Project::new();
    p.ensure_master_track();
    let drums = p.add_track("Drums", Uuid::nil());
    let kick = p.add_track("Kick", Uuid::nil());
    let snare = p.add_track("Snare", Uuid::nil());
    p.set_track_parent(kick, drums);
    p.set_track_parent(snare, drums);
    let bass = p.add_track("Bass", Uuid::nil());
    let verb = p.add_track("Verb", Uuid::nil());
    p.add_send(kick, verb, 1.0, false, 0.0, Default::default());
    assert_eq!(p.sends(kick).len(), 1);
    Fx {
        p,
        drums,
        kick,
        snare,
        bass,
        verb,
    }
}

/// The greyed tracks' names, in the project's order.
fn greyed(p: &Project, automated: &[(Uuid, Automated)]) -> Vec<String> {
    let s = SilenceNodes::of(p).silenced(automated);
    (p.tracks().into_iter())
        .filter(|t| s.contains_key(t))
        .map(|t| p.track_name(t))
        .collect()
}

#[test]
fn a_mute_greys_its_track_and_a_folders_what_plays_through_it() {
    let mut f = fx();
    assert!(greyed(&f.p, &[]).is_empty());
    f.p.set_track_muted(f.bass, true);
    assert_eq!(greyed(&f.p, &[]), ["Bass"]);
    f.p.set_track_muted(f.drums, true);
    assert_eq!(greyed(&f.p, &[]), ["Drums", "Kick", "Snare", "Bass"]);
    f.p.set_master_send(f.snare, false);
    assert_eq!(
        greyed(&f.p, &[]),
        ["Drums", "Kick", "Bass"],
        "Snare does not play through the folder"
    );
}

#[test]
fn a_solo_greys_the_others_but_not_what_the_soloed_track_sounds_into() {
    let mut f = fx();
    f.p.set_track_soloed(f.bass, true);
    assert_eq!(greyed(&f.p, &[]), ["Drums", "Kick", "Snare", "Verb"]);
    f.p.set_track_soloed(f.bass, false);
    f.p.set_track_soloed(f.kick, true);
    assert_eq!(
        greyed(&f.p, &[]),
        ["Snare", "Bass"],
        "its folder and its send's target pass it on"
    );
    f.p.set_send_mute(f.kick, 0, true);
    assert_eq!(greyed(&f.p, &[]), ["Snare", "Bass", "Verb"]);
    f.p.set_track_solo_safe(f.verb, true);
    assert_eq!(greyed(&f.p, &[]), ["Snare", "Bass"]);
    f.p.set_track_soloed(f.kick, false);
    f.p.set_track_soloed(f.drums, true);
    assert_eq!(
        greyed(&f.p, &[]),
        ["Bass"],
        "a folder's solo reaches its children"
    );
    f.p.set_track_muted(f.drums, true);
    let s = SilenceNodes::of(&f.p).silenced(&[]);
    assert!(s[&f.drums].muted && !s[&f.drums].solo_cut);
}

#[test]
fn a_vcas_mute_and_solo_reach_its_members() {
    let mut f = fx();
    let vca = f.p.add_vca_track("Group");
    f.p.assign_to_vca(f.bass, vca);
    f.p.set_track_muted(vca, true);
    assert_eq!(greyed(&f.p, &[]), ["Bass", "Group"]);
    f.p.set_track_muted(vca, false);
    f.p.set_track_soloed(vca, true);
    assert_eq!(greyed(&f.p, &[]), ["Drums", "Kick", "Snare", "Verb"]);
    f.p.set_track_soloed(vca, false);
    f.p.set_track_soloed(f.bass, true);
    assert_eq!(
        greyed(&f.p, &[]),
        ["Drums", "Kick", "Snare", "Verb"],
        "the group of a heard track stays"
    );
}

#[test]
fn a_playing_mute_envelope_outranks_the_switch() {
    let mut f = fx();
    f.p.set_track_muted(f.bass, true);
    let at = |muted| Automated {
        muted: Some(muted),
        ..Default::default()
    };
    assert!(greyed(&f.p, &[(f.bass, at(false))]).is_empty());
    assert_eq!(greyed(&f.p, &[(f.verb, at(true))]), ["Bass", "Verb"]);
}

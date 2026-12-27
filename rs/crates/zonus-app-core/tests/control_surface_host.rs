//! The message-thread half of the MIDI control surface (C++ `ControlSurfaceHost`) without the
//! engine or the project: which source slots each mapping claims, what an arriving message is (its
//! monitor line, its action), the bank, a fader's pause before its undo step, the configurations,
//! the device chooser, and a configuration exported and imported.

use std::time::{Duration, Instant};

use zonus_app_core::control_surface_host::*;
use zonus_model::control_surface::{
    Address, AddressKind, Map, Mapping, Target, TargetKind, claim_key,
};

fn cc(channel: i32, number: i32) -> Address {
    Address {
        kind: AddressKind::Controller,
        channel,
        number,
    }
}

fn mapping(device: &str, a: Address, kind: TargetKind) -> Mapping {
    Mapping {
        device: device.into(),
        address: a,
        target: Target {
            kind,
            ..Target::default()
        },
        ..Mapping::default()
    }
}

#[test]
fn a_mapping_claims_on_its_device_or_on_every_source() {
    let mut host = SurfaceHost::default();
    let mut map = Map::default();
    map.mappings
        .push(mapping("", cc(1, 7), TargetKind::TrackGain));
    map.mappings
        .push(mapping("Pads", cc(1, 8), TargetKind::TrackPan));
    map.mappings
        .push(mapping("Unplugged", cc(1, 9), TargetKind::TrackPan));
    host.set_map(map);
    let sources = ["Keys".to_string(), "Pads".to_string()];
    let claims = host.claims(&sources);
    println!("claims {claims:?}");
    let k7 = claim_key(&cc(1, 7));
    let k8 = claim_key(&cc(1, 8));
    assert!(
        claims.contains(&(0, k7)) && claims.contains(&(1, k7)),
        "any device: every source"
    );
    assert_eq!(
        claims.iter().filter(|(_, k)| *k == k8).collect::<Vec<_>>(),
        [&(1, k8)]
    );
    assert!(
        !claims.iter().any(|(_, k)| *k == claim_key(&cc(1, 9))),
        "not plugged in: nothing"
    );
}

#[test]
fn a_message_is_monitored_and_a_mapped_one_acts() {
    let mut host = SurfaceHost::default();
    let mut map = Map::default();
    map.mappings
        .push(mapping("", cc(1, 7), TargetKind::TrackGain));
    host.set_map(map);
    let got = host.receive("Keys", &[0xB0, 7, 127], &|_| 0.0);
    println!("{got:?}");
    let m = got.monitored.expect("monitored");
    assert_eq!(
        (m.device.as_str(), m.address, m.raw),
        ("Keys", cc(1, 7), 127)
    );
    let a = got.action.expect("acts");
    assert_eq!(a.kind, TargetKind::TrackGain);
    assert!(
        a.value > 1.0,
        "the top of the fader is above unity: {}",
        a.value
    );

    let other = host.receive("Keys", &[0xB0, 10, 64], &|_| 0.0);
    assert!(
        other.monitored.is_some() && other.action.is_none(),
        "unmapped: monitored only"
    );
    assert!(
        host.receive("Keys", &[0xF8], &|_| 0.0).monitored.is_none(),
        "a clock is no control"
    );
}

#[test]
fn a_fader_waits_for_a_pause_before_its_undo_step() {
    let mut host = SurfaceHost::default();
    let t0 = Instant::now();
    let track = TrackRef::Track(zonus_box::Uuid::from_u128(1));
    host.schedule_commit(track, TargetKind::TrackGain, 0.5, t0);
    host.schedule_commit(
        track,
        TargetKind::TrackGain,
        0.7,
        t0 + Duration::from_millis(100),
    );
    assert!(
        host.due_commits(t0 + Duration::from_millis(300), false)
            .is_empty(),
        "still moving"
    );
    assert_eq!(
        host.next_commit_at(),
        Some(t0 + Duration::from_millis(100) + COMMIT_DELAY)
    );
    let due = host.due_commits(t0 + Duration::from_millis(460), false);
    assert_eq!(
        due,
        [Commit {
            track,
            kind: TargetKind::TrackGain,
            value: 0.7
        }],
        "one step, the last value"
    );
    assert!(host.next_commit_at().is_none());
    host.schedule_commit(track, TargetKind::TrackPan, 0.1, t0);
    assert_eq!(
        host.due_commits(t0, true).len(),
        1,
        "forced: everything now"
    );
}

#[test]
fn the_bank_moves_by_strips_and_a_strip_names_its_track() {
    let mut host = SurfaceHost::default();
    let tracks: Vec<zonus_box::Uuid> = (1..=10).map(zonus_box::Uuid::from_u128).collect();
    host.set_strip_count(4);
    assert_eq!(host.strip_track(&tracks, 2), Some(tracks[2]));
    host.bank_by(1, tracks.len());
    assert_eq!(host.bank(), 4);
    assert_eq!(host.strip_track(&tracks, 2), Some(tracks[6]));
    host.bank_by(1, tracks.len());
    host.bank_by(1, tracks.len());
    assert_eq!(host.bank(), 9, "held at the last track");
    assert_eq!(host.strip_track(&tracks, 2), None, "past the end");
    host.bank_by(-5, tracks.len());
    assert_eq!(host.bank(), 0);
}

#[test]
fn configurations_are_made_kept_unique_and_the_last_is_kept() {
    let mut host = SurfaceHost::default();
    assert_eq!(host.library().names(), ["Default"]);
    assert!(!host.remove_active(), "the last one stays");
    host.add_configuration("Mixing");
    host.duplicate_active("Mixing");
    println!("{:?}", host.library().names());
    assert_eq!(host.library().names(), ["Default", "Mixing", "Mixing 2"]);
    assert_eq!(host.library().active_index(), 2);
    host.rename_active("Default");
    assert_eq!(host.map().name, "Default 2", "unique on the way in");
    assert!(host.remove_active());
    assert_eq!(host.library().names(), ["Default", "Mixing"]);

    let text = host.export_configuration(1).expect("exported");
    assert_eq!(host.import(&text), Some(2));
    assert_eq!(host.library().names(), ["Default", "Mixing", "Mixing 2"]);
    assert_eq!(host.import("{\"something\": 1}"), None, "not ours");
}

#[test]
fn the_device_chooser_keeps_a_controller_that_is_not_plugged_in() {
    let mut host = SurfaceHost::default();
    let mut map = Map {
        device: "Old Desk".into(),
        ..Map::default()
    };
    map.mappings
        .push(mapping("Pads", cc(1, 8), TargetKind::TrackPan));
    host.set_map(map);
    let options = host.device_options(&["Keys".to_string()], &|n| n == "Keys");
    println!("{options:?}");
    assert_eq!(
        options,
        [
            DeviceOption {
                name: "Keys".into(),
                present: true,
                open: true
            },
            DeviceOption {
                name: "Old Desk".into(),
                present: false,
                open: false
            },
            DeviceOption {
                name: "Pads".into(),
                present: false,
                open: false
            },
        ]
    );
    assert_eq!(device_item_text(&options[1]), "Old Desk   (not connected)");
}

#[test]
fn the_library_is_kept_in_the_settings_folder() {
    let dir = std::env::temp_dir().join(format!("zonus-surface-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host = SurfaceHost::default();
    host.add_configuration("Mixing");
    host.save(&dir).unwrap();
    let back = SurfaceHost::load(&dir);
    assert_eq!(back.library().names(), ["Default", "Mixing"]);
    assert_eq!(back.library().active_index(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

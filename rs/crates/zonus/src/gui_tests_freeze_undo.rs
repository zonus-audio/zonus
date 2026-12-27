//! Unfreeze Track and its undo (C++ `toggleFreezeTrack`: the flag goes down, the file goes, the
//! audio stays cached on the track, so an accidental unfreeze is one click back). Through the
//! app's own Freeze command, Undo and Redo and Save, with a build of the project asking what the
//! engine plays: the capture, or the live chain.

use super::*;
use zonus_app_core::session::ProjectKind;
use zonus_box::Uuid;
use zonus_model::schema::key;

/// The freezing track, its capture's file and the copy the project was opened from.
fn target(f: &mut Fixture, tag: &str) -> Option<(PathBuf, PathBuf, Uuid, PathBuf)> {
    let (dir, copy) = corpus_copy("audio-plain.zproj", tag)?;
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let p = &f.app.session.project;
    let track = *p
        .tracks()
        .iter()
        .find(|t| !p.clip_ids(**t).is_empty() && !p.track_name(**t).contains("Muted"))
        .expect("a track with clips");
    let file = zonus_model::freeze_files::file_for(p.project_id(), track, p.freeze_dir());
    f.app.view.select_track(Some(track));
    Some((dir, copy, track, file))
}

fn flag(f: &Fixture, track: Uuid) -> bool {
    (f.app.session.project.track_box(track)).is_some_and(|b| b.get(key::FROZEN).to_bool())
}

fn peak(channels: &[Vec<f32>]) -> f32 {
    channels
        .iter()
        .flat_map(|c| c.iter())
        .fold(0.0f32, |m, v| m.max(v.abs()))
}

/// Freeze Track on the selected track, run to its end.
fn freeze(f: &mut Fixture) {
    f.command(commands::FREEZE_SELECTED_TRACK);
    assert!(f.app.freezing(), "rendering in the idle turns");
    while f.app.freezing() {
        f.with(|a, h| a.poll_lane_g(h, std::time::Instant::now()));
    }
}

/// What a build of the project plays for `track`: its capture's length and peak, or None when it
/// plays the live chain.
fn plays(f: &mut Fixture, track: Uuid) -> Option<(usize, f32)> {
    let off = (f.app.audio.handle)
        .offline_engine(&mut f.app.session.project)
        .expect("a build of the project");
    let t = off.engine.tracks().iter().find(|t| t.box_id() == track)?;
    if !t.is_frozen() {
        return None;
    }
    let source = t.frozen_audio()?;
    let mut ch = vec![vec![0.0f32; source.len()]; source.channels()];
    let mut dest: Vec<&mut [f32]> = ch.iter_mut().map(Vec::as_mut_slice).collect();
    source.read_offline(0, &mut dest);
    Some((source.len(), peak(&ch)))
}

#[test]
fn undoing_an_unfreeze_plays_the_capture_again_and_redo_drops_it() {
    let mut f = Fixture::new();
    let Some((dir, _, track, file)) = target(&mut f, "unfreeze-undo") else {
        return;
    };
    freeze(&mut f);
    assert!(
        flag(&f, track) && file.is_file(),
        "frozen, with its capture"
    );
    let capture = zonus_wav::read_file(&file).unwrap();
    let (len, level) = (capture.info.frames as usize, peak(&capture.channels));
    assert!(level > 0.0, "the capture sounds: peak {level}");
    let frozen = plays(&mut f, track).expect("plays the capture");
    assert_eq!(frozen.0, len, "plays the {len} samples written");

    f.command(commands::FREEZE_SELECTED_TRACK); // Unfreeze
    assert!(!flag(&f, track) && !file.exists(), "no flag, no file");
    assert!(plays(&mut f, track).is_none(), "the live chain plays");

    f.command(commands::UNDO);
    let again = plays(&mut f, track);
    assert!(flag(&f, track), "the flag is back up");
    assert!(
        again.is_some_and(|(n, p)| n == len && (p - level).abs() < 1.0e-6),
        "undo: engine plays {again:?}, the capture was {len} samples, peak {level}"
    );
    assert!(
        file.is_file(),
        "a project that claims a freeze has its file"
    );

    f.command(commands::REDO);
    assert!(!flag(&f, track), "redo: unfrozen");
    assert!(
        plays(&mut f, track).is_none() && !file.exists(),
        "redo: live chain, and no file claiming otherwise (file {})",
        file.exists()
    );

    f.command(commands::UNDO);
    let third = plays(&mut f, track);
    assert!(
        third.is_some_and(|(n, p)| n == len && (p - level).abs() < 1.0e-6),
        "undo again: engine plays {third:?}, capture {len} samples, peak {level}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_project_saved_after_the_undo_reopens_frozen() {
    let mut f = Fixture::new();
    let Some((dir, copy, track, file)) = target(&mut f, "unfreeze-undo-save") else {
        return;
    };
    freeze(&mut f);
    let level = peak(&zonus_wav::read_file(&file).unwrap().channels);
    f.command(commands::FREEZE_SELECTED_TRACK);
    f.command(commands::UNDO);
    assert!(
        f.with(|a, h| a.write(h, &copy, ProjectKind::Folder)),
        "saved"
    );
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let after = plays(&mut f, track);
    assert!(
        flag(&f, track) && after.is_some_and(|(_, p)| (p - level).abs() < 1.0e-6),
        "reopened: flag {}, engine plays {after:?}, capture peak {level}",
        flag(&f, track)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_project_saved_while_unfrozen_leaves_no_capture_in_its_bundle() {
    let mut f = Fixture::new();
    let Some((dir, copy, track, file)) = target(&mut f, "unfreeze-save") else {
        return;
    };
    freeze(&mut f);
    f.command(commands::FREEZE_SELECTED_TRACK);
    assert!(
        f.with(|a, h| a.write(h, &copy, ProjectKind::Folder)),
        "saved"
    );
    f.with(|a, _| a.open_path(&copy)).unwrap();
    assert!(
        !flag(&f, track) && !file.exists() && plays(&mut f, track).is_none(),
        "unfrozen, no file ({}), the live chain",
        file.exists()
    );
    let _ = std::fs::remove_dir_all(dir);
}

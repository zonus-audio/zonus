//! The missing look (C++ `missingmark`) where the app draws it: a clip whose media is gone, in the
//! arrangement, as a hatched placeholder saying so.

use super::*;

#[test]
fn a_clip_whose_file_is_gone_is_drawn_as_missing() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "missing-clip") else {
        return;
    };
    // One of its files gone before it opens, as when a bundle is copied without its media.
    let media = copy.join("media");
    let gone = std::fs::read_dir(&media)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "wav"))
        .expect("the corpus has a WAV");
    std::fs::remove_file(&gone).unwrap();
    let name = gone.file_name().unwrap().to_string_lossy().to_string();

    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let main = f.app.main_window().unwrap();
    super::fx::snapshot_window_if_asked(&mut f, main, "-missing-clip");
    let p = &f.app.session.project;
    let scene = f.app.arrangement.lanes_scene(p, &f.app.view);
    let missing: Vec<bool> = scene.clips.iter().map(|c| c.media_missing).collect();
    println!("{name} gone: clips missing {missing:?}");
    assert!(
        missing.iter().any(|m| *m),
        "a clip of {name} is drawn as missing"
    );
    assert!(missing.iter().any(|m| !*m), "the others are not");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without the device library every device of a project is a stand-in: each of its mixer insert
/// positions wears the missing look (C++ `paintInsertColumn`), as its block does in the FX panel.
#[test]
fn a_device_this_machine_cannot_make_is_marked_missing_in_the_mixer() {
    let Some((dir, copy)) = corpus_copy("fx-chains.zproj", "missing-inserts") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.with(|a, h| a.show_mixer(h.ui()));
    f.deliver();
    assert!(
        !f.app.mixer.stand_ins.is_empty(),
        "the devices are stand-ins"
    );
    let p = &f.app.session.project;
    let t = (p.tracks().into_iter())
        .max_by_key(|t| p.effect_ids(*t).len())
        .unwrap();
    // The docked mixer here is too short for its insert column: the cells it would draw.
    use zonus_app_core::mixer_columns::{InsertCell, chain_of, insert_cells};
    let chain = chain_of(p, t, f.app.fx.panel.registry());
    let cells = insert_cells(&chain, 8, &f.app.mixer.stand_ins);
    let devices = (cells.iter())
        .filter(|c| matches!(c, InsertCell::Device { .. }))
        .count();
    let missing = (cells.iter())
        .filter(|c| matches!(c, InsertCell::Device { missing: true, .. }))
        .count();
    println!("{devices} devices, {missing} missing");
    assert!(
        devices > 0 && missing == devices,
        "every device is drawn as missing: {cells:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// C++ `reportMissingMedia` and `locateMissingMedia`: the report counts the clips and offers
/// Locate..., which asks for the file by its name; the picked file's audio is read in under the
/// name the clips carry, they play again, and nothing is missing any more.
#[test]
fn locate_relinks_a_missing_file_and_the_clips_play_again() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "locate-media") else {
        return;
    };
    let media = copy.join("media");
    let gone = std::fs::read_dir(&media)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "wav"))
        .expect("the corpus has a WAV");
    // The file moved elsewhere, under another name, as a person finds it.
    let moved = dir.join("found elsewhere.wav");
    std::fs::rename(&gone, &moved).unwrap();
    let name = gone.file_name().unwrap().to_string_lossy().to_string();

    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    assert_eq!(
        f.app.session.project.missing_media(),
        std::slice::from_ref(&name)
    );
    let clips = f.app.session.project.missing_media_clip_count();
    f.s.answers.push_back(Some(0)); // Locate...
    f.s.files.push_back(vec![moved.clone()]);
    f.with(|a, h| a.report_missing(h));
    let report = f.s.alerts.first().expect("the report").clone();
    assert!(
        report.title == "1 media file not found"
            && report.text.contains(&name)
            && report.text.contains(&format!("{clips} clip"))
            && report.buttons.first().map(String::as_str) == Some("Locate..."),
        "said as C++ says it: {report:?}"
    );
    let p = &f.app.session.project;
    assert!(p.missing_media().is_empty(), "nothing missing any more");
    assert!(media.join(&name).is_file(), "read in under the clips' name");
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let p = &f.app.session.project;
    let scene = f.app.arrangement.lanes_scene(p, &f.app.view);
    assert!(
        scene.clips.iter().all(|c| !c.media_missing),
        "no clip is drawn as missing"
    );
    let named = (p
        .graph()
        .boxes_of_type(zonus_model::schema::types::AUDIO_CLIP))
    .filter(|b| b.get(zonus_model::schema::key::MEDIA).to_text() == name)
    .all(|b| b.get(zonus_model::schema::key::SOURCE_FILE).to_text() == "found elsewhere.wav");
    assert!(named, "and its clips say where the audio came from");
    let _ = std::fs::remove_dir_all(&dir);
}

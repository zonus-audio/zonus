//! Files dropped from the OS onto the lanes, as the shell delivers them: the outline while they
//! are over a track, a WAV imported onto it at the drop point, and several files off the tracks
//! asking where they go.

use super::*;
use std::time::{Duration, Instant};

/// A second of a 440 Hz tone at `rate`, stereo, written to `path`.
pub(super) fn tone(path: &Path, rate: u32) {
    let n = rate as usize;
    let s: Vec<f32> = (0..n)
        .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5)
        .collect();
    let spec = zonus_wav::WavSpec {
        channels: 2,
        sample_rate: rate,
        format: zonus_wav::SampleFormat::Int24,
    };
    zonus_wav::write_file(path, spec, None, &[&s, &s]).expect("a WAV written");
}

/// The import run to its end, as the loop would poll it.
pub(super) fn finish_import(f: &mut Fixture) {
    let until = Instant::now() + Duration::from_secs(20);
    while f.with(|a, h| a.poll_import(h, Instant::now())).is_some() {
        assert!(Instant::now() < until, "the import never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
    f.h.frame();
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zonus-drop-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_wav_dragged_over_a_track_is_outlined_and_dropped_lands_there_at_the_drop() {
    let dir = scratch("one");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let wav = dir.join("kick.wav");
    tone(&wav, rate);
    let track = f
        .app
        .session
        .project
        .add_track("Drums", zonus_box::Uuid::nil());
    f.app.view.set_snap_enabled(false);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let lane = *f
        .app
        .arrangement
        .lanes()
        .iter()
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == track)
        .expect("its lane");
    let (x, y) = (200.0, lane.top as f32 + 20.0);
    let at = zonus_ui::Point::new(o.x + x, o.y + y);
    let effect = f.h.drag_files_over(std::slice::from_ref(&wav), at);
    assert_eq!(effect, zonus_ui::DropEffect::Copy, "the lanes take it");
    f.deliver();
    let outline = f
        .app
        .arrangement
        .file_drop_outline(&f.app.session.project, &f.app.view, f.app.snap_playhead())
        .expect("an outline while it is over the track");
    let p = &f.app.session.project;
    let start =
        f.app
            .arrangement
            .sample_at_x(p, &f.app.view, f64::from(x) + f.app.arrangement.scroll_x);
    let want_w = f
        .app
        .arrangement
        .x_of_sample(p, &f.app.view, start + i64::from(rate))
        - f.app.arrangement.x_of_sample(p, &f.app.view, start);
    assert!(
        (outline.2 - want_w as f32).abs() <= 1.0,
        "as long as the file: {outline:?} vs {want_w} px"
    );
    assert_eq!(f.h.drop_files_here(), zonus_ui::DropEffect::Copy);
    f.deliver();
    assert!(f.app.arrangement.file_drag.is_none(), "the outline goes");
    finish_import(&mut f);
    let p = &f.app.session.project;
    let clips = p.clip_ids(track);
    assert_eq!(clips.len(), 1, "one clip on the track");
    let tc = p.time_conv();
    let b = p.graph().get_box(clips[0]).unwrap();
    let (s, l) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::length(b, &tc),
    );
    assert_eq!(
        (s, l),
        (start, i64::from(rate)),
        "at the drop, a second long"
    );
    let media = b.get(zonus_model::schema::key::MEDIA).to_text();
    let in_folder = p.media_dir().map(|d| d.join(&media));
    assert!(
        in_folder.as_ref().is_some_and(|f| f.is_file()),
        "copied into the project's media: {in_folder:?}"
    );
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn several_files_dropped_off_the_tracks_ask_where_and_go_on_new_tracks() {
    let dir = scratch("two");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let files = [dir.join("take 10.wav"), dir.join("take 2.wav")];
    for w in &files {
        tone(w, rate);
    }
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let before = f.app.session.project.tracks().len();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let below = zonus_ui::Point::new(o.x + 100.0, o.y + o.h - 10.0);
    f.h.drop_files(&files, below);
    f.deliver();
    assert_eq!(
        f.s.opened.last().map(|w| w.title.as_str()),
        Some("Import Audio"),
        "asked in the Import Audio dialog"
    );
    super::import_destination::choose_and_import(&mut f, "One new track per file");
    finish_import(&mut f);
    let p = &f.app.session.project;
    let tracks = p.tracks();
    assert_eq!(tracks.len(), before + 2, "a new track each");
    let names: Vec<String> = tracks[before..].iter().map(|t| p.track_name(*t)).collect();
    assert_eq!(names, ["take 2", "take 10"], "in natural order");
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn file_import_puts_the_chosen_file_on_the_selected_track_at_the_playhead() {
    let dir = scratch("menu");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let wav = dir.join("bass.wav");
    tone(&wav, rate);
    let p = &mut f.app.session.project;
    let first = p.add_track("First", zonus_box::Uuid::nil());
    let chosen = p.add_track("Bass", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(chosen));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.app.audio.transport().set_position(i64::from(rate) * 2);
    f.s.files.push_back(vec![wav]);
    f.command(commands::IMPORT_AUDIO);
    finish_import(&mut f);
    let p = &f.app.session.project;
    assert!(p.clip_ids(first).is_empty(), "not the first track");
    let clips = p.clip_ids(chosen);
    assert_eq!(clips.len(), 1, "on the selected one");
    let tc = p.time_conv();
    let b = p.graph().get_box(clips[0]).unwrap();
    assert_eq!(
        zonus_model::boxtime::start(b, &tc),
        i64::from(rate) * 2,
        "at the playhead"
    );
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_the_project_already_has_is_not_copied_again() {
    let dir = scratch("dedup");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let wav = dir.join("loop.wav");
    tone(&wav, rate);
    // The same bytes under another name and folder: the content check finds it too.
    let copy_dir = dir.join("elsewhere");
    std::fs::create_dir_all(&copy_dir).unwrap();
    let copy = copy_dir.join("loop copy.wav");
    std::fs::copy(&wav, &copy).unwrap();
    let track = f
        .app
        .session
        .project
        .add_track("Loops", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for file in [&wav, &wav, &copy] {
        f.s.files.push_back(vec![file.clone()]);
        f.command(commands::IMPORT_AUDIO);
        finish_import(&mut f);
    }
    let p = &f.app.session.project;
    let clips = p.clip_ids(track);
    assert_eq!(clips.len(), 3, "three clips placed");
    let media: Vec<String> = (clips.iter())
        .map(|c| {
            p.graph()
                .get_box(*c)
                .unwrap()
                .get(zonus_model::schema::key::MEDIA)
                .to_text()
        })
        .collect();
    assert!(
        media.iter().all(|m| *m == media[0]),
        "one media for all: {media:?}"
    );
    let folder = p
        .media_dir()
        .expect("the import's media folder")
        .to_path_buf();
    let wavs: Vec<_> = (std::fs::read_dir(&folder).unwrap().flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
        .map(|e| e.file_name())
        .collect();
    assert_eq!(wavs.len(), 1, "copied once: {wavs:?}");
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ `quickReuse`: a file the project already has by the checks that read nothing -- imported
/// before and untouched since -- is placed at once, with no import thread and no progress window,
/// as long as its first clip; and an original that is gone is placed from the media a clip
/// imported from that path names (placing it again from the Project Media list).
#[test]
fn a_file_the_project_has_is_placed_at_once_even_when_its_original_is_gone() {
    let dir = scratch("quick");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let wav = dir.join("loop.wav");
    tone(&wav, rate);
    let p = &mut f.app.session.project;
    let track = p.add_track("Loops", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.s.files.push_back(vec![wav.clone()]);
    f.command(commands::IMPORT_AUDIO);
    finish_import(&mut f);
    let first = f.app.session.project.clip_ids(track);
    assert_eq!(first.len(), 1, "the first import placed");
    let media_files = |f: &Fixture| {
        let folder = f.app.session.project.media_dir().unwrap().to_path_buf();
        std::fs::read_dir(folder).unwrap().count()
    };
    let files_before = media_files(&f);
    let box_of = |f: &Fixture, c| f.app.session.project.graph().get_box(c).unwrap().clone();
    let len_of = |f: &Fixture, c| {
        let p = &f.app.session.project;
        zonus_model::boxtime::length(p.graph().get_box(c).unwrap(), &p.time_conv())
    };
    let (media, length) = {
        let b = box_of(&f, first[0]);
        let key = zonus_model::schema::key::MEDIA;
        (b.get(key).to_text(), len_of(&f, first[0]))
    };

    for (what, file) in [("untouched", wav.clone()), ("gone", wav.clone())] {
        if what == "gone" {
            std::fs::remove_file(&wav).unwrap();
        }
        let before = f.app.session.project.clip_ids(track);
        f.s.files.push_back(vec![file]);
        f.command(commands::IMPORT_AUDIO);
        assert!(f.app.import.is_none(), "{what}: no import thread");
        let clips = f.app.session.project.clip_ids(track);
        assert_eq!(clips.len(), before.len() + 1, "{what}: placed at once");
        let last = *clips.iter().find(|c| !before.contains(c)).unwrap();
        let on = box_of(&f, last)
            .get(zonus_model::schema::key::MEDIA)
            .to_text();
        assert_eq!(on, media, "{what}: on the media the first import made");
        assert_eq!(len_of(&f, last), length, "{what}: as long as the first");
    }
    assert_eq!(media_files(&f), files_before, "nothing copied");
    let p = &f.app.session.project;
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_reaper_project_makes_a_new_unsaved_project_with_its_media() {
    let dir = scratch("rpp");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    std::fs::create_dir_all(dir.join("media")).unwrap();
    tone(&dir.join("media/kick.wav"), rate);
    // One track with one item on the kick, and one whose file is not there.
    let rpp = dir.join("Song.RPP");
    std::fs::write(
        &rpp,
        "<REAPER_PROJECT 0.1 \"7.09/macOS\" 1700000000 0\n  TEMPO 120 4 4\n  <TRACK\n    NAME \"Kick\"\n    <ITEM\n      POSITION 2\n      LENGTH 1\n      <SOURCE WAVE\n        FILE \"media/kick.wav\"\n      >\n    >\n    <ITEM\n      POSITION 4\n      LENGTH 1\n      <SOURCE WAVE\n        FILE \"media/gone.wav\"\n      >\n    >\n  >\n>\n",
    )
    .unwrap();
    let before = f.app.session.project.root();
    f.s.files.push_back(vec![rpp]);
    f.command(commands::IMPORT_REAPER_PROJECT);
    let until = Instant::now() + Duration::from_secs(20);
    while f
        .with(|a, h| a.poll_session_import(h, Instant::now()))
        .is_some()
    {
        assert!(Instant::now() < until, "the import never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
    let p = &f.app.session.project;
    assert_ne!(p.root(), before, "a new project");
    assert!(
        f.app.session.is_dirty() && f.app.session.save_path().is_none(),
        "never saved"
    );
    let kick = (p.tracks().into_iter())
        .find(|t| p.track_name(*t) == "Kick")
        .expect("the Kick track");
    let clips = p.clip_ids(kick);
    assert_eq!(clips.len(), 2, "both items");
    let media = |c| {
        p.graph()
            .get_box(c)
            .unwrap()
            .get(zonus_model::schema::key::MEDIA)
            .to_text()
    };
    let folder = p.media_dir().expect("its scratch media").to_path_buf();
    assert!(
        folder.join(media(clips[0])).is_file(),
        "the kick's audio read in: {}",
        media(clips[0])
    );
    // Missing media by its file name, as C++ `attachMedia` notes it: a Locate... behind it.
    assert_eq!(
        p.missing_media(),
        ["gone.wav"],
        "the gone file is missing media, not a failure"
    );
    // Matched by its source file's name (lane A2's `names_media`): drawn as missing, relinkable.
    assert!(
        p.is_clip_media_missing(clips[1]),
        "the clip draws as missing"
    );
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_imported_fx_chain_loads_what_is_here_and_holds_a_placeholder_for_the_rest() {
    use zonus_model::schema::key;
    let dir = scratch("rpp-fx");
    let mut f = Fixture::new();
    // This machine has the reverb (as a scan found it), not REAPER's own EQ.
    let reverb = zonus_plugin_api::PluginDescriptor {
        format: zonus_plugin_api::Format::Vst3,
        id: "2046504473616C633172666400000000".into(),
        name: "Dragonfly Hall Reverb".into(),
        vendor: "Michael Willis and Rob vd Berg".into(),
        version: String::new(),
        features: Vec::new(),
        description: String::new(),
        path: std::path::PathBuf::from("/Library/Audio/Plug-Ins/VST3/DragonflyHallReverb.vst3"),
    };
    f.app.fx.plugins.known = vec![reverb.clone()];
    let rpp = dir.join("Fx.RPP");
    std::fs::write(
        &rpp,
        "<REAPER_PROJECT 0.1 \"7.09/macOS\" 1700000000 0\n  <TRACK\n    NAME \"Keys\"\n    <FXCHAIN\n      SHOW 0\n      BYPASS 1 0 0\n      <VST \"VST3: Dragonfly Hall Reverb (Michael Willis and Rob vd Berg)\" DragonflyHallReverb.vst3 0 \"\" 285855749{2046504473616C633172666400000000} \"\"\n        AFByb2dyYW0gMQAQAAAA\n      >\n      BYPASS 0 0 0\n      <VST \"VST: ReaEQ (Cockos)\" reaeq.vst.dylib 0 \"\" 1919247729<56535472656571726561657100000000> \"\"\n        cWVlcu5e7f4CAAAAAQAAAAAAAAA=\n      >\n    >\n  >\n>\n",
    )
    .unwrap();
    f.s.files.push_back(vec![rpp]);
    f.command(commands::IMPORT_REAPER_PROJECT);
    let until = Instant::now() + Duration::from_secs(20);
    while f
        .with(|a, h| a.poll_session_import(h, Instant::now()))
        .is_some()
    {
        assert!(Instant::now() < until, "the import never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
    let p = &f.app.session.project;
    let keys = (p.tracks().into_iter())
        .find(|t| p.track_name(*t) == "Keys")
        .expect("the Keys track");
    let fx = p.effect_ids(keys);
    assert_eq!(fx.len(), 2, "both, in order");
    let b = |id| p.graph().get_box(id).unwrap();
    let id_of = |id| zonus_model::plugin::PluginRef::of(b(id)).unwrap().key();
    assert_eq!(
        id_of(fx[0]),
        zonus_engine::plugin_refs::stored_ref_of(&reverb).key(),
        "the reverb this machine has, by its own identifier"
    );
    assert!(b(fx[0]).get(key::BYPASS).to_bool(), "bypassed as it was");
    assert_eq!(
        id_of(fx[1]),
        "reaper:vst2:reaeq.vst.dylib",
        "a placeholder for REAPER's EQ"
    );
    assert!(
        !b(fx[1]).get(key::REAPER_STATE).to_text().is_empty(),
        "REAPER's state kept for a later converter"
    );
    let report =
        f.s.alerts
            .last()
            .map(|a| a.text.clone())
            .unwrap_or_default();
    assert!(
        report.contains("1 plug-in imported without its settings"),
        "{report}"
    );
    assert!(report.contains("ReaEQ"), "the placeholder named: {report}");
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ `ImportFlow`'s `runWithProgress`: an import shows "Importing audio..." with Cancel, and a
/// cancelled import places nothing, even when its thread had read the file by then.
#[test]
fn an_imports_cancel_places_nothing() {
    let dir = scratch("cancel");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let wav = dir.join("take.wav");
    tone(&wav, rate);
    let p = &mut f.app.session.project;
    let track = p.add_track("Vox", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.s.files.push_back(vec![wav]);
    f.command(commands::IMPORT_AUDIO);
    f.with(|a, h| a.show_import_window(h));
    let win = f.app.import_window().expect("the progress window");
    let main = f.h.window;
    f.h.set_window(win);
    f.h.frame();
    let spec = f.s.opened.last().expect("the window's spec").clone();
    assert_eq!(spec.title, "Importing audio\u{2026}", "titled as C++'s");
    f.h.click_on(Role::Button, Some("Cancel"));
    f.deliver();
    f.h.set_window(main);
    finish_import(&mut f);
    let p = &f.app.session.project;
    assert!(
        p.clip_ids(track).is_empty() && f.app.import_window().is_none(),
        "nothing placed, the window gone: {} clips",
        p.clip_ids(track).len()
    );
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

/// The media is read several files at once; each clip still gets its own file, and a file missing
/// among them is missing media. A file at another rate than the engine's is kept at its own
/// (zonus-media v0.7.0: the stream converts it as it plays), the original byte for byte.
#[test]
fn a_reaper_imports_files_read_side_by_side_each_land_on_their_own_clip() {
    let dir = scratch("rpp-parallel");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let other = if rate == 44_100 { 48_000 } else { 44_100 };
    std::fs::create_dir_all(dir.join("media")).unwrap();
    let names = ["a", "b", "c", "gone", "d", "e", "f"];
    let mut rpp =
        String::from("<REAPER_PROJECT 0.1 \"7.09/macOS\" 1700000000 0\n  TEMPO 120 4 4\n");
    for name in names {
        if name != "gone" {
            tone(&dir.join(format!("media/{name}.wav")), other);
        }
        rpp += &format!(
            "  <TRACK\n    NAME \"{name}\"\n    <ITEM\n      POSITION 0\n      LENGTH 1\n      <SOURCE WAVE\n        FILE \"media/{name}.wav\"\n      >\n    >\n  >\n"
        );
    }
    rpp += ">\n";
    let file = dir.join("Song.RPP");
    std::fs::write(&file, rpp).unwrap();
    f.s.files.push_back(vec![file]);
    f.command(commands::IMPORT_REAPER_PROJECT);
    let until = Instant::now() + Duration::from_secs(60);
    while f
        .with(|a, h| a.poll_session_import(h, Instant::now()))
        .is_some()
    {
        assert!(Instant::now() < until, "the import never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
    let p = &f.app.session.project;
    let folder = p.media_dir().expect("its scratch media").to_path_buf();
    for name in names {
        let track = (p.tracks().into_iter())
            .find(|t| p.track_name(*t) == name)
            .unwrap_or_else(|| panic!("the {name} track"));
        let clip = p.clip_ids(track)[0];
        let media = p
            .graph()
            .get_box(clip)
            .unwrap()
            .get(zonus_model::schema::key::MEDIA)
            .to_text();
        if name == "gone" {
            assert!(
                p.is_clip_media_missing(clip),
                "the gone file is missing media"
            );
            continue;
        }
        assert!(
            media.ends_with(&format!("_{name}.wav")),
            "{name}'s clip plays {name}'s file, not {media}"
        );
        let info = zonus_wav::read_info(folder.join(&media)).expect("its media read in");
        assert_eq!(info.spec.sample_rate, other, "{name} kept at its own rate");
        assert!(
            std::fs::read(folder.join(&media)).unwrap()
                == std::fs::read(dir.join(format!("media/{name}.wav"))).unwrap(),
            "{name}'s media is the original, byte for byte"
        );
    }
    assert_eq!(p.missing_media(), ["gone.wav"]);
    zonus_model::scratch_media::discard(p.root());
    let _ = std::fs::remove_dir_all(dir);
}

/// Hand-found: Cancel did nothing for as long as the files being read took to convert (half a minute
/// on a real project), since the window waited for the readers. It ends the import at once now, and
/// the scratch media the readers go on writing is gone once they stop.
#[test]
fn cancel_ends_a_reaper_import_at_once_while_its_files_still_convert() {
    let dir = scratch("rpp-cancel-slow");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    let other = if rate == 44_100 { 48_000 } else { 44_100 };
    std::fs::create_dir_all(dir.join("media")).unwrap();
    // Long enough at another rate that converting it outlasts the test's clicks by far.
    let n = other as usize * 20;
    let s: Vec<f32> = (0..n).map(|i| ((i % 100) as f32 / 100.0) - 0.5).collect();
    let spec = zonus_wav::WavSpec {
        channels: 2,
        sample_rate: other,
        format: zonus_wav::SampleFormat::Int24,
    };
    zonus_wav::write_file(dir.join("media/long.wav"), spec, None, &[&s, &s]).unwrap();
    let rpp = dir.join("Song.RPP");
    std::fs::write(
        &rpp,
        "<REAPER_PROJECT 0.1 \"7.09/macOS\" 1700000000 0\n  TEMPO 120 4 4\n  <TRACK\n    NAME \"Long\"\n    <ITEM\n      POSITION 0\n      LENGTH 20\n      <SOURCE WAVE\n        FILE \"media/long.wav\"\n      >\n    >\n  >\n>\n",
    )
    .unwrap();
    let before = f.app.session.project.root();
    f.s.files.push_back(vec![rpp]);
    f.command(commands::IMPORT_REAPER_PROJECT);
    let scratch_dir = zonus_model::scratch_media::dir_for(
        f.app
            .session_import
            .as_ref()
            .expect("the import runs")
            .project_root(),
    );
    let win = f
        .with(|a, h| a.show_session_import_window(h))
        .expect("the progress window");
    // The reader is on the file, converting it.
    let until = Instant::now() + Duration::from_secs(20);
    while !scratch_dir.join("media").is_dir() {
        assert!(Instant::now() < until, "the reader never began");
        std::thread::sleep(Duration::from_millis(10));
    }
    let main = f.h.window;
    f.h.set_window(win);
    f.h.frame();
    f.h.click_on(Role::Button, Some("Cancel"));
    f.deliver();
    f.h.set_window(main);
    assert!(
        f.with(|a, h| a.poll_session_import(h, Instant::now()))
            .is_none(),
        "the import ended at the first look after Cancel"
    );
    assert!(
        f.app.session_import.is_none(),
        "nothing left running in the app"
    );
    assert_eq!(
        f.app.session.project.root(),
        before,
        "the open project stays"
    );
    let until = Instant::now() + Duration::from_secs(120);
    while scratch_dir.exists() {
        assert!(Instant::now() < until, "the scratch media never went");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ "Importing REAPER project..." with Cancel: a cancelled import adopts nothing, and the open
/// project is the one that was open.
#[test]
fn a_cancelled_reaper_import_leaves_the_open_project() {
    let dir = scratch("rpp-cancel");
    let mut f = Fixture::new();
    let rate = f.app.audio.rate() as u32;
    std::fs::create_dir_all(dir.join("media")).unwrap();
    tone(&dir.join("media/kick.wav"), rate);
    let rpp = dir.join("Song.RPP");
    std::fs::write(
        &rpp,
        "<REAPER_PROJECT 0.1 \"7.09/macOS\" 1700000000 0\n  TEMPO 120 4 4\n  <TRACK\n    NAME \"Kick\"\n    <ITEM\n      POSITION 2\n      LENGTH 1\n      <SOURCE WAVE\n        FILE \"media/kick.wav\"\n      >\n    >\n  >\n>\n",
    )
    .unwrap();
    let before = f.app.session.project.root();
    f.s.files.push_back(vec![rpp]);
    f.command(commands::IMPORT_REAPER_PROJECT);
    let win = f
        .with(|a, h| a.show_session_import_window(h))
        .expect("the progress window");
    let spec = f.s.opened.last().expect("the window's spec").clone();
    assert_eq!(
        spec.title, "Importing REAPER project\u{2026}",
        "titled as C++'s"
    );
    let main = f.h.window;
    f.h.set_window(win);
    f.h.frame();
    f.h.click_on(Role::Button, Some("Cancel"));
    f.deliver();
    f.h.set_window(main);
    let until = Instant::now() + Duration::from_secs(20);
    while f
        .with(|a, h| a.poll_session_import(h, Instant::now()))
        .is_some()
    {
        assert!(Instant::now() < until, "the import never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        f.app.session.project.root(),
        before,
        "the open project stays"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ `ImportDestinationDialog`'s other two answers, for files dropped on a track: Takes makes
/// one comp group on it holding a take per file, One After Another lays them end to end on it.
#[test]
fn several_files_dropped_on_a_track_go_in_as_takes_or_one_after_another() {
    let dir = scratch("dest");
    let rate = f64::from(48_000u32);
    for (answer, tag, option) in [
        (1, "takes", "Takes in one comp"),
        (2, "sequential", "One after another"),
    ] {
        let mut f = Fixture::new();
        let r = f.app.audio.rate() as u32;
        let files = [
            dir.join(format!("{tag} a.wav")),
            dir.join(format!("{tag} b.wav")),
        ];
        for w in &files {
            tone(w, r);
        }
        let track = (f.app.session.project).add_track("Vox", zonus_box::Uuid::nil());
        f.with(|a, h| a.refresh_arrangement(h.ui()));
        f.deliver();
        let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
        let o = f.h.ui.rect(lanes).unwrap();
        let lane = (f.app.arrangement.lanes().iter())
            .find(|l| f.app.arrangement.rows.tracks[l.index].id == track)
            .copied()
            .expect("its lane");
        let on = zonus_ui::Point::new(o.x + 100.0, o.y + lane.top as f32 + 10.0);
        f.h.drop_files(&files, on);
        f.deliver();
        super::import_destination::choose_and_import(&mut f, option);
        finish_import(&mut f);
        let p = &f.app.session.project;
        assert_eq!(
            p.tracks().len(),
            1 + usize::from(p.master_track().is_some()),
            "{tag}: no new track"
        );
        let tc = p.time_conv();
        if answer == 1 {
            let groups = p.comp_group_ids(track);
            assert_eq!(groups.len(), 1, "takes: one comp group");
            assert_eq!(p.take_ids(groups[0]).len(), 2, "a take per file");
        } else {
            let clips = p.clip_ids(track);
            assert_eq!(clips.len(), 2, "one after another: two clips");
            let span = |c| {
                let b = p.graph().get_box(c).unwrap();
                let s = zonus_model::boxtime::start(b, &tc);
                (s, s + zonus_model::boxtime::length(b, &tc))
            };
            let (mut a, mut b) = (span(clips[0]), span(clips[1]));
            if b.0 < a.0 {
                std::mem::swap(&mut a, &mut b);
            }
            assert_eq!(
                b.0, a.1,
                "the second starts where the first ends: {a:?} {b:?}"
            );
            assert!((a.1 - a.0 - rate as i64).abs() <= 1, "a second each: {a:?}");
        }
        zonus_model::scratch_media::discard(p.root());
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// File > Import with a Standard MIDI File (C++ `MainComponentMidiFiles`): a file of one part and
/// no tempo of its own asks nothing and lands as a MIDI clip on the selected track, its note kept.
#[test]
fn file_import_of_a_midi_file_puts_its_part_on_the_selected_track() {
    let dir = scratch("midi");
    let mid = dir.join("riff.mid");
    // Format 0, 480 PPQN, middle C for a quarter note.
    let mut smf = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk\x00\x00\x00\x0d".to_vec();
    smf.extend_from_slice(&[
        0x00, 0x90, 0x3c, 0x64, 0x83, 0x60, 0x80, 0x3c, 0x00, 0x00, 0xff, 0x2f, 0x00,
    ]);
    std::fs::write(&mid, smf).unwrap();
    let mut f = Fixture::new();
    let track = (f.app.session.project).add_track("Keys", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.s.files.push_back(vec![mid]);
    f.command(commands::IMPORT_AUDIO);
    f.deliver();
    let p = &f.app.session.project;
    let clips = p.midi_clip_ids(track);
    assert_eq!(
        clips.len(),
        1,
        "a MIDI clip on the selected track; asked {:?}",
        f.s.alerts
    );
    let notes = p.midi_clip(clips[0]).unwrap().notes().to_vec();
    assert_eq!(notes.len(), 1, "its note");
    assert_eq!(notes[0].note_number, 60);
    let _ = std::fs::remove_dir_all(dir);
}

/// A file of another format is outlined as long as its header says too (C++ `lengthInSamples`):
/// a FLAC, read through zonus-media's probe, not decoded.
#[test]
fn a_flac_dragged_over_a_track_is_outlined_as_long_as_it_is() {
    let flac = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.deps/zonus-media/crates/zonus-media/tests/fixtures/tone.flac");
    if !flac.is_file() {
        println!("SKIPPED: no zonus-media fixture at {}", flac.display());
        return;
    }
    let probed = zonus_media::import::probe_file(&flac).unwrap();
    let mut f = Fixture::new();
    let rate = f.app.audio.rate();
    let track = f
        .app
        .session
        .project
        .add_track("Keys", zonus_box::Uuid::nil());
    f.app.view.set_snap_enabled(false);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes).unwrap();
    let lane = *f
        .app
        .arrangement
        .lanes()
        .iter()
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == track)
        .expect("its lane");
    let (x, y) = (200.0, lane.top as f32 + 20.0);
    f.h.drag_files_over(
        std::slice::from_ref(&flac),
        zonus_ui::Point::new(o.x + x, o.y + y),
    );
    f.deliver();
    let outline = f
        .app
        .arrangement
        .file_drop_outline(&f.app.session.project, &f.app.view, f.app.snap_playhead())
        .expect("an outline while it is over the track");
    let p = &f.app.session.project;
    let a = &f.app.arrangement;
    let start = a.sample_at_x(p, &f.app.view, f64::from(x) + a.scroll_x);
    let frames = probed.frames.unwrap() as f64 * rate / f64::from(probed.sample_rate);
    let want_w = a.x_of_sample(p, &f.app.view, start + frames.round() as i64)
        - a.x_of_sample(p, &f.app.view, start);
    assert!(
        want_w > 10 && (outline.2 - want_w as f32).abs() <= 1.0,
        "as long as the FLAC's {} frames at {} Hz: {outline:?} vs {want_w} px",
        probed.frames.unwrap(),
        probed.sample_rate
    );
}

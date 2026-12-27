//! A take whose file is missing makes no row in C++ (it builds no runtime clip for it, and
//! `ensureLanes` runs only for a built one), so everything that asks about rows -- the new-row
//! strip, a click on a row, a drop's free-row check, a recording's lane, the menu, Unpack, the
//! Inspector -- is asked of the takes that play. Two scenarios over three rows: "last" (the
//! row-2 file is missing: two rows) and "middle" (the row-1 file: three rows, the middle one empty).

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::arrangement_folds::first_take_on;
use zonus_app_core::track_layout::{
    DEFAULT_TRACK_HEIGHT, NEW_LANE_DROP_H, TAKE_ROW_HEIGHT_DEFAULT,
};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;

const SR: i64 = 48000;

struct Fx {
    p: Project,
    v: ViewState,
    a: Arrangement,
    cg: Uuid,
    takes: [Uuid; 3],
}

/// Three takes of a 10 s file on rows 0..2 of a comp from 1 s to 5 s; `missing` names the row
/// whose file is gone.
fn fx(missing: usize) -> Fx {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let t = p.add_track("Vocal", Uuid::nil());
    let cg = p.add_comp_group(t, SR, 4 * SR);
    let mut takes = [Uuid::nil(); 3];
    for (k, slot) in takes.iter_mut().enumerate() {
        let media = format!("{k}.wav");
        *slot = p.add_take(cg, &media, 0, 10 * SR, &format!("Take {k}"), k as i32);
        p.graph_mut().set(*slot, key::MEDIA, media.as_str());
        p.note_media_length(&media, Some(10 * SR));
    }
    p.note_missing_media(&format!("{missing}.wav"));
    p.set_comp_expanded(cg, true);
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    v.set_snap_enabled(false);
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 600.0);
    Fx { p, v, a, cg, takes }
}

fn row_y(k: i32) -> f32 {
    (DEFAULT_TRACK_HEIGHT + k * TAKE_ROW_HEIGHT_DEFAULT) as f32
}

#[test]
fn the_strip_under_the_rows_is_the_next_row_after_those_that_play() {
    use zonus_app_core::take_edit::TakeEdit;
    let mut f = fx(2);
    let rows = f.p.take_row_count(f.cg);
    // Take 1, slid with the option key onto the strip (under two rows, not three).
    let mid = row_y(1) + 27.0;
    let hit = f.a.take_edit_at(&f.p, &f.v, 112.0, mid, true).unwrap();
    let mut e = TakeEdit::press(&f.a, &f.p, hit, 112.0).unwrap();
    e.drag_to(&f.a, &f.p, &f.v, 140.0, row_y(rows) + 6.0, false, None);
    let scene = f.a.lanes_scene(&f.p, &f.v);
    let fold = &scene.folds[0];
    println!(
        "rows {rows}, drawn {}, strip target {:?}, strip at {}",
        fold.rows.len(),
        e.target_lane,
        fold.strip.0
    );
    assert_eq!(rows, 2);
    assert_eq!(fold.rows.len(), 2, "two rows are drawn");
    assert_eq!(e.target_lane, Some(2), "C++ `getNumLanes()`: the next row");
    assert_eq!(fold.strip.1 as i32, NEW_LANE_DROP_H);
}

#[test]
fn a_click_on_the_empty_middle_row_edits_no_take_and_a_drop_there_is_free() {
    let f = fx(1);
    assert_eq!(f.p.take_row_count(f.cg), 3, "the middle row stays");
    assert_eq!(first_take_on(&f.p, f.cg, 1), None);
    let hit = f.a.take_edit_at(&f.p, &f.v, 150.0, row_y(1) + 27.0, true);
    println!("hit on the empty row: {hit:?}");
    assert!(hit.is_none(), "no take is there to edit: {hit:?}");
    // A drop there: nothing plays on the row, though the missing take's window covers it.
    assert!(f.p.take_row_is_free(f.cg, 1, SR, 3 * SR));
    assert!(!f.p.take_row_is_free(f.cg, 0, SR, 3 * SR), "row 0 plays");
    // The unlit switches are still drawn on it.
    let mut f = f;
    let scene = f.a.lanes_scene(&f.p, &f.v);
    let c = &scene.folds[0].controls;
    assert_eq!(c.len(), 3, "a switch box on every row: {c:?}");
    assert!(c[1].take.is_nil() && !c[1].muted && !c[1].starred);
}

#[test]
fn a_recording_goes_after_the_rows_that_play_and_is_named_for_its_row() {
    use zonus_app_core::record_placement::{Placed, StopContext, place_audio};
    use zonus_engine::live_record::RecordedTake;
    use zonus_model::project::ImportedFile;
    let mut f = fx(2);
    let track = f.p.tracks()[0];
    let take = RecordedTake {
        track,
        file: Some("/tmp/rec.wav".into()),
        start_sample: 2 * SR,
        stop_sample: 3 * SR,
        visible_length: SR,
        source_offset: 0,
        frames: 0,
        dropped_frames: 0,
        midi_events: Vec::new(),
        midi_overflowed: false,
    };
    let media = ImportedFile {
        name: "Vox".into(),
        length: SR,
        source_file: String::new(),
        source_rate: SR as f64,
        media: "rec_0123456789ab_Vox.wav".into(),
    };
    let ctx = StopContext {
        rate: SR as f64,
        comp_mode: 2, // any overlap
        ..Default::default()
    };
    let placed = place_audio(&mut f.p, &take, &media, &ctx);
    assert_eq!(
        placed,
        Placed::Takes {
            comp: f.cg,
            count: 1
        }
    );
    let made = *f.p.take_ids(f.cg).last().unwrap();
    let name = f.p.graph().get_box(made).unwrap().get(key::NAME).to_text();
    println!(
        "lane {}, name {name:?}, active {}",
        f.p.take_lane(made),
        f.p.active_take(f.cg)
    );
    assert_eq!(f.p.take_lane(made), 2, "after two rows");
    assert_eq!(name, "Take 3");
    assert_eq!(f.p.active_take(f.cg), 2, "the newest take is active");
}

#[test]
fn a_comp_none_of_whose_takes_play_cannot_unpack_or_follow_the_tempo() {
    use zonus_app_core::arrangement::ClipKind;
    use zonus_app_core::clip_hit::{ClipHit, ClipZone};
    use zonus_app_core::clip_menu as clm;
    use zonus_app_core::menu_rows::MenuRow;
    let f = fx(0);
    let hit = ClipHit {
        id: f.cg,
        kind: ClipKind::Comp,
        zone: ClipZone::Body,
        track: 0,
        neighbor: None,
    };
    let enabled = |p: &Project, id: u32| {
        clm::clip_menu(p, &f.v, &hit, false, None)
            .iter()
            .find_map(|r| match r {
                MenuRow::Item { id: i, enabled, .. } if *i == id => Some(*enabled),
                _ => None,
            })
    };
    let (unpack, follow) = (
        zonus_app_core::commands::UNPACK_TAKES.0,
        clm::COMP_FOLLOW_TEMPO,
    );
    // Rows 1 and 2 still play, so both are on; then every file goes.
    assert_eq!(enabled(&f.p, unpack), Some(true));
    let mut p = f.p;
    p.note_missing_media("1.wav");
    p.note_missing_media("2.wav");
    println!(
        "all missing: unpack {:?}, follow {:?}",
        enabled(&p, unpack),
        enabled(&p, follow)
    );
    assert_eq!(enabled(&p, unpack), Some(false));
    assert_eq!(enabled(&p, follow), Some(false));
}

#[test]
fn unpack_makes_a_track_for_each_row_that_plays() {
    for (missing, names) in [(2, ["Take 0", "Take 1"]), (1, ["Take 0", "Take 2"])] {
        let mut f = fx(missing);
        let n = f.p.tracks().len();
        let made = f.p.unpack_takes_to_tracks(f.cg);
        let got: Vec<String> = made
            .iter()
            .map(|t| f.p.track_box(*t).unwrap().get(key::NAME).to_text())
            .collect();
        println!("missing row {missing}: {got:?}");
        assert_eq!(f.p.tracks().len(), n + 2, "missing row {missing}");
        assert_eq!(got, names);
    }
}

#[test]
fn a_selected_take_that_does_not_play_is_not_inspected_as_a_take() {
    use zonus_app_core::inspector::{Inspected, inspected, take_place};
    let mut f = fx(2);
    f.v.select_take(f.takes[2]);
    assert_ne!(inspected(&f.v, &f.p), Inspected::Take(f.takes[2]));
    assert_eq!(take_place(&f.p, f.takes[2]), None);
    f.v.select_take(f.takes[1]);
    assert_eq!(inspected(&f.v, &f.p), Inspected::Take(f.takes[1]));
    assert_eq!(take_place(&f.p, f.takes[1]), Some((f.cg, 1)));
}

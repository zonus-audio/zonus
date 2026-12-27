//! Files dropped into a take folder's row (C++ `insertTake` from a drop): takes where the row is
//! free, a clip on the track where it is not, one undo step.

use zonus_box::Uuid;
use zonus_model::project::{ImportDestination, ImportedFile, Project};

fn file(name: &str, length: i64) -> ImportedFile {
    ImportedFile {
        name: name.into(),
        length,
        source_file: format!("/tmp/{name}.wav"),
        source_rate: 48000.0,
        media: format!("import_{name}.wav"),
    }
}

/// The media lengths as the runtime reports them once it has read the files.
fn read(p: &mut Project, files: &[(&str, i64)]) {
    for (name, len) in files {
        p.note_media_length(&format!("import_{name}.wav"), Some(*len));
    }
}

#[test]
fn a_free_row_takes_takes_and_a_taken_stretch_gets_a_clip() {
    let mut p = Project::new();
    read(&mut p, &[("a", 4000), ("b", 1000), ("c", 500), ("d", 100)]);
    let t = p.add_track("A", Uuid::nil());
    let made = p.import_clip_batch(ImportDestination::CompTakes, t, 1000, &[file("a", 4000)]);
    let cg = made.comp_group;
    // Row 0 holds "a" over [1000, 5000).
    assert!(!p.take_row_is_free(cg, 0, 2000, 3000));
    assert!(p.take_row_is_free(cg, 1, 2000, 3000));
    let depth = p.graph().history_mark().depth;
    let got = p.import_into_take_lane(cg, 1, 2000, &[file("b", 1000), file("c", 500)]);
    assert_eq!(got.len(), 2);
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one undo step");
    let takes = p.take_ids(cg);
    assert_eq!(takes.len(), 3, "both became takes: {takes:?}");
    let w = p.take_window(takes[1], 1000).unwrap();
    assert_eq!((w.start, w.length), (2000, 1000), "b at the drop");
    let w = p.take_window(takes[2], 1000).unwrap();
    assert_eq!((w.start, w.length), (3000, 500), "c after it");

    // Row 0 is taken where "d" would go: it lands on the track as a clip.
    let got = p.import_into_take_lane(cg, 0, 1500, &[file("d", 100)]);
    assert_eq!(p.take_ids(cg).len(), 3);
    assert_eq!(p.clip_ids(t), got, "a clip on the comp's track");
}

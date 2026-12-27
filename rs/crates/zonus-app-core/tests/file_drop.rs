//! Files dropped on the lanes (C++ `filesDropped`, `importFilesToTrack`): natural name order, the
//! split into audio and MIDI, and what one file or several do.

use std::cmp::Ordering;
use std::path::PathBuf;

use zonus_app_core::file_drop::{AudioPlan, DropTarget, FileDrag, audio_plan, natural_cmp};
use zonus_box::Uuid;
use zonus_model::project::ImportDestination;

#[test]
fn numbers_in_names_sort_as_numbers() {
    assert_eq!(natural_cmp("take 2", "take 10"), Ordering::Less);
    assert_eq!(
        natural_cmp("Take 02", "take 2"),
        Ordering::Equal,
        "zeros and case aside"
    );
    assert_eq!(natural_cmp("b", "a10"), Ordering::Greater);
    let paths: Vec<PathBuf> = ["take 10.wav", "song.mid", "take 2.WAV", "notes.txt"]
        .iter()
        .map(PathBuf::from)
        .collect();
    let d = FileDrag::new(&paths, &|_| 0).expect("importable files");
    assert_eq!(
        d.audio,
        [PathBuf::from("take 2.WAV"), PathBuf::from("take 10.wav")]
    );
    assert_eq!(d.midi, [PathBuf::from("song.mid")]);
    assert_eq!(d.length, 0, "no header to read: no length");
    assert!(FileDrag::new(&[PathBuf::from("a.txt")], &|_| 0).is_none());
}

#[test]
fn one_file_goes_straight_on_and_several_ask() {
    let t = Uuid::new_v4();
    assert_eq!(
        audio_plan(1, DropTarget::Track(t)),
        AudioPlan::Batch {
            dest: ImportDestination::Sequential,
            track: Some(t)
        }
    );
    assert_eq!(
        audio_plan(1, DropTarget::NewTracks),
        AudioPlan::Batch {
            dest: ImportDestination::NewTracks,
            track: None
        }
    );
    assert_eq!(
        audio_plan(3, DropTarget::Track(t)),
        AudioPlan::Ask { track: Some(t) }
    );
    assert_eq!(
        audio_plan(3, DropTarget::NewTracks),
        AudioPlan::Ask { track: None }
    );
    let row = DropTarget::TakeRow { comp: t, lane: 1 };
    assert_eq!(
        audio_plan(3, row),
        AudioPlan::TakeRow { comp: t, lane: 1 },
        "a take row never asks"
    );
}

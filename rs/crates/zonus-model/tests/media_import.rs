//! One file of an import, the way the app imports it (C++ `importOrReuse`, `Tests_MediaDedup`'s
//! import half): a new file is copied into the media folder and learnt by the matcher; the same file
//! again, or a byte-identical copy, is that media -- nothing copied, its length read off the header;
//! a file that cannot be read says why.

use std::path::{Path, PathBuf};

use zonus_media::import::StreamTarget;
use zonus_media::source::ReadAhead;
use zonus_model::media_identity::{self, Matcher};
use zonus_model::media_import::import_or_reuse;

/// A 48 kHz stereo 16-bit WAV of `frames` frames.
fn wav(path: &Path, frames: usize) {
    wav_at(path, frames, 48000);
}

/// A stereo 16-bit WAV of `frames` frames at `rate`.
fn wav_at(path: &Path, frames: usize, rate: u32) {
    let data = frames * 4;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data as u32).to_le_bytes());
    for i in 0..frames * 2 {
        b.extend_from_slice(&((i % 1000) as i16 * 10).to_le_bytes());
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b).unwrap();
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-import-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_file_is_imported_once_and_is_that_media_after() {
    let d = dir("dedup");
    let (src, copy) = (d.join("in/Kick.wav"), d.join("elsewhere/Kick copy.wav"));
    wav(&src, 4800);
    wav(&copy, 4800);
    let media = d.join("media");
    let read_ahead = ReadAhead::start();
    let target = StreamTarget::new(media.clone(), &read_ahead);
    let probe: media_identity::Probe = Box::new(|_| Some((48000.0, 2)));
    let mut m = Matcher::new(Some(media.clone()), Vec::new(), None, probe);

    let first = import_or_reuse(
        &mut m,
        &src,
        48000.0,
        Some(&media),
        Some(&target),
        &mut |_| {},
    );
    let f = first.file.as_ref().expect("imported");
    assert!(first.reuse_media.is_none() && first.error.is_empty());
    assert_eq!((f.name.as_str(), f.length), ("Kick", 4800));
    assert!(
        media.join(&f.media).is_file(),
        "copied into the media folder as {}",
        f.media
    );
    assert_eq!(first.identity.name, f.media, "and learnt for the index");
    let in_media = std::fs::read_dir(&media).unwrap().count();

    for again in [&src, &copy] {
        let r = import_or_reuse(
            &mut m,
            again,
            48000.0,
            Some(&media),
            Some(&target),
            &mut |_| {},
        );
        let g = r.file.as_ref().expect("placed");
        assert_eq!(
            r.reuse_media.as_deref(),
            Some(f.media.as_str()),
            "{}",
            again.display()
        );
        assert_eq!((g.media.as_str(), g.length), (f.media.as_str(), 4800));
    }
    assert_eq!(
        std::fs::read_dir(&media).unwrap().count(),
        in_media,
        "nothing copied again"
    );

    let none = import_or_reuse(
        &mut m,
        &d.join("nope.wav"),
        48000.0,
        Some(&media),
        None,
        &mut |_| {},
    );
    assert!(
        none.file.is_none() && !none.error.is_empty(),
        "{}",
        none.error
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_at_another_rate_goes_into_the_project_at_its_own() {
    // A 44.1 kHz file into a 48 kHz project: the media folder keeps the original, so a later
    // switch to 44.1 kHz plays it and not a conversion of a conversion.
    let d = dir("own-rate");
    let src = d.join("in/Pad.wav");
    wav_at(&src, 4410, 44100);
    let media = d.join("media");
    let read_ahead = ReadAhead::start();
    let target = StreamTarget::new(media.clone(), &read_ahead);
    let probe: media_identity::Probe = Box::new(|_| Some((44100.0, 2)));
    let mut m = Matcher::new(Some(media.clone()), Vec::new(), None, probe);

    let first = import_or_reuse(
        &mut m,
        &src,
        48000.0,
        Some(&media),
        Some(&target),
        &mut |_| {},
    );
    let f = first.file.as_ref().expect("imported");
    let at_48k = zonus_media::resample::converted_len(4410, 44100.0, 48000.0) as i64;
    assert_eq!(
        (f.length, f.source_rate),
        (at_48k, 44100.0),
        "the engine's length, the file's rate"
    );
    assert_eq!(
        std::fs::read(media.join(&f.media)).unwrap(),
        std::fs::read(&src).unwrap(),
        "the original, byte for byte"
    );
    assert!(!first.identity.converted, "{:?}", first.identity);

    // The same file again is that media, measured at whichever rate the project now runs.
    let again = import_or_reuse(
        &mut m,
        &src,
        44100.0,
        Some(&media),
        Some(&target),
        &mut |_| {},
    );
    let g = again.file.as_ref().expect("placed");
    assert_eq!(again.reuse_media.as_deref(), Some(f.media.as_str()));
    assert_eq!(g.length, 4410, "at 44.1 kHz, the file's own length");
    let _ = std::fs::remove_dir_all(&d);
}

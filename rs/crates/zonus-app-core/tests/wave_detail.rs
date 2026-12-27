//! When a clip's waveform is read from its audio rather than its summary: by how far the view is
//! zoomed in, never by where the clip's edge cuts its first column, and once a stretch of audio.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_media::source::AudioSource;
use zonus_model::project::{ClipInput, Project};

const N: usize = 4 * 48000;

/// A streamed source that alternates between 0.5 and -0.5 every 32 samples, counting its reads.
#[derive(Default)]
struct Streamed(AtomicUsize);

fn value(i: i64) -> f32 {
    if i / 32 % 2 == 0 { 0.5 } else { -0.5 }
}

impl AudioSource for Streamed {
    fn channels(&self) -> usize {
        1
    }
    fn len(&self) -> usize {
        N
    }
    fn sample(&self, _: usize, index: i64) -> f32 {
        value(index)
    }
    fn magnitude(&self, _: usize, _: i64, _: usize) -> f32 {
        0.5
    }
    fn read_offline(&self, start: i64, dest: &mut [&mut [f32]]) {
        self.0.fetch_add(1, Ordering::Relaxed);
        for (i, v) in dest[0].iter_mut().enumerate() {
            *v = value(start + i as i64);
        }
    }
}

fn settle(a: &mut Arrangement) -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    let mut any = false;
    loop {
        let (arrived, more) = a.poll_wave_detail();
        any |= arrived;
        if !more {
            return any;
        }
        assert!(Instant::now() < until, "the audio never came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_zoom_decides_what_a_waveform_is_read_from_not_its_cut_first_column() {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    p.prepare_for_engine(48000.0);
    p.ensure_master_track();
    let track = p.add_track("Track", Uuid::nil());
    let dir = std::env::temp_dir().join(format!("zonus-wave-detail-{}", std::process::id()));
    let (media, peaks) = (dir.join("media"), dir.join("peaks"));
    std::fs::create_dir_all(&peaks).unwrap();
    let mut w = zonus_media::peaks::WaveformPeaks::default();
    w.build(&[(0..N as i64).map(value).collect()]);
    std::fs::write(peaks.join("clip_0.wfc"), w.to_bytes()).unwrap();
    p.set_media_folders(&media, &peaks);
    p.note_media_length("clip_0.wav", Some(N as i64));
    let clip = p.add_clip(
        track,
        &ClipInput {
            name: "take".into(),
            // At 857 samples a pixel, all but the last 86 samples of a column before its start.
            start: 771,
            length: N as i64,
            media: "clip_0.wav".into(),
            ..Default::default()
        },
        "/elsewhere/take.wav",
    );
    let mut v = ViewState::default();
    let source = Arc::new(Streamed::default());
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 1000.0);
    a.set_media_sources([("clip_0.wav".to_string(), source.clone() as _)].into());
    let cols = |a: &mut Arrangement, v: &ViewState| {
        let s = a.lanes_scene(&p, v);
        let c = s.clips.iter().find(|c| c.id == clip).unwrap();
        c.wave
            .as_ref()
            .expect("its summary is known")
            .wave
            .cols
            .clone()
    };

    assert_eq!((48000.0 * 0.5 / v.pixels_per_beat()).round(), 857.0);
    cols(&mut a, &v);
    assert!(!settle(&mut a));
    assert_eq!(
        source.0.load(Ordering::Relaxed),
        0,
        "the summary is fine enough"
    );

    // 21 samples a column: each lies in one half of the wave or across one edge of it.
    v.set_zoom_x(40.0);
    a.refresh(&p, &v);
    let both = |c: &[(f32, f32)]| c.iter().filter(|(lo, hi)| *lo < 0.0 && *hi > 0.0).count();
    let summary = cols(&mut a, &v);
    assert!(
        both(&summary) + 2 >= summary.len(),
        "drawn from the summary, and at once"
    );
    assert!(settle(&mut a), "the audio came");
    let read = source.0.load(Ordering::Relaxed);
    let audio = cols(&mut a, &v);
    assert!(
        both(&audio) < audio.len() * 3 / 4,
        "{} of {}",
        both(&audio),
        audio.len()
    );
    // Drawn again and again, scrolled a little: nothing is read again.
    for x in 0..20 {
        a.scroll_to(&v, f64::from(x), 0.0);
        cols(&mut a, &v);
        settle(&mut a);
    }
    assert_eq!(source.0.load(Ordering::Relaxed), read);
    let _ = std::fs::remove_dir_all(dir);
}

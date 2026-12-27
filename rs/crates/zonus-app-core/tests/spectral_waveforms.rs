//! Coloured-by-frequency and spectrogram waveforms through the arrangement's scene: a paint asks
//! for what its library lacks, the library computes it from the source it is given, and the next
//! scene colours each column or carries the spectrogram's picture. The mode is the project's or
//! the clip's own, chosen through the clip's Waveform submenu.

use std::time::{Duration, Instant};

use zonus_app_core::arrangement::{Arrangement, WaveDraw};
use zonus_app_core::clip_waveform_menu::{self as wm, waveform_menu};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::spectral_colours::{Palette, QUIET_ARGB};
use zonus_app_core::spectral_view::{Analysis, Wanted};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_media::source::make_ram_source;
use zonus_model::project::{ClipInput, Project, WaveformDisplay};
use zonus_model::spectral_library::SpectralLibrary;

const SR: f64 = 48000.0;
const N: usize = 48000;

struct Fx {
    p: Project,
    clip: Uuid,
    channels: Vec<Vec<f32>>,
    dir: std::path::PathBuf,
}

/// A stereo clip two seconds long: silent for a second, then a 1 kHz sine at 0.5; its summary
/// beside the project as a save writes it.
fn fx(tag: &str) -> Fx {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.ensure_master_track();
    p.set_tempo(120.0);
    let track = p.add_track("Vox", Uuid::nil());
    let dir = std::env::temp_dir().join(format!("zonus-spectral-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (media, peaks) = (dir.join("media"), dir.join("peaks"));
    std::fs::create_dir_all(&media).unwrap();
    std::fs::create_dir_all(&peaks).unwrap();
    let mut tone = vec![0.0f32; 2 * N];
    for (i, s) in tone[N..].iter_mut().enumerate() {
        *s = 0.5 * (std::f64::consts::TAU * 1000.0 * i as f64 / SR).sin() as f32;
    }
    let channels = vec![tone.clone(), tone];
    let mut w = zonus_media::peaks::WaveformPeaks::default();
    w.build(&channels);
    std::fs::write(peaks.join("clip_0.wfc"), w.to_bytes()).unwrap();
    p.set_media_folders(&media, &peaks);
    p.note_media_length("clip_0.wav", Some(2 * N as i64));
    let clip = p.add_clip(
        track,
        &ClipInput {
            name: "tone".into(),
            start: 0,
            length: 2 * N as i64,
            media: "clip_0.wav".into(),
            ..Default::default()
        },
        "/elsewhere/tone.wav",
    );
    Fx {
        p,
        clip,
        channels,
        dir,
    }
}

fn arrangement(f: &Fx, v: &ViewState) -> Arrangement {
    let mut a = Arrangement::default();
    let library = SpectralLibrary::new(|| true);
    library.set_store_dir(f.p.peaks_dir());
    a.spectral.set_library(Some(library));
    a.refresh(&f.p, v);
    a.set_size(v, 800.0, 1000.0);
    a
}

fn wave(a: &mut Arrangement, f: &Fx, v: &ViewState) -> (WaveDraw, bool) {
    let s = a.lanes_scene(&f.p, v);
    let c = s.clips.iter().find(|c| c.id == f.clip).unwrap();
    (
        c.wave.clone().expect("its summary is known"),
        c.spectral_body,
    )
}

/// What the scene asked for, handed to the library with the clip's audio, and waited for.
fn deliver(a: &mut Arrangement, f: &Fx, analysis: Analysis) -> Vec<Wanted> {
    let wanted = a.spectral.take_wanted();
    let source = make_ram_source(f.channels.clone());
    let lib = a.spectral.library().unwrap();
    for w in &wanted {
        match w.analysis {
            Analysis::Bands => lib.request_bands(w.fingerprint, source.clone(), SR, w.priority),
            Analysis::Spectrogram => {
                lib.request_spectrogram(w.fingerprint, source.clone(), SR, w.priority)
            }
        }
    }
    let fp = wanted.first().map_or(0, |w| w.fingerprint);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        a.spectral.poll();
        let lib = a.spectral.library().unwrap();
        let here = match analysis {
            Analysis::Bands => lib.bands_for(fp).is_some(),
            Analysis::Spectrogram => lib.spectrogram_for(fp).is_some(),
        };
        if here {
            break;
        }
        assert!(Instant::now() < deadline, "no analysis arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
    wanted
}

/// Where in the palette `c` is: the step it matches, 0..1.
fn place(p: &Palette, c: u32) -> Option<f32> {
    (0..256).map(|i| i as f32 / 255.0).find(|&t| p.at(t) == c)
}

#[test]
fn coloured_by_frequency_asks_for_the_bands_then_colours_each_column() {
    let mut f = fx("bands");
    let v = ViewState::default();
    let mut a = arrangement(&f, &v);
    let (plain, body) = wave(&mut a, &f, &v);
    assert!(plain.wave.colours.is_empty() && !body, "plain by default");
    assert!(
        a.spectral.take_wanted().is_empty(),
        "nothing asked for plain"
    );

    f.p.set_view_waveform_display(WaveformDisplay::Coloured);
    let (w, body) = wave(&mut a, &f, &v);
    assert!(body, "a dark body as soon as the mode says so");
    assert!(
        w.wave.colours.is_empty(),
        "drawn plain until the bands arrive"
    );
    let wanted = deliver(&mut a, &f, Analysis::Bands);
    assert_eq!(wanted.len(), 1, "{wanted:?}");
    assert_eq!(
        (wanted[0].media.as_str(), wanted[0].priority),
        ("clip_0.wav", 1),
        "the media on screen, at the front of the queue"
    );

    let (w, _) = wave(&mut a, &f, &v);
    assert_eq!(
        w.wave.colours.len(),
        w.wave.cols.len(),
        "a colour per column per lane"
    );
    // Columns 2 px in: column 10 is in the silent second, 80 in the tone's.
    let lanes = w.wave.lanes;
    assert_eq!(w.wave.colours[10 * lanes], QUIET_ARGB, "silence is grey");
    let palette = Palette::new(0.0, 270.0, false);
    let t = place(&palette, w.wave.colours[80 * lanes]).expect("a palette colour");
    // 1 kHz in the full range 30 Hz .. 16 kHz, the octave bands' centroid around it.
    let expect = ((1000.0f64 / 30.0).log2() / (16000.0f64 / 30.0).log2()) as f32;
    assert!(
        (t - expect).abs() < 0.1,
        "1 kHz at {t}, expected about {expect}"
    );
    let _ = std::fs::remove_dir_all(&f.dir);
}

#[test]
fn a_clip_of_its_own_shows_a_spectrogram_with_the_tone_where_its_frequency_is() {
    let mut f = fx("spectro");
    let v = ViewState::default();
    let mut a = arrangement(&f, &v);
    let track = f.p.track_of_clip(f.clip).unwrap();
    let ticked = |rows: &[MenuRow], id: u32| {
        rows.iter().find_map(|r| match r {
            MenuRow::Item {
                id: i,
                checked,
                enabled,
                ..
            } if *i == id => Some((*checked, *enabled)),
            _ => None,
        })
    };
    let MenuRow::Submenu { rows, .. } = waveform_menu(&f.p, f.clip, track) else {
        panic!("a submenu");
    };
    assert_eq!(ticked(&rows, wm::PROJECT_DEFAULT), Some((Some(true), true)));
    let range_rows = |rows: &[MenuRow]| match rows
        .iter()
        .find(|r| matches!(r, MenuRow::Submenu { title, .. } if title == "Spectrogram Range"))
    {
        Some(MenuRow::Submenu { rows, .. }) => rows.clone(),
        _ => panic!("the range submenu"),
    };
    assert_eq!(
        ticked(&range_rows(&rows), wm::RANGE),
        Some((Some(true), false)),
        "the range only for a spectrogram"
    );

    // Spectrogram, the clip's own (the third mode after Plain and Coloured).
    assert!(wm::perform_waveform(&mut f.p, &[f.clip], wm::MODE + 2));
    assert_eq!(
        f.p.view_waveform_display(),
        WaveformDisplay::Plain,
        "the project's stays"
    );
    let MenuRow::Submenu { rows, .. } = waveform_menu(&f.p, f.clip, track) else {
        panic!("a submenu");
    };
    assert_eq!(ticked(&rows, wm::MODE + 2), Some((Some(true), true)));
    assert_eq!(
        ticked(&range_rows(&rows), wm::RANGE),
        Some((Some(true), true))
    );

    wave(&mut a, &f, &v);
    deliver(&mut a, &f, Analysis::Spectrogram);
    let (w, body) = wave(&mut a, &f, &v);
    assert!(body);
    let (p, range) = w.picture.clone().expect("the spectrogram's picture");
    assert_eq!(range, (30.0, 16000.0), "Full");
    assert_eq!(
        p.width as usize * w.wave.lanes,
        w.wave.cols.len(),
        "a column per column"
    );
    assert_eq!(p.height, w.h.round() as u32);
    // In the tone's second, the brightest row of the top lane is where 1 kHz is on the log axis.
    let lane_h = p.height as f32 / w.wave.lanes as f32;
    let x = 80usize;
    let bright = |y: usize| {
        let px = &p.rgba[(y * p.width as usize + x) * 4..][..3];
        px.iter().map(|&c| u32::from(c)).sum::<u32>()
    };
    let top = (0..lane_h as usize).max_by_key(|&y| bright(y)).unwrap();
    let frac = (1000.0f64 / 30.0).ln() / (16000.0f64 / 30.0).ln();
    let expect = (1.0 - frac) as f32 * lane_h;
    assert!(
        (top as f32 - expect).abs() <= 3.0,
        "1 kHz at row {top}, expected about {expect} of {lane_h}"
    );
    let silent = (0..lane_h as usize).map(|y| {
        let px = &p.rgba[(y * p.width as usize + 10) * 4..][..3];
        px.iter().map(|&c| u32::from(c)).sum::<u32>()
    });
    assert!(silent.max().unwrap() < 30, "the silent second near black");
    let _ = std::fs::remove_dir_all(&f.dir);
}

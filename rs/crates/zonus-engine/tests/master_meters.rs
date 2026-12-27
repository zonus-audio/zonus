//! The master's output level, correlation and BS.1770 loudness on the live engine (C++
//! `AudioEngine::getOutputMeter`, `getCorrelation` and `getLoudness`, fed in `AudioEngineRender` after the master bus
//! and before the click, never offline): what the mixer's master column reads, lock-free, on the
//! message thread.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_dsp::LoudnessMeter;
use zonus_engine::engine::Engine;
use zonus_engine::offline_renderer::{Options, render};
use zonus_engine::runtime::build;
use zonus_engine::transport::Transport;
use zonus_model::project::{ClipInput, Project};
use zonus_wav::{SampleFormat, WavSpec};

use crate::devices_fixture::{BLOCK, FakeFactory, LiveRig, SR, live_rig, opts};

/// Long enough for the meter's smoothing (a tenth per block) to settle: 64 blocks.
const LEN: usize = 64 * BLOCK;

/// A project of one stereo clip, its right channel `right` times its left (a 1 kHz sine).
fn stereo(name: &str, right: f32) -> Project {
    let dir = std::env::temp_dir().join(format!("zonus-master-meters-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.wav"));
    let l: Vec<f32> = (0..LEN)
        .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / SR as f32).sin())
        .collect();
    let r: Vec<f32> = l.iter().map(|v| v * right).collect();
    let spec = WavSpec {
        channels: 2,
        sample_rate: SR as u32,
        format: SampleFormat::Float32,
    };
    zonus_wav::write_file(&path, spec, None, &[&l, &r]).unwrap();
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("T", Uuid::nil());
    let input = ClipInput {
        name: "sine".into(),
        length: LEN as i64,
        source_rate: SR,
        media: path.to_string_lossy().into_owned(),
        ..ClipInput::default()
    };
    p.add_clip(t, &input, "");
    p.ensure_master_track();
    p
}

/// The live engine after playing `p` for a while.
fn played(p: &mut Project) -> LiveRig {
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(p).unwrap();
    rig.handle.transport().play();
    rig.play(LEN / BLOCK - 2);
    rig
}

/// The correlation the live engine reads after playing `p` for a while.
fn live_correlation(p: &mut Project) -> f32 {
    played(p).handle.live().correlation()
}

#[test]
fn the_live_master_reads_its_correlation() {
    let same = live_correlation(&mut stereo("same", 1.0));
    assert!(same > 0.99, "the same on both sides: {same}");
    let inverted = live_correlation(&mut stereo("inverted", -1.0));
    assert!(inverted < -0.99, "one side inverted: {inverted}");
}

#[test]
fn the_live_master_reads_its_output_level_per_channel() {
    let rig = played(&mut stereo("level", -0.5));
    let m = rig.handle.live().output_meter();
    let peaks = (m.read_peak(0), m.read_peak(1));
    assert!(
        (peaks.0 - 0.5).abs() < 0.01 && (peaks.1 - 0.25).abs() < 0.01,
        "left at 0.5, right at half that: {peaks:?}"
    );
    assert_eq!(
        m.read_peak(0),
        0.0,
        "a read takes the peak since the last one"
    );
}

#[test]
fn an_offline_render_leaves_the_correlation_alone() {
    let mut p = stereo("offline", -1.0);
    let mut e = Engine::new(Arc::new(Transport::new()));
    build(&mut p, &mut e, &opts()).unwrap();
    let before = e.live().correlation();
    render(
        &mut e,
        &Options {
            from: 0,
            to: LEN as i64,
            tail: 0,
            track_index: -1,
        },
        &mut |_| true,
    )
    .unwrap();
    assert_eq!(
        e.live().correlation(),
        before,
        "a bounce is not what anybody listened to"
    );
    assert_eq!(e.live().output_meter().read_peak(0), 0.0, "nor its level");
    let loud = e.live().loudness();
    assert!(
        loud.momentary_lufs() == LoudnessMeter::SILENCE_FLOOR
            && loud.integrated_lufs() == LoudnessMeter::SILENCE_FLOOR,
        "nor its loudness: {} momentary, {} integrated",
        loud.momentary_lufs(),
        loud.integrated_lufs()
    );
}

#[test]
fn the_live_master_reads_its_loudness_and_restarts_the_integrated_one() {
    // What the master plays, measured by the same meter on its own: the engine must read that --
    // and, the meter being BS.1770's, a stereo 1 kHz sine of peak 0.5 reads -6.02 LUFS (EBU Tech
    // 3341). zonus-dsp v0.3.1 fixed a K-weighting shelf 0.26 LU low, which the C++ meter had.
    let mut rig = played(&mut stereo("loudness", 1.0));
    let sine: Vec<f32> = (0..LEN)
        .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / SR as f32).sin())
        .collect();
    let mut alone = LoudnessMeter::new();
    alone.prepare(SR);
    for b in sine.chunks(BLOCK).take(LEN / BLOCK - 2) {
        alone.process(&[b, b], b.len());
    }
    let loud = std::sync::Arc::clone(rig.handle.live().loudness());
    let (m, i) = (loud.momentary_lufs(), loud.integrated_lufs());
    let (want_m, want_i) = (alone.momentary_lufs(), alone.integrated_lufs());
    assert!(
        (m - want_m).abs() < 0.05 && (i - want_i).abs() < 0.15,
        "momentary {m} against {want_m}, integrated {i} against {want_i}"
    );
    let norm = 20.0 * 0.5f32.log10();
    assert!(
        (m - norm).abs() < 0.1,
        "momentary {m}, BS.1770 wants {norm}"
    );
    loud.reset_integrated();
    rig.play(1);
    assert_eq!(
        loud.integrated_lufs(),
        LoudnessMeter::SILENCE_FLOOR,
        "restarted at the next block, as the master meter's click does in C++"
    );
    assert!(
        (loud.momentary_lufs() - want_m).abs() < 0.05,
        "the momentary one runs on: {}",
        loud.momentary_lufs()
    );
}

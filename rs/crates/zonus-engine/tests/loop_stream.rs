//! A loop over STREAMED media (the person's report, 2026-10-25: a short pause in the sound each
//! time the playhead came back from the loop's end). A streamed source answers a frame it does not
//! hold with silence and a request to its read-ahead thread; playing on, it asks for the next
//! window halfway through each, but a wrap jumps back to the loop's start, whose window a loop
//! longer than the source's windows has long given up -- so the first block after each wrap was
//! silent.

use std::time::Duration;

use crate::devices_fixture;
use devices_fixture::*;

/// The source's window, in frames: the clip (`LEN`) is sixteen of them.
const WINDOW: usize = BLOCK;

/// Plays `blocks` one at a time, as a device would, with time between them for the read-ahead
/// thread; channel 0 of each. The thread looks every 20 ms, and a virtual machine's timers can be
/// that late again.
fn play_paced(rig: &mut LiveRig, blocks: usize) -> Vec<Vec<f32>> {
    (0..blocks)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(100));
            rig.play(1)
        })
        .collect()
}

#[test]
fn a_loop_over_streamed_media_comes_back_without_a_gap() {
    let (mut p, _) = project("loop-stream");
    let mut rig = live_rig(FakeFactory::default());
    rig.handle
        .set_stream_media(Some(zonus_engine::runtime_clips::StreamMedia {
            read_ahead: std::sync::Arc::new(zonus_media::source::ReadAhead::start()),
            window_frames: WINDOW,
            blocking_reads: false,
        }));
    rig.handle.rebuild(&mut p).unwrap();
    // Twelve blocks a pass: twelve windows, three times what a source keeps.
    let (start, end) = (0, 12 * BLOCK as i64);
    let t = rig.handle.transport().clone();
    t.set_loop(start, end);
    t.set_loop_enabled(true);
    t.set_position(start);
    rig.handle.prime(start, end);
    t.play();
    let blocks = play_paced(&mut rig, 3 * 12);
    // Every block after the first plays the clip's 0.5 whole: no silent run at a pass's head.
    let silent: Vec<(usize, usize)> = blocks
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, b)| (i, b.iter().filter(|v| v.abs() < 0.25).count()))
        .filter(|&(_, n)| n > 0)
        .collect();
    assert!(
        silent.is_empty(),
        "(block, silent samples) -- the passes start at blocks 12 and 24: {silent:?}"
    );
}

/// Windows of the shared file's two readers, in blocks.
const SHARED_WINDOW: usize = 4;

/// Two tracks reading ONE file twenty windows apart, over a loop of six windows: the (block,
/// silent samples) runs where either of them was missing.
fn gaps_of_two_tracks_on_one_file(name: &str, looping: bool) -> Vec<(usize, usize)> {
    use zonus_box::Uuid;
    use zonus_model::project::ClipInput;

    let window = SHARED_WINDOW * BLOCK;
    let frames = 40 * window;
    let dir = std::env::temp_dir().join(format!("zonus-loop-stream-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("shared.wav");
    let spec = zonus_wav::WavSpec {
        channels: 2,
        sample_rate: SR as u32,
        format: zonus_wav::SampleFormat::Float32,
    };
    let dc = vec![0.25; frames];
    zonus_wav::write_file(&wav, spec, None, &[&dc, &dc]).unwrap();

    let mut p = zonus_model::project::Project::new();
    p.set_sample_rate(SR);
    for (track, offset) in [("A", 0), ("B", 20 * window)] {
        let t = p.add_track(track, Uuid::nil());
        let input = ClipInput {
            name: "shared".into(),
            length: frames as i64,
            source_rate: SR,
            media: wav.to_string_lossy().into_owned(),
            ..ClipInput::default()
        };
        let c = p.add_clip(t, &input, "");
        p.trim_clip(c, 0, offset as i64, (12 * window) as i64);
    }
    p.ensure_master_track();

    let mut rig = live_rig(FakeFactory::default());
    rig.handle
        .set_stream_media(Some(zonus_engine::runtime_clips::StreamMedia {
            read_ahead: std::sync::Arc::new(zonus_media::source::ReadAhead::start()),
            window_frames: window,
            blocking_reads: false,
        }));
    rig.handle.rebuild(&mut p).unwrap();
    let pass = 6 * SHARED_WINDOW;
    let t = rig.handle.transport().clone();
    t.set_loop(0, (pass * BLOCK) as i64);
    t.set_loop_enabled(looping);
    t.set_position(0);
    rig.handle.prime(0, BLOCK as i64);
    t.play();
    let blocks = play_paced(&mut rig, if looping { 2 * pass } else { pass });
    let _ = std::fs::remove_dir_all(&dir);
    // Both tracks sound 0.5 together; one of them alone 0.25.
    blocks
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, b)| (i, b.iter().filter(|v| v.abs() < 0.375).count()))
        .filter(|&(_, n)| n > 0)
        .collect()
}

#[test]
fn two_tracks_on_one_file_play_whole_without_a_loop() {
    let gaps = gaps_of_two_tracks_on_one_file("straight", false);
    assert!(gaps.is_empty(), "(block, silent samples): {gaps:?}");
}

/// The person's report, 2026-12-14: the sound stutters toward a loop's end, before the jump. Two
/// tracks played one file at two places, and the loop's start asked for ahead took the windows
/// they were about to read.
#[test]
fn two_tracks_on_one_file_play_whole_up_to_a_loops_end() {
    let gaps = gaps_of_two_tracks_on_one_file("looping", true);
    assert!(gaps.is_empty(), "(block, silent samples): {gaps:?}");
}

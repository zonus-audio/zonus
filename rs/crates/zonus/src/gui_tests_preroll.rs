//! Pre-roll capture and the clip window (C++ `AudioEngine` `preRoll` / `sourceOffset`, `ProjectTakes`):
//! a recording with a count-in captures the pre-roll audio too; the take's file holds all of it,
//! and the clip starts at the record point with its offset hiding the head (pre-roll plus the
//! device's latency). Driven through Record on a fake device whose input is a ramp that says which
//! sample of the stream each sample is.

use super::rig::*;
use super::*;
use std::time::{Duration, Instant};
use zonus_io_api::fake::InputSignal;

/// One step of the input ramp: sample `t` of the stream carries `t * STEP`. A power of two, so the
/// take's 24-bit file (steps of 2^-23) keeps every value exactly.
const STEP: f32 = 1.0 / 1_048_576.0;

/// Which stream sample a ramp value is.
fn stream_time(v: f32) -> i64 {
    (v / STEP).round() as i64
}

#[test]
fn a_count_in_recording_keeps_its_pre_roll_in_the_file_and_the_clip_window_hides_it() {
    let ramp = InputSignal::Generator(Box::new(|_, t| t as f32 * STEP));
    let mut f = Fixture::with_device(
        FakeDevice::interface("speakers", 2, 2)
            .with_latency(64, 32)
            .with_input(ramp),
    );
    let p = &mut f.app.session.project;
    let track = p.add_track("Vox", zonus_box::Uuid::nil());
    p.set_track_input_bus(track, ""); // the first channels
    p.set_track_armed(track, true);
    f.app.adopt_engine().unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let rate = f.app.audio.rate() as i64;
    let blk = block(&f);

    // A one-bar count-in (Count-In cycles 0 -> 1), and the record point two bars in.
    f.command(commands::CYCLE_COUNT_IN);
    assert_eq!(f.app.model.settings.metronome_count_in_bars, 1);
    f.command(commands::NEXT_BAR);
    f.command(commands::NEXT_BAR);
    let bar = 2 * rate; // 4/4 at 120 BPM
    let record_point = f.app.audio.transport().position();
    assert_eq!(record_point, 2 * bar, "the record point is bar 3");

    // Some stream time passes first, so the file's first sample is not stream sample 0.
    f.backend.pump(&speakers(), 10);
    let before = 10 * blk as i64;
    f.command(commands::TRANSPORT_RECORD);
    assert!(
        f.s.alerts.is_empty(),
        "no refusal: {:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    assert!(f.app.audio.handle.live().is_counting_in(), "counting in");
    assert_eq!(
        f.app.audio.transport().position(),
        bar,
        "rolled back one bar from the record point"
    );
    // The count-in's bar, then half a second of recording; paced so the disk keeps up.
    let total = (bar + rate / 2) as usize / blk + 2;
    for _ in 0..total.div_ceil(20) {
        f.backend.pump(&speakers(), 20);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        f.app.audio.transport().is_recording(),
        "recording past the count-in"
    );
    f.command(commands::TRANSPORT_STOP);
    let until = Instant::now() + Duration::from_secs(10);
    while f.with(|a, h| a.poll_record(h, Instant::now())).is_some() {
        assert!(Instant::now() < until, "the takes never came back");
        f.backend.pump(&speakers(), 1);
    }
    assert!(
        f.s.alerts.is_empty(),
        "{:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );

    // The clip: from the record point, with a head hidden by its offset.
    let p = &f.app.session.project;
    let clips = p.clip_ids(track);
    assert_eq!(clips.len(), 1, "the take is a clip");
    let tc = p.time_conv();
    let b = p.graph().get_box(clips[0]).unwrap();
    let (start, offset, length) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::offset(b, &tc),
        zonus_model::boxtime::length(b, &tc),
    );
    let media = b.get(zonus_model::schema::key::MEDIA).to_text();
    let file = p.media_dir().unwrap().join(&media);
    let wav = zonus_wav::read_file(&file).expect("the take's file");
    let frames = wav.channels[0].len() as i64;
    let head = &wav.channels[0];
    println!(
        "clip start {start} (record point {record_point}), offset {offset} (one bar {bar} + latency 96), \
         length {length}, media {frames} frames"
    );
    assert_eq!(start, record_point, "the clip starts at the record point");
    assert_eq!(
        offset,
        bar + 96,
        "the hidden head is the pre-roll bar plus the device's latency (64 + 32)"
    );
    assert_eq!(
        offset + length,
        frames,
        "the window ends where the file does: head {offset} + visible {length} = file {frames}"
    );

    // The file holds the pre-roll: it begins at the first count-in block, a bar before the point.
    let first = stream_time(head[0]);
    let at_point = stream_time(head[offset as usize]);
    println!(
        "file starts at stream sample {first} (recording began after {before}); the clip's first sample is stream {at_point}"
    );
    assert_eq!(
        first, before,
        "the first sample of the file is the first block after Record"
    );
    assert_eq!(
        at_point - first,
        offset,
        "the clip's first sample sits {offset} samples into the file"
    );
    assert!(
        head[..offset as usize].iter().all(|v| *v > 0.0),
        "the head is audio, not padding"
    );

    // What is played: from the record point the clip plays the file from its offset, and the
    // head is never heard -- starting a little before the point, silence, then the visible start.
    let lead = 1000usize;
    f.app
        .audio
        .transport()
        .set_position(record_point - lead as i64);
    f.backend.take_output(&speakers(), 0);
    f.command(commands::TRANSPORT_PLAY_STOP);
    f.backend.pump(&speakers(), (lead + 3 * blk) / blk + 1);
    let out = f.backend.take_output(&speakers(), 0);
    f.command(commands::TRANSPORT_STOP);
    let quiet = peak(&out[..lead]);
    let want = &head[offset as usize..offset as usize + 64];
    let worst = out[lead..lead + 64]
        .iter()
        .zip(want)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!(
        "played from {lead} samples before the point: peak of those {lead} samples {quiet}, \
         first sample at the point {} (file[offset] {}), worst difference over 64 samples {worst:e}",
        out[lead], want[0]
    );
    assert!(
        quiet < 1e-6,
        "the head is not heard before the clip: peak {quiet}"
    );
    assert!(
        worst < 1e-6,
        "the clip plays the file from its offset: worst {worst:e}"
    );
    zonus_model::scratch_media::discard(f.app.session.project.root());
}

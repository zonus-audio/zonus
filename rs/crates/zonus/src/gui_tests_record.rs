//! Recording as the app does it, on a fake device with a tone on its inputs: Record starts a pass
//! on the armed track, the lanes show it growing with its waveform, Stop closes it, and the take
//! lands as a clip from the record point with its audio in the project's media.

use super::*;
use std::time::{Duration, Instant};
use zonus_io_api::fake::InputSignal;

fn device() -> zonus_io_api::DeviceId {
    zonus_io_api::DeviceId("speakers".into())
}

/// The playhead's line as painted on each of its layers: its colour, and the record colour.
fn playhead_inks(f: &mut Fixture) -> (Vec<zonus_ui::Colour>, zonus_ui::Colour) {
    f.with(|a, h| a.idle(h.ui(), Instant::now()));
    f.deliver();
    let layers = (f.app.views[0].1.arrangement.as_ref().unwrap()).playhead_layers();
    let record =
        f.h.ui
            .with_widget::<zonus_app_ui::arrangement::Playhead, _>(layers[0], |_, c| {
                let state = zonus_ui::WidgetState::default();
                c.theme().colour(zonus_app_ui::theme::tokens::RECORD, state)
            });
    let inks = (layers.iter())
        .filter_map(|id| {
            f.h.ui
                .display_list(*id)?
                .items()
                .iter()
                .find_map(|p| match p {
                    zonus_ui::Primitive::Rect {
                        rect,
                        fill: zonus_ui::Paint::Solid(c),
                        ..
                    } if rect.w == 1.0 && rect.h > 3.0 => Some(*c),
                    _ => None,
                })
        })
        .collect();
    (inks, record.expect("a playhead layer"))
}

#[test]
fn record_on_an_armed_track_draws_the_take_growing_and_stop_makes_it_a_clip() {
    let tone = InputSignal::Generator(Box::new(|_, t| (t as f32 * 0.05).sin() * 0.5));
    let mut f = Fixture::with_device(FakeDevice::interface("speakers", 2, 2).with_input(tone));
    let p = &mut f.app.session.project;
    let track = p.add_track("Vox", zonus_box::Uuid::nil());
    p.set_track_input_bus(track, ""); // the first channels
    p.set_track_armed(track, true);
    f.app.adopt_engine().unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();

    let rate = f.app.audio.rate();
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    f.command(commands::TRANSPORT_RECORD);
    assert!(
        f.s.alerts.is_empty(),
        "no refusal: {:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    assert!(
        f.app.audio.handle.is_recording_pass_open(),
        "a pass is open"
    );
    // Half a second of tone: the fake device delivers it at once, and that much fits in the disk
    // thread's ring however late the thread runs.
    f.backend.pump(&device(), rate as usize / 2 / block);
    // The playhead in the record colour while it records (C++ `PlayheadOverlay::setPlayheadX`).
    let (inks, record) = playhead_inks(&mut f);
    assert!(
        !inks.is_empty() && inks.iter().all(|c| *c == record),
        "{inks:?} against {record:?}"
    );
    let h = &f.app.audio.handle;
    let start = h.record_visible_start().expect("past the count-in");
    let now = h.transport().position();
    let blocks = f.app.arrangement.live_blocks(
        &f.app.session.project,
        &f.app.view,
        start,
        now,
        h.live().capture_anchor(),
        &|t| h.record_trail(t),
    );
    assert_eq!(blocks.len(), 1, "a block on the armed lane");
    assert!(
        blocks[0].peaks.iter().any(|(lo, hi)| hi - lo > 0.5),
        "the tone's waveform in it: {:?}",
        &blocks[0].peaks[..blocks[0].peaks.len().min(4)]
    );
    // "● Rec" at its top left, 6 px in (C++ live record block's caption).
    f.with(|a, h| a.show_live_record(h.ui()));
    f.deliver();
    let lanes = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let b = &blocks[0];
    let texts: Vec<_> = (f.h.ui.display_list(lanes).unwrap().items().iter())
        .filter_map(|p| match p {
            zonus_ui::Primitive::Text { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert!(
        texts
            .iter()
            .any(|r| (r.x - (b.x + 6.0)).abs() < 0.5 && (r.y - (b.y + 2.0)).abs() < 0.5),
        "the caption at {}, {}: texts at {texts:?}",
        b.x + 6.0,
        b.y + 2.0
    );
    let main = f.app.main_window().unwrap();
    snapshot_window_into(&mut f, main, "ZONUS_FX_SNAPSHOT", "-rec-caption");

    f.command(commands::TRANSPORT_STOP);
    let until = Instant::now() + Duration::from_secs(10);
    while f.with(|a, h| a.poll_record(h, Instant::now())).is_some() {
        assert!(Instant::now() < until, "the takes never came back");
        f.backend.pump(&device(), 1);
    }
    assert!(
        f.s.alerts.is_empty(),
        "{:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    let (inks, record) = playhead_inks(&mut f);
    assert!(
        !inks.is_empty() && inks.iter().all(|c| *c != record),
        "back to the playhead's own colour once stopped: {inks:?}"
    );
    let p = &f.app.session.project;
    let clips = p.clip_ids(track);
    assert_eq!(clips.len(), 1, "the take is a clip");
    let tc = p.time_conv();
    let b = p.graph().get_box(clips[0]).unwrap();
    let (s, l) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::length(b, &tc),
    );
    assert_eq!(s, start, "from the record point");
    let half_second = rate as i64 / 2;
    assert!(
        (l - half_second).abs() <= block as i64 * 2,
        "about half a second long: {l} samples"
    );
    let media = b.get(zonus_model::schema::key::MEDIA).to_text();
    assert!(media.starts_with("rec_"), "named as a recording: {media}");
    assert!(
        p.media_dir().unwrap().join(&media).is_file(),
        "in the project's media"
    );
    zonus_model::scratch_media::discard(p.root());
}

/// C++ "Recording MIDI": an armed track routed to a MIDI source and to no audio input records
/// what is played into a MIDI clip from the record point, no file made -- here played on the
/// on-screen keyboard's source.
#[test]
fn record_on_an_armed_midi_track_makes_a_midi_clip_of_what_was_played() {
    let mut f = Fixture::new();
    let p = &mut f.app.session.project;
    let track = p.add_track("Keys", zonus_box::Uuid::nil());
    p.set_track_input_bus(track, zonus_model::track_io::NONE_SENTINEL);
    p.set_track_midi_source(track, zonus_engine::live_midi::VIRTUAL_KEYBOARD);
    p.set_track_armed(track, true);
    f.app.adopt_engine().unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let slot = (f.app.audio.handle)
        .virtual_midi_source(zonus_engine::live_midi::VIRTUAL_KEYBOARD)
        .unwrap();

    let rate = f.app.audio.rate();
    let block = f.app.audio.config.as_ref().unwrap().max_frames as usize;
    f.command(commands::TRANSPORT_RECORD);
    assert!(
        f.s.alerts.is_empty() && f.app.audio.handle.is_recording_pass_open(),
        "a pass is open: {:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    let quarter = rate as usize / 4 / block;
    f.backend.pump(&device(), quarter);
    for (on, off) in [
        ([0x90, 60, 100], [0x80, 60, 0]),
        ([0x90, 64, 90], [0x80, 64, 0]),
    ] {
        f.app.audio.handle.inject_midi(slot, 0, &on);
        f.backend.pump(&device(), quarter);
        f.app.audio.handle.inject_midi(slot, 0, &off);
        f.backend.pump(&device(), quarter);
    }
    // While it records, the notes so far below the "● Rec" caption, the higher one above.
    let h = &f.app.audio.handle;
    let blocks = f.app.arrangement.live_blocks(
        &f.app.session.project,
        &f.app.view,
        h.record_visible_start().expect("past the count-in"),
        h.transport().position(),
        h.live().capture_anchor(),
        &|t| h.record_trail(t),
    );
    let b = &blocks[0];
    println!("block y {} h {}; notes {:?}", b.y, b.h, b.notes);
    assert_eq!(b.notes.len(), 2);
    assert!(
        b.notes
            .iter()
            .all(|n| n.1 >= b.y + 15.0 && n.1 + n.3 <= b.y + b.h),
        "clear of the caption, inside the block"
    );
    assert!(b.notes[1].1 < b.notes[0].1, "64 drawn above 60");
    f.command(commands::TRANSPORT_STOP);
    let until = Instant::now() + Duration::from_secs(10);
    while f.with(|a, h| a.poll_record(h, Instant::now())).is_some() {
        assert!(Instant::now() < until, "the takes never came back");
        f.backend.pump(&device(), 1);
    }
    assert!(
        f.s.alerts.is_empty(),
        "{:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    let p = &f.app.session.project;
    assert!(
        p.clip_ids(track).is_empty(),
        "no audio clip: nothing to record from"
    );
    let clips = p.midi_clip_ids(track);
    assert_eq!(clips.len(), 1, "the take is a MIDI clip");
    let clip = p.midi_clip(clips[0]).unwrap();
    let notes: Vec<(i32, i32)> = (clip.notes().iter())
        .map(|n| (n.note_number, n.velocity))
        .collect();
    assert_eq!(notes, [(60, 100), (64, 90)], "the two notes, as played");
}

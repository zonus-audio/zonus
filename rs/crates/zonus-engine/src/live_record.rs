//! Starting and stopping a recording pass (the C++ `AudioEngine::startRecording` and
//! `stopRecording`), on the message thread's `EngineHandle`.
//!
//! Start opens one file per armed track with an audio input (slow, so before anything reaches the
//! audio thread), hands the pass over, and then either records at once or rolls back by the count-in
//! and plays until the audio thread reaches the record point. Stop halts the transport and asks for
//! the pass back; the audio thread returns it at its next block, and `finish_recording` then closes
//! the files and says where each take belongs. Two calls because the audio thread has to run in
//! between: with a real device it does so on its own, with the fake a test pumps a block.
//!
//! A track with an audio input records a file; an armed track with only a MIDI source records the
//! messages it hears, which `midi_take::build` turns into a clip.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zonus_box::Uuid;
use zonus_media::peaks::RecordPeaks;

use crate::live::{ActiveRecording, RecordingSet};
use crate::live_callback::{Command, EngineHandle};
use crate::midi_recorder::{DEFAULT_CAPACITY, MidiRecorder, RecordedEvent, midi_recorder};
use crate::recorder::{DiskThread, Recorder};
use crate::track::Track;
use crate::track_params::{NO_MIDI_SOURCE, TrackParams, record_channels_for};
use crate::types::SampleCount;

/// What the handle knows of a track it handed over.
#[derive(Clone)]
pub struct TrackInfo {
    pub box_id: Uuid,
    pub name: String,
    pub params: Arc<TrackParams>,
    /// The MIDI source and output it is routed to by name; empty is "any" and "none".
    pub midi_source: String,
    pub midi_output: String,
    /// How many sends and hardware sends it plays.
    pub sends: usize,
    pub hw_sends: usize,
    /// Each audio clip it plays: its name and how wide its output is (`AudioClip::output_channels`);
    /// `AudioClip::outputs_not_reached` against the track's width says how many are not heard
    /// (C++ `routes::lostChannels`).
    pub clip_outputs: Vec<(String, i32)>,
    /// Each hardware send's resolved output width, in the track's hardware-send order: 0 when its
    /// bus is unbound or missing on this machine.
    pub hw_send_outputs: Vec<i32>,
    /// Each FX tree's box and the live return level its audio reads (`set_tree_return_live`).
    pub(crate) trees_live: Vec<(Uuid, Arc<crate::atomic::AtomicF32>)>,
    /// Each device's box and the live mix its audio reads (`set_effect_mix_live`).
    pub(crate) mixes_live: Vec<(Uuid, Arc<crate::atomic::AtomicF32>)>,
    /// Each device's box and the track channels it runs on (`FxGraph::device_width`): its window,
    /// narrowed to its main port, or all its outputs.
    pub device_widths: Vec<(Uuid, i32)>,
    /// Each clip's, take's and comp group's box and the live gain its audio reads
    /// (`set_clip_gain_live`).
    pub(crate) gains_live: Vec<(Uuid, Arc<crate::atomic::AtomicF32>)>,
}

pub(crate) fn track_infos(tracks: &[Track]) -> Vec<TrackInfo> {
    tracks
        .iter()
        .map(|t| TrackInfo {
            box_id: t.box_id(),
            name: t.name().to_string(),
            params: Arc::clone(t.params()),
            midi_source: t.midi_source_name().to_string(),
            midi_output: t.midi_output_name().to_string(),
            sends: t.sends().len(),
            hw_sends: t.hw_sends().len(),
            clip_outputs: t
                .clips()
                .iter()
                .map(|c| (c.name().to_string(), c.output_channels()))
                .collect(),
            hw_send_outputs: t.hw_sends().iter().map(|h| h.num_outputs).collect(),
            trees_live: t
                .fx_trees
                .iter()
                .map(|f| (f.box_id, Arc::clone(&f.wet_live)))
                .collect(),
            mixes_live: t
                .fx_trees
                .iter()
                .flat_map(|f| f.graph.slots.iter())
                .map(|s| (s.box_id, Arc::clone(&s.mix_live)))
                .collect(),
            gains_live: t
                .clips()
                .iter()
                .map(|c| (c.box_id(), Arc::clone(&c.gain_live)))
                .chain(t.comp_groups().iter().flat_map(|g| {
                    std::iter::once((g.box_id(), Arc::clone(&g.gain_live))).chain(
                        g.lanes()
                            .iter()
                            .flatten()
                            .map(|c| (c.box_id(), Arc::clone(&c.gain_live))),
                    )
                }))
                .collect(),
            device_widths: t
                .fx_trees
                .iter()
                .flat_map(|f| {
                    let g = &f.graph;
                    (0..g.slots.len()).map(move |i| (g.slots[i].box_id, g.device_width(i)))
                })
                .collect(),
        })
        .collect()
}

/// How to record.
#[derive(Clone, Debug)]
pub struct RecordOptions {
    /// Whole bars of pre-roll with the click before the record point; 0 for none.
    pub count_in_bars: i32,
    /// 16, 24, else 32-bit float.
    pub bit_depth: u16,
    /// Where the takes' files go until the project adopts them.
    pub dir: PathBuf,
    /// The manual latency offsets (calibration) on top of the driver's figures, in frames: the
    /// main device's input and output, and each satellite input device's by its name (C++
    /// `inputLatencyOffsetFor` the take's own source device). A satellite not named has none.
    pub input_offset: i64,
    pub output_offset: i64,
    pub satellite_input_offsets: Vec<(String, i64)>,
}

/// One finished take: where its file (or its events) is and where it lands.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedTake {
    pub track: Uuid,
    /// An audio take's file; None for a MIDI take.
    pub file: Option<PathBuf>,
    /// The record point: the visible left edge.
    pub start_sample: SampleCount,
    /// Where the transport was when it stopped.
    pub stop_sample: SampleCount,
    /// With punch, the record point to punch-out; 0 for the rest of the file after the head.
    pub visible_length: SampleCount,
    /// The hidden head: the pre-roll plus the latency compensation.
    pub source_offset: SampleCount,
    pub frames: u64,
    /// Frames the ring had no room for (an overloaded disk).
    pub dropped_frames: u64,
    /// A MIDI take's messages, stamped in timeline samples where they were PLAYED (so no head and
    /// no latency); `midi_take::build` turns them into a clip.
    pub midi_events: Vec<RecordedEvent>,
    /// The take filled its capacity and lost its tail.
    pub midi_overflowed: bool,
}

struct Take {
    track: Uuid,
    recorder: Option<Recorder>,
    midi: Option<MidiRecorder>,
    latency: SampleCount,
}

struct Stopping {
    was_counting_in: bool,
    stop_pos: SampleCount,
}

/// The message thread's half of a pass.
#[derive(Default)]
pub(crate) struct RecordingState {
    disk: Option<DiskThread>,
    takes: Vec<Take>,
    visible_start: SampleCount,
    start_sample: SampleCount,
    stopping: Option<Stopping>,
    pub(crate) returned: Option<Box<RecordingSet>>,
}

impl RecordingState {
    /// The frames the takes being recorded dropped so far (their disk fell behind).
    pub(crate) fn dropped_frames(&self) -> u64 {
        self.takes
            .iter()
            .filter_map(|t| t.recorder.as_ref())
            .map(Recorder::dropped_frames)
            .sum()
    }
}

/// A file stem from a track name, of at most 40 of its characters.
fn file_stem(name: &str) -> String {
    let short: String = name.trim().chars().take(40).collect();
    if short.is_empty() {
        return "Recording".into();
    }
    zonus_model::file_name::for_file(&short)
}

/// `dir/stem.wav`, or `stem2.wav`, `stem3.wav`... when that is taken.
fn nonexistent(dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.wav"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|i| dir.join(format!("{stem}{i}.wav")))
        .find(|p| !p.exists())
        .unwrap()
}

/// What a take has captured so far, for the arrangement to draw while it records (C++
/// `getRecordPeaks` and `getRecordMidi`).
#[derive(Clone)]
pub struct RecordTrail {
    /// An audio take's min/max trail, filled by the audio thread as it captures: pair 0 starts at
    /// the capture anchor (`LiveShared::capture_anchor`), each pair spans `samples_per_peak`. The
    /// visible block begins `record_visible_start - capture_anchor` samples in.
    pub peaks: Option<Arc<RecordPeaks>>,
    /// A MIDI take's messages so far, stamped in timeline samples where they were played.
    pub midi: Vec<RecordedEvent>,
    pub midi_overflowed: bool,
}

impl EngineHandle {
    /// The record point of the pass that is open, while it captures: None with no pass, while
    /// counting in (nothing is drawn yet) and once it is stopping.
    pub fn record_visible_start(&self) -> Option<SampleCount> {
        let open = !self.recording.takes.is_empty() && self.recording.stopping.is_none();
        (open && !self.live.is_counting_in()).then_some(self.recording.visible_start)
    }

    /// What the open pass has captured on track `track` so far; None when it records nothing
    /// there. Lock-free: the audio thread only appends and publishes each count with a release.
    pub fn record_trail(&self, track: Uuid) -> Option<RecordTrail> {
        let take = self.recording.takes.iter().find(|t| t.track == track)?;
        Some(RecordTrail {
            peaks: take.recorder.as_ref().map(|r| Arc::clone(r.peaks())),
            midi: take
                .midi
                .as_ref()
                .map(MidiRecorder::events)
                .unwrap_or_default(),
            midi_overflowed: take.midi.as_ref().is_some_and(MidiRecorder::overflowed),
        })
    }

    pub fn is_recording_pass_open(&self) -> bool {
        !self.recording.takes.is_empty() || self.recording.stopping.is_some()
    }

    /// Start a pass on every armed track with an audio input. Err is a message for people.
    pub fn start_recording(&mut self, opts: &RecordOptions) -> Result<(), String> {
        if self.transport.is_recording() || self.is_recording_pass_open() {
            return Ok(());
        }
        let total_inputs = self.total_inputs() as i32;
        let wants_midi = |t: &TrackInfo| t.params.midi_source_index() != NO_MIDI_SOURCE;
        let armed: Vec<TrackInfo> = self
            .tracks
            .iter()
            .filter(|t| t.params.is_armed() && (t.params.has_audio_input() || wants_midi(t)))
            .cloned()
            .collect();
        // "No audio input" is an error only when something armed WANTS audio: a laptop with nothing
        // plugged in can still record a keyboard.
        if armed.is_empty() {
            return Err("Arm a track first, and give it an input to record from.".into());
        }
        if total_inputs <= 0 && armed.iter().any(|t| t.params.has_audio_input()) {
            return Err(
                "No audio input available \u{2014} check the input device and microphone permission."
                    .into(),
            );
        }
        let rate = self.transport.sample_rate();
        let start = self.transport.position();
        // The visible record point. Everything before it (pre-roll, pre-punch) is still captured
        // and becomes the clip's hidden head.
        let visible = if self.transport.is_punch_enabled() {
            start.max(self.transport.punch_in())
        } else {
            start
        };
        let out_lat = i64::from(self.shape.output_latency()) + opts.output_offset;

        // The input path of each take's device: its first channel decides which, the master or a
        // satellite (whose figure carries the bridge too).
        let in_lats: Vec<i64> = armed
            .iter()
            .map(|t| {
                let first = t.params.input_source_for(0).max(0) as usize;
                let offset = match self.satellite_input_name(first) {
                    None => opts.input_offset,
                    Some(name) => (opts.satellite_input_offsets.iter())
                        .find(|(n, _)| n == name)
                        .map_or(0, |(_, o)| *o),
                };
                self.input_latency_for(first) + offset
            })
            .collect();
        let disk = self.recording.disk.get_or_insert_with(DiskThread::start);
        let mut takes = Vec::with_capacity(armed.len());
        let mut set = RecordingSet::default();
        for (t, in_lat) in armed.iter().zip(in_lats) {
            if !(t.params.has_audio_input() && total_inputs > 0) {
                // MIDI only: no file, no channels, no latency -- a note was stamped where it was
                // played, not where a converter got round to it.
                let (midi, input) = midi_recorder(DEFAULT_CAPACITY);
                takes.push(Take {
                    track: t.box_id,
                    recorder: None,
                    midi: Some(midi),
                    latency: 0,
                });
                set.recs.push(ActiveRecording {
                    params: Arc::clone(&t.params),
                    input: None,
                    midi: Some(input),
                });
                continue;
            }
            let channels = record_channels_for(t.params.input_count(), total_inputs);
            let file = nonexistent(&opts.dir, &file_stem(&t.name));
            let (recorder, input) =
                Recorder::start(disk, &file, rate, channels.max(1) as usize, opts.bit_depth)
                    .map_err(|_| "Failed to create a temporary file for recording.".to_string())?;
            takes.push(Take {
                track: t.box_id,
                recorder: Some(recorder),
                midi: None,
                latency: in_lat + out_lat,
            });
            set.recs.push(ActiveRecording {
                params: Arc::clone(&t.params),
                input: Some(input),
                midi: None,
            });
        }

        self.live.reset_capture_anchor();
        self.send(Command::StartRecording(Box::new(set)))?;
        self.recording.takes = takes;
        self.recording.visible_start = visible;
        self.recording.start_sample = visible;

        if opts.count_in_bars > 0 {
            // Roll back whole bars before the record point's bar (the meter map's bars, so an odd or
            // changing meter counts in right) and play with the click until the audio thread
            // reaches the record point. Never before 0: a grid offset can put a bar line there.
            let meter = self.transport.meter_map();
            let start_beat = self.transport.seconds_to_beats(start as f64 / rate);
            let bar = meter.bar_for_beat(start_beat);
            let pre_beat = meter.bar_start_beat((bar - opts.count_in_bars).max(0));
            let pre_pos =
                (self.transport.beats_to_seconds(pre_beat) * rate).max(0.0) as SampleCount;
            self.live.set_record_start_target(start);
            self.transport.set_position(pre_pos);
            self.live.set_counting_in(true);
            self.transport.play();
        } else {
            self.transport.record();
        }
        Ok(())
    }

    /// Stop the transport and ask the audio thread for the pass back; `finish_recording` completes.
    pub fn stop_recording(&mut self) -> Result<(), String> {
        if self.recording.takes.is_empty() || self.recording.stopping.is_some() {
            return Ok(());
        }
        let was_counting_in = self.live.set_counting_in(false);
        // Read before stop() moves the playhead ("return to start").
        let stop_pos = self.transport.position();
        self.transport.stop();
        self.send(Command::StopRecording)?;
        self.recording.stopping = Some(Stopping {
            was_counting_in,
            stop_pos,
        });
        Ok(())
    }

    /// The takes, once the audio thread has given the pass back (None until then). A pass stopped
    /// during the count-in captured nothing: its files are deleted and no take is returned.
    pub fn finish_recording(&mut self) -> Option<Result<Vec<RecordedTake>, String>> {
        self.recording.stopping.as_ref()?;
        self.collect();
        let set = self.recording.returned.take()?;
        drop(set); // the audio side of every ring, so the disk thread can close the files
        let stopping = self.recording.stopping.take()?;
        let takes = std::mem::take(&mut self.recording.takes);

        if stopping.was_counting_in {
            for r in takes.into_iter().filter_map(|t| t.recorder) {
                let file = r.file().to_path_buf();
                let _ = r.finalize();
                let _ = std::fs::remove_file(file);
            }
            return Some(Ok(Vec::new()));
        }

        // One capture clock and one record point: the same pre-roll for every take.
        let anchor = self.live.capture_anchor();
        let visible = self.recording.visible_start;
        let pre_roll = if anchor >= 0 {
            (visible - anchor).max(0)
        } else {
            0
        };
        let visible_length = if self.transport.is_punch_enabled() {
            (self.transport.punch_out() - visible).max(0)
        } else {
            0
        };
        let mut out = Vec::with_capacity(takes.len());
        for t in takes {
            let mut tk = RecordedTake {
                track: t.track,
                file: None,
                start_sample: self.recording.start_sample,
                stop_sample: stopping.stop_pos,
                visible_length,
                source_offset: 0,
                frames: 0,
                dropped_frames: 0,
                midi_events: Vec::new(),
                midi_overflowed: false,
            };
            if let Some(m) = t.midi {
                tk.midi_events = m.events();
                tk.midi_overflowed = m.overflowed();
            }
            if let Some(r) = t.recorder {
                let file = r.file().to_path_buf();
                tk.dropped_frames = r.dropped_frames();
                tk.frames = match r.finalize() {
                    Ok(f) => f,
                    Err(e) => {
                        return Some(Err(format!(
                            "Zonus could not finish {}: {e}",
                            file.display()
                        )));
                    }
                };
                tk.file = Some(file);
                tk.source_offset = pre_roll + t.latency;
            }
            out.push(tk);
        }
        Some(Ok(out))
    }
}

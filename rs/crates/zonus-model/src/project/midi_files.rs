//! Standard MIDI Files in the project: placing a read song
//! (`ProjectMidiImport.cpp`, the C++ `MidiImport.h` types) and gathering what MIDI clips play into
//! one (`ProjectMidiExport.cpp`). The file itself is `smf`.

use zonus_box::Uuid;

use super::Project;
use crate::meter_map::MeterMap;
use crate::midi_clip::{ClipEvent, MidiClip, Note};
use crate::schema::{self, key, types};
use crate::smf::{self, Song};
use crate::tempo_map::{PPQN, TempoMap, beats_to_ticks, ticks_to_beats};
use crate::timeline::{Marker, MeterPoint, TempoPoint, TimeSignature};

/// Where a file's parts go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MidiDestination {
    #[default]
    NewTracks,
    MergedOnTarget,
}

/// What the import dialog answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MidiImportOptions {
    pub destination: MidiDestination,
    /// A one-part file, or a merge, lands on this track; nil, or a track that takes no clips, makes
    /// new ones.
    pub target_track: Uuid,
    /// Where the file's time zero goes; ignored when the timing is taken (it goes to the start).
    pub at_sample: i64,
    /// The file's tempo, meter and markers replace the project's, and its grid offset.
    pub take_timing: bool,
    /// Names a part with no name of its own, and a merged clip.
    pub file_name: String,
}

/// What the import dialog asks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MidiImportQuestions {
    /// Several parts, landing on an existing track.
    pub ask_destination: bool,
    /// A tempo, meter or markers the project does not already have.
    pub offer_timing: bool,
    /// ...taken by default when the project has no clips yet.
    pub timing_by_default: bool,
}

impl MidiImportQuestions {
    pub fn any(&self) -> bool {
        self.ask_destination || self.offer_timing
    }
}

/// What an import made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MidiImportResult {
    pub tracks: Vec<Uuid>,
    pub clips: Vec<Uuid>,
    /// What placing it approximated.
    pub report: Vec<String>,
}

fn ticks_per_bar(sig: TimeSignature) -> i64 {
    let sig = sig.normalised();
    i64::from(sig.numerator) * i64::from(PPQN) * 4 / i64::from(sig.denominator)
}

/// The file's tempo as jumps; before its first tempo event a file is at 120.
fn tempo_points_of(song: &Song) -> Vec<TempoPoint> {
    let mut pts = Vec::new();
    if song.tempo.first().is_none_or(|t| t.tick > 0) {
        pts.push(TempoPoint {
            beat: 0.0,
            bpm: 120.0,
            ramp: false,
        });
    }
    pts.extend(song.tempo.iter().map(|t| TempoPoint {
        beat: ticks_to_beats(t.tick),
        bpm: t.bpm,
        ramp: false,
    }));
    pts
}

/// The file's time signatures in bars from its start; a change off a bar line goes to the nearest
/// one, and the next is counted from where it landed.
fn meter_points_of(song: &Song, report: &mut Vec<String>) -> Vec<MeterPoint> {
    let four = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let mut pts = vec![MeterPoint { bar: 0, sig: four }];
    let (mut last_tick, mut last_bar, mut moved) = (0i64, 0i32, 0);
    let mut sig = four;
    for m in &song.meter {
        let per = ticks_per_bar(sig);
        let bars = (m.tick - last_tick) as f64 / per as f64;
        let bar = last_bar + bars.round() as i32;
        if (bars - bars.round()).abs() > 1.0e-9 {
            moved += 1;
        }
        let last = pts.last_mut().expect("never empty");
        if bar == last.bar {
            last.sig = m.sig.normalised();
        } else {
            pts.push(MeterPoint {
                bar,
                sig: m.sig.normalised(),
            });
        }
        last_tick += i64::from(bar - last_bar) * per;
        last_bar = bar;
        sig = m.sig;
    }
    if moved > 0 {
        report.push(format!(
            "{moved}{}",
            if moved == 1 {
                " time-signature change was off a bar line and moved onto the nearest"
            } else {
                " time-signature changes were off a bar line and moved onto the nearest"
            }
        ));
    }
    pts
}

/// A clip's window: from the file's time zero to its last note or event, up to the next bar line.
fn window_length_for(meter: &MeterMap, at_tick: i64, end_tick: i64) -> i64 {
    let end_beat = ticks_to_beats(at_tick + end_tick.max(1));
    let last_bar = meter.bar_for_beat(end_beat - 1.0e-9);
    let bar_end = beats_to_ticks(meter.bar_start_beat(last_bar + 1));
    (bar_end - at_tick).max(1)
}

fn clip_of(parts: &[&smf::Track], name: &str, at_tick: i64, meter: &MeterMap) -> MidiClip {
    let mut notes: Vec<Note> = Vec::new();
    let mut events: Vec<ClipEvent> = Vec::new();
    let mut end = 0;
    for p in parts {
        notes.extend_from_slice(&p.notes);
        events.extend_from_slice(&p.events);
        end = end.max(p.end_tick);
    }
    notes.sort_by_key(|n| n.start_tick);
    events.sort_by_key(|e| e.tick);
    let mut clip = MidiClip::default();
    clip.name = name.to_string();
    clip.timeline_start_tick = at_tick;
    clip.window_offset_tick = 0;
    clip.window_length_ticks = window_length_for(meter, at_tick, end);
    for n in notes {
        clip.add_note(n);
    }
    for e in events {
        clip.add_event(e);
    }
    clip
}

/// The same tempo curve; the first point's ramp says nothing and is not compared.
fn same_tempo(a: &[TempoPoint], b: &[TempoPoint]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).enumerate().all(|(i, (x, y))| {
            (x.beat - y.beat).abs() <= 1.0e-6
                && (x.bpm - y.bpm).abs() <= 1.0e-6
                && (i == 0 || x.ramp == y.ramp)
        })
}

// --- export -------------------------------------------------------------------------------------

/// What `clip` plays, appended to `part` from `from_tick`.
fn append_what_plays(part: &mut smf::Track, clip: &MidiClip, from_tick: i64) {
    let mut notes = Vec::new();
    let mut events = Vec::new();
    clip.for_each_scheduled(
        |s, e, n, velocity| {
            notes.push(Note {
                start_tick: s - from_tick,
                length_ticks: (e - s).max(1),
                velocity,
                ..*n
            });
        },
        |tick, ev| {
            events.push(ClipEvent {
                tick: tick - from_tick,
                ..*ev
            });
        },
    );
    for n in notes {
        part.end_tick = part.end_tick.max(n.end_tick());
        part.notes.push(n);
    }
    for e in events {
        part.end_tick = part.end_tick.max(e.tick);
        part.events.push(e);
    }
}

fn sort_part(part: &mut smf::Track) {
    part.notes.sort_by_key(|n| n.start_tick);
    part.events.sort_by_key(|e| e.tick);
}

impl Project {
    fn project_name(&self) -> String {
        self.root_value(key::NAME).to_text()
    }

    fn has_any_clip(&self) -> bool {
        self.tracks().into_iter().any(|t| {
            self.track_box(t).is_some_and(|b| {
                !schema::child_ids(b, key::CLIPS).is_empty()
                    || !schema::child_ids(b, key::MIDI_CLIPS).is_empty()
                    || !schema::child_ids(b, key::COMP_GROUPS).is_empty()
            })
        })
    }

    /// What the import dialog asks about this song landing on `target` (nil: none).
    pub fn midi_import_questions(&self, song: &Song, target: Uuid) -> MidiImportQuestions {
        let mut ignored = Vec::new();
        let differs = !same_tempo(&tempo_points_of(song), self.tempo_map().points())
            || meter_points_of(song, &mut ignored) != self.meter_map().points()
            || !song.markers.is_empty();
        MidiImportQuestions {
            ask_destination: song.tracks.len() > 1
                && self.caps(target).is_some_and(|c| c.allows_clips()),
            offer_timing: song.has_timing() && differs,
            timing_by_default: !self.has_any_clip(),
        }
    }

    /// Places a song: its parts as clips on new tracks or merged on the target, the timing taken
    /// when asked, all as one undo step.
    pub fn import_midi_song(
        &mut self,
        song: &Song,
        options: &MidiImportOptions,
    ) -> MidiImportResult {
        let mut out = MidiImportResult::default();
        if song.tracks.is_empty() {
            return out;
        }
        let target =
            Some(options.target_track).filter(|t| self.caps(*t).is_some_and(|c| c.allows_clips()));
        let on_target = target.is_some()
            && (options.destination == MidiDestination::MergedOnTarget || song.tracks.len() == 1);

        // The meter the windows round to, and the tick the file's time zero lands on.
        let mut meter = self.meter_map();
        let mut at_tick = 0;
        let sr = if self.sample_rate() > 0.0 {
            self.sample_rate()
        } else {
            44100.0
        };
        if options.take_timing {
            meter = MeterMap::new(meter_points_of(song, &mut out.report));
        } else {
            at_tick =
                beats_to_ticks(self.tempo_map().time_to_beat(options.at_sample as f64 / sr)).max(0);
        }
        let name_of = |t: &smf::Track| {
            if t.name.is_empty() {
                options.file_name.clone()
            } else {
                t.name.clone()
            }
        };

        self.graph.begin_transaction();
        if options.take_timing {
            self.set_grid_beat_offset(0.0);
            let points = tempo_points_of(song);
            self.set_tempo_points(points.clone());
            self.set_meter_points(meter.points().to_vec());
            // Markers are samples, placed by the tempo the file just set.
            let file_tempo = TempoMap::new(points);
            let mut list = self.markers().markers().to_vec();
            for m in &song.markers {
                list.push(Marker {
                    start: (file_tempo.beat_to_time(ticks_to_beats(m.tick)) * sr).round() as i64,
                    length: 0,
                    name: m.name.clone(),
                    colour: 0,
                });
            }
            if !song.markers.is_empty() {
                self.set_markers(list);
            }
        }
        if let (true, Some(t)) = (on_target, target) {
            let all: Vec<&smf::Track> = song.tracks.iter().collect();
            let name = if song.tracks.len() == 1 {
                name_of(&song.tracks[0])
            } else {
                options.file_name.clone()
            };
            let clip = clip_of(&all, &name, at_tick, &meter);
            out.clips.push(self.materialize_midi_clip(t, &clip));
        } else {
            for part in &song.tracks {
                let name = name_of(part);
                let tb = self.graph.create_box(types::TRACK);
                schema::init_track_box(&mut self.graph, tb, &name, Uuid::nil());
                let root = self.root;
                schema::append_child(&mut self.graph, root, key::TRACKS, tb);
                out.tracks.push(tb);
                let clip = clip_of(&[part], &name, at_tick, &meter);
                out.clips.push(self.materialize_midi_clip(tb, &clip));
            }
        }
        self.graph.commit_transaction();
        out
    }

    /// The tempo, meter and markers over [from, to), counted from `from`. A ramp is written a
    /// sixteenth at a time, each step at the tempo that takes as long as the ramp does over it.
    fn timing_over(&self, song: &mut Song, from_tick: i64, to_tick: i64) {
        const STEP: i64 = PPQN as i64 / 4;
        let tempo = self.tempo_map();
        let meter = self.meter_map();
        let bpm_over = |a: i64, b: i64| {
            let (b0, b1) = (ticks_to_beats(a), ticks_to_beats(b));
            let dt = tempo.beat_to_time(b1) - tempo.beat_to_time(b0);
            if dt > 0.0 {
                60.0 * (b1 - b0) / dt
            } else {
                tempo.tempo_at(b0)
            }
        };
        let pts = tempo.points();
        let tick_of = |i: usize| beats_to_ticks(pts[i].beat + tempo.beat_offset());
        let mut cuts = vec![from_tick];
        for (i, p) in pts.iter().enumerate() {
            let at = tick_of(i);
            if at > from_tick && at < to_tick {
                cuts.push(at);
            }
            if i > 0 && p.ramp {
                let mut t = tick_of(i - 1) + STEP;
                while t < at {
                    if t > from_tick && t < to_tick {
                        cuts.push(t);
                    }
                    t += STEP;
                }
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        for (k, &a) in cuts.iter().enumerate() {
            let b = cuts.get(k + 1).copied().unwrap_or(to_tick.max(a + STEP));
            let bpm = bpm_over(a, b);
            if song
                .tempo
                .last()
                .is_none_or(|t| (t.bpm - bpm).abs() > 1.0e-6)
            {
                song.tempo.push(smf::TempoChange {
                    tick: a - from_tick,
                    bpm,
                });
            }
        }
        song.meter.push(smf::MeterChange {
            tick: 0,
            sig: meter.meter_at(ticks_to_beats(from_tick)),
        });
        for p in meter.points() {
            let at = beats_to_ticks(meter.bar_start_beat(p.bar));
            if at > from_tick && at < to_tick {
                song.meter.push(smf::MeterChange {
                    tick: at - from_tick,
                    sig: p.sig,
                });
            }
        }
        let sr = self.export_rate();
        for m in self.markers().markers() {
            let at = beats_to_ticks(tempo.time_to_beat(m.start as f64 / sr));
            if at >= from_tick && at < to_tick {
                song.markers.push(smf::Marker {
                    tick: at - from_tick,
                    name: m.name.clone(),
                });
            }
        }
    }

    fn export_rate(&self) -> f64 {
        if self.sample_rate() > 0.0 {
            self.sample_rate()
        } else {
            44100.0
        }
    }

    /// The chosen MIDI clips as a song: a part per track in track order, from the first clip's
    /// start, with the timing in force over them. One clip alone is named for itself.
    pub fn midi_song_of_clips(&self, clips: &[Uuid]) -> Song {
        let mut song = Song {
            name: self.project_name(),
            ..Song::default()
        };
        let mut groups: Vec<(Uuid, Vec<MidiClip>)> = Vec::new();
        let mut from_tick = i64::MAX;
        for t in self.tracks() {
            let chosen: Vec<MidiClip> = self
                .midi_clip_ids(t)
                .into_iter()
                .filter(|c| clips.contains(c))
                .filter_map(|c| self.midi_clip(c))
                .collect();
            for c in &chosen {
                from_tick = from_tick.min(c.timeline_start_tick);
            }
            if !chosen.is_empty() {
                groups.push((t, chosen));
            }
        }
        if groups.is_empty() {
            return song;
        }
        let mut end = 0;
        let single = groups.len() == 1 && groups[0].1.len() == 1;
        for (t, chosen) in &groups {
            let mut part = smf::Track {
                name: if single && !chosen[0].name.is_empty() {
                    chosen[0].name.clone()
                } else {
                    self.track_name(*t)
                },
                ..smf::Track::default()
            };
            for c in chosen {
                append_what_plays(&mut part, c, from_tick);
            }
            sort_part(&mut part);
            end = end.max(part.end_tick);
            song.tracks.push(part);
        }
        self.timing_over(&mut song, from_tick, from_tick + end.max(1));
        song
    }

    /// The tracks' MIDI clips (every track's when `tracks` is empty) as a song from the project's
    /// start, a part per track; a muted clip plays nothing and is left out. The timing runs to the
    /// last thing that has a place.
    pub fn midi_song_of_tracks(&self, tracks: &[Uuid]) -> Song {
        let mut song = Song {
            name: self.project_name(),
            ..Song::default()
        };
        let mut end = 0;
        for t in self.tracks() {
            let ids = self.midi_clip_ids(t);
            if ids.is_empty() || (!tracks.is_empty() && !tracks.contains(&t)) {
                continue;
            }
            let mut part = smf::Track {
                name: self.track_name(t),
                ..smf::Track::default()
            };
            for c in ids.into_iter().filter_map(|c| self.midi_clip(c)) {
                if !c.muted {
                    append_what_plays(&mut part, &c, 0);
                }
            }
            if part.notes.is_empty() && part.events.is_empty() {
                continue;
            }
            sort_part(&mut part);
            end = end.max(part.end_tick);
            song.tracks.push(part);
        }
        if song.tracks.len() == 1 && tracks.len() == 1 {
            song.name = song.tracks[0].name.clone();
        }
        let tempo = self.tempo_map();
        let meter = self.meter_map();
        let mut to = end.max(1);
        for p in tempo.points() {
            to = to.max(beats_to_ticks(p.beat + tempo.beat_offset()) + 1);
        }
        for p in meter.points() {
            to = to.max(beats_to_ticks(meter.bar_start_beat(p.bar)) + 1);
        }
        let sr = self.export_rate();
        for m in self.markers().markers() {
            to = to.max(beats_to_ticks(tempo.time_to_beat(m.start as f64 / sr)) + 1);
        }
        self.timing_over(&mut song, 0, to);
        song
    }
}

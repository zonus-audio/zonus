//! What Logic's arrangement holds on each track: audio regions, take folders with their comps,
//! MIDI regions, and the volume and pan automation written in regions and on tracks.

use std::collections::{BTreeMap, HashMap};

use super::super::session::{
    Clip, Comp, CompSegment, CompVariant, EnvelopePoint, MidiClip, MidiEvent, MidiEventKind,
    MidiNote, TakeFolder,
};
use super::chunks::{Chunk, Event, LINE, events, fixed_at, name_at, u8_at, u16_at, u32_at};
use super::media::{AudioFile, AudioFiles};
use super::mixer::{fader_gain, pan_of};
use super::report::Tally;
use super::timeline::{Clock, EVENT_ORIGIN, PPQ, REGION_ORIGIN};
use crate::automation_curve::HOLD;
use crate::timeline::FadeCurve;

pub(super) const SEQUENCE_CLASS: u32 = 0x17;

const SEQUENCE_REGION: u8 = 0x20;
const AUDIO_REGION: u8 = 0x24;
const NOTE: u8 = 0x90;
const AUTOMATION: u8 = 0x50;

/// Automation's names for a strip's own faders.
const VOLUME: u8 = 7;
const PAN: u8 = 10;

/// A comp's piece and the take it was cut from sit this close, in seconds.
const ALIGNED: f64 = 0.002;
/// How far a piece may reach past its take, in seconds: a crossfade's worth.
const OVERHANG: f64 = 0.05;
/// A note this far before its region (a Drummer's groove) is moved to its start, in beats.
const EARLY_NOTE: f64 = 0.25;

/// A sequence: the list a MIDI region, a take folder or the arrangement itself holds.
#[derive(Clone, Debug, Default)]
pub(super) struct Sequence<'a> {
    pub name: String,
    /// In beats.
    pub length: f64,
    /// How many of a take folder's lanes are takes; those after them are comps.
    takes: u32,
    pub events: &'a [u8],
}

pub(super) fn read_sequences<'a>(chunks: &[Chunk<'a>]) -> HashMap<u32, Sequence<'a>> {
    let mut out: HashMap<u32, Sequence<'a>> = HashMap::new();
    for c in chunks.iter().filter(|c| c.class == SEQUENCE_CLASS) {
        match &c.tag {
            b"MSeq" => {
                let s = out.entry(c.key).or_default();
                let after;
                (s.name, after) = name_at(c.data, 16);
                s.length = f64::from(u32_at(c.data, after + 0x3c)) / PPQ;
                s.takes = u32::from(u16_at(c.data, after + 0xfa));
            }
            b"EvSq" => out.entry(c.key).or_default().events = c.data,
            _ => {}
        }
    }
    out
}

/// What the regions of one track object became.
#[derive(Clone, Debug, Default)]
pub(super) struct Content {
    pub clips: Vec<Clip>,
    pub folders: Vec<TakeFolder>,
    pub midi: Vec<MidiClip>,
    pub volume: Vec<EnvelopePoint>,
    pub pan: Vec<EnvelopePoint>,
    /// The last of `clips` crossfades into the region after it.
    crossfade_open: bool,
}

impl Content {
    fn add_automation(&mut self, points: Vec<(u8, EnvelopePoint)>) {
        for (parameter, point) in points {
            match parameter {
                VOLUME => self.volume.push(point),
                _ => self.pan.push(point),
            }
        }
    }

    /// Adds an audio region, a crossfade with the one before it made as two overlapping fades: Logic
    /// keeps the pair cut at the join and says only how long the fade across it is.
    fn add_clip(&mut self, next: Placed<'_>) {
        let open = std::mem::replace(&mut self.crossfade_open, next.crossfaded);
        let mut next = next.clip;
        if let Some(prev) = self.clips.last_mut()
            && open
            && (next.position - (prev.position + prev.length)).abs() < ALIGNED
        {
            let half = (prev.fade_out / 2.0).min(next.offset).min(next.position);
            prev.length += half;
            prev.fade_out = 2.0 * half;
            next.position -= half;
            next.offset -= half;
            next.length += half;
            next.fade_in = 2.0 * half;
            next.fade_in_curve = prev.fade_out_curve;
        }
        self.clips.push(next);
    }
}

pub(super) struct Reader<'a> {
    pub clock: &'a Clock,
    pub sequences: &'a HashMap<u32, Sequence<'a>>,
    pub files: &'a AudioFiles,
    pub tally: &'a mut Tally,
}

/// An audio region as placed, before it is a clip or a take.
struct Placed<'a> {
    clip: Clip,
    file: &'a AudioFile,
    lane: u32,
    /// The lane it is in is the one that plays.
    active: bool,
    crossfaded: bool,
}

impl Placed<'_> {
    fn end(&self) -> f64 {
        self.clip.position + self.clip.length
    }

    /// Where its file's first sample would fall.
    fn source_origin(&self) -> f64 {
        self.clip.position - self.clip.offset
    }
}

fn fade_curve(kind: u8, bend: u8, tally: &mut Tally) -> FadeCurve {
    if bend != 0 {
        tally.approximate_fades += 1;
    }
    match kind {
        5 => FadeCurve::EqualPower,
        6 => FadeCurve::SCurve,
        _ => FadeCurve::Linear,
    }
}

/// Cuts what lies before bar 1, where a project here begins.
fn trim_to_start(clip: &mut Clip) -> bool {
    let early = -clip.position;
    if early > 0.0 {
        clip.position = 0.0;
        clip.offset += early;
        clip.length -= early;
        clip.fade_in = (clip.fade_in - early).max(0.0);
    }
    early > ALIGNED
}

impl<'a> Reader<'a> {
    /// The arrangement's regions by the track object they lie on.
    pub fn arrangement(&mut self, sequence: u32) -> BTreeMap<u32, Content> {
        let mut out: BTreeMap<u32, Content> = BTreeMap::new();
        let Some(arrangement) = self.sequences.get(&sequence) else {
            return out;
        };
        for region in events(arrangement.events) {
            let track = u32_at(region.bytes(), LINE);
            let content = out.entry(track).or_default();
            match region.kind() {
                AUDIO_REGION => match self.audio_region(region, 0.0) {
                    Some(mut placed) => {
                        self.tally.before_start += usize::from(trim_to_start(&mut placed.clip));
                        if placed.clip.length > 0.0 {
                            content.add_clip(placed);
                        }
                    }
                    None => self.tally.lost_regions += 1,
                },
                SEQUENCE_REGION => self.sequence_region(region, content),
                _ => {}
            }
        }
        out
    }

    fn audio_region(&mut self, region: Event<'a>, shift: f64) -> Option<Placed<'a>> {
        let b = region.bytes();
        let (index, key) = (u32_at(b, 2 * LINE + 8), u32_at(b, 2 * LINE + 12));
        let (file, window) = self.files.region(key, index)?;
        let beat = (region.tick() - REGION_ORIGIN) / PPQ + shift;
        self.tally.loops += usize::from(u8_at(b, 13) & 2 != 0);
        self.tally.flexed += usize::from(u8_at(b, 15) & 0x10 != 0);
        let fades = 4 * LINE;
        let rate = f64::from(file.rate);
        Some(Placed {
            clip: Clip {
                name: window.name.clone(),
                source_file: file.path.clone(),
                position: self.clock.seconds(beat),
                length: f64::from(window.length) / rate,
                offset: f64::from(window.first) / rate,
                muted: u8_at(b, 12) & 1 != 0,
                fade_in: f64::from(u16_at(b, fades + 12)) / 1000.0,
                fade_out: f64::from(u16_at(b, fades + 8)) / 1000.0,
                fade_in_curve: fade_curve(u8_at(b, fades + 1), u8_at(b, fades + 15), self.tally),
                fade_out_curve: fade_curve(u8_at(b, fades + 3), u8_at(b, fades + 11), self.tally),
                ..Clip::default()
            },
            file,
            lane: u32::from(u16_at(b, LINE + 4)),
            active: u8_at(b, 12) & 0x10 == 0,
            crossfaded: u8_at(b, fades + 2) & 0x80 != 0,
        })
    }

    /// A region that is a sequence of its own: a take folder where it holds audio, else MIDI. One
    /// that holds neither is an empty sequence of Logic's and says nothing.
    fn sequence_region(&mut self, region: Event<'a>, content: &mut Content) {
        let b = region.bytes();
        let Some(sequence) = self.sequences.get(&u32_at(b, 8)) else {
            return;
        };
        let start = (region.tick() - REGION_ORIGIN) / PPQ;
        let muted = u8_at(b, 12) & 1 != 0;
        let list = events(sequence.events);
        let looped = u8_at(b, 13) & 2 != 0;
        content.add_automation(automation(&list, start, self.clock, self.tally));
        if list.iter().any(|e| e.kind() == AUDIO_REGION) {
            self.tally.loops += usize::from(looped);
            let takes: Vec<Placed<'a>> = list
                .iter()
                .filter(|e| e.kind() == AUDIO_REGION)
                .filter_map(|e| {
                    let mut placed = self.audio_region(*e, start);
                    match &mut placed {
                        Some(p) => _ = trim_to_start(&mut p.clip),
                        None => self.tally.lost_regions += 1,
                    }
                    placed
                })
                .collect();
            let span = (
                self.clock.seconds(start),
                self.clock.seconds(start + sequence.length),
            );
            self.take_folder(sequence, takes, span, muted, content);
            return;
        }
        if let Some(clip) = self.midi_region(sequence, &list, start, muted) {
            self.tally.loops += usize::from(looped);
            content.midi.push(clip);
        }
    }

    fn take_folder(
        &mut self,
        sequence: &Sequence<'_>,
        mut placed: Vec<Placed<'_>>,
        (start, end): (f64, f64),
        muted: bool,
        content: &mut Content,
    ) {
        let start = start.max(0.0);
        if placed.is_empty() || end <= start {
            return;
        }
        // One region: a folder in name only.
        if placed.len() == 1 {
            let mut clip = placed.remove(0).clip;
            clip.muted |= muted;
            clip.length = clip.length.min(end - clip.position);
            if clip.length > 0.0 {
                content.clips.push(clip);
            }
            return;
        }
        let active = placed.iter().find(|p| p.active).map_or(1, |p| p.lane);
        let (takes, pieces): (Vec<_>, Vec<_>) = placed
            .into_iter()
            .partition(|p| p.lane <= sequence.takes.max(1));
        let mut lanes = takes.iter().map(|t| t.lane).max().unwrap_or(0);
        let mut clips: Vec<Clip> = Vec::new();
        for t in &takes {
            clips.push(Clip {
                lane: t.lane.max(1) as i32 - 1,
                ..t.clip.clone()
            });
        }
        let mut comps: BTreeMap<u32, Vec<CompSegment>> = BTreeMap::new();
        for p in pieces {
            let source = takes.iter().find(|t| {
                std::ptr::eq(t.file, p.file)
                    && (t.source_origin() - p.source_origin()).abs() < ALIGNED
                    && t.clip.position < p.clip.position + OVERHANG
                    && p.end() < t.end() + OVERHANG
            });
            let lane = match source {
                Some(t) => t.lane.max(1),
                // Cut from a take that is no longer in the folder: it gets a lane of its own.
                None => {
                    lanes += 1;
                    self.tally.orphan_pieces += 1;
                    clips.push(Clip {
                        lane: lanes as i32 - 1,
                        ..p.clip.clone()
                    });
                    lanes
                }
            };
            comps.entry(p.lane).or_default().push(CompSegment {
                start: p.clip.position.max(start),
                end: p.end().min(end),
                lane: lane as i32 - 1,
                fade_in: p.clip.fade_in,
                fade_out: p.clip.fade_out,
            });
        }
        let mut comp = Comp {
            num_lanes: lanes as i32,
            ..Comp::default()
        };
        // Where a take plays and not a comp, the active comp is an empty one: the take shows through.
        if !comps.contains_key(&active) {
            comp.variants.push(CompVariant::default());
        }
        let (mut fade_in, mut fade_out) = (0.0, 0.0);
        for (lane, segments) in comps {
            if lane == active {
                comp.active = comp.variants.len() as i32;
                let by_start = |a: &&CompSegment, b: &&CompSegment| a.start.total_cmp(&b.start);
                fade_in = segments.iter().min_by(by_start).map_or(0.0, |s| s.fade_in);
                fade_out = segments.iter().max_by(by_start).map_or(0.0, |s| s.fade_out);
            }
            comp.variants.push(CompVariant {
                name: String::new(),
                segments: joined(segments),
            });
        }
        content.folders.push(TakeFolder {
            start,
            length: end - start,
            muted,
            fade_in,
            fade_out,
            active_lane: (active.min(lanes).max(1) - 1) as i32,
            takes: clips,
            comp,
        });
    }

    fn midi_region(
        &mut self,
        sequence: &Sequence<'_>,
        list: &[Event<'_>],
        start: f64,
        muted: bool,
    ) -> Option<MidiClip> {
        let mut clip = MidiClip {
            name: sequence.name.clone(),
            start_beat: start,
            length_beats: sequence.length,
            muted,
            ..MidiClip::default()
        };
        for e in list {
            let b = e.bytes();
            let beat = (e.tick() - EVENT_ORIGIN) / PPQ;
            let channel = i32::from(e.kind() & 0x0f) + 1;
            let (first, second) = (i32::from(u8_at(b, 11)), i32::from(u8_at(b, 12)));
            let (kind, a, b) = match e.kind() & 0xf0 {
                NOTE => {
                    let Some(line) = e.line_of(0x89) else {
                        self.tally.lost_notes += 1;
                        continue;
                    };
                    clip.notes.push(MidiNote {
                        start_beat: beat,
                        length_beats: f64::from(u32_at(line, 12)) / PPQ,
                        note: second,
                        velocity: first,
                        channel,
                    });
                    continue;
                }
                0xa0 => (MidiEventKind::PolyPressure, second, first),
                0xb0 => (MidiEventKind::Controller, first, second),
                0xc0 => (MidiEventKind::ProgramChange, second, 0),
                0xd0 => (MidiEventKind::ChannelPressure, 0, second),
                // The bend whole, 0 to 16383, as a clip holds it.
                0xe0 => (MidiEventKind::PitchBend, 0, (first << 7) | second),
                _ => continue,
            };
            clip.events.push(MidiEvent {
                start_beat: beat,
                kind,
                channel,
                a,
                b,
            });
        }
        if (clip.notes.is_empty() && clip.events.is_empty()) || clip.length_beats <= 0.0 {
            return None;
        }
        settle_early(&mut clip, self.tally);
        if clip.start_beat < 0.0 {
            self.tally.before_start += 1;
            clip.window_offset_beats -= clip.start_beat;
            clip.length_beats += clip.start_beat;
            clip.start_beat = 0.0;
        }
        (clip.length_beats > 0.0).then_some(clip)
    }

    /// The track automation, kept in a folder of its own: volume and pan by track object.
    pub fn track_automation(&mut self, folder: u32, out: &mut BTreeMap<u32, Content>) {
        let Some(sequence) = self.sequences.get(&folder) else {
            return;
        };
        for region in events(sequence.events) {
            let b = region.bytes();
            let Some(s) = self.sequences.get(&u32_at(b, 2 * LINE)) else {
                continue;
            };
            if region.kind() != SEQUENCE_REGION {
                continue;
            }
            let start = (region.tick() - REGION_ORIGIN) / PPQ;
            let content = out.entry(u32_at(b, LINE)).or_default();
            content.add_automation(automation(&events(s.events), start, self.clock, self.tally));
        }
    }
}

/// The volume and pan points among `list`, whose bar 1 is at beat `start`; any other parameter's are
/// counted.
fn automation(
    list: &[Event<'_>],
    start: f64,
    clock: &Clock,
    tally: &mut Tally,
) -> Vec<(u8, EnvelopePoint)> {
    let mut out = Vec::new();
    for e in list.iter().filter(|e| e.kind() == AUTOMATION) {
        let value = fixed_at(e.bytes(), 8);
        let parameter = u8_at(e.bytes(), 12);
        let value = match parameter {
            VOLUME => fader_gain(value),
            PAN => pan_of(value),
            _ => {
                tally.other_automation += 1;
                continue;
            }
        };
        let beat = start + (e.tick() - EVENT_ORIGIN) / PPQ;
        out.push((
            parameter,
            EnvelopePoint {
                time: clock.seconds(beat).max(0.0),
                value,
                shape: HOLD,
                tension: 0.0,
            },
        ));
    }
    out
}

/// Notes a player or a Drummer put before their region: a little early, to its start; any further,
/// the whole list is moved along so that none is lost and the window opens where it did.
fn settle_early(clip: &mut MidiClip, tally: &mut Tally) {
    let mut moved = false;
    for n in clip.notes.iter_mut().filter(|n| n.start_beat < 0.0) {
        if n.start_beat > -EARLY_NOTE {
            n.length_beats = (n.length_beats + n.start_beat).max(1.0 / PPQ);
            n.start_beat = 0.0;
            moved = true;
        }
    }
    tally.early_notes += usize::from(moved);
    let first = (clip.notes.iter().map(|n| n.start_beat))
        .chain(clip.events.iter().map(|e| e.start_beat))
        .fold(0.0, f64::min);
    if first < 0.0 {
        clip.window_offset_beats = -first;
        clip.notes.iter_mut().for_each(|n| n.start_beat -= first);
        clip.events.iter_mut().for_each(|e| e.start_beat -= first);
    }
}

/// A comp's pieces in order, each ending where the next begins. A stretch no piece covers is a
/// segment of no lane, so that the crossfade into it does not play the next one early. Only the
/// fades at a join are the comp's; the two outermost are the folder's.
fn joined(mut pieces: Vec<CompSegment>) -> Vec<CompSegment> {
    pieces.retain(|s| s.end > s.start);
    pieces.sort_by(|a, b| a.start.total_cmp(&b.start));
    if let Some(first) = pieces.first_mut() {
        first.fade_in = 0.0;
    }
    if let Some(last) = pieces.last_mut() {
        last.fade_out = 0.0;
    }
    let mut out: Vec<CompSegment> = Vec::with_capacity(pieces.len());
    for p in pieces {
        if let Some(last) = out.last_mut() {
            if p.start - last.end > ALIGNED {
                let gap = CompSegment {
                    start: last.end,
                    end: p.start,
                    lane: -1,
                    ..CompSegment::default()
                };
                out.push(gap);
            } else {
                last.end = p.start;
            }
        }
        out.push(p);
    }
    out.retain(|s| s.end > s.start);
    out
}

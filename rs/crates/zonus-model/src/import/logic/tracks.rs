//! The rows of Logic's arrangement as tracks: their names, stacks and strips, the auxes no row
//! shows, and the buses between them, which are sends here.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::super::session::{
    Envelope, EnvelopePoint, HwSend, ImportedSession, OutputBus, Send, Track,
};
use super::chunks::{Chunk, name_at, u8_at, u16_at, u32_at};
use super::mixer::{Kind, Output, Strip};
use super::regions::{Content, SEQUENCE_CLASS};
use super::report::Tally;
use crate::automation_curve::HOLD;

/// The sequence that is the arrangement in every project measured.
const ARRANGEMENT: u32 = 4;

const HIDDEN: u32 = 0x0400_0000;

/// A track object: what a row shows and a strip is played through.
#[derive(Clone, Debug)]
struct Object {
    name: String,
    colour: u32,
    strip: Option<u32>,
}

struct Row {
    object: u32,
    /// How many stacks it is inside.
    depth: u16,
    hidden: bool,
}

/// Logic's palette runs once around the hues in 24 steps, four times over in other shades. The six
/// a real project used are as Logic draws them on a track; the rest lie between them by hue, which
/// is close and not exact.
fn colour(index: u8) -> u32 {
    const SEEN: [(u8, u32); 6] = [
        (4, 0xffa3_8a24),
        (25, 0xff76_3322),
        (33, 0xff2a_7e30),
        (40, 0xff3b_5681),
        (44, 0xff55_2e81),
        (48, 0xff79_176c),
    ];
    if let Some((_, c)) = SEEN.iter().find(|(i, _)| *i == index) {
        return *c;
    }
    if !(1..=96).contains(&index) {
        return 0;
    }
    let step = f64::from((index - 1) % 24);
    // Hue in degrees at a step, from the six above.
    const HUES: [(f64, f64); 6] = [
        (0.0, 12.0),
        (3.0, 48.0),
        (8.0, 124.0),
        (15.0, 217.0),
        (19.0, 268.0),
        (23.0, 308.0),
    ];
    let at = HUES.windows(2).find(|w| step <= w[1].0);
    let hue = at.map_or(HUES[5].1, |w| {
        w[0].1 + (w[1].1 - w[0].1) * (step - w[0].0) / (w[1].0 - w[0].0)
    });
    let (saturation, value) = (0.68, 0.52);
    let channel = |n: f64| {
        let k = (n + hue / 60.0) % 6.0;
        let v = value - value * saturation * k.min(4.0 - k).clamp(0.0, 1.0);
        (v * 255.0).round() as u32
    };
    0xff00_0000 | (channel(5.0) << 16) | (channel(3.0) << 8) | channel(1.0)
}

fn read_objects(chunks: &[Chunk<'_>]) -> HashMap<u32, Object> {
    chunks
        .iter()
        .filter(|c| &c.tag == b"Envi" && c.data.len() > 0xa0)
        .map(|c| {
            let (name, after) = name_at(c.data, 0x9e);
            let object = Object {
                name: name.trim().to_string(),
                colour: colour(u8_at(c.data, 0x9b)),
                strip: u32::from(u16_at(c.data, after)).checked_sub(1),
            };
            (u32_at(c.data, 16), object)
        })
        .collect()
}

/// The sequence the arrangement is, by its rows.
pub(super) fn find_arrangement(chunks: &[Chunk<'_>]) -> Option<u32> {
    let mut rows: BTreeMap<u32, usize> = BTreeMap::new();
    for c in chunks.iter().filter(|c| is_row(c)) {
        *rows.entry(c.key).or_default() += 1;
    }
    if rows.contains_key(&ARRANGEMENT) {
        return Some(ARRANGEMENT);
    }
    rows.into_iter().max_by_key(|(_, n)| *n).map(|(key, _)| key)
}

fn is_row(c: &Chunk<'_>) -> bool {
    &c.tag == b"Trak" && c.class == SEQUENCE_CLASS && c.data.len() >= 16
}

fn read_rows(chunks: &[Chunk<'_>], arrangement: u32) -> Vec<Row> {
    let mut seen = BTreeSet::new();
    chunks
        .iter()
        .filter(|c| c.key == arrangement && is_row(c))
        .map(|c| Row {
            object: u32_at(c.data, 8),
            depth: u16_at(c.data, 14),
            hidden: u32_at(c.data, 0) & HIDDEN != 0,
        })
        // Two rows of one object play through the same strip: one track here.
        .filter(|r| seen.insert(r.object))
        .collect()
}

/// An envelope of `points`, from the project's start: before the first point the strip stands
/// where its control is.
fn envelope(key: &str, mut points: Vec<EnvelopePoint>, rest: f64) -> Option<Envelope> {
    points.sort_by(|a, b| a.time.total_cmp(&b.time));
    if points.first()?.time > 0.0 {
        points.insert(
            0,
            EnvelopePoint {
                time: 0.0,
                value: rest,
                shape: HOLD,
                tension: 0.0,
            },
        );
    }
    Some(Envelope {
        key: key.into(),
        points,
        ..Envelope::default()
    })
}

fn track_of(name: &str, colour: u32, strip: Option<&Strip>, content: Content) -> Track {
    let mut track = Track {
        name: name.into(),
        colour,
        clips: content.clips,
        take_folders: content.folders,
        midi_clips: content.midi,
        ..Track::default()
    };
    if let Some(s) = strip {
        track.gain = s.gain;
        track.pan = s.pan;
        track.muted = s.muted;
        track.soloed = s.soloed;
        track.fx = s.fx.clone();
    }
    track
        .envelopes
        .extend(envelope("gain", content.volume, track.gain));
    track
        .envelopes
        .extend(envelope("pan", content.pan, track.pan));
    track
}

/// Every row and every aux that sounds, as tracks of `session`, and the mix between them.
/// `routed` false: the project says its routing another way, so every track plays to the master.
pub(super) fn read_tracks(
    chunks: &[Chunk<'_>],
    arrangement: u32,
    strips: &BTreeMap<u32, Strip>,
    mut content: BTreeMap<u32, Content>,
    routed: bool,
    session: &mut ImportedSession,
    tally: &mut Tally,
) {
    let objects = read_objects(chunks);
    // The strip each track plays through, beside `session.tracks`.
    let mut played: Vec<Option<u32>> = Vec::new();
    // The track each open stack is, by depth; none for a row that became no track.
    let mut stacks: Vec<Option<usize>> = Vec::new();
    for row in read_rows(chunks, arrangement) {
        let Some(object) = objects.get(&row.object) else {
            continue;
        };
        let index = object.strip.filter(|i| strips.contains_key(i));
        let strip = index.map(|i| &strips[&i]);
        let depth = usize::from(row.depth).min(stacks.len());
        stacks.truncate(depth);
        if strip.is_some_and(|s| matches!(s.kind, Kind::Output | Kind::Master)) {
            stacks.push(None);
            continue;
        }
        tally.hidden_tracks += usize::from(row.hidden);
        let mut track = track_of(
            &object.name,
            object.colour,
            strip,
            content.remove(&row.object).unwrap_or_default(),
        );
        let parent = depth.checked_sub(1).and_then(|d| stacks[d]);
        track.parent = parent.map_or(-1, |p| p as i32);
        stacks.push(Some(session.tracks.len()));
        session.tracks.push(track);
        played.push(index);
    }
    tally.lost_regions += content
        .values()
        .map(|c| c.clips.len() + c.folders.len() + c.midi.len())
        .sum::<usize>();
    if routed {
        add_auxes(&objects, strips, &mut played, session);
        route(strips, &played, session, tally);
    }
}

/// The auxes without a row of their own that something plays into, at the end, in mixer order. A
/// strip no track object plays through is left over from one that was deleted (a real project held
/// a copy of its drum stack's aux so) and Logic does not show it.
fn add_auxes(
    objects: &HashMap<u32, Object>,
    strips: &BTreeMap<u32, Strip>,
    played: &mut Vec<Option<u32>>,
    session: &mut ImportedSession,
) {
    let named: HashMap<u32, &Object> = objects
        .values()
        .filter_map(|o| Some((o.strip?, o)))
        .collect();
    loop {
        let fed: BTreeSet<u16> = (played.iter().flatten())
            .filter_map(|i| strips.get(i))
            .flat_map(|s| {
                let output = match s.output {
                    Output::Bus(bus) => Some(bus),
                    _ => None,
                };
                output.into_iter().chain(s.sends.iter().map(|b| b.bus))
            })
            .collect();
        let next = strips.iter().find_map(|(i, s)| {
            let heard = s.listens.is_some_and(|bus| fed.contains(&bus));
            (heard && !played.contains(&Some(*i))).then_some((i, s, named.get(i)?))
        });
        let Some((index, strip, object)) = next else {
            return;
        };
        let name = if object.name.is_empty() {
            &strip.label
        } else {
            &object.name
        };
        session.tracks.push(track_of(
            name,
            object.colour,
            Some(strip),
            Content::default(),
        ));
        played.push(Some(*index));
    }
}

fn hardware_pair(session: &mut ImportedSession, pair: u16) -> String {
    let first = 2 * i32::from(pair) + 1;
    let name = format!("Out {first}/{}", first + 1);
    if !session.output_buses.iter().any(|b| b.name == name) {
        session.output_buses.push(OutputBus {
            name: name.clone(),
            width: 2,
        });
    }
    name
}

/// Outputs and sends. A bus is not a thing here: a track that plays into one plays into every aux
/// that listens to it, through its folder where that is the aux (a summing stack) and by a send at
/// unity otherwise.
fn route(
    strips: &BTreeMap<u32, Strip>,
    played: &[Option<u32>],
    session: &mut ImportedSession,
    tally: &mut Tally,
) {
    let strip_of = |i: usize| played[i].and_then(|s| strips.get(&s));
    let mut listeners: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    for i in 0..played.len() {
        if let Some(bus) = strip_of(i).and_then(|s| s.listens) {
            listeners.entry(bus).or_default().push(i);
        }
    }
    let to = |bus: u16| listeners.get(&bus).map_or(&[][..], Vec::as_slice);
    for i in 0..played.len() {
        let Some(strip) = strip_of(i) else {
            continue;
        };
        tally.unknown_sends += strip.unknown_sends;
        tally.instrument_outputs += usize::from(strip.instrument_output);
        let parent = usize::try_from(session.tracks[i].parent).ok();
        let parent_kind = parent.and_then(strip_of).map(|s| s.kind);
        match strip.output {
            // A folder stack passes on what is in it; a summing stack takes only its own bus.
            Output::Main => {
                tally.past_stack += usize::from(parent_kind == Some(Kind::Aux));
            }
            Output::Bus(bus) => {
                let heard = to(bus);
                let track = &mut session.tracks[i];
                track.master_send = parent.is_some_and(|p| heard.contains(&p));
                for &aux in heard.iter().filter(|a| **a != i && Some(**a) != parent) {
                    track.sends.push(Send {
                        target_track: aux as i32,
                        ..Send::default()
                    });
                }
                tally.past_stack += usize::from(
                    parent_kind == Some(Kind::Folder)
                        && parent
                            .and_then(strip_of)
                            .is_some_and(|s| s.muted || (s.gain - 1.0).abs() > 0.001),
                );
            }
            Output::Pair(pair) => {
                let bus = hardware_pair(session, pair);
                let track = &mut session.tracks[i];
                track.master_send = false;
                track.hw_sends.push(HwSend {
                    bus,
                    ..HwSend::default()
                });
            }
            Output::Unknown => tally.unknown_outputs += 1,
        }
        for send in &strip.sends {
            for &aux in to(send.bus).iter().filter(|a| **a != i) {
                session.tracks[i].sends.push(Send {
                    target_track: aux as i32,
                    gain: send.gain,
                    tap: i32::from(send.pre_fader),
                    muted: send.bypassed,
                    ..Send::default()
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_palette_colour_seen_is_exact_and_one_between_lies_between() {
        assert_eq!(colour(0), 0);
        assert_eq!(colour(97), 0);
        assert_eq!(colour(40), 0xff3b_5681);
        // Between the green and the blue: more of both than of red.
        let c = colour(37);
        let (r, g, b) = ((c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff);
        assert!(g > r && b > r, "{c:08x}");
    }
}

//! Logic's tempo list, signature list and markers. Its arrangement counts ticks, 960 a quarter
//! note, and bar 1 is not tick 0: events sit past [`EVENT_ORIGIN`], regions past
//! [`REGION_ORIGIN`].

use super::super::session::{ImportedSession, Marker};
use super::chunks::{Chunk, LINE, events, u8_at, u16_at, u32_at};
use crate::timeline::{MeterPoint, TempoPoint, TimeSignature};

pub(super) const PPQ: f64 = 960.0;
/// Bar 1 among the events of a sequence, the tempo list and the markers.
pub(super) const EVENT_ORIGIN: f64 = 38400.0;
/// Bar 1 among the regions of the arrangement.
pub(super) const REGION_ORIGIN: f64 = 34560.0;

const TEMPO_CLASS: u32 = 3;
const SIGNATURE_CLASS: u32 = 1;
const MARKER_CLASS: u32 = 5;

const TEMPO_EVENT: u8 = 0x60;
const SIGNATURE_EVENT: u8 = 0x30;
const MARKER_EVENT: u8 = 0x12;

const DEFAULT_BPM: f64 = 120.0;

/// Seconds of a beat under Logic's tempo list, which only ever jumps: every change measured is
/// constant up to the next one, its curves being written out as many small steps.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Clock {
    /// Beat, seconds there, beats a minute from there on; the first at beat 0.
    points: Vec<(f64, f64, f64)>,
}

impl Clock {
    pub fn new(tempo: &[TempoPoint]) -> Self {
        let mut points: Vec<(f64, f64, f64)> = Vec::with_capacity(tempo.len().max(1));
        for p in tempo {
            let at = points
                .last()
                .map_or(0.0, |(b, s, bpm)| s + (p.beat - b) * 60.0 / bpm);
            points.push((p.beat, at, p.bpm));
        }
        if points.is_empty() {
            points.push((0.0, 0.0, DEFAULT_BPM));
        }
        Self { points }
    }

    /// Seconds from bar 1; negative before it.
    pub fn seconds(&self, beat: f64) -> f64 {
        let after = self.points.partition_point(|p| p.0 <= beat);
        let (b, s, bpm) = self.points[after.saturating_sub(1)];
        s + (beat - b) * 60.0 / bpm
    }
}

fn list<'a>(chunks: &[Chunk<'a>], class: u32) -> &'a [u8] {
    chunks
        .iter()
        .find(|c| &c.tag == b"EvSq" && c.class == class && c.key == 0)
        .map_or(&[], |c| c.data)
}

pub(super) fn read_tempo(chunks: &[Chunk<'_>]) -> Vec<TempoPoint> {
    let mut points: Vec<TempoPoint> = Vec::new();
    for e in events(list(chunks, TEMPO_CLASS)) {
        let bpm = f64::from(u32_at(e.bytes(), LINE)) / 10_000.0;
        if e.kind() != TEMPO_EVENT || !(1.0..=10_000.0).contains(&bpm) {
            continue;
        }
        // The last change at or before bar 1 is the tempo the project begins in.
        let beat = ((e.tick() - EVENT_ORIGIN) / PPQ).max(0.0);
        points.retain(|p| p.beat != beat);
        points.push(TempoPoint {
            beat,
            bpm,
            ramp: false,
        });
    }
    points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    if let Some(first) = points.first_mut() {
        first.beat = 0.0;
    }
    points
}

pub(super) fn read_signatures(chunks: &[Chunk<'_>]) -> Vec<MeterPoint> {
    let mut points: Vec<MeterPoint> = Vec::new();
    for e in events(list(chunks, SIGNATURE_CLASS)) {
        let b = e.bytes();
        let (denominator, numerator) = (u8_at(b, 11), u8_at(b, 12));
        if e.kind() != SIGNATURE_EVENT || numerator == 0 || denominator > 6 || b.len() < 2 * LINE {
            continue;
        }
        let bar = i32::from(u16_at(b, LINE + 8) as i16).max(0);
        points.retain(|p| p.bar != bar);
        points.push(MeterPoint {
            bar,
            sig: TimeSignature {
                numerator: i32::from(numerator),
                denominator: 1 << denominator,
            },
        });
    }
    points.sort_by_key(|p| p.bar);
    points
}

pub(super) fn read_markers(chunks: &[Chunk<'_>], clock: &Clock, session: &mut ImportedSession) {
    for e in events(list(chunks, MARKER_CLASS)) {
        if e.kind() != MARKER_EVENT {
            continue;
        }
        let text = u32_at(e.bytes(), LINE);
        let name = chunks
            .iter()
            .find(|c| &c.tag == b"TxSq" && c.key == text)
            .map_or(String::new(), |c| marker_text(c.data));
        // Logic's marker lasts until the next one unless told otherwise, so its length says
        // nothing the next marker does not: each is a point here.
        session.markers.push(Marker {
            start: clock.seconds((e.tick() - EVENT_ORIGIN) / PPQ).max(0.0),
            length: 0.0,
            name,
            colour: 0,
        });
    }
}

/// A marker's name: the first line of its text, which is plain or RTF.
fn marker_text(data: &[u8]) -> String {
    let from = u32_at(data, 16) as usize;
    let bytes = data.get(from..).unwrap_or_default();
    let end = bytes.iter().position(|c| *c == 0).unwrap_or(bytes.len());
    let raw = String::from_utf8_lossy(&bytes[..end]);
    let plain = if raw.starts_with("{\\rtf") {
        rtf_text(&raw)
    } else {
        raw.into_owned()
    };
    plain
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Groups of an RTF document that hold no text of its own.
const RTF_TABLES: [&str; 4] = ["fonttbl", "colortbl", "stylesheet", "info"];

/// The text of an RTF document, without its formatting.
fn rtf_text(rtf: &str) -> String {
    let mut out = String::new();
    // Whether each open group is one to skip.
    let mut groups = vec![false];
    let mut chars = rtf.chars().peekable();
    // Characters left of a `\u` escape's fallback.
    let mut fallback = 0;
    while let Some(c) = chars.next() {
        let skipping = groups.last() == Some(&true);
        let mut put = |c: char, fallback: &mut i32| {
            if *fallback > 0 {
                *fallback -= 1;
            } else if !skipping {
                out.push(c);
            }
        };
        match c {
            '{' => groups.push(skipping),
            '}' => {
                groups.pop();
            }
            '\r' | '\n' => {}
            '\\' => match chars.next() {
                Some('*') => {
                    if let Some(g) = groups.last_mut() {
                        *g = true;
                    }
                }
                Some('\'') => {
                    let hex: String = chars.by_ref().take(2).collect();
                    if let Ok(v) = u8::from_str_radix(&hex, 16) {
                        put(char::from(v), &mut fallback);
                    }
                }
                Some('~') => put(' ', &mut fallback),
                Some('\n' | '\r') => put('\n', &mut fallback),
                Some(first) if first.is_ascii_alphabetic() => {
                    let mut word = String::from(first);
                    while let Some(l) = chars.next_if(char::is_ascii_alphabetic) {
                        word.push(l);
                    }
                    let mut number = String::new();
                    while let Some(d) =
                        chars.next_if(|d| d.is_ascii_digit() || (*d == '-' && number.is_empty()))
                    {
                        number.push(d);
                    }
                    chars.next_if_eq(&' ');
                    match word.as_str() {
                        "par" | "line" => put('\n', &mut fallback),
                        "u" => {
                            let code = number.parse::<i32>().unwrap_or(0);
                            let code = if code < 0 { code + 65536 } else { code };
                            fallback = 0;
                            if let Some(c) = u32::try_from(code).ok().and_then(char::from_u32) {
                                put(c, &mut fallback);
                            }
                            fallback = 1;
                        }
                        w if RTF_TABLES.contains(&w) => {
                            if let Some(g) = groups.last_mut() {
                                *g = true;
                            }
                        }
                        _ => {}
                    }
                }
                Some(literal) => put(literal, &mut fallback),
                None => {}
            },
            c => put(c, &mut fallback),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_in_rtf_is_its_text() {
        let rtf = "{\\rtf1\\ansi{\\fonttbl\\f0 Helvetica;}{\\colortbl;\\red0\\green0\\blue0;}\n\
                   {\\*\\expandedcolortbl;;}\\pard\\f0\\fs24 \\cf2 Verse \\'e1 \\u269 ?x}";
        assert_eq!(rtf_text(rtf).trim(), "Verse \u{e1} \u{10d}x");
        assert_eq!(rtf_text("{\\rtf1 a\\\\b\\{c\\}}"), "a\\b{c}");
    }

    #[test]
    fn the_clock_jumps_at_each_tempo_and_runs_backwards_before_bar_one() {
        let at = |beat, bpm| TempoPoint {
            beat,
            bpm,
            ramp: false,
        };
        let c = Clock::new(&[at(0.0, 60.0), at(4.0, 120.0)]);
        assert_eq!(c.seconds(4.0), 4.0);
        assert_eq!(c.seconds(6.0), 5.0);
        assert_eq!(c.seconds(-2.0), -2.0);
        assert_eq!(Clock::new(&[]).seconds(2.0), 1.0);
    }
}

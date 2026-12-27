//! A Logic project written byte by byte for the tests, in the layout
//! the importer reads: no real project is in the repository.

/// Bar 1 among the regions, and among everything else.
pub const REGION_ORIGIN: i64 = 34560;
pub const EVENT_ORIGIN: i64 = 38400;
const PPQ: f64 = 960.0;

/// A region's place as Logic stores it, from beats after bar 1.
pub fn region_tick(beat: f64) -> u32 {
    (REGION_ORIGIN + (beat * PPQ).round() as i64) as u32
}

pub fn event_tick(beat: f64) -> u32 {
    (EVENT_ORIGIN + (beat * PPQ).round() as i64) as u32
}

fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
    b[at..at + bytes.len()].copy_from_slice(bytes);
}

fn put_name(b: &mut Vec<u8>, name: &str) {
    b.extend((name.len() as u16).to_le_bytes());
    b.extend(name.as_bytes());
    if name.len() % 2 == 1 {
        b.push(0);
    }
}

/// One 16-byte line of an event list; a continuation line has the top bit of byte 7 set.
fn line(parts: &[(usize, &[u8])]) -> [u8; 16] {
    let mut l = [0u8; 16];
    for (at, bytes) in parts {
        put(&mut l, *at, bytes);
    }
    l
}

fn end_mark() -> [u8; 16] {
    line(&[(0, &[0xf1]), (4, &0x3fff_ffffu32.to_le_bytes())])
}

/// An audio region as the arrangement or a take folder lists it.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub beat: f64,
    /// Its track object; in a take folder unused.
    pub track: u32,
    pub lane: u16,
    pub file: u32,
    pub window: u32,
    pub muted: bool,
    /// In the lane of a folder that does not play.
    pub idle: bool,
    pub fade_in_ms: u16,
    pub fade_out_ms: u16,
    pub crossfade: bool,
}

impl Region {
    pub fn new(beat: f64, track: u32, file: u32, window: u32) -> Self {
        Self {
            beat,
            track,
            lane: 1,
            file,
            window,
            muted: false,
            idle: false,
            fade_in_ms: 0,
            fade_out_ms: 0,
            crossfade: false,
        }
    }
}

pub fn audio_region(r: Region) -> Vec<u8> {
    let flags = u8::from(r.muted) | if r.idle { 0x10 } else { 0 };
    let (kind, cross) = if r.crossfade { (5, 0x80) } else { (0, 0) };
    [
        line(&[
            (0, &[0x24]),
            (4, &region_tick(r.beat).to_le_bytes()),
            (12, &[flags, 4]),
        ]),
        line(&[
            (0, &r.track.to_le_bytes()),
            (4, &r.lane.to_le_bytes()),
            (7, &[0x89]),
            (12, &0x3fff_ffffu32.to_le_bytes()),
        ]),
        line(&[
            (7, &[0x88]),
            (8, &r.window.to_le_bytes()),
            (12, &r.file.to_le_bytes()),
        ]),
        line(&[(7, &[0x8a])]),
        line(&[
            (2, &[cross, kind]),
            (7, &[0x88]),
            (8, &r.fade_out_ms.to_le_bytes()),
            (12, &r.fade_in_ms.to_le_bytes()),
        ]),
    ]
    .concat()
}

/// A region that plays sequence `key`: MIDI, or a take folder.
pub fn sequence_region(beat: f64, track: u32, key: u32, muted: bool) -> Vec<u8> {
    [
        line(&[
            (0, &[0x20]),
            (4, &region_tick(beat).to_le_bytes()),
            (8, &key.to_le_bytes()),
            (12, &[u8::from(muted), 4]),
        ]),
        line(&[
            (0, &track.to_le_bytes()),
            (4, &1u16.to_le_bytes()),
            (7, &[0x89]),
            (12, &0x3fff_ffffu32.to_le_bytes()),
        ]),
        line(&[(7, &[0x88])]),
        line(&[(7, &[0x8a])]),
        line(&[(7, &[0x88])]),
    ]
    .concat()
}

/// Track automation: a region in the automation folder that names its sequence on its third line.
pub fn automation_region(beat: f64, track: u32, key: u32) -> Vec<u8> {
    let mut b = sequence_region(beat, track, 0, false);
    put(&mut b, 32, &key.to_le_bytes());
    b
}

pub fn note(beat: f64, length: f64, note: u8, velocity: u8) -> Vec<u8> {
    [
        line(&[
            (0, &[0x90]),
            (4, &event_tick(beat).to_le_bytes()),
            (11, &[velocity, note]),
        ]),
        line(&[
            (7, &[0x89]),
            (12, &((length * PPQ).round() as u32).to_le_bytes()),
        ]),
    ]
    .concat()
}

/// An automation point: `parameter` 7 the volume, 10 the pan, `value` in the fader's travel.
pub fn automation(beat: f64, parameter: u8, value: f64) -> Vec<u8> {
    line(&[
        (0, &[0x50]),
        (4, &event_tick(beat).to_le_bytes()),
        (8, &fixed(value)),
        (12, &[parameter]),
    ])
    .to_vec()
}

fn fixed(value: f64) -> [u8; 4] {
    ((value * f64::from(1 << 24)).round() as u32).to_le_bytes()
}

/// A channel strip as the mixer holds it.
#[derive(Clone, Copy, Debug)]
pub struct Strip {
    /// 0x40 audio, 0x42 aux, 0x43 instrument, 0x45 bus, 0x46 master and folders, 0x4c output.
    pub kind: u8,
    pub number: u16,
    /// 90 is 0 dB.
    pub fader: f64,
    pub pan: u8,
    pub muted: bool,
    pub output: u16,
    pub input: u16,
}

impl Strip {
    pub fn new(kind: u8) -> Self {
        Self {
            kind,
            number: 0,
            fader: 90.0,
            pan: 64,
            muted: false,
            output: 0,
            input: 0,
        }
    }
}

/// `ProjectData` under construction.
pub struct Project {
    bytes: Vec<u8>,
}

const SEQUENCE: u32 = 0x17;
const MIXER: u32 = 0x24;
const NONE: u32 = u32::MAX;

impl Default for Project {
    fn default() -> Self {
        let mut bytes = vec![0u8; 0x18];
        put(&mut bytes, 0, &[0x23, 0x47, 0xc0, 0xab]);
        Self { bytes }
    }
}

impl Project {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn chunk(&mut self, tag: &[u8; 4], ids: [u32; 4], data: &[u8]) {
        let mut head = [0u8; 36];
        for (i, c) in tag.iter().rev().enumerate() {
            head[i] = *c;
        }
        for (i, id) in ids.iter().enumerate() {
            put(&mut head, 6 + 4 * i, &id.to_le_bytes());
        }
        put(&mut head, 28, &(data.len() as u64).to_le_bytes());
        self.bytes.extend(head);
        self.bytes.extend(data);
    }

    fn list(&mut self, class: u32, key: u32, events: &[Vec<u8>]) {
        let mut data = events.concat();
        data.extend(end_mark());
        self.chunk(b"EvSq", [class, key, NONE, NONE], &data);
    }

    /// Tempo changes: beats after bar 1, beats a minute.
    pub fn tempo(&mut self, points: &[(f64, f64)]) {
        let events: Vec<Vec<u8>> = points
            .iter()
            .map(|(beat, bpm)| {
                [
                    line(&[(0, &[0x60]), (4, &event_tick(*beat).to_le_bytes())]),
                    line(&[
                        (0, &((bpm * 10_000.0).round() as u32).to_le_bytes()),
                        (7, &[0x88]),
                    ]),
                ]
                .concat()
            })
            .collect();
        self.list(3, 0, &events);
    }

    /// Signatures: bar (0-based), numerator, the denominator's power of two.
    pub fn signatures(&mut self, points: &[(i16, u8, u8)]) {
        let events: Vec<Vec<u8>> = points
            .iter()
            .map(|(bar, numerator, power)| {
                [
                    line(&[(0, &[0x30]), (11, &[*power, *numerator])]),
                    line(&[(7, &[0x88]), (8, &bar.to_le_bytes())]),
                ]
                .concat()
            })
            .collect();
        self.list(1, 0, &events);
    }

    /// Markers: beat and text, which may be RTF.
    pub fn markers(&mut self, markers: &[(f64, &str)]) {
        let events: Vec<Vec<u8>> = (markers.iter().enumerate())
            .map(|(i, (beat, _))| {
                [
                    line(&[(0, &[0x12]), (4, &event_tick(*beat).to_le_bytes())]),
                    line(&[(0, &(4 * i as u32 + 4).to_le_bytes()), (7, &[0x88])]),
                ]
                .concat()
            })
            .collect();
        self.list(5, 0, &events);
        for (i, (_, text)) in markers.iter().enumerate() {
            let mut data = vec![0u8; 98];
            put(&mut data, 16, &98u32.to_le_bytes());
            data.extend(text.as_bytes());
            data.push(0);
            self.chunk(b"TxSq", [0x20, 4 * i as u32 + 4, NONE, NONE], &data);
        }
    }

    /// Sequence `key`, `length` beats long; `takes` for a take folder.
    pub fn sequence(&mut self, key: u32, name: &str, length: f64, takes: u16, events: &[Vec<u8>]) {
        let mut data = vec![0u8; 16];
        put_name(&mut data, name);
        let after = data.len();
        data.resize(after + 0x100, 0);
        put(
            &mut data,
            after + 0x3c,
            &((length * PPQ).round() as u32).to_le_bytes(),
        );
        put(&mut data, after + 0xfa, &takes.to_le_bytes());
        self.chunk(b"MSeq", [SEQUENCE, key, NONE, NONE], &data);
        self.list(SEQUENCE, key, events);
    }

    /// A row of the arrangement (sequence 4) on track object `object`.
    pub fn row(&mut self, object: u32, depth: u16, hidden: bool) {
        let mut data = vec![0u8; 56];
        let flags: u32 = if hidden { 0x0400_0001 } else { 1 };
        put(&mut data, 0, &flags.to_le_bytes());
        put(&mut data, 8, &object.to_le_bytes());
        put(&mut data, 14, &depth.to_le_bytes());
        self.chunk(b"Trak", [SEQUENCE, 4, NONE, NONE], &data);
    }

    /// Track object `id`, played through the strip in place `strip` of all put in order by kind.
    pub fn object(&mut self, id: u32, name: &str, colour: u8, strip: u16) {
        let mut data = vec![0u8; 0x9e];
        put(&mut data, 16, &id.to_le_bytes());
        data[0x9b] = colour;
        put_name(&mut data, name);
        data.extend((strip + 1).to_le_bytes());
        self.chunk(b"Envi", [0x14, id, NONE, NONE], &data);
    }

    pub fn strip(&mut self, index: u32, s: Strip) {
        let mut data = vec![0u8; 208];
        data[4] = s.kind;
        put(&mut data, 6, &s.number.to_le_bytes());
        put(&mut data, 60, format!("Strip {index}").as_bytes());
        data[86] = 1;
        data[89] = s.pan;
        data[90] = u8::from(s.muted);
        put(&mut data, 92, &s.output.to_le_bytes());
        put(&mut data, 94, &s.input.to_le_bytes());
        put(&mut data, 116, &fixed(s.fader));
        self.chunk(b"AuCO", [14, MIXER, index, NONE], &data);
    }

    /// A strip never used, which still counts among its kind.
    pub fn unused_strip(&mut self, index: u32, kind: u8) {
        let mut data = vec![0u8; 140];
        data[4] = kind;
        self.chunk(b"AuCO", [14, MIXER, index, NONE], &data);
    }

    pub fn send(&mut self, strip: u32, slot: u32, destination: u16, level: f64, pre_fader: bool) {
        let mut data = vec![0u8; 44];
        data[18] = u8::from(pre_fader);
        put(&mut data, 20, &destination.to_le_bytes());
        put(&mut data, 24, &fixed(level));
        self.chunk(b"AuCU", [14, MIXER, strip, slot], &data);
    }

    /// A plug-in of Logic's own; `kind` 1 an instrument or an effect, 2 a MIDI effect.
    pub fn plug_in(&mut self, strip: u32, slot: u32, kind: u16, name: &str, id: u32, off: bool) {
        let mut data = vec![0u8; 160];
        put(&mut data, 4, &kind.to_le_bytes());
        data[112] = u8::from(off);
        put(&mut data, 120, name.as_bytes());
        put(&mut data, 132, b"GAME");
        put(&mut data, 140, &id.to_le_bytes());
        self.chunk(b"AuCU", [14, MIXER, strip, slot], &data);
    }

    /// Audio file `key` and the windows into it, as first frame and length.
    pub fn audio_file(&mut self, key: u32, name: &str, rate: u32, windows: &[(&str, u32, u32)]) {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut data = vec![0u8; 8];
        data.extend((units.len() as u16).to_le_bytes());
        data.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        let details = data.len();
        data.resize(details + 500, 0);
        put(&mut data, details, b"LFUA");
        put(&mut data, details + 138, b"Audio Files");
        put(&mut data, details + 476, &rate.to_le_bytes());
        self.chunk(b"AuFl", [11, key, NONE, NONE], &data);
        for (i, (name, first, length)) in windows.iter().enumerate() {
            let mut data = vec![0u8; 74];
            put(&mut data, 6, &first.to_le_bytes());
            put(&mut data, 22, &length.to_le_bytes());
            put_name(&mut data, name);
            self.chunk(b"AuRg", [11, key, i as u32, NONE], &data);
        }
    }
}

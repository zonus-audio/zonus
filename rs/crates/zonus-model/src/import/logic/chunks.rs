//! `ProjectData` as Logic writes it: a file header, then a flat run of chunks, each a reversed
//! four-character tag, 24 bytes naming whose it is, a length and its payload. Everything is little
//! endian. The reads below answer 0 past the end, as a chunk of another Logic version may be
//! shorter than the ones measured.

const FILE_MAGIC: [u8; 4] = [0x23, 0x47, 0xc0, 0xab];
const FILE_HEADER: usize = 0x18;
const CHUNK_HEADER: usize = 36;

pub(super) fn u8_at(b: &[u8], at: usize) -> u8 {
    b.get(at).copied().unwrap_or(0)
}

pub(super) fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}

pub(super) fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// A fader position or a control value: 8.24 fixed point.
pub(super) fn fixed_at(b: &[u8], at: usize) -> f64 {
    f64::from(u32_at(b, at)) / f64::from(1 << 24)
}

/// A name: its length in bytes at `at`, its text behind it, padded to an even length. The text and
/// the offset just past the padding.
pub(super) fn name_at(b: &[u8], at: usize) -> (String, usize) {
    let len = usize::from(u16_at(b, at));
    let from = at + 2;
    let text = b.get(from..from + len).unwrap_or_default();
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    (
        String::from_utf8_lossy(&text[..end]).into_owned(),
        from + len + (len & 1),
    )
}

/// One chunk: its tag the right way round, whose it is, and its payload.
#[derive(Clone, Copy, Debug)]
pub(super) struct Chunk<'a> {
    pub tag: [u8; 4],
    /// What kind of object owns it (0x17 a sequence, 3 the tempo list ...).
    pub class: u32,
    /// Which object of that kind.
    pub key: u32,
    /// Which part of it: a region of an audio file, a channel strip.
    pub part: u32,
    /// Which slot of that part.
    pub slot: u32,
    pub data: &'a [u8],
}

/// Every chunk of the file, in its order. An error names what is not a Logic project; a file cut
/// short is one too, as what was lost cannot be told.
pub(super) fn read_chunks(file: &[u8]) -> Result<Vec<Chunk<'_>>, String> {
    if file.get(..4) != Some(&FILE_MAGIC[..]) {
        return Err("Not a Logic Pro project (its ProjectData has another format)".into());
    }
    let mut chunks = Vec::new();
    let mut at = FILE_HEADER;
    while at + CHUNK_HEADER <= file.len() {
        let head = &file[at..at + CHUNK_HEADER];
        let size = u64::from(u32_at(head, 28)) | (u64::from(u32_at(head, 32)) << 32);
        let from = at + CHUNK_HEADER;
        let data = usize::try_from(size)
            .ok()
            .and_then(|size| from.checked_add(size))
            .and_then(|to| file.get(from..to))
            .ok_or("The Logic Pro project is damaged: its ProjectData ends inside a chunk")?;
        chunks.push(Chunk {
            tag: [head[3], head[2], head[1], head[0]],
            class: u32_at(head, 6),
            key: u32_at(head, 10),
            part: u32_at(head, 14),
            slot: u32_at(head, 18),
            data,
        });
        at = from + data.len();
    }
    Ok(chunks)
}

pub(super) const LINE: usize = 16;

/// One event of an `EvSq` list: its first line and the continuation lines that follow it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Event<'a>(&'a [u8]);

impl<'a> Event<'a> {
    pub fn kind(self) -> u8 {
        u8_at(self.0, 0)
    }

    /// Its place in ticks (960 a quarter note), the fraction of a tick with it.
    pub fn tick(self) -> f64 {
        f64::from(u32_at(self.0, 4)) + f64::from(u16_at(self.0, 2)) / 65536.0
    }

    /// Its lines as one run of bytes: line `n` begins at `n * 16`.
    pub fn bytes(self) -> &'a [u8] {
        self.0
    }

    /// The first continuation line whose own type byte (at 7) is `kind`.
    pub fn line_of(self, kind: u8) -> Option<&'a [u8]> {
        self.0.chunks_exact(LINE).skip(1).find(|l| l[7] == kind)
    }
}

/// The events of an `EvSq` payload, up to its end mark.
pub(super) fn events(data: &[u8]) -> Vec<Event<'_>> {
    const END: u8 = 0xf1;
    let mut out = Vec::new();
    let mut from = 0;
    let lines = data.len() / LINE;
    for i in 1..=lines {
        let continues = i < lines && data[i * LINE + 7] & 0x80 != 0;
        if continues {
            continue;
        }
        let event = Event(&data[from..i * LINE]);
        if event.kind() == END {
            break;
        }
        out.push(event);
        from = i * LINE;
    }
    out
}

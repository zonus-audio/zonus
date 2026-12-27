//! Counts what a file holds and the song leaves out.

/// The kinds, in the order the report lists them.
#[derive(Clone, Copy)]
pub enum LeftOut {
    SysEx,
    ChannelMode,
    Lyric,
    Text,
    KeySignature,
    SmpteOffset,
    SequencerSpecific,
    OtherMeta,
}

/// Singular and plural, indexed by [`LeftOut`].
const TEXTS: [(&str, &str); 8] = [
    ("SysEx message was", "SysEx messages were"),
    (
        "channel-mode message (all notes off, reset...) was",
        "channel-mode messages (all notes off, reset...) were",
    ),
    ("lyric was", "lyrics were"),
    (
        "text event (text, copyright, instrument name) was",
        "text events (text, copyright, instrument name) were",
    ),
    ("key signature was", "key signatures were"),
    ("SMPTE offset was", "SMPTE offsets were"),
    (
        "sequencer-specific event was",
        "sequencer-specific events were",
    ),
    ("other meta event was", "other meta events were"),
];

#[derive(Default)]
pub struct Counts([usize; TEXTS.len()]);

impl Counts {
    pub fn add(&mut self, kind: LeftOut) {
        self.0[kind as usize] += 1;
    }

    pub fn lines(&self) -> Vec<String> {
        self.0
            .iter()
            .zip(TEXTS)
            .filter(|(count, _)| **count > 0)
            .map(|(count, (one, many))| {
                let text = if *count == 1 { one } else { many };
                format!("{count} {text} not imported")
            })
            .collect()
    }
}

//! Splits a track chunk's bytes into raw events.

/// A read position in a byte slice; every read is checked and `None` means "not enough bytes".
pub struct Cursor<'a> {
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.rest.split_at_checked(count)?;
        self.rest = rest;
        Some(head)
    }

    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn byte(&mut self) -> Option<u8> {
        self.array::<1>().map(|[b]| b)
    }

    /// A byte without the status bit.
    fn data_byte(&mut self) -> Option<u8> {
        self.byte().filter(|b| *b < 0x80)
    }

    /// A variable-length quantity; more than four bytes are not allowed.
    fn vlq(&mut self) -> Option<u32> {
        let mut value = 0;
        for _ in 0..4 {
            let b = self.byte()?;
            value = value << 7 | u32::from(b & 0x7F);
            if b < 0x80 {
                return Some(value);
            }
        }
        None
    }

    fn block(&mut self) -> Option<&'a [u8]> {
        let length = self.vlq()?;
        self.take(usize::try_from(length).ok()?)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RawEvent<'a> {
    /// `b` is 0 for the messages with one data byte.
    Channel {
        status: u8,
        a: u8,
        b: u8,
    },
    /// An F0 event, or an F7 one, which continues an F0 or carries escaped bytes.
    SysEx {
        starts: bool,
        data: &'a [u8],
    },
    Meta {
        kind: u8,
        data: &'a [u8],
    },
}

/// The events of a track, each with its delta time. Ends at the first one that makes no sense.
pub struct RawEvents<'a> {
    cursor: Cursor<'a>,
    running: Option<u8>,
}

impl<'a> RawEvents<'a> {
    pub fn new(track: &'a [u8]) -> Self {
        Self {
            cursor: Cursor::new(track),
            running: None,
        }
    }

    fn event(&mut self) -> Option<RawEvent<'a>> {
        let first = self.cursor.byte()?;
        if first >= 0xF0 {
            // The file specification: SysEx and meta events cancel running status.
            self.running = None;
        }
        let (status, a) = match first {
            0x00..=0x7F => (self.running?, first),
            0x80..=0xEF => (first, self.cursor.data_byte()?),
            0xF0 | 0xF7 => {
                return Some(RawEvent::SysEx {
                    starts: first == 0xF0,
                    data: self.cursor.block()?,
                });
            }
            0xFF => {
                return Some(RawEvent::Meta {
                    kind: self.cursor.data_byte()?,
                    data: self.cursor.block()?,
                });
            }
            // Other system messages have no place in a file.
            _ => return None,
        };
        self.running = Some(status);
        let b = match status & 0xF0 {
            0xC0 | 0xD0 => 0,
            _ => self.cursor.data_byte()?,
        };
        Some(RawEvent::Channel { status, a, b })
    }
}

impl<'a> Iterator for RawEvents<'a> {
    type Item = (u32, RawEvent<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let delta = self.cursor.vlq();
        let event = delta.and_then(|_| self.event());
        if event.is_none() {
            // Whatever follows a broken event cannot be told apart from noise.
            self.cursor = Cursor::new(&[]);
        }
        Some((delta?, event?))
    }
}

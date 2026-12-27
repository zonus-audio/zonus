//! Which media a file to import already is: the file half of the C++ `MediaIdentity` (the index
//! half is [`crate::media_index`]).
//!
//! A file is matched, cheapest first: it IS project media (it sits in the media folder); it was
//! imported before from this path and has not changed since (path, size, modification time); a
//! media file of its size has the same bytes; or a conversion's source had its size and hash, and
//! the rate and channel count agree.
//!
//! Reading a file's rate and channel count needs an audio decoder, which comes with the media
//! (P2). Until then the caller hands the matcher a [`Probe`] that answers it.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::media_index::{self, Entry, Index, Seen};

const BLOCK: usize = 1 << 16; // 64 KB per read once two files have started out the same
const FIRST: usize = 1 << 12; // 4 KB first: equal-size files that differ almost always do so here

/// What an audio file says about itself: its rate and channel count. `None` when it is not audio
/// the decoder reads.
pub type Probe = Box<dyn Fn(&Path) -> Option<(f64, i32)>>;

/// Whether the project can still place a media name (held in RAM, or a file in media/).
pub type Available = Box<dyn Fn(&str) -> bool>;

/// What the project's media folder can hold: the importer writes `.wav`, a save `.wav`, an old
/// project may have anything the format manager reads. Not the sidecars.
pub fn is_media_file(f: &Path) -> bool {
    f.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["wav", "wave", "aif", "aiff", "flac", "w64", "bwf"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

fn absolute(file: &Path) -> PathBuf {
    std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf())
}

fn modified_ms(m: &std::fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The file as it is now: its full path, size and last modification (ms since the epoch). A file
/// that is not there is seen with size and time 0.
pub fn seen_now(file: &Path) -> Seen {
    let meta = std::fs::metadata(file)
        .ok()
        .filter(std::fs::Metadata::is_file);
    Seen {
        path: absolute(file).to_string_lossy().into_owned(),
        size: meta
            .as_ref()
            .map_or(0, |m| i64::try_from(m.len()).unwrap_or(i64::MAX)),
        modified: meta.as_ref().map_or(0, modified_ms),
    }
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(n)
}

/// Whether two files hold the same bytes: sizes first, then a small first block, then the rest.
pub fn same_bytes(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    if size(a) != size(b) {
        return false;
    }
    let (Ok(mut ia), Ok(mut ib)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    let (mut buf_a, mut buf_b) = (vec![0u8; BLOCK], vec![0u8; BLOCK]);
    let mut block = FIRST;
    loop {
        let (Some(na), Some(nb)) = (
            read_up_to(&mut ia, &mut buf_a[..block]),
            read_up_to(&mut ib, &mut buf_b[..block]),
        ) else {
            return false;
        };
        if na != nb {
            return false;
        }
        if na == 0 {
            return true;
        }
        if buf_a[..na] != buf_b[..na] {
            return false;
        }
        block = BLOCK;
    }
}

/// FNV-1a, 64 bits, as `engine::Fnv1a64` -- `zonus-media`'s, the one the waveform fingerprint
/// uses too. Its offset basis is C++'s, one digit short of the standard 14695981039346656037; saved
/// media indexes hold its hashes, so it is never "corrected".
pub use zonus_media::fnv::Fnv1a64;

/// The file's bytes hashed; 0 when it cannot be read, and never 0 otherwise (zero is "unknown").
pub fn hash_file(file: &Path) -> u64 {
    let Ok(mut f) = std::fs::File::open(file) else {
        return 0;
    };
    let mut buf = vec![0u8; BLOCK];
    let mut h = Fnv1a64::default();
    loop {
        match f.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => h.add(&buf[..n]),
        }
    }
    if h.value == 0 { 1 } else { h.value }
}

/// How a match was found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    None,
    ProjectMedia,
    Seen,
    Bytes,
    Hash,
}

/// The media a file is, by name, and the rate of the original it was made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Match {
    pub name: String,
    pub by: By,
    pub source_rate: f64,
}

impl Match {
    pub fn found(&self) -> bool {
        self.by != By::None
    }
}

/// Matches files to the media a project has, over one import batch: the media folder is listed
/// once, and what the batch adds is matched by the files after it.
pub struct Matcher {
    media_dir: Option<PathBuf>,
    entries: Index,
    available: Option<Available>,
    probe: Probe,
    sizes: BTreeMap<String, i64>,
    listed: bool,
}

impl Matcher {
    /// `available` says which names the project can still place; `None` takes every name as
    /// available.
    pub fn new(
        media_dir: Option<PathBuf>,
        index: Index,
        available: Option<Available>,
        probe: Probe,
    ) -> Self {
        Self {
            media_dir,
            entries: index,
            available,
            probe,
            sizes: BTreeMap::new(),
            listed: false,
        }
    }

    pub fn index(&self) -> &Index {
        &self.entries
    }

    fn is_available(&self, name: &str) -> bool {
        self.available.as_ref().is_none_or(|a| a(name))
    }

    fn rate_of(&self, file: &Path) -> f64 {
        (self.probe)(file).map_or(0.0, |(rate, _)| rate)
    }

    fn list_sizes(&mut self) {
        if self.listed {
            return;
        }
        self.listed = true;
        let Some(dir) = &self.media_dir else {
            return;
        };
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for f in rd.flatten() {
            let path = f.path();
            if path.is_file() && is_media_file(&path) {
                let size = f.metadata().map_or(0, |m| m.len());
                self.sizes.insert(
                    f.file_name().to_string_lossy().into_owned(),
                    i64::try_from(size).unwrap_or(i64::MAX),
                );
            }
        }
    }

    /// The checks that read no file's contents: the project's own media, or a path seen before
    /// and unchanged since.
    pub fn quick(&self, file: &Path) -> Match {
        if !file.is_file() {
            return Match::default();
        }

        // 1. It IS project media: dragged in from the project's own media folder.
        if let Some(dir) = &self.media_dir
            && absolute(file).parent() == Some(absolute(dir).as_path())
        {
            return Match {
                name: file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                by: By::ProjectMedia,
                source_rate: self.rate_of(file),
            };
        }

        // 2. Imported before from this path, and not touched since -- the quick check rsync and
        //    make use. A file rewritten in place has a new modification time and goes on to the
        //    content.
        let now = seen_now(file);
        for e in &self.entries {
            if self.is_available(&e.name) && e.seen.contains(&now) {
                return Match {
                    name: e.name.clone(),
                    by: By::Seen,
                    source_rate: e.source_rate,
                };
            }
        }
        Match::default()
    }

    /// Every check, the content ones too.
    pub fn find(&mut self, file: &Path) -> Match {
        let m = self.quick(file);
        if m.found() || !file.is_file() {
            return m;
        }
        let size = seen_now(file).size;

        // 3a. Any media file of this size, compared byte for byte: a media kept as it was IS its
        //     source, so this is exact, and it covers media made before there was an index.
        self.list_sizes();
        if let Some(dir) = self.media_dir.clone() {
            for (name, bytes) in &self.sizes {
                if *bytes == size && self.is_available(name) {
                    let media = dir.join(name);
                    if same_bytes(file, &media) {
                        return Match {
                            name: name.clone(),
                            by: By::Bytes,
                            source_rate: self.rate_of(&media),
                        };
                    }
                }
            }
        }

        // 3b. A conversion is not its source: its source's size and hash say whether this is it,
        //     and its rate and channel count have to agree as well.
        let mut hash = 0;
        let mut probed: Option<Option<(f64, i32)>> = None;
        for e in &self.entries {
            if !e.converted || e.source_hash == 0 || e.source_size != size {
                continue;
            }
            if !self.is_available(&e.name) {
                continue;
            }
            if hash == 0 {
                hash = hash_file(file);
            }
            if hash != e.source_hash {
                continue;
            }
            let Some((rate, channels)) = *probed.get_or_insert_with(|| (self.probe)(file)) else {
                return Match::default();
            };
            let rate_agrees = e.source_rate <= 0.0 || (rate - e.source_rate).abs() < 1.0;
            let ch_agree = e.source_channels <= 0 || channels == e.source_channels;
            if rate_agrees && ch_agree {
                return Match {
                    name: e.name.clone(),
                    by: By::Hash,
                    source_rate: e.source_rate,
                };
            }
        }
        Match::default()
    }

    /// What the batch has just made, so the files after it match it.
    pub fn add(&mut self, e: &Entry) {
        media_index::merge(&mut self.entries, e);
        if let Some(dir) = &self.media_dir {
            let f = dir.join(&e.name);
            if let Ok(m) = std::fs::metadata(&f)
                && m.is_file()
            {
                self.sizes
                    .insert(e.name.clone(), i64::try_from(m.len()).unwrap_or(i64::MAX));
            }
        }
    }
}

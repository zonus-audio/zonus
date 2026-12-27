//! The root's `mediaIndex`: what the project knows about each media file (the index half of the C++
//! `MediaIdentity`; the file hashing and comparing come with media import).
//!
//! A media that is the original kept as it was ("copy") describes itself: its bytes ARE the
//! source's. A conversion ("convert": compressed, or at another rate) is not its source, so the
//! source's size and a hash of its bytes are kept to recognise it again.
//!
//! Read and written in exactly C++'s shape, because the index is a view property on the root box
//! and so part of the graph the fingerprint hashes: `size` and `modified` are int64 even when
//! small, the hash is 16 hex digits (a JSON number cannot carry 64 bits).

use zonus_box::{Object, Value};

/// A file as it was when an import met it: where, how big, last modified (ms).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub path: String,
    pub size: i64,
    pub modified: i64,
}

/// One entry of the index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// The file in media/.
    pub name: String,
    pub converted: bool,
    /// The original's rate, both kinds.
    pub source_rate: f64,
    /// Converted only.
    pub source_size: i64,
    /// Converted only; 0 = unknown, never matches.
    pub source_hash: u64,
    /// Converted only.
    pub source_channels: i32,
    /// The paths imported as this media.
    pub seen: Vec<Seen>,
}

pub type Index = Vec<Entry>;

/// `String::getHexValue64`: the hex digits of the text, anything else skipped.
fn hex_value(s: &str) -> u64 {
    s.chars()
        .filter_map(|c| c.to_digit(16))
        .fold(0u64, |v, d| (v << 4) | u64::from(d))
}

fn prop<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.as_object().and_then(|o| o.get(key))
}

pub fn read_index(v: &Value) -> Index {
    let Some(root) = v.as_object() else {
        return Index::new();
    };
    root.iter()
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, ev)| {
            let mut e = Entry {
                name: name.to_string(),
                converted: prop(ev, "kind").is_some_and(|k| k.to_text() == "convert"),
                source_rate: prop(ev, "rate").map_or(0.0, Value::to_double),
                ..Entry::default()
            };
            if let Some(src) = prop(ev, "source").filter(|s| s.is_object()) {
                e.source_size = prop(src, "size").map_or(0, Value::to_int64);
                e.source_hash = prop(src, "hash").map_or(0, |h| hex_value(&h.to_text()));
                e.source_channels = prop(src, "channels").map_or(0, Value::to_int);
            }
            if let Some(seen) = prop(ev, "seen").and_then(Value::as_array) {
                e.seen = seen
                    .iter()
                    .map(|s| Seen {
                        path: prop(s, "path").map(Value::to_text).unwrap_or_default(),
                        size: prop(s, "size").map_or(0, Value::to_int64),
                        modified: prop(s, "modified").map_or(0, Value::to_int64),
                    })
                    .collect();
            }
            e
        })
        .collect()
}

/// Fresh objects every time.
pub fn write_index(index: &[Entry]) -> Value {
    let root: Object = index
        .iter()
        .map(|e| {
            let mut o = Object::new()
                .with("kind", if e.converted { "convert" } else { "copy" })
                .with("rate", e.source_rate);
            if e.converted {
                let src = Object::new()
                    .with("size", e.source_size)
                    .with("hash", format!("{:016x}", e.source_hash))
                    .with("channels", e.source_channels);
                o = o.with("source", src);
            }
            let seen: Value = e
                .seen
                .iter()
                .map(|s| {
                    Object::new()
                        .with("path", s.path.as_str())
                        .with("size", s.size)
                        .with("modified", s.modified)
                        .into()
                })
                .collect();
            (e.name.clone(), Value::from(o.with("seen", seen)))
        })
        .collect();
    root.into()
}

/// `e` folded into `index`: a new name added whole; a known one keeps what it knew and gains `e`'s
/// paths (the same path replaced, since the file may have been seen again).
pub fn merge(index: &mut Index, e: &Entry) {
    if e.name.is_empty() {
        return;
    }
    let Some(it) = index.iter_mut().find(|x| x.name == e.name) else {
        index.push(e.clone());
        return;
    };
    if it.source_rate <= 0.0 {
        it.source_rate = e.source_rate;
    }
    for s in &e.seen {
        match it.seen.iter_mut().find(|x| x.path == s.path) {
            Some(same) => *same = s.clone(),
            None => it.seen.push(s.clone()),
        }
    }
}

/// `index` without the names `keep` does not list.
pub fn pruned(index: &[Entry], keep: &[String]) -> Index {
    index
        .iter()
        .filter(|e| keep.contains(&e.name))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_cpp_types_and_reads_them_back() {
        let e = Entry {
            name: "a.wav".into(),
            converted: true,
            source_rate: 44100.0,
            source_size: 12,
            source_hash: 0xab,
            source_channels: 2,
            seen: vec![Seen {
                path: "/x.mp3".into(),
                size: 12,
                modified: 5,
            }],
        };
        let v = write_index(std::slice::from_ref(&e));
        assert_eq!(
            v.to_string(),
            r#"{"a.wav":{"kind":"convert","rate":44100.0,"source":{"size":12,"hash":"00000000000000ab","channels":2},"seen":[{"path":"/x.mp3","size":12,"modified":5}]}}"#
        );
        assert!(
            matches!(v.get("a.wav").get("source").get("size"), Value::Int(12)),
            "size is an integer"
        );
        assert_eq!(read_index(&v), vec![e]);
    }

    #[test]
    fn pruned_keeps_order_and_only_named_entries() {
        let idx: Index = ["a", "b", "c"]
            .iter()
            .map(|n| Entry {
                name: (*n).into(),
                ..Entry::default()
            })
            .collect();
        let kept = pruned(&idx, &["c".into(), "a".into()]);
        assert_eq!(
            kept.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["a", "c"]
        );
    }
}

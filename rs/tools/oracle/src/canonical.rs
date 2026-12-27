//! `oracle compare-ops`: compares two dumps of the same operations, whose box ids (and RAM media names)
//! were drawn at random in each run.
//!
//! A dump is first put into a canonical form that does not depend on those random draws:
//!
//! - every box id is renamed `#0001`, `#0002`, ... in the order it is met walking the document from
//!   the root box: a box's properties in key order, arrays in order, and a box named by a property
//!   is walked when it is met (depth first); then any box the walk did not reach; then the undo and
//!   redo logs, op by op;
//! - a box id inside an automation send key (`send.<id>.<field>`) is renamed the same way;
//! - every `ram_<hex>.wav` media name is renamed `#media1.wav`, ... in the same walk;
//! - the boxes are listed in canonical id order, and the log's fingerprint is dropped (a hash over
//!   random ids).
//!
//! Two documents equal in that form hold the same boxes, linked the same way, with the same
//! properties and the same history. The walk does not look at the ids themselves, so it orders both
//! documents the same way exactly when they have the same shape.

use std::collections::BTreeMap;

use zonus_box::{Object, Value, json};

fn is_uuid(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_ram_media(s: &str) -> bool {
    s.starts_with("ram_")
        && s.ends_with(".wav")
        && s[4..s.len() - 4].bytes().all(|b| b.is_ascii_hexdigit())
}

/// The box id inside an automation send key, `send.<id>.<field>`: the one place a document names a
/// box inside a longer string.
fn embedded_id(s: &str) -> Option<&str> {
    let id = s.strip_prefix("send.")?.get(..32)?;
    (is_uuid(id) && s[5 + 32..].starts_with('.')).then_some(id)
}

struct Names<'a> {
    boxes: BTreeMap<String, &'a Value>,
    ids: BTreeMap<String, String>,
    media: BTreeMap<String, String>,
    walked: Vec<String>,
}

impl<'a> Names<'a> {
    fn id(&mut self, s: &str) {
        if !self.ids.contains_key(s) {
            let n = format!("#{:04}", self.ids.len() + 1);
            self.ids.insert(s.to_string(), n);
        }
    }

    fn value(&mut self, v: &Value) {
        match v {
            Value::String(s) if is_uuid(s) => {
                self.id(s);
                if let Some(b) = self.boxes.get(&**s).copied() {
                    self.walk_box(b);
                }
            }
            Value::String(s) if embedded_id(s).is_some() => {
                let id = embedded_id(s).unwrap();
                self.id(id);
                if let Some(b) = self.boxes.get(id).copied() {
                    self.walk_box(b);
                }
            }
            Value::String(s) if is_ram_media(s) => {
                if !self.media.contains_key(&**s) {
                    let n = format!("#media{}.wav", self.media.len() + 1);
                    self.media.insert(s.to_string(), n);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| self.value(x)),
            Value::Object(o) => o.iter().for_each(|(_, x)| self.value(x)),
            _ => {}
        }
    }

    fn walk_box(&mut self, b: &'a Value) {
        let id = b.get("id").to_text();
        if self.walked.contains(&id) {
            return;
        }
        self.walked.push(id.clone());
        self.id(&id);
        if let Some(props) = b.get("props").as_object() {
            for (_, v) in props.iter() {
                self.value(v);
            }
        }
    }
}

fn rename(v: &Value, names: &Names) -> Value {
    match v {
        Value::String(s) => match names.ids.get(&**s).or_else(|| names.media.get(&**s)) {
            Some(n) => n.as_str().into(),
            None => match embedded_id(s).and_then(|id| names.ids.get(id).map(|n| (id, n))) {
                Some((id, n)) => s.replacen(id, n, 1).as_str().into(),
                None => v.clone(),
            },
        },
        Value::Array(a) => a.iter().map(|x| rename(x, names)).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(k, x)| (k, rename(x, names)))
            .collect::<Object>()
            .into(),
        _ => v.clone(),
    }
}

/// The canonical form of a dump (see the module comment).
pub fn canonicalize(dump: &Value) -> Value {
    let boxes = dump.get("graph").get("boxes").as_array().unwrap_or(&[]);
    let mut names = Names {
        boxes: boxes.iter().map(|b| (b.get("id").to_text(), b)).collect(),
        ids: BTreeMap::new(),
        media: BTreeMap::new(),
        walked: Vec::new(),
    };
    if let Some(root) = boxes
        .iter()
        .find(|b| b.get("type").as_str() == Some("Root"))
    {
        names.walk_box(root);
    }
    // Boxes nothing links to, ordered by what they hold with their own ids blanked, so the order
    // does not depend on the ids either.
    let mut rest: Vec<&Value> = boxes
        .iter()
        .filter(|b| !names.walked.contains(&b.get("id").to_text()))
        .collect();
    rest.sort_by_key(|b| (b.get("type").to_text(), b.get("props").to_string()));
    for b in rest {
        names.walk_box(b);
    }
    let log = dump.get("history").get("log");
    for stack in ["undo", "redo"] {
        for op in log
            .get(stack)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .flat_map(|t| t.as_array().unwrap_or(&[]))
        {
            names.value(op.get("box"));
            names.value(op.get("old"));
            names.value(op.get("new"));
            let b = op.get("data");
            if b.is_object() {
                names.value(b.get("id"));
                names.value(b.get("props"));
            }
        }
    }

    let mut renamed: Vec<Value> = boxes.iter().map(|b| rename(b, &names)).collect();
    renamed.sort_by_key(|b| b.get("id").to_text());
    let graph = dump
        .get("graph")
        .as_object()
        .cloned()
        .unwrap_or_default()
        .with("boxes", renamed);
    let mut history = dump
        .get("history")
        .as_object()
        .cloned()
        .unwrap_or_default()
        .without("fingerprint");
    if let Some(log) = rename(log, &names).as_object() {
        history = history.with("log", log.clone().without("graphSha256"));
    }
    dump.as_object()
        .cloned()
        .unwrap_or_default()
        .with("graph", graph)
        .with("history", history)
        .into()
}

pub fn compare_files(first: &str, second: &str) -> Result<bool, String> {
    let read = |p: &str| -> Result<Value, String> {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
        json::parse(&text).map_err(|e| format!("{p}: {e}"))
    };
    let (a, b) = (canonicalize(&read(first)?), canonicalize(&read(second)?));
    match crate::graph::first_difference(&a, &b) {
        None => {
            println!("ops EQUAL  {first}  {second}");
            Ok(true)
        }
        Some(d) => {
            println!("ops DIFFERENT  {first}  {second}\n  first difference at {d}");
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(boxes: &str) -> Value {
        json::parse(&format!(
            r#"{{"graph": {{"boxes": {boxes}}}, "history": {{"fingerprint": "x"}}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn the_same_shape_with_other_ids_is_equal() {
        let a = dump(
            r#"[{"id": "11111111111111111111111111111111", "type": "Track", "props": {"media": "ram_aaaaaaaaaaaa.wav"}},
                         {"id": "ffffffffffffffffffffffffffffffff", "type": "Root", "props": {"tracks": ["11111111111111111111111111111111"]}}]"#,
        );
        let b = dump(
            r#"[{"id": "00000000000000000000000000000002", "type": "Root", "props": {"tracks": ["eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"]}},
                         {"id": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "type": "Track", "props": {"media": "ram_bbbbbbbbbbbb.wav"}}]"#,
        );
        assert_eq!(
            crate::graph::first_difference(&canonicalize(&a), &canonicalize(&b)),
            None
        );
    }

    #[test]
    fn an_id_inside_a_send_key_is_renamed_with_the_box() {
        let key = |id: &str| format!("send.{id}.gain");
        let a = dump(&format!(
            r#"[{{"id": "ffffffffffffffffffffffffffffffff", "type": "Root", "props": {{"tracks": ["11111111111111111111111111111111"], "k": "{}"}}}},
                {{"id": "11111111111111111111111111111111", "type": "Track", "props": {{}}}}]"#,
            key("11111111111111111111111111111111")
        ));
        let b = dump(&format!(
            r#"[{{"id": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "type": "Root", "props": {{"tracks": ["22222222222222222222222222222222"], "k": "{}"}}}},
                {{"id": "22222222222222222222222222222222", "type": "Track", "props": {{}}}}]"#,
            key("22222222222222222222222222222222")
        ));
        let (ca, cb) = (canonicalize(&a), canonicalize(&b));
        assert_eq!(crate::graph::first_difference(&ca, &cb), None);
        assert!(json::to_string(&ca, json::Spacing::Compact).contains("send.#"));
    }

    #[test]
    fn a_different_link_is_a_difference() {
        let a = dump(
            r#"[{"id": "ffffffffffffffffffffffffffffffff", "type": "Root", "props": {"x": "11111111111111111111111111111111", "y": "22222222222222222222222222222222"}},
                         {"id": "11111111111111111111111111111111", "type": "T", "props": {"n": 1}},
                         {"id": "22222222222222222222222222222222", "type": "T", "props": {"n": 2}}]"#,
        );
        let b = dump(
            r#"[{"id": "ffffffffffffffffffffffffffffffff", "type": "Root", "props": {"x": "22222222222222222222222222222222", "y": "11111111111111111111111111111111"}},
                         {"id": "11111111111111111111111111111111", "type": "T", "props": {"n": 1}},
                         {"id": "22222222222222222222222222222222", "type": "T", "props": {"n": 2}}]"#,
        );
        assert!(crate::graph::first_difference(&canonicalize(&a), &canonicalize(&b)).is_some());
    }
}

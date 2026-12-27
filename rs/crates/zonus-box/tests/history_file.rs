//! The graph and history documents, key by key as `docs/project-format.md` gives them.

use zonus_box::json::{self, Spacing};
use zonus_box::{BoxGraph, Object, Uuid, Value, uuid_from_str};

const ID: &str = "2204482615df4643925e3f1dc6aeec06";

fn track() -> (BoxGraph, Uuid) {
    let mut g = BoxGraph::new();
    let id = g.create_box_with_id("Track", uuid_from_str(ID));
    g.set(id, "name", "Bass");
    (g, id)
}

fn compact(v: &Value) -> String {
    json::to_string(v, Spacing::Compact)
}

#[test]
fn the_graph_and_its_fingerprint() {
    let (g, _) = track();
    let text = format!(r#"{{"boxes":[{{"id":"{ID}","type":"Track","props":{{"name":"Bass"}}}}]}}"#);
    assert_eq!(compact(&g.to_value()), text);
    // `printf '%s' '<that text>' | shasum -a 256`
    assert_eq!(g.fingerprint(), GRAPH_SHA256);
}

const GRAPH_SHA256: &str = "4b2606ab29b103d4577032349bc8ca3f8219240b751bcc6b3dcbc7dfe3cbd377";

#[test]
fn the_history_text() {
    let (mut g, id) = track();
    g.set(id, "gain", 1.0);
    g.set(id, "gain", 0.5);
    g.set(id, "note", Value::Void);
    g.set(id, "note", 1);
    g.delete_box(id);
    g.undo();
    let whole = compact(&g.to_value().get("boxes").as_array().unwrap()[0]);
    let set = |rest: &str| format!(r#"[{{"op":"set","box":"{ID}",{rest}}}]"#);
    let undo = [
        format!(r#"[{{"op":"create","data":{whole}}}]"#),
        set(r#""key":"name","new":"Bass""#),
        set(r#""key":"gain","new":1.0"#),
        set(r#""key":"gain","old":1.0,"new":0.5"#),
        set(r#""key":"note","new":null"#),
        set(r#""key":"note","old":null,"new":1"#),
    ]
    .join(",");
    assert_eq!(
        compact(&g.history_to_value()),
        format!(
            r#"{{"format":"zonus-history","version":2,"graphSha256":"{}","undo":[{undo}],"redo":[[{{"op":"delete","data":{whole}}}]]}}"#,
            g.fingerprint()
        )
    );
    assert_eq!(
        g.snapshot().history_to_value(),
        Some(g.history_to_value()),
        "written on another thread it is the same"
    );
}

/// A key that held `null` and a key that was not there come back as what they were.
#[test]
fn absent_and_null_are_told_apart_after_a_reload() {
    let (mut g, id) = track();
    g.set(id, "note", Value::Void);
    g.set(id, "note", 1);
    let mut back = BoxGraph::new();
    assert!(back.from_value(&g.to_value()));
    assert!(back.history_from_value(&g.history_to_value()));
    let note = |g: &BoxGraph| {
        let b = g.get_box(id).unwrap();
        b.properties()
            .find(|(k, _)| *k == "note")
            .map(|(_, v)| v.clone())
    };
    assert_eq!(note(&back), Some(1.into()));
    back.undo();
    assert_eq!(note(&back), Some(Value::Void));
    back.undo();
    assert_eq!(note(&back), None);
}

/// `ops` as the only undo step of a history that fits `g`.
fn history(g: &BoxGraph, ops: &str) -> Value {
    json::parse(&format!(
        r#"{{"format":"zonus-history","version":2,"graphSha256":"{}","undo":[[{ops}]],"redo":[]}}"#,
        g.fingerprint()
    ))
    .unwrap()
}

#[test]
fn a_removed_property_is_undone_and_redone() {
    let (mut g, id) = track();
    let before = g.fingerprint();
    let op = format!(r#"{{"op":"set","box":"{ID}","key":"gain","old":1.0}}"#);
    assert!(g.history_from_value(&history(&g, &op)));
    g.undo();
    assert_eq!(g.get_box(id).unwrap().get("gain"), 1.0.into());
    let mut held = Vec::new();
    g.for_each_history_value("gain", |v| held.push(v.clone()));
    assert_eq!(held, [Value::from(1.0)]);
    g.redo();
    assert_eq!(g.fingerprint(), before, "the key is gone again");
}

#[test]
fn a_malformed_history_changes_nothing() {
    let (mut g, _) = track();
    let mark = g.history_mark();
    let (slots, before) = (g.live_slot_count(), g.history_to_value());
    let good = format!(r#"{{"op":"create","data":{{"id":"{ID}","type":"Track","props":{{}}}}}}"#);
    let bad = [
        "1".to_owned(),
        "{}".into(),
        r#"{"op":"move"}"#.into(),
        r#"{"op":2}"#.into(),
        r#"{"op":"create"}"#.into(),
        r#"{"op":"delete","data":null}"#.into(),
        r#"{"op":"create","data":{"id":"01","type":"Track","props":{}}}"#.into(),
        good.replace("Track", ""),
        good.replace(r#""type":"Track","#, ""),
        good.replace(r#","props":{}"#, ""),
        good.replace("{}", "[]"),
        r#"{"op":"set","box":"01","key":"gain","new":1}"#.into(),
        format!(r#"{{"op":"set","box":"{ID}","new":1}}"#),
        format!(r#"{{"op":"set","box":"{ID}","key":"","new":1}}"#),
        format!(r#"{{"op":"set","box":"{ID}","key":"gain"}}"#),
    ];
    let mut documents: Vec<Value> = bad
        .iter()
        .map(|b| history(&g, &format!("{good},{b}")))
        .collect();
    let fine = history(&g, &good);
    let with = |key: &str, v: Value| {
        let o: Object = fine.as_object().unwrap().clone();
        Value::from(o.with(key, v))
    };
    let without = |key: &str| Value::from(fine.as_object().unwrap().clone().without(key));
    documents.extend([
        Value::Void,
        with("format", "zonus-history-1".into()),
        with("version", 1.into()),
        with("version", 3.into()),
        with("version", 2.0.into()),
        without("version"),
        with("graphSha256", "".into()),
        with("graphSha256", g.fingerprint().to_uppercase().into()),
        without("graphSha256"),
        without("undo"),
        without("redo"),
        with("redo", vec![Value::from(1)].into()),
        with("redo", vec![vec![Value::Void].into()].into()),
    ]);
    for d in &documents {
        assert!(!g.history_from_value(d), "{d}");
        assert_eq!(g.history_mark(), mark, "{d}");
        assert_eq!(g.live_slot_count(), slots, "{d}");
    }
    assert_eq!(g.history_to_value(), before);
    assert!(g.history_from_value(&fine), "and the good one is taken");
}

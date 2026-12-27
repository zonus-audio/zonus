//! The graph and its history as `Value`s and JSON text, in the form `docs/project-format.md` gives
//! them ("`project.json`" and "`project.history.json`").

use std::fmt::Write;
use std::sync::Arc;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::graph::{BoxData, BoxGraph, Op, Slot};
use crate::json::{self, Spacing};
use crate::value::{Object, Value};

/// How many transactions the written log keeps. Beyond this the oldest are dropped, from the log
/// that is written, not from the live session, so undo in a running Zonus stays unlimited.
pub const MAX_UNDO_DEPTH: usize = 200;

const HISTORY_FORMAT: &str = "zonus-history";
const HISTORY_VERSION: i64 = 2;

/// A box id as text: 32 lowercase hex digits, no dashes.
pub fn uuid_to_string(id: Uuid) -> String {
    id.simple().to_string()
}

/// The id a text names, 32 hex digits with or without the dashes of the usual form; nil for any
/// other text.
pub fn uuid_from_str(text: &str) -> Uuid {
    // The parser alone would take a braced id and a URN as well.
    match text.len() {
        32 | 36 => Uuid::try_parse(text).unwrap_or_default(),
        _ => Uuid::nil(),
    }
}

fn box_to_value(b: &BoxData) -> Value {
    let props: Object = b.properties().map(|(k, v)| (k, v.clone())).collect();
    Object::new()
        .with("id", uuid_to_string(b.id()))
        .with("type", b.box_type())
        .with("props", props)
        .into()
}

/// A box as the graph holds it. An id or a type that is missing stays empty: a graph is taken whole.
fn box_from_value(v: &Value) -> BoxData {
    let id = uuid_from_str(v.get("id").as_str().unwrap_or_default());
    let mut data = BoxData::new(id, v.get("type").as_str().unwrap_or_default().into());
    if let Some(props) = v.get("props").as_object() {
        for (k, value) in props.iter() {
            data.set_raw(Arc::from(k), value.clone());
        }
    }
    data
}

/// A box of the log, or `None` when it lacks an id, a type or properties.
fn logged_box(v: &Value) -> Option<BoxData> {
    v.get("props").as_object()?;
    let data = box_from_value(v);
    (!data.id().is_nil() && !data.box_type().is_empty()).then_some(data)
}

/// The lower-case hexadecimal SHA-256 of a graph's compact JSON.
fn graph_sha256(graph: &Value) -> String {
    let digest = Sha256::digest(json::to_string(graph, Spacing::Compact));
    digest.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

impl BoxGraph {
    /// `{boxes: [{id, type, props}]}`, boxes in id order, properties in key order.
    pub fn to_value(&self) -> Value {
        let boxes: Value = self.all_boxes().map(box_to_value).collect();
        Object::new().with("boxes", boxes).into()
    }

    /// Replaces all content and clears the history. False when there is no `boxes` array; the
    /// graph is left empty then. A successful load queues a single `Reset`.
    pub fn from_value(&mut self, v: &Value) -> bool {
        self.reset_contents();
        let Some(boxes) = v.get("boxes").as_array() else {
            return false;
        };
        for bv in boxes {
            let data = box_from_value(bv);
            let id = data.id();
            let slot = self.alloc(data);
            self.boxes.insert(id, slot);
        }
        self.collect_slots();
        self.queue_reset();
        true
    }

    /// The graph as indented JSON.
    pub fn write_to_string(&self) -> String {
        json::to_string(&self.to_value(), Spacing::Pretty)
    }

    /// Parses JSON text and loads it; any parse error loads `Void`, which fails.
    pub fn read_from_str(&mut self, text: &str) -> bool {
        self.from_value(&json::parse_or_void(text))
    }

    /// Identifies this graph's exact contents: two graphs with the same fingerprint hold the same
    /// boxes with the same properties.
    ///
    /// The SHA-256 of the graph's compact JSON, in lower-case hexadecimal. Over the text rather than
    /// anything cheaper: `to_value` is already the definition of "this graph's contents", so a
    /// fingerprint taken from it cannot drift from what the two states actually are.
    pub fn fingerprint(&self) -> String {
        graph_sha256(&self.to_value())
    }

    /// The undo and redo stacks, so closing a project does not throw away what was done to it.
    ///
    /// **A history is only meaningful against the exact document it was recorded from.** Replay an
    /// old op log onto a graph that has moved on and it does not fail, it corrupts, quietly,
    /// because every op is individually well-formed. So the log carries the `fingerprint` of the
    /// state it ends at, and `history_from_value` refuses anything that does not match.
    pub fn history_to_value(&self) -> Value {
        history_value(
            self.fingerprint(),
            self.stack_to_value(&self.undo_stack),
            self.stack_to_value(&self.redo_stack),
        )
    }

    /// The graph and its history as they are now, to be written on another thread: the strings and
    /// arrays are shared, not copied, and the expensive half (the text, the history's fingerprint)
    /// is left to whoever writes it.
    pub fn snapshot(&self) -> GraphSnapshot {
        let has_history = !self.undo_stack.is_empty() || !self.redo_stack.is_empty();
        GraphSnapshot {
            graph: self.to_value(),
            stacks: has_history.then(|| {
                (
                    self.stack_to_value(&self.undo_stack),
                    self.stack_to_value(&self.redo_stack),
                )
            }),
        }
    }

    fn stack_to_value(&self, stack: &[Vec<Op>]) -> Value {
        // Oldest first are dropped: the recent past is what anybody actually reaches for.
        let from = stack.len().saturating_sub(MAX_UNDO_DEPTH);
        stack[from..]
            .iter()
            .map(|ops| ops.iter().map(|op| self.op_to_value(op)).collect::<Value>())
            .collect()
    }

    fn op_to_value(&self, op: &Op) -> Value {
        // A create or a delete carries the whole box: undoing a delete has to put back everything
        // it held, and nothing else in the log remembers it.
        let whole = |name: &str, slot: Slot| {
            Object::new()
                .with("op", name)
                .with("data", box_to_value(self.slot(slot)))
        };
        match op {
            Op::Create(s) => whole("create", *s),
            Op::Delete(s) => whole("delete", *s),
            Op::Set {
                box_id,
                key,
                old,
                new,
            } => {
                // A value that is absent is left out: `null` would be a value.
                let mut o = Object::new()
                    .with("op", "set")
                    .with("box", uuid_to_string(*box_id))
                    .with("key", key.clone());
                if let Some(old) = old {
                    o = o.with("old", old.clone());
                }
                if let Some(new) = new {
                    o = o.with("new", new.clone());
                }
                o
            }
        }
        .into()
    }

    /// Replaces the history. False, and nothing changed, if the log is malformed or was recorded
    /// against a different document state.
    pub fn history_from_value(&mut self, v: &Value) -> bool {
        if v.get("format").as_str() != Some(HISTORY_FORMAT)
            || *v.get("version") != Value::Int(HISTORY_VERSION)
        {
            return false;
        }
        // THE check that makes this safe. Refusing an unrecognised history costs the user their
        // undo; accepting a wrong one costs their work.
        if v.get("graphSha256").as_str() != Some(&self.fingerprint()) {
            return false;
        }

        // Into locals first: a half-read history is worse than none, so nothing is installed
        // until both stacks have parsed. Boxes the log carries get slots of their own (they are
        // not the graph's live boxes); a failed read frees them again.
        let parsed = self
            .read_stack(v.get("undo"))
            .and_then(|undo| self.read_stack(v.get("redo")).map(|redo| (undo, redo)));
        match parsed {
            Some((undo, redo)) => {
                self.install_history(undo, redo);
                true
            }
            None => {
                self.collect_slots();
                false
            }
        }
    }

    fn read_stack(&mut self, sv: &Value) -> Option<Vec<Vec<Op>>> {
        let transactions = sv.as_array()?;
        let mut out = Vec::with_capacity(transactions.len());
        for tv in transactions {
            let ops = tv.as_array()?;
            let mut transaction = Vec::with_capacity(ops.len());
            for ov in ops {
                transaction.push(self.read_op(ov)?);
            }
            out.push(transaction);
        }
        Some(out)
    }

    /// One operation, or `None` when it is not one this version writes: undo would do something else
    /// than the edit's opposite.
    fn read_op(&mut self, ov: &Value) -> Option<Op> {
        match ov.get("op").as_str()? {
            "create" => Some(Op::Create(self.alloc(logged_box(ov.get("data"))?))),
            "delete" => Some(Op::Delete(self.alloc(logged_box(ov.get("data"))?))),
            "set" => {
                let box_id = uuid_from_str(ov.get("box").as_str()?);
                let key = ov.get("key").as_str()?;
                let fields = ov.as_object()?;
                let (old, new) = (fields.get("old").cloned(), fields.get("new").cloned());
                if box_id.is_nil() || key.is_empty() || (old.is_none() && new.is_none()) {
                    return None;
                }
                Some(Op::Set {
                    box_id,
                    key: key.into(),
                    old,
                    new,
                })
            }
            _ => None,
        }
    }
}

fn history_value(graph_sha256: String, undo: Value, redo: Value) -> Value {
    Object::new()
        .with("format", HISTORY_FORMAT)
        .with("version", HISTORY_VERSION)
        .with("graphSha256", graph_sha256)
        .with("undo", undo)
        .with("redo", redo)
        .into()
}

/// A graph and its history at one moment ([`BoxGraph::snapshot`]).
#[derive(Clone, Debug)]
pub struct GraphSnapshot {
    graph: Value,
    stacks: Option<(Value, Value)>,
}

impl GraphSnapshot {
    /// What [`BoxGraph::to_value`] gave.
    pub fn graph(&self) -> &Value {
        &self.graph
    }

    /// What [`BoxGraph::history_to_value`] would have given; None when there was no history.
    pub fn history_to_value(&self) -> Option<Value> {
        let (undo, redo) = self.stacks.clone()?;
        Some(history_value(graph_sha256(&self.graph), undo, redo))
    }
}

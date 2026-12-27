//! The Zonus document model: boxes, transactions, undo and redo, and JSON with key order kept.
//!
//! A `BoxGraph` holds
//! boxes (a UUID, a type name, and named [`Value`] properties; arrays of UUID strings are the
//! edges), records every edit as an op in nestable transactions, and serializes to JSON. Undo,
//! redo, save and load all fall out of that one log.

mod dispatcher;
mod graph;
pub mod json;
mod serial;
mod value;

pub use dispatcher::{ChangeDispatcher, Subscription};
pub use graph::{BoxData, BoxGraph, Change, ChangeKind, HistoryEdit, HistoryMark, Notification};
pub use serial::{GraphSnapshot, MAX_UNDO_DEPTH, uuid_from_str, uuid_to_string};
pub use uuid::Uuid;
pub use value::{Object, Value, ValueType};

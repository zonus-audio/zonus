//! `Value`: a box property.
//!
//! **Values are immutable.** Arrays and objects are shared through `Arc`, and nothing hands out a
//! mutable reference to what a box holds: an edit builds a new value, so the undo record keeps the old
//! one. Objects keep their keys in insertion order.

use std::fmt;
use std::sync::Arc;

/// A property value. Cheap to clone: strings, arrays and objects are reference-counted.
#[derive(Clone, Debug, Default)]
pub enum Value {
    /// No value. Written as `null`.
    #[default]
    Void,
    Bool(bool),
    Int(i64),
    Double(f64),
    String(Arc<str>),
    Array(Arc<Vec<Value>>),
    Object(Arc<Object>),
}

/// An object: named values in insertion order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Object {
    entries: Vec<(Arc<str>, Value)>,
}

impl Object {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries
            .iter()
            .find(|(k, _)| &**k == key)
            .map(|(_, v)| v)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// The entries in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries.iter().map(|(k, v)| (&**k, v))
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| &**k)
    }

    /// This object with `key` set: an existing key keeps its
    /// position and takes the new value, a new key goes at the end.
    #[must_use]
    pub fn with(mut self, key: impl Into<Arc<str>>, value: impl Into<Value>) -> Self {
        self.insert(key.into(), value.into());
        self
    }

    /// This object without `key`; the others keep their order.
    #[must_use]
    pub fn without(mut self, key: &str) -> Self {
        self.entries.retain(|(k, _)| &**k != key);
        self
    }

    /// This object with `from` replaced by `to` holding `value`, **in `from`'s position**. A
    /// missing `from` leaves the object as it is. An existing `to` is dropped rather than kept: an
    /// object carrying one time under both names is malformed, and keeping the old entry would put
    /// the unconverted number back on top of the one just written.
    ///
    /// Not a `with` followed by a `without`: the order is part of the document and of its
    /// fingerprint, so a renamed key that moved to the end would make a needless difference.
    #[must_use]
    pub fn renamed(self, from: &str, to: &str, value: impl Into<Value>) -> Self {
        if !self.contains_key(from) {
            return self;
        }
        let to: Arc<str> = to.into();
        let mut value = Some(value.into());
        let entries = self
            .entries
            .into_iter()
            .filter_map(|(k, v)| {
                if &*k == from {
                    Some((to.clone(), value.take().unwrap_or_default()))
                } else if k == to {
                    None
                } else {
                    Some((k, v))
                }
            })
            .collect();
        Self { entries }
    }

    /// An object of entries whose names are known to differ.
    pub(crate) fn from_unique(entries: Vec<(Arc<str>, Value)>) -> Self {
        Self { entries }
    }

    /// Building only: an `Object` is owned by its builder until it is wrapped in a `Value`, and
    /// after that nothing can reach it mutably.
    pub(crate) fn insert(&mut self, key: Arc<str>, value: Value) {
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => *v = value,
            None => self.entries.push((key, value)),
        }
    }
}

impl<K: Into<Arc<str>>, V: Into<Value>> FromIterator<(K, V)> for Object {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut o = Object::new();
        for (k, v) in iter {
            o.insert(k.into(), v.into());
        }
        o
    }
}

/// The type a `Value` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    Void,
    Bool,
    Int,
    Double,
    String,
    Array,
    Object,
}

impl Value {
    pub fn value_type(&self) -> ValueType {
        match self {
            Value::Void => ValueType::Void,
            Value::Bool(_) => ValueType::Bool,
            Value::Int(_) => ValueType::Int,
            Value::Double(_) => ValueType::Double,
            Value::String(_) => ValueType::String,
            Value::Array(_) => ValueType::Array,
            Value::Object(_) => ValueType::Object,
        }
    }

    pub fn is_void(&self) -> bool {
        matches!(self, Value::Void)
    }

    pub fn is_string(&self) -> bool {
        matches!(self, Value::String(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Value::Array(_))
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Value::Object(_))
    }

    pub fn is_double(&self) -> bool {
        matches!(self, Value::Double(_))
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    /// An object's property, or `Void` for a missing key or a value that is not an
    /// object.
    pub fn get(&self, key: &str) -> &Value {
        static VOID: Value = Value::Void;
        self.as_object().and_then(|o| o.get(key)).unwrap_or(&VOID)
    }

    /// Whether this is an object with `key`, whatever the key holds.
    pub fn has_property(&self, key: &str) -> bool {
        self.as_object().is_some_and(|o| o.contains_key(key))
    }

    // --- conversions -----------------------------------------------------------------------
    //
    // Numbers and bools convert among themselves; text, arrays, objects and Void are none of them
    // and give the plain default. A reader that has to take a number written as text parses it
    // itself, where that can happen.

    /// The number, a bool as 1 or 0, else 0.
    pub fn to_double(&self) -> f64 {
        match self {
            Value::Bool(b) => f64::from(u8::from(*b)),
            Value::Int(i) => *i as f64,
            Value::Double(d) => *d,
            _ => 0.0,
        }
    }

    /// As [`Self::to_int64`], held to the range of an `i32`.
    pub fn to_int(&self) -> i32 {
        self.to_int64().clamp(i32::MIN.into(), i32::MAX.into()) as i32
    }

    /// The number, a double cut toward zero and held to the range (NaN is 0), a bool as 1 or 0,
    /// else 0.
    pub fn to_int64(&self) -> i64 {
        match self {
            Value::Bool(b) => i64::from(*b),
            Value::Int(i) => *i,
            Value::Double(d) => *d as i64,
            _ => 0,
        }
    }

    /// The bool, a number as whether it is not 0, else false.
    pub fn to_bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Double(d) => *d != 0.0,
            _ => false,
        }
    }

    /// The string, else an empty one. [`Self::as_str`] tells the two apart.
    pub fn to_text(&self) -> String {
        self.as_str().unwrap_or_default().to_owned()
    }
}

/// The same type and the same value at every depth: `1` is not `1.0`, a double equals only its own
/// bits (so `0.0` is not `-0.0`, and a NaN is itself), and an object's order counts. What is equal
/// is written as the same text.
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Void, Value::Void) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Double(a), Value::Double(b)) => a.to_bits() == b.to_bits(),
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Array(a), Value::Array(b)) => a == b,
            (Value::Object(a), Value::Object(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Value {}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}

impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(v.into())
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Double(v)
    }
}

impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Double(f64::from(v))
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::String(v.into())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::String(v.into())
    }
}

impl From<Arc<str>> for Value {
    fn from(v: Arc<str>) -> Self {
        Value::String(v)
    }
}

impl From<Vec<Value>> for Value {
    fn from(v: Vec<Value>) -> Self {
        Value::Array(Arc::new(v))
    }
}

impl From<Object> for Value {
    fn from(v: Object) -> Self {
        Value::Object(Arc::new(v))
    }
}

impl FromIterator<Value> for Value {
    fn from_iter<I: IntoIterator<Item = Value>>(iter: I) -> Self {
        Value::Array(Arc::new(iter.into_iter().collect()))
    }
}

impl fmt::Display for Value {
    /// The compact JSON the fingerprint is taken over.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::json::to_string(self, crate::json::Spacing::Compact))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_keeps_the_position_of_an_existing_key() {
        let o = Object::new().with("a", 1).with("b", 2).with("a", 3);
        assert_eq!(o.keys().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(o.get("a").map(Value::to_int), Some(3));
    }

    #[test]
    fn renamed_keeps_the_position_and_drops_a_stale_target() {
        let o = Object::new()
            .with("start", 1)
            .with("startSec", 9.0)
            .with("name", "M")
            .renamed("start", "startSec", 0.5);
        assert_eq!(o.keys().collect::<Vec<_>>(), ["startSec", "name"]);
        assert_eq!(
            o.get("startSec").map(Value::to_double),
            Some(0.5),
            "the converted value wins"
        );
        let same = Object::new().with("a", 1).renamed("missing", "b", 2);
        assert_eq!(same.keys().collect::<Vec<_>>(), ["a"]);
    }
}

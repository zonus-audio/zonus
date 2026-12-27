//! JSON text to and from [`Value`], by the rules of `docs/project-format.md` ("JSON text").
//!
//! The grammar, the escapes and the shortest text of a double are `serde_json`'s. What a Zonus
//! document asks for on top of it is here:
//!
//! - an object keeps its order, and a name repeated in one object is an error;
//! - a number without a point and exponent is an integer: outside 64 signed bits it is an error,
//!   never a rounded double;
//! - arrays and objects nest at most [`MAX_DEPTH`] deep, for the writer and the reader alike.
//!
//! `serde_json` answers none of the last two by itself (it reads a long integer as a double, and `-0`
//! too), so the reader passes over the text once before parsing it ([`check_tokens`]).

use std::borrow::Cow;
use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::sync::Arc;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};

use crate::value::{Object, Value};

/// How deep arrays and objects may nest. An FX tree takes two levels per rack, so this is far past
/// anything a person builds, and both directions stay within half of a 2 MB thread stack even in an
/// unoptimised build (`the_limit_fits_half_a_thread_stack`).
pub const MAX_DEPTH: usize = 512;

/// How the text is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spacing {
    /// No spaces and no line breaks.
    Compact,
    /// One entry per line, indented by two spaces, lines ending in `\n`.
    Pretty,
}

/// Why a text is not a document, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    /// From 1.
    pub line: usize,
    /// From 1, in bytes. 0 when the line is empty.
    pub column: usize,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            message,
            line,
            column,
        } = self;
        write!(f, "{message} (line {line}, column {column})")
    }
}

impl Error for ParseError {}

/// `value` as JSON text, without a line break at the end.
///
/// What JSON or the reader has no room for, a double that is not finite or a value nested deeper
/// than [`MAX_DEPTH`], is a mistake of the caller: it stops a debug build and is written as `null`
/// by a release build, so that the rest of the document stays readable.
pub fn to_string(value: &Value, spacing: Spacing) -> String {
    let node = Node { value, depth: 0 };
    match spacing {
        Spacing::Compact => serde_json::to_string(&node),
        Spacing::Pretty => serde_json::to_string_pretty(&node),
    }
    .expect("every name is a string and writing to memory does not fail")
}

/// Whether `value` nests at most [`MAX_DEPTH`] deep, with `around` more arrays and objects outside it.
/// What writes a file asks this first: [`to_string`] would leave the excess out.
pub fn fits_depth(value: &Value, around: usize) -> bool {
    let depth = around + 1;
    match value {
        Value::Array(items) => depth <= MAX_DEPTH && items.iter().all(|v| fits_depth(v, depth)),
        Value::Object(o) => depth <= MAX_DEPTH && o.iter().all(|(_, v)| fits_depth(v, depth)),
        _ => true,
    }
}

/// Reads one JSON value. Anything but white space after it is an error, and so is an empty text.
pub fn parse(text: &str) -> Result<Value, ParseError> {
    let text = check_tokens(text)?;
    let mut reader = serde_json::Deserializer::from_str(&text);
    // `check_tokens` has bounded the depth.
    reader.disable_recursion_limit();
    let Parsed(value) = Parsed::deserialize(&mut reader)?;
    reader.end()?;
    Ok(value)
}

/// [`parse`], with `Void` for a text that is not JSON.
pub fn parse_or_void(text: &str) -> Value {
    parse(text).unwrap_or_default()
}

// --- writing ---------------------------------------------------------------------------------

/// A value and the number of arrays and objects around it.
struct Node<'a> {
    value: &'a Value,
    depth: usize,
}

impl Serialize for Node<'_> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        let depth = self.depth + 1;
        if matches!(self.value, Value::Array(_) | Value::Object(_)) && depth > MAX_DEPTH {
            debug_assert!(false, "a value nested deeper than {MAX_DEPTH} levels");
            return out.serialize_unit();
        }
        match self.value {
            Value::Void => out.serialize_unit(),
            Value::Bool(b) => out.serialize_bool(*b),
            Value::Int(i) => out.serialize_i64(*i),
            Value::Double(d) if d.is_finite() => out.serialize_f64(*d),
            Value::Double(d) => {
                debug_assert!(false, "{d} cannot be stored");
                out.serialize_unit()
            }
            Value::String(s) => out.serialize_str(s),
            Value::Array(items) => {
                let mut seq = out.serialize_seq(Some(items.len()))?;
                for value in items.iter() {
                    seq.serialize_element(&Node { value, depth })?;
                }
                seq.end()
            }
            Value::Object(o) => {
                let mut map = out.serialize_map(Some(o.len()))?;
                for (name, value) in o.iter() {
                    map.serialize_entry(name, &Node { value, depth })?;
                }
                map.end()
            }
        }
    }
}

// --- reading ---------------------------------------------------------------------------------

struct Parsed(Value);

impl<'de> Deserialize<'de> for Parsed {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_any(ValueVisitor).map(Parsed)
    }
}

struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Void)
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Int(v))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Value, E> {
        i64::try_from(v)
            .map(Value::Int)
            .map_err(|_| E::custom(INTEGER_TOO_LARGE))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(Value::Double(v))
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(Parsed(v)) = seq.next_element()? {
            items.push(v);
        }
        Ok(items.into())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut entries: Vec<(Arc<str>, Value)> = Vec::new();
        let mut names = Names::default();
        while let Some(name) = map.next_key::<Cow<'de, str>>()? {
            let name: Arc<str> = name.into();
            if !names.add(&name, &entries) {
                return Err(de::Error::custom(format_args!(
                    "the name {name:?} is repeated in one object"
                )));
            }
            let Parsed(value) = map.next_value()?;
            entries.push((name, value));
        }
        Ok(Object::from_unique(entries).into())
    }
}

/// The names an object has had so far. Most objects are small and are looked through; a large one
/// gets a set.
#[derive(Default)]
struct Names(HashSet<Arc<str>>);

impl Names {
    const SMALL: usize = 24;

    /// False when `name` is among `entries` already.
    fn add(&mut self, name: &Arc<str>, entries: &[(Arc<str>, Value)]) -> bool {
        if entries.len() < Self::SMALL {
            return !entries.iter().any(|(n, _)| n == name);
        }
        if self.0.is_empty() {
            self.0.extend(entries.iter().map(|(n, _)| n.clone()));
        }
        self.0.insert(name.clone())
    }
}

const INTEGER_TOO_LARGE: &str = "an integer outside 64 signed bits";

/// Looks at the tokens `serde_json` would not judge as this format does: refuses an integer outside
/// 64 signed bits and nesting beyond [`MAX_DEPTH`], and gives back the text with every integer `-0`
/// written as ` 0` (which moves nothing), since `serde_json` makes a double of it.
///
/// Not a check of the grammar. Up to the first syntax error, where the parser stops, both agree on
/// what is a string, a number and a bracket, and that is all the depth bound needs.
fn check_tokens(text: &str) -> Result<Cow<'_, str>, ParseError> {
    let bytes = text.as_bytes();
    let mut minus_zeros = Vec::new();
    let mut depth = 0_usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'[' | b'{' => {
                depth += 1;
                if depth > MAX_DEPTH {
                    let message = format!("nested deeper than {MAX_DEPTH} levels");
                    return Err(error_at(text, i, message));
                }
                i += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                let number = &text[start..i];
                let digits = number.strip_prefix('-').unwrap_or(number);
                if number == "-0" {
                    minus_zeros.push(start);
                } else if digits.len() > 18
                    && digits.bytes().all(|b| b.is_ascii_digit())
                    && number.parse::<i64>().is_err()
                {
                    return Err(error_at(text, start, INTEGER_TOO_LARGE.into()));
                }
            }
            _ => i += 1,
        }
    }
    if minus_zeros.is_empty() {
        return Ok(text.into());
    }
    let mut fixed = text.to_owned();
    for at in minus_zeros {
        fixed.replace_range(at..=at, " ");
    }
    Ok(fixed.into())
}

fn error_at(text: &str, at: usize, message: String) -> ParseError {
    let before = &text.as_bytes()[..at];
    let line_start = before
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |n| n + 1);
    ParseError {
        message,
        line: before.iter().filter(|b| **b == b'\n').count() + 1,
        column: at - line_start + 1,
    }
}

impl From<serde_json::Error> for ParseError {
    fn from(e: serde_json::Error) -> Self {
        let (line, column) = (e.line(), e.column());
        let text = e.to_string();
        // Its text ends with the position, which has fields of its own here.
        let place = format!(" at line {line} column {column}");
        Self {
            message: text.strip_suffix(&place).unwrap_or(&text).to_owned(),
            line,
            column,
        }
    }
}

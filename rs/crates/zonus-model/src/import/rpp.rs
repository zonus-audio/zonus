//! RPP, REAPER's plain-text project format: text into a tree of nodes (the C++ `RppFile`).
//! This layer knows the syntax and nothing else, so a
//! malformed file fails here, once, with a line number.
//!
//! A node is an attribute line (`POSITION 0.5`) or a chunk (`<SOURCE WAVE` ... `>`), the same
//! shape. One ordered list of children keeps the order, which is data: an item's takes are its
//! `NAME` / `VOLPAN` / `SOFFS` / `<SOURCE>` lines repeated.

use std::path::Path;

/// Chunks nested deeper than this are a corrupt file (REAPER nests single digits).
pub const MAX_NESTING_DEPTH: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    /// The chunk tag ("TRACK") or attribute key ("POSITION"); a `|` line whole.
    pub name: String,
    /// Positional values, already unquoted.
    pub values: Vec<String>,
    pub is_chunk: bool,
    /// The 1-based source line.
    pub line: usize,
    pub children: Vec<Node>,
}

/// `CharacterFunctions::isWhitespace` in the C locale: space and `\t`..`\r`.
fn is_white(c: char) -> bool {
    c == ' ' || ('\t'..='\r').contains(&c)
}

/// `String::getIntValue`: leading whitespace, an optional `-`, digits, wrapping as C++'s
/// unsigned arithmetic does; anything else ends it.
pub fn int_value(s: &str) -> i32 {
    let s = s.trim_start_matches(is_white);
    let (neg, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let v = digits
        .bytes()
        .take_while(u8::is_ascii_digit)
        .fold(0u32, |v, c| {
            v.wrapping_mul(10).wrapping_add(u32::from(c - b'0'))
        });
    let v = v as i32;
    if neg { v.wrapping_neg() } else { v }
}

/// The longest decimal number `s` starts with, after any white space: an optional sign, digits with
/// or without a point, and an exponent when digits follow it. 0 when there is none, or when it is
/// beyond what a double holds.
pub fn double_value(s: &str) -> f64 {
    let s = s.trim_start_matches(is_white);
    let b = s.as_bytes();
    let digits_from = |i: usize| i + b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let sign_at = |i: usize| usize::from(matches!(b.get(i), Some(b'+' | b'-')));

    let start = sign_at(0);
    let mut end = digits_from(start);
    let mut digits = end - start;
    if b.get(end) == Some(&b'.') {
        let fraction = digits_from(end + 1);
        digits += fraction - (end + 1);
        end = fraction;
    }
    if digits == 0 {
        return 0.0;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let exponent = end + 1 + sign_at(end + 1);
        let after = digits_from(exponent);
        if after > exponent {
            end = after;
        }
    }
    s[..end]
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
        .unwrap_or(0.0)
}

impl Node {
    /// The first child of this name; lines and chunks share one namespace, as in the file.
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Every child of this name, in file order.
    pub fn all_children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    // Each of these DEFAULTS rather than fails: REAPER writes a different number of fields per
    // version.
    pub fn text(&self, index: usize) -> Option<&str> {
        self.values.get(index).map(String::as_str)
    }

    pub fn text_or(&self, index: usize, fallback: &str) -> String {
        self.text(index).unwrap_or(fallback).to_string()
    }

    pub fn number(&self, index: usize, fallback: f64) -> f64 {
        self.text(index).map_or(fallback, double_value)
    }

    pub fn integer(&self, index: usize, fallback: i32) -> i32 {
        self.text(index).map_or(fallback, int_value)
    }

    pub fn flag(&self, index: usize, fallback: bool) -> bool {
        self.text(index).map_or(fallback, |t| int_value(t) != 0)
    }

    // One field of a named child, falling back when either is missing.
    pub fn text_of(&self, name: &str, index: usize, fallback: &str) -> String {
        self.child(name)
            .map_or(fallback.to_string(), |c| c.text_or(index, fallback))
    }

    pub fn number_of(&self, name: &str, index: usize, fallback: f64) -> f64 {
        self.child(name)
            .map_or(fallback, |c| c.number(index, fallback))
    }

    pub fn integer_of(&self, name: &str, index: usize, fallback: i32) -> i32 {
        self.child(name)
            .map_or(fallback, |c| c.integer(index, fallback))
    }

    pub fn flag_of(&self, name: &str, index: usize, fallback: bool) -> bool {
        self.child(name)
            .map_or(fallback, |c| c.flag(index, fallback))
    }
}

/// REAPER quotes with whichever of these a string does not contain, with no escapes: a quoted
/// token runs to the next occurrence of the SAME character.
fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}

fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        let Some(first) = rest.chars().next() else {
            return Ok(tokens);
        };
        if is_quote(first) {
            let body = &rest[first.len_utf8()..];
            let Some(end) = body.find(first) else {
                return Err("unterminated string".into());
            };
            tokens.push(body[..end].to_string()); // an empty "" is a real, positional value
            rest = &body[end + first.len_utf8()..];
        } else {
            let end = rest.find([' ', '\t']).unwrap_or(rest.len());
            tokens.push(rest[..end].to_string());
            rest = &rest[end..];
        }
    }
}

/// `StringArray::addLines`: split at `\n`, `\r\n` or `\r`.
fn lines_of(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            b'\r' => {
                out.push(&text[start..i]);
                if b.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if !text.is_empty() {
        out.push(&text[start..]);
    }
    out
}

fn fail_at(line: usize, what: &str) -> String {
    format!("line {line}: {what}")
}

fn parse_body(
    lines: &[&str],
    index: &mut usize,
    parent: &mut Node,
    depth: usize,
) -> Result<(), String> {
    while *index < lines.len() {
        let line_number = *index + 1;
        let line = lines[*index].trim_matches(is_white);
        *index += 1;
        let Some(first) = line.chars().next() else {
            continue;
        };
        if first == '>' {
            if depth == 0 {
                return Err(fail_at(line_number, "'>' with no open chunk"));
            }
            return Ok(());
        }
        // Raw text to the end of the line (<NOTES>): kept whole, never tokenized.
        if first == '|' {
            parent.children.push(Node {
                name: line.to_string(),
                line: line_number,
                ..Node::default()
            });
            continue;
        }
        let opens_chunk = first == '<';
        let tokens = tokenize(if opens_chunk { &line[1..] } else { line })
            .map_err(|e| fail_at(line_number, &e))?;
        let mut tokens = tokens.into_iter();
        let Some(name) = tokens.next() else {
            continue; // a bare '<'
        };
        let mut node = Node {
            name,
            values: tokens.collect(),
            is_chunk: opens_chunk,
            line: line_number,
            children: Vec::new(),
        };
        if opens_chunk {
            if depth + 1 >= MAX_NESTING_DEPTH {
                return Err(fail_at(
                    line_number,
                    &format!("chunks nested more than {MAX_NESTING_DEPTH} deep"),
                ));
            }
            parse_body(lines, index, &mut node, depth + 1)?;
        }
        parent.children.push(node);
    }
    if depth > 0 {
        return Err(format!(
            "unexpected end of file: <{}> opened at line {} was never closed",
            parent.name, parent.line
        ));
    }
    Ok(())
}

/// RPP text into a DOCUMENT node: an unnamed chunk whose children are the file's top-level chunks
/// (a `.RPP` has one, a `.RTrackTemplate` may have several). Fails only on syntax no REAPER file
/// contains: an unterminated string, a `>` with nothing open, a chunk left open, nesting too deep.
pub fn parse(text: &str) -> Result<Node, String> {
    let mut document = Node {
        is_chunk: true,
        ..Node::default()
    };
    let lines = lines_of(text);
    let mut index = 0;
    parse_body(&lines, &mut index, &mut document, 0)?;
    Ok(document)
}

/// Reads a file and parses it; a failure names the file. A UTF-8 byte order mark is skipped and
/// bytes that are not UTF-8 are replaced.
pub fn parse_file(file: &Path) -> Result<Node, String> {
    if !file.is_file() {
        return Err(format!("{} does not exist", file.display()));
    }
    let bytes = std::fs::read(file).unwrap_or_default();
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let text = String::from_utf8_lossy(bytes);
    if text.is_empty() {
        return Err(format!("{} is empty or could not be read", file.display()));
    }
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    parse(&text).map_err(|e| format!("{name}, {e}"))
}

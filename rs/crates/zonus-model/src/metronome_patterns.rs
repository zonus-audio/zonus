//! The click's accent patterns as they are stored (the C++ `MetronomePatterns.h`):
//! `{ "7/8": "DBABABB", ... }`, the signature as a score writes it, the pattern as `Pattern` spells
//! it -- a file somebody might edit by hand. The user's table and a project's overrides.

use std::collections::BTreeMap;

use zonus_box::{Object, Value};

use crate::click_notes::{Pattern, PatternTable};
use crate::import::rpp::int_value;
use crate::timeline::TimeSignature;

/// "7/8".
pub fn signature_key(sig: TimeSignature) -> String {
    format!("{}/{}", sig.numerator, sig.denominator)
}

fn is_white(c: char) -> bool {
    c == ' ' || ('\t'..='\r').contains(&c)
}

/// The signature a key names; `None` for one that is not a key, or names no bar (1..=64 each).
pub fn parse_signature_key(key: &str) -> Option<TimeSignature> {
    let (n, d) = key.split_once('/')?;
    let num = int_value(n.trim_matches(is_white));
    let den = int_value(d.trim_matches(is_white));
    ((1..=64).contains(&num) && (1..=64).contains(&den)).then_some(TimeSignature {
        numerator: num,
        denominator: den,
    })
}

/// The user's table as stored.
pub fn patterns_to_value(table: &PatternTable) -> Value {
    let mut o = Object::new();
    for (sig, p) in table.entries() {
        o = o.with(signature_key(*sig), p.to_text());
    }
    o.into()
}

/// A pattern is fitted to its bar on the way in.
pub fn patterns_from_value(v: &Value) -> PatternTable {
    let mut table = PatternTable::default();
    for (k, p) in v.as_object().into_iter().flat_map(|o| o.iter()) {
        if let Some(sig) = parse_signature_key(k) {
            table.set(sig, &Pattern::parse(&p.to_text()));
        }
    }
    table
}

/// The patterns a PROJECT plays instead of the user's, per signature. An override equal to the
/// default is kept ("this song's 4/4 is plain" overrules an accented 4/4). Keyed in score order
/// (denominator, then numerator), so the file depends on the overrides, not on the editing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PatternOverrides {
    by_sig: BTreeMap<(i32, i32), Pattern>,
}

impl PatternOverrides {
    fn key_of(sig: TimeSignature) -> (i32, i32) {
        (sig.denominator, sig.numerator)
    }

    pub fn find(&self, sig: TimeSignature) -> Option<&Pattern> {
        self.by_sig.get(&Self::key_of(sig))
    }

    pub fn set(&mut self, sig: TimeSignature, p: &Pattern) {
        self.by_sig
            .insert(Self::key_of(sig), p.fitted_to(sig.beats_per_bar()));
    }

    pub fn remove(&mut self, sig: TimeSignature) {
        self.by_sig.remove(&Self::key_of(sig));
    }

    pub fn is_empty(&self) -> bool {
        self.by_sig.is_empty()
    }

    pub fn signatures(&self) -> Vec<TimeSignature> {
        self.by_sig
            .keys()
            .map(|&(d, n)| TimeSignature {
                numerator: n,
                denominator: d,
            })
            .collect()
    }

    fn iter(&self) -> impl Iterator<Item = (TimeSignature, &Pattern)> {
        self.by_sig.iter().map(|(&(d, n), p)| {
            (
                TimeSignature {
                    numerator: n,
                    denominator: d,
                },
                p,
            )
        })
    }
}

/// A fresh object in score order; void for none.
pub fn overrides_to_value(o: &PatternOverrides) -> Value {
    if o.is_empty() {
        return Value::Void;
    }
    let mut obj = Object::new();
    for (sig, p) in o.iter() {
        obj = obj.with(signature_key(sig), p.to_text());
    }
    obj.into()
}

pub fn overrides_from_value(v: &Value) -> PatternOverrides {
    let mut o = PatternOverrides::default();
    for (k, p) in v.as_object().into_iter().flat_map(|o| o.iter()) {
        if let Some(sig) = parse_signature_key(k) {
            o.set(sig, &Pattern::parse(&p.to_text()));
        }
    }
    o
}

/// The patterns the click plays: the user's, with the project's overrides on top.
pub fn resolve_patterns(mine: &PatternTable, project: &PatternOverrides) -> PatternTable {
    let mut out = mine.clone();
    for (sig, p) in project.iter() {
        out.set(sig, p);
    }
    out
}

/// The signatures a pattern editor lists: 4/4, the project's, the table's, any added, each once,
/// in score order.
pub fn pattern_signatures(
    project: &[TimeSignature],
    table: &PatternTable,
    added: &[TimeSignature],
) -> Vec<TimeSignature> {
    let mut out = vec![TimeSignature {
        numerator: 4,
        denominator: 4,
    }];
    let all = project
        .iter()
        .copied()
        .chain(table.entries().iter().map(|(s, _)| *s))
        .chain(added.iter().copied());
    for sig in all {
        let sig = sig.normalised();
        if !out.contains(&sig) {
            out.push(sig);
        }
    }
    out.sort_by_key(|s| (s.denominator, s.numerator));
    out
}

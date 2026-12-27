//! A plug-in's parameter list folded into a menu somebody can read (the C++
//! `model/ParamMenuTree`). The fold is by the WORDS the names already share -- `Chorus Filter
//! Cutoff`, `Modulation 45 Ramp Up`, `MIDI CC 2|116` -- which rebuilds the hierarchy the author
//! flattened. A short list is left alone, in the device's own order; a group of one is not a group;
//! when the words run out and the list is still long it is cut into runs labelled by their ends.

use std::collections::BTreeMap;

use crate::natural;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// The parameter id an envelope is keyed on.
    pub id: String,
    /// What to show HERE: the name minus the words its parents already said.
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// Empty for the root.
    pub label: String,
    pub items: Vec<Item>,
    pub groups: Vec<Group>,
    /// How many parameters live under this node, at any depth.
    pub total: usize,
}

/// One comfortable column.
pub const DEFAULT_MAX_FLAT: usize = 24;

const ELLIPSIS: &str = "\u{2026}";
const RUN: &str = "  \u{2026}  ";

/// The separators a display name uses across plug-ins: whitespace and `| : / _`. Not `-`, which
/// is as often inside a word (`Low-Pass`) as between two.
fn words(name: &str) -> Vec<String> {
    name.replace(['|', ':', '/', '_'], " ")
        .split([' ', '\t'])
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn remainder(w: &[String], from: usize) -> String {
    if from >= w.len() {
        ELLIPSIS.to_string()
    } else {
        w[from..].join(" ")
    }
}

#[derive(Clone)]
struct Split {
    id: String,
    words: Vec<String>,
}

/// A run of same-named things cut into chunks labelled by their two ends.
fn chunk(into: &mut Group, entries: &[Split], depth: usize, max_flat: usize) {
    for run in entries.chunks(max_flat) {
        let items: Vec<Item> = run
            .iter()
            .map(|e| Item {
                id: e.id.clone(),
                label: remainder(&e.words, depth),
            })
            .collect();
        into.groups.push(Group {
            label: format!(
                "{}{RUN}{}",
                remainder(&run[0].words, depth),
                remainder(&run[run.len() - 1].words, depth)
            ),
            total: items.len(),
            items,
            groups: Vec::new(),
        });
    }
}

fn build_level(entries: Vec<Split>, depth: usize, max_flat: usize) -> Group {
    let mut out = Group {
        total: entries.len(),
        ..Default::default()
    };
    // Short enough to read: left alone, ORDER INCLUDED (an amplifier's order is its signal path).
    if entries.len() <= max_flat {
        out.items = entries
            .iter()
            .map(|e| Item {
                id: e.id.clone(),
                label: remainder(&e.words, depth),
            })
            .collect();
        return out;
    }

    // By the next word, in code-point order.
    let mut by_word: BTreeMap<String, Vec<Split>> = BTreeMap::new();
    let mut exhausted = Vec::new();
    for e in &entries {
        match e.words.get(depth) {
            Some(w) => by_word.entry(w.clone()).or_default().push(e.clone()),
            None => exhausted.push(e.clone()),
        }
    }

    if by_word.len() <= 1 && exhausted.is_empty() {
        // Every name shares this word too: consume it rather than make a submenu of one child.
        if let Some((_, group)) = by_word.into_iter().next()
            && depth < group[0].words.len()
        {
            return build_level(group, depth + 1, max_flat);
        }
        chunk(&mut out, &entries, depth, max_flat);
        return out;
    }

    for (word, group) in by_word {
        if group.len() == 1 {
            out.items.push(Item {
                id: group[0].id.clone(),
                label: remainder(&group[0].words, depth),
            });
            continue;
        }
        let mut child = build_level(group, depth + 1, max_flat);
        child.label = word;
        out.groups.push(child);
    }
    out.groups
        .sort_by(|a, b| natural::compare(&a.label, &b.label));
    for e in &exhausted {
        out.items.push(Item {
            id: e.id.clone(),
            label: remainder(&e.words, depth),
        });
    }

    // Sixty-four submenus is a wall too: a node is too wide because of what it HOLDS.
    if out.groups.len() > max_flat {
        let loose = std::mem::take(&mut out.groups);
        for run in loose.chunks(max_flat) {
            out.groups.push(Group {
                label: format!("{}{RUN}{}", run[0].label, run[run.len() - 1].label),
                total: run.iter().map(|g| g.total).sum(),
                items: Vec::new(),
                groups: run.to_vec(),
            });
        }
    }
    if out.items.len() > max_flat {
        let mut loose = std::mem::take(&mut out.items);
        loose.sort_by(|a, b| natural::compare(&a.label, &b.label));
        for run in loose.chunks(max_flat) {
            out.groups.push(Group {
                label: format!("{}{RUN}{}", run[0].label, run[run.len() - 1].label),
                total: run.len(),
                items: run.to_vec(),
                groups: Vec::new(),
            });
        }
    }
    out
}

/// A device's parameters (id, name), in the DEVICE's order, folded into menu shape.
pub fn build(id_and_name: &[(String, String)], max_flat: usize) -> Group {
    let entries = id_and_name
        .iter()
        .map(|(id, name)| Split {
            id: id.clone(),
            words: words(name),
        })
        .collect();
    build_level(entries, 0, max_flat.max(2))
}

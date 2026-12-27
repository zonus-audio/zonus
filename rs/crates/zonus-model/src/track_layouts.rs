//! Named track layouts: which tracks a view shows, in what order, and how wide (the C++
//! `TrackLayouts.h`).
//!
//! The default layout is not one of these: it is the project (its track order, each track's own
//! visibility and width). A project with no named layout stores nothing here. What follows is only
//! what an override looks like, and the rules both views resolve it by.

use zonus_box::{Object, Uuid, Value, uuid_from_str, uuid_to_string};

/// Which view a layout belongs to. The two lists are independent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    Arrangement,
    #[default]
    Mixer,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Scope::Mixer => "mixer",
            Scope::Arrangement => "arrangement",
        }
    }

    /// Anything but "mixer" is the arrangement.
    pub fn from_name(s: &str) -> Self {
        if s == "mixer" {
            Scope::Mixer
        } else {
            Scope::Arrangement
        }
    }
}

/// One row of a layout: a track, or (with a nil track id) a separator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Nil: this entry is a separator.
    pub track: Uuid,
    pub visible: bool,
    /// Mixer strip width in px; 0 is the skin's default.
    pub width: i32,
    /// Separator only.
    pub label: String,
    /// Separator only; 0 is the theme's default.
    pub colour: u32,
}

impl Entry {
    pub fn track(id: Uuid, visible: bool, width: i32) -> Self {
        Self {
            track: id,
            visible,
            width,
            label: String::new(),
            colour: 0,
        }
    }

    pub fn separator(label: &str, colour: u32) -> Self {
        Self {
            track: Uuid::nil(),
            visible: true,
            width: 0,
            label: label.to_string(),
            colour,
        }
    }

    pub fn is_separator(&self) -> bool {
        self.track.is_nil()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub scope: Scope,
    pub name: String,
    pub entries: Vec<Entry>,
}

impl Layout {
    pub fn find(&self, track: Uuid) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| !e.is_separator() && e.track == track)
    }
}

/// A layout brought up to date with the tracks that exist (`present`, in the project's order): a
/// track the layout never heard of is appended and visible; an entry naming a track that is gone
/// is dropped from what is SHOWN, never from what is stored, so undoing the deletion brings the
/// track back to its place.
pub fn reconcile(l: &Layout, present: &[Uuid]) -> Vec<Entry> {
    let mut out: Vec<Entry> = l
        .entries
        .iter()
        .filter(|e| e.is_separator() || present.contains(&e.track))
        .cloned()
        .collect();
    out.extend(
        present
            .iter()
            .filter(|id| l.find(**id).is_none())
            .map(|id| Entry::track(*id, true, 0)),
    );
    out
}

/// The tracks a layout shows, in its order. `peeking` (the view's "show hidden") reveals a
/// layout's own hidden entries as it reveals the project's hidden tracks.
pub fn visible_tracks(resolved: &[Entry], peeking: bool) -> Vec<Uuid> {
    resolved
        .iter()
        .filter(|e| !e.is_separator() && (peeking || e.visible))
        .map(|e| e.track)
        .collect()
}

/// Moves the entry at `from` to `to`, as a drag does; a drop past the end is a drop at the end, and
/// an index out of range is no move.
pub fn move_entry(entries: &mut Vec<Entry>, from: i32, to: i32) {
    let n = entries.len() as i32;
    if from < 0 || from >= n || from == to {
        return;
    }
    let to = to.clamp(0, n - 1);
    let e = entries.remove(from as usize);
    entries.insert(to as usize, e);
}

/// A fresh value: scope, name, entries (a hidden flag and a width only where they say something).
pub fn to_value(l: &Layout) -> Value {
    let entries: Vec<Value> = l
        .entries
        .iter()
        .map(|e| {
            let mut o = Object::new();
            if e.is_separator() {
                o = o.with("separator", e.label.as_str());
                if e.colour != 0 {
                    o = o.with("colour", e.colour as i32);
                }
            } else {
                o = o.with("track", uuid_to_string(e.track));
                if !e.visible {
                    o = o.with("hidden", true);
                }
                if e.width > 0 {
                    o = o.with("width", e.width);
                }
            }
            o.into()
        })
        .collect();
    Object::new()
        .with("scope", l.scope.name())
        .with("name", l.name.as_str())
        .with("entries", entries)
        .into()
}

/// A layout read back; an entry that is neither a track nor a separator is skipped. An unnamed
/// result is not a layout (the caller drops it).
pub fn from_value(v: &Value) -> Layout {
    let mut l = Layout::default();
    if !v.is_object() {
        return l;
    }
    l.scope = if v.has_property("scope") {
        Scope::from_name(&v.get("scope").to_text())
    } else {
        Scope::Mixer
    };
    l.name = v.get("name").to_text();
    for ev in v.get("entries").as_array().unwrap_or(&[]) {
        if !ev.is_object() {
            continue;
        }
        if ev.has_property("separator") {
            l.entries.push(Entry::separator(
                &ev.get("separator").to_text(),
                crate::schema::colour_argb(ev.get("colour")),
            ));
            continue;
        }
        let id = uuid_from_str(&ev.get("track").to_text());
        if id.is_nil() {
            continue;
        }
        l.entries.push(Entry::track(
            id,
            !ev.get("hidden").to_bool(),
            ev.get("width").to_int(),
        ));
    }
    l
}

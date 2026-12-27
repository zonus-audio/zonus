//! Where every panel lives (the C++ `model::DockLayout`): a pure, serialisable tree the dock widget
//! renders, nothing in it knowing about widgets.
//!
//! A layout is a list of top-level windows, one of them the main window (the menu, the transport,
//! the status chrome). Each window holds a tree: a split divides its area among two or more
//! children by `ratios` (summing to 1; horizontal is columns), a tab group holds one or more panel
//! ids. The Arrangement is an ordinary panel kept in the main window by `normalize`, never closed.

use zonus_box::{Object, Value};

pub const ARRANGEMENT: &str = "arrangement";
/// A toolbar's panel is this prefix and the toolbar's id: `toolbar:main`, `toolbar:<uuid>`.
pub const TOOLBAR_PREFIX: &str = "toolbar:";
pub const MAIN_TOOLBAR: &str = "main";
pub const TRANSPORT_TOOLBAR: &str = "transport";
pub const MIXER: &str = "mixer";
pub const FX: &str = "fx";
pub const ROUTING: &str = "routing";
pub const TEMPO_TABLE: &str = "tempoTable";
pub const SEND_MATRIX: &str = "sendMatrix";
pub const INSPECTOR: &str = "inspector";
pub const BROWSER: &str = "browser";
pub const PIANO_ROLL: &str = "pianoroll";
pub const EVENT_LIST: &str = "eventlist";
pub const MIDI_KEYBOARD: &str = "midikeyboard";
pub const PERFORMANCE: &str = "performance";
pub const MAIN_WINDOW: &str = "main";

pub fn toolbar_panel_id(toolbar: &str) -> String {
    format!("{TOOLBAR_PREFIX}{toolbar}")
}
pub fn is_toolbar_panel_id(panel: &str) -> bool {
    panel.starts_with(TOOLBAR_PREFIX)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    /// Columns side by side.
    #[default]
    Horizontal,
    /// Rows.
    Vertical,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DockNode {
    Split {
        orientation: Orientation,
        children: Vec<DockNode>,
        ratios: Vec<f64>,
    },
    Tabs {
        panels: Vec<String>,
        active: i32,
    },
}

impl Default for DockNode {
    fn default() -> Self {
        Self::tabs(&[], 0)
    }
}

impl DockNode {
    pub fn tabs(ids: &[&str], active: i32) -> Self {
        Self::Tabs {
            panels: ids.iter().map(|s| s.to_string()).collect(),
            active,
        }
    }

    /// Even shares unless `ratios` has one per child.
    pub fn split(orientation: Orientation, children: Vec<DockNode>, ratios: &[f64]) -> Self {
        let n = children.len();
        let ratios = if ratios.len() == n {
            ratios.to_vec()
        } else {
            vec![if n == 0 { 0.0 } else { 1.0 / n as f64 }; n]
        };
        Self::Split {
            orientation,
            children,
            ratios,
        }
    }

    pub fn is_split(&self) -> bool {
        matches!(self, Self::Split { .. })
    }

    /// A tab group with no panels, or a split with no children.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Tabs { panels, .. } => panels.is_empty(),
            Self::Split { children, .. } => children.is_empty(),
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Self::Split {
                orientation,
                children,
                ratios,
            } => Object::new()
                .with("kind", "split")
                .with(
                    "orientation",
                    if *orientation == Orientation::Horizontal {
                        "h"
                    } else {
                        "v"
                    },
                )
                .with(
                    "children",
                    children.iter().map(DockNode::to_value).collect::<Vec<_>>(),
                )
                .with(
                    "ratios",
                    ratios.iter().map(|r| Value::from(*r)).collect::<Vec<_>>(),
                )
                .into(),
            Self::Tabs { panels, active } => Object::new()
                .with("kind", "tabs")
                .with(
                    "panels",
                    panels
                        .iter()
                        .map(|p| Value::from(p.as_str()))
                        .collect::<Vec<_>>(),
                )
                .with("active", *active)
                .into(),
        }
    }

    pub fn from_value(v: &Value) -> Self {
        if !v.is_object() {
            return Self::default();
        }
        let kind = if v.has_property("kind") {
            v.get("kind").to_text()
        } else {
            "tabs".into()
        };
        if kind == "split" {
            let orientation = if v.get("orientation").to_text() == "v" {
                Orientation::Vertical
            } else {
                Orientation::Horizontal
            };
            Self::Split {
                orientation,
                children: v
                    .get("children")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(Self::from_value)
                    .collect(),
                ratios: v
                    .get("ratios")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(Value::to_double)
                    .collect(),
            }
        } else {
            Self::Tabs {
                panels: v
                    .get("panels")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(Value::to_text)
                    .collect(),
                active: v.get("active").to_int(),
            }
        }
    }

    pub fn contains_panel(&self, id: &str) -> bool {
        match self {
            Self::Tabs { panels, .. } => panels.iter().any(|p| p == id),
            Self::Split { children, .. } => children.iter().any(|c| c.contains_panel(id)),
        }
    }

    pub fn collect_panels(&self, out: &mut Vec<String>) {
        match self {
            Self::Tabs { panels, .. } => out.extend(panels.iter().cloned()),
            Self::Split { children, .. } => children.iter().for_each(|c| c.collect_panels(out)),
        }
    }

    pub fn find_tab_group_containing(&mut self, id: &str) -> Option<&mut DockNode> {
        if self.is_split() {
            let Self::Split { children, .. } = self else {
                unreachable!()
            };
            return children
                .iter_mut()
                .find_map(|c| c.find_tab_group_containing(id));
        }
        let has = matches!(self, Self::Tabs { panels, .. } if panels.iter().any(|p| p == id));
        has.then_some(self)
    }

    pub fn first_tab_group(&mut self) -> Option<&mut DockNode> {
        if self.is_split() {
            let Self::Split { children, .. } = self else {
                unreachable!()
            };
            return children.iter_mut().find_map(DockNode::first_tab_group);
        }
        Some(self)
    }

    /// A new one-panel tab group beside this node, split along `o`; `before` puts it left or top.
    pub fn split_insert(&mut self, new_id: &str, o: Orientation, before: bool) {
        let moved = std::mem::take(self);
        let fresh = Self::tabs(&[new_id], 0);
        let kids = if before {
            vec![fresh, moved]
        } else {
            vec![moved, fresh]
        };
        *self = Self::split(o, kids, &[0.5, 0.5]);
    }

    /// `new_id` as a tab at `at` in this tab group, made active.
    pub fn add_as_tab(&mut self, new_id: &str, at: i32) {
        if let Self::Tabs { panels, active } = self {
            let at = at.clamp(0, panels.len() as i32);
            panels.insert(at as usize, new_id.to_string());
            *active = at;
        }
    }

    /// Take a panel out of whichever tab group holds it (no normalize, no closed list).
    pub fn detach_panel(&mut self, id: &str) -> bool {
        match self {
            Self::Tabs { panels, active } => {
                let Some(i) = panels.iter().position(|p| p == id) else {
                    return false;
                };
                panels.remove(i);
                *active = (*active).clamp(0, (panels.len() as i32 - 1).max(0));
                true
            }
            Self::Split { children, .. } => children.iter_mut().any(|c| c.detach_panel(id)),
        }
    }

    /// The tree's invariants, bottom up: empty children dropped (their ratio with them), nested
    /// splits of the same orientation flattened (proportions kept), a one-child split collapsed into
    /// its child, the ratios and the active tab repaired.
    pub fn normalize(&mut self) {
        let Self::Split {
            orientation,
            children,
            ratios,
        } = self
        else {
            if let Self::Tabs { panels, active } = self {
                *active = if panels.is_empty() {
                    0
                } else {
                    (*active).clamp(0, panels.len() as i32 - 1)
                };
            }
            return;
        };
        for c in children.iter_mut() {
            c.normalize();
        }
        let mut kept = Vec::new();
        let mut kept_r = Vec::new();
        for (i, c) in std::mem::take(children).into_iter().enumerate() {
            if !c.is_empty() {
                kept_r.push(ratios.get(i).copied().unwrap_or(0.0));
                kept.push(c);
            }
        }
        let mut flat = Vec::new();
        let mut flat_r = Vec::new();
        for (c, r) in kept.into_iter().zip(kept_r) {
            match c {
                Self::Split {
                    orientation: co,
                    children: gc,
                    ratios: cr,
                } if co == *orientation => {
                    let sub: f64 = cr.iter().sum();
                    let n = gc.len();
                    for (j, g) in gc.into_iter().enumerate() {
                        let x = cr.get(j).copied().unwrap_or(0.0);
                        let share = if sub > 1.0e-12 {
                            x / sub
                        } else {
                            1.0 / n as f64
                        };
                        flat_r.push(r * share);
                        flat.push(g);
                    }
                }
                other => {
                    flat_r.push(r);
                    flat.push(other);
                }
            }
        }
        *children = flat;
        *ratios = flat_r;
        if children.len() == 1 {
            *self = children.pop().unwrap();
            return;
        }
        if children.is_empty() {
            *self = Self::tabs(&[], 0); // the parent drops it
            return;
        }
        fix_ratios(ratios, children.len());
    }

    fn dedup(&mut self, seen: &mut Vec<String>) {
        match self {
            Self::Tabs { panels, active } => {
                panels.retain(|p| {
                    if seen.contains(p) {
                        false
                    } else {
                        seen.push(p.clone());
                        true
                    }
                });
                *active = if panels.is_empty() {
                    0
                } else {
                    (*active).clamp(0, panels.len() as i32 - 1)
                };
            }
            Self::Split { children, .. } => children.iter_mut().for_each(|c| c.dedup(seen)),
        }
    }
}

fn fix_ratios(ratios: &mut Vec<f64>, k: usize) {
    let even = || vec![if k == 0 { 0.0 } else { 1.0 / k as f64 }; k];
    if ratios.len() != k {
        *ratios = even();
    }
    let sum: f64 = ratios.iter().sum();
    if sum <= 1.0e-12 {
        *ratios = even();
    } else {
        ratios.iter_mut().for_each(|r| *r /= sum);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockWindow {
    /// Stable identity ("main" for the main window).
    pub id: String,
    pub is_main: bool,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Pinned above the main window: the window's fate, shared by everything docked in it.
    pub always_on_top: bool,
    pub root: DockNode,
}

impl Default for DockWindow {
    fn default() -> Self {
        Self {
            id: String::new(),
            is_main: false,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            always_on_top: false,
            root: DockNode::tabs(&[ARRANGEMENT], 0),
        }
    }
}

impl DockWindow {
    pub fn to_value(&self) -> Value {
        Object::new()
            .with("id", self.id.as_str())
            .with("isMain", self.is_main)
            .with("x", self.x)
            .with("y", self.y)
            .with("w", self.w)
            .with("h", self.h)
            .with("alwaysOnTop", self.always_on_top)
            .with("root", self.root.to_value())
            .into()
    }

    pub fn from_value(v: &Value) -> Self {
        if !v.is_object() {
            return Self::default();
        }
        Self {
            id: v.get("id").to_text(),
            is_main: v.get("isMain").to_bool(),
            x: v.get("x").to_int(),
            y: v.get("y").to_int(),
            w: v.get("w").to_int(),
            h: v.get("h").to_int(),
            always_on_top: v.get("alwaysOnTop").to_bool(),
            root: DockNode::from_value(v.get("root")),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DockLayout {
    pub windows: Vec<DockWindow>,
    /// Shown nowhere, kept so they can reopen where they were.
    pub closed_panels: Vec<String>,
}

impl DockLayout {
    pub fn to_value(&self) -> Value {
        Object::new()
            .with(
                "windows",
                self.windows
                    .iter()
                    .map(DockWindow::to_value)
                    .collect::<Vec<_>>(),
            )
            .with(
                "closedPanels",
                self.closed_panels
                    .iter()
                    .map(|p| Value::from(p.as_str()))
                    .collect::<Vec<_>>(),
            )
            .into()
    }

    pub fn from_value(v: &Value) -> Self {
        if !v.is_object() {
            return Self::default();
        }
        Self {
            windows: v
                .get("windows")
                .as_array()
                .unwrap_or(&[])
                .iter()
                .map(DockWindow::from_value)
                .collect(),
            closed_panels: v
                .get("closedPanels")
                .as_array()
                .unwrap_or(&[])
                .iter()
                .map(Value::to_text)
                .collect(),
        }
    }

    /// Each id at most once (the first in the windows wins, the trees over the closed list), every
    /// tree normalized, emptied windows dropped but the main one, exactly one main window, and the
    /// Arrangement always in it.
    pub fn normalize(&mut self) {
        let mut seen = Vec::new();
        for w in &mut self.windows {
            w.root.dedup(&mut seen);
        }
        let mut closed: Vec<String> = Vec::new();
        for id in std::mem::take(&mut self.closed_panels) {
            if id != ARRANGEMENT && !seen.contains(&id) && !closed.contains(&id) {
                closed.push(id);
            }
        }
        self.closed_panels = closed;
        for w in &mut self.windows {
            w.root.normalize();
        }
        self.windows.retain(|w| w.is_main || !w.root.is_empty());
        if !self.windows.iter().any(|w| w.is_main) {
            if self.windows.is_empty() {
                self.windows.push(DockWindow::default());
            }
            self.windows[0].is_main = true;
        }
        let mut seen_main = false;
        for w in &mut self.windows {
            if w.is_main {
                if seen_main {
                    w.is_main = false;
                } else {
                    seen_main = true;
                }
            }
        }
        let main = self.windows.iter_mut().find(|w| w.is_main).unwrap();
        if main.id.is_empty() {
            main.id = MAIN_WINDOW.into();
        }
        if !main.root.contains_panel(ARRANGEMENT) {
            match main.root.first_tab_group() {
                Some(DockNode::Tabs { panels, .. }) => panels.insert(0, ARRANGEMENT.into()),
                _ => main.root = DockNode::tabs(&[ARRANGEMENT], 0),
            }
        }
    }

    /// Close a panel: never the Arrangement; otherwise detached, remembered as closed, normalized.
    /// False when it is not here or refused.
    pub fn remove_panel(&mut self, id: &str) -> bool {
        if id == ARRANGEMENT {
            return false;
        }
        if !self.windows.iter_mut().any(|w| w.root.detach_panel(id)) {
            return false;
        }
        if !self.closed_panels.iter().any(|p| p == id) {
            self.closed_panels.push(id.into());
        }
        self.normalize();
        true
    }

    /// How many times `id` appears in the trees and the closed list (at most once when normalized).
    pub fn count_panel(&self, id: &str) -> usize {
        let mut all = Vec::new();
        for w in &self.windows {
            w.root.collect_panels(&mut all);
        }
        all.iter()
            .chain(&self.closed_panels)
            .filter(|p| *p == id)
            .count()
    }

    /// Docked anywhere, or closed.
    pub fn mentions_panel(&self, id: &str) -> bool {
        self.closed_panels.iter().any(|p| p == id)
            || self.windows.iter().any(|w| w.root.contains_panel(id))
    }

    /// Drop every toolbar panel not in `keep`, from the trees and from the closed list too: a deleted
    /// toolbar must not leave a slot that the next launch fills with an empty strip.
    pub fn prune_toolbar_panels(&mut self, keep: &[String]) -> bool {
        let mut mentioned = Vec::new();
        for w in &self.windows {
            w.root.collect_panels(&mut mentioned);
        }
        mentioned.extend(self.closed_panels.iter().cloned());
        let mut changed = false;
        for id in mentioned {
            if !is_toolbar_panel_id(&id) || keep.contains(&id) {
                continue;
            }
            self.remove_panel(&id);
            self.closed_panels.retain(|p| *p != id);
            changed = true;
        }
        changed
    }

    /// A panel as its own row at the top of the main window (a toolbar from a layout saved before
    /// toolbars were panels, or a new one).
    pub fn insert_panel_at_top_of_main(&mut self, id: &str) {
        let Some(w) = self.windows.iter_mut().find(|w| w.is_main) else {
            return;
        };
        let row = DockNode::tabs(&[id], 0);
        match &mut w.root {
            DockNode::Split {
                orientation: Orientation::Vertical,
                children,
                ratios,
            } => {
                // A column of rows already: in at the top with a nominal share (a toolbar takes its
                // own thickness).
                children.insert(0, row);
                ratios.insert(0, 0.04);
            }
            root => {
                let old = std::mem::take(root);
                *root = DockNode::split(Orientation::Vertical, vec![row, old], &[0.04, 0.96]);
            }
        }
    }

    /// The default: the two toolbars on top, the Arrangement with FX over Routing to its right, the
    /// Mixer below; the tempo table, the routing matrix, the inspector and the browser closed.
    pub fn default_layout() -> Self {
        let right = DockNode::split(
            Orientation::Vertical,
            vec![DockNode::tabs(&[FX], 0), DockNode::tabs(&[ROUTING], 0)],
            &[0.6, 0.4],
        );
        let top = DockNode::split(
            Orientation::Horizontal,
            vec![DockNode::tabs(&[ARRANGEMENT], 0), right],
            &[0.81, 0.19],
        );
        let root = DockNode::split(
            Orientation::Vertical,
            vec![
                DockNode::tabs(&[&toolbar_panel_id(TRANSPORT_TOOLBAR)], 0),
                DockNode::tabs(&[&toolbar_panel_id(MAIN_TOOLBAR)], 0),
                top,
                DockNode::tabs(&[MIXER], 0),
            ],
            &[0.06, 0.04, 0.60, 0.30],
        );
        Self {
            windows: vec![DockWindow {
                id: MAIN_WINDOW.into(),
                is_main: true,
                x: 0,
                y: 0,
                w: 1280,
                h: 800,
                always_on_top: false,
                root,
            }],
            closed_panels: [TEMPO_TABLE, SEND_MATRIX, INSPECTOR, BROWSER]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        }
    }
}

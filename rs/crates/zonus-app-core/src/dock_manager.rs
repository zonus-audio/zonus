//! What the dock's gestures do to the layout model (the model half of the C++
//! `app/dock/DockManager`): a drop onto a leaf or a wall, a panel shown, hidden, floated or brought
//! back, a tab chosen, a divider moved. The views report the gesture; this edits the `DockLayout`
//! and normalizes it, and the views show the result.

use crate::dock_layout::{
    ARRANGEMENT, DockLayout, DockNode, DockWindow, MIXER, Orientation, SEND_MATRIX, TEMPO_TABLE,
    is_toolbar_panel_id,
};

/// Where a dragged panel lands, relative to a leaf or a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropZone {
    /// Onto a leaf: a tab. Not a wall.
    Centre,
    Left,
    Right,
    Top,
    Bottom,
}

fn orientation_for(z: DropZone) -> Orientation {
    match z {
        DropZone::Left | DropZone::Right => Orientation::Horizontal,
        _ => Orientation::Vertical,
    }
}

fn before_for(z: DropZone) -> bool {
    matches!(z, DropZone::Left | DropZone::Top)
}

/// After a split that made `root` a two-child split, the new child sized: 22 % for a column,
/// 28 % for a row.
fn set_edge_ratio(root: &mut DockNode, side: DropZone) {
    if let DockNode::Split {
        children, ratios, ..
    } = root
        && children.len() == 2
    {
        let new = if orientation_for(side) == Orientation::Horizontal {
            0.22
        } else {
            0.28
        };
        *ratios = if before_for(side) {
            vec![new, 1.0 - new]
        } else {
            vec![1.0 - new, new]
        };
    }
}

/// Where a panel goes back to: a toolbar to the TOP (where toolbars live), a wide grid along the
/// bottom, everything else to the right.
pub fn default_side_for(id: &str) -> DropZone {
    if is_toolbar_panel_id(id) {
        DropZone::Top
    } else if [MIXER, TEMPO_TABLE, SEND_MATRIX].contains(&id) {
        DropZone::Bottom
    } else {
        DropZone::Right
    }
}

/// The node at `path` (child indices from `root`).
pub fn node_at_mut<'a>(root: &'a mut DockNode, path: &[usize]) -> Option<&'a mut DockNode> {
    let mut at = root;
    for &i in path {
        let DockNode::Split { children, .. } = at else {
            return None;
        };
        at = children.get_mut(i)?;
    }
    Some(at)
}

pub fn node_at<'a>(root: &'a DockNode, path: &[usize]) -> Option<&'a DockNode> {
    let mut at = root;
    for &i in path {
        let DockNode::Split { children, .. } = at else {
            return None;
        };
        at = children.get(i)?;
    }
    Some(at)
}

impl DockLayout {
    fn window_index(&self, id: &str) -> Option<usize> {
        self.windows.iter().position(|w| w.id == id)
    }

    fn main_index(&self) -> Option<usize> {
        self.windows.iter().position(|w| w.is_main)
    }

    fn detach_anywhere(&mut self, id: &str) {
        for w in &mut self.windows {
            if w.root.detach_panel(id) {
                return;
            }
        }
    }

    /// In some window's tree.
    pub fn is_shown(&self, id: &str) -> bool {
        self.windows.iter().any(|w| w.root.contains_panel(id))
    }

    /// In a window that is not the main one.
    pub fn is_floating(&self, id: &str) -> bool {
        self.windows
            .iter()
            .any(|w| !w.is_main && w.root.contains_panel(id))
    }

    /// The tab group at `path` in `window` shows tab `index`.
    pub fn set_active_tab(&mut self, window: &str, path: &[usize], index: usize) -> bool {
        let Some(w) = self.window_index(window) else {
            return false;
        };
        match node_at_mut(&mut self.windows[w].root, path) {
            Some(DockNode::Tabs { panels, active }) if index < panels.len() => {
                *active = index as i32;
                true
            }
            _ => false,
        }
    }

    /// `id` brought into view wherever it is docked: its tab made the one its group shows. The
    /// window holding it and whether the layout changed; None when it is shown nowhere.
    pub fn reveal_panel(&mut self, id: &str) -> Option<(String, bool)> {
        for w in &mut self.windows {
            let mut path = Vec::new();
            if !leaf_path(&w.root, id, &mut path) {
                continue;
            }
            let mut changed = false;
            if let Some(DockNode::Tabs { panels, active }) = node_at_mut(&mut w.root, &path)
                && let Some(i) = panels.iter().position(|p| p == id)
            {
                changed = *active != i as i32;
                *active = i as i32;
            }
            return Some((w.id.clone(), changed));
        }
        None
    }

    /// A divider was moved: the split at `path` takes `ratios` (one per child).
    pub fn set_split_ratios(&mut self, window: &str, path: &[usize], ratios: &[f64]) -> bool {
        let Some(w) = self.window_index(window) else {
            return false;
        };
        match node_at_mut(&mut self.windows[w].root, path) {
            Some(DockNode::Split {
                children,
                ratios: r,
                ..
            }) if children.len() == ratios.len() => {
                *r = ratios.to_vec();
                true
            }
            _ => false,
        }
    }

    /// `dragged` dropped on the leaf holding `anchor`: a tab in the centre, a split at an edge. The
    /// leaf is found BEFORE the panel is detached, so dropping a lone panel on its own area loses
    /// nothing. The Arrangement never moves.
    pub fn perform_drop(&mut self, dragged: &str, anchor: &str, zone: DropZone) -> bool {
        if dragged == ARRANGEMENT || (dragged == anchor && zone == DropZone::Centre) {
            return false;
        }
        // The leaf by its window and path, so detaching (which edits a list) cannot lose it.
        let Some((w, path)) = self.windows.iter().enumerate().find_map(|(i, w)| {
            let mut p = Vec::new();
            leaf_path(&w.root, anchor, &mut p).then_some((i, p))
        }) else {
            return false;
        };
        self.detach_anywhere(dragged);
        let Some(target) = node_at_mut(&mut self.windows[w].root, &path) else {
            return false;
        };
        match zone {
            DropZone::Centre => {
                let n = match target {
                    DockNode::Tabs { panels, .. } => panels.len() as i32,
                    _ => 0,
                };
                target.add_as_tab(dragged, n);
            }
            z => target.split_insert(dragged, orientation_for(z), before_for(z)),
        }
        self.normalize();
        true
    }

    /// `dragged` along a wall of the window holding `anchor`: the whole tree split there.
    pub fn dock_to_window_edge(&mut self, window: &str, dragged: &str, side: DropZone) -> bool {
        if side == DropZone::Centre || dragged == ARRANGEMENT {
            return false;
        }
        let Some(w) = self.window_index(window) else {
            return false;
        };
        // No normalize between: it could drop the window the panel was dragged out of, and with it
        // the place the panel is going.
        self.detach_anywhere(dragged);
        let root = &mut self.windows[w].root;
        root.split_insert(dragged, orientation_for(side), before_for(side));
        set_edge_ratio(root, side);
        self.normalize();
        true
    }

    /// `id` along a wall of the main window.
    pub fn dock_to_main_edge(&mut self, id: &str, side: DropZone) -> bool {
        if id == ARRANGEMENT {
            return false;
        }
        self.detach_anywhere(id);
        self.normalize();
        let Some(m) = self.main_index() else {
            return false;
        };
        let root = &mut self.windows[m].root;
        root.split_insert(id, orientation_for(side), before_for(side));
        set_edge_ratio(root, side);
        self.normalize();
        true
    }

    /// `id` in a window of its own, under the new window's `window_id` (stable, so a live window is
    /// reused), at least 240x160.
    pub fn detach_to_new_window(
        &mut self,
        id: &str,
        window_id: &str,
        bounds: [i32; 4],
        pinned: bool,
    ) -> bool {
        if id == ARRANGEMENT {
            return false;
        }
        self.detach_anywhere(id);
        self.windows.push(DockWindow {
            id: window_id.into(),
            is_main: false,
            x: bounds[0],
            y: bounds[1],
            w: bounds[2].max(240),
            h: bounds[3].max(160),
            always_on_top: pinned,
            root: DockNode::tabs(&[id], 0),
        });
        self.normalize();
        true
    }

    /// Floating window `window_id` kept above the others, or not (C++ `togglePanelPinned`: the
    /// window's fate, shared by everything docked in it). False for the main window, an unknown
    /// one, or no change.
    pub fn set_window_pinned(&mut self, window_id: &str, on: bool) -> bool {
        match self
            .windows
            .iter_mut()
            .find(|w| w.id == window_id && !w.is_main)
        {
            Some(w) if w.always_on_top != on => {
                w.always_on_top = on;
                true
            }
            _ => false,
        }
    }

    /// A hidden panel back in the main window, at its default side.
    pub fn show_panel(&mut self, id: &str) -> bool {
        !self.is_shown(id) && self.dock_to_main_edge(id, default_side_for(id))
    }

    pub fn toggle_panel_shown(&mut self, id: &str) -> bool {
        if self.is_shown(id) {
            self.remove_panel(id)
        } else {
            self.show_panel(id)
        }
    }

    /// `id` back to the main window, at its default side (C++ `moveToMainWindow`): from a floating
    /// window, and from the main window too, where it moves to that side.
    pub fn move_to_main_window(&mut self, id: &str) -> bool {
        self.dock_to_main_edge(id, default_side_for(id))
    }

    /// Floating back to the main window, docked out to a window of its own.
    pub fn toggle_panel_float(&mut self, id: &str, window_id: &str, bounds: [i32; 4]) -> bool {
        if self.is_floating(id) {
            self.move_to_main_window(id)
        } else {
            self.detach_to_new_window(id, window_id, bounds, false)
        }
    }

    /// The panels in the tab group that holds `id` (itself included); empty when it is not shown.
    pub fn tab_group_of(&self, id: &str) -> Vec<String> {
        for w in &self.windows {
            let mut path = Vec::new();
            if leaf_path(&w.root, id, &mut path)
                && let Some(DockNode::Tabs { panels, .. }) = node_at(&w.root, &path)
            {
                return panels.clone();
            }
        }
        Vec::new()
    }

    /// The panels a secondary window holds, which closing it closes (the View menu reopens them).
    pub fn panels_in_window(&self, window: &str) -> Vec<String> {
        let mut ids = Vec::new();
        if let Some(w) = self.windows.iter().find(|w| w.id == window && !w.is_main) {
            w.root.collect_panels(&mut ids);
        }
        ids
    }
}

/// What a tab's menu offers (C++ `DockAreaComponent::showTabMenu`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabMenuItem {
    /// Into a window of its own, even from one.
    NewWindow,
    /// Back to the main window, at its default side, even from the main window.
    MainWindow,
    Close,
}

/// A menu item's id: above every command's, below the toolkit's header row.
const TAB_MENU_BASE: u32 = 0xFFFF_1000;

impl TabMenuItem {
    pub fn id(self) -> u32 {
        TAB_MENU_BASE + self as u32
    }

    /// The item a menu choice `id` is, None for any other menu's.
    pub fn from_id(id: u32) -> Option<Self> {
        [Self::NewWindow, Self::MainWindow, Self::Close]
            .into_iter()
            .find(|i| i.id() == id)
    }

    fn label(self) -> &'static str {
        match self {
            Self::NewWindow => "Move to new window",
            Self::MainWindow => "Move to main window",
            Self::Close => "Close",
        }
    }
}

/// The menu of a tab: both moves always, Close only for a panel that can be closed (C++ adds no
/// item for one that cannot).
pub fn tab_menu_rows(closable: bool) -> Vec<crate::menu_rows::MenuRow> {
    let mut items = vec![TabMenuItem::NewWindow, TabMenuItem::MainWindow];
    if closable {
        items.push(TabMenuItem::Close);
    }
    items
        .into_iter()
        .map(|i| crate::menu_rows::item(i.id(), i.label()))
        .collect()
}

/// Where a panel moved to a new window opens: its tab group's area, 40 px right and down (C++
/// `bounds.translated (40, 40)`). `group` is the area in its window's coordinates, `origin` the
/// window's place on the screen.
pub fn new_window_bounds(group: [f32; 4], origin: [f32; 2]) -> [i32; 4] {
    [
        (origin[0] + group[0]).round() as i32 + 40,
        (origin[1] + group[1]).round() as i32 + 40,
        group[2].round() as i32,
        group[3].round() as i32,
    ]
}

/// The child indices from `node` to the tab group holding `id`.
fn leaf_path(node: &DockNode, id: &str, path: &mut Vec<usize>) -> bool {
    match node {
        DockNode::Tabs { panels, .. } => panels.iter().any(|p| p == id),
        DockNode::Split { children, .. } => {
            for (i, c) in children.iter().enumerate() {
                path.push(i);
                if leaf_path(c, id, path) {
                    return true;
                }
                path.pop();
            }
            false
        }
    }
}

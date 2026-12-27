//! The FX chain panel's model (C++ `FxChainPanel`, `FxChainPanelMouse.cpp`): the selected track's
//! FX trees, one shown as an AxeFX-style graph -- click a block to select it, its badges to toggle
//! solo, mute, bypass and dry, drag it to restage it or out of the graph to remove it, a "+" to
//! insert there -- with the tree bar above and the selected block's strip below. Every edit is one
//! undo step on the project; what the panel cannot do itself (open an editor, pick a device to
//! insert) comes back as an `FxOutcome` for the app. The view draws `scene()` and reports the
//! pointer.

use zonus_box::Uuid;
use zonus_model::fx_tree::{self, Node};
use zonus_model::project::{FxPlacement, PathPoint, Project};
use zonus_model::schema::{self, key};

use crate::fx_clipboard::FxClipboard;
use crate::fx_graph_layout::{Badge, DropKind, DropTarget, GraphLayout, graph_height};
use crate::fx_tree_bar::{self, TreeBar, TreeMenuDone};
use crate::geometry::Rect;
use crate::preset_actions::PresetDropPoint;
use crate::preset_catalog::DeviceInfo;

pub use crate::fx_chain_scene::{BlockDraw, BlockEdge, FxScene, GraphScene, StripScene};

/// The width a scrollbar takes from the graph when the tree is taller than the panel.
pub const SCROLL_W: i32 = 10;
/// How far a press moves before it is a drag.
const DRAG_DISTANCE: i32 = 5;

/// A press, with its meaning resolved at the edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FxPress {
    pub clicks: u8,
    /// The platform's context-menu click.
    pub popup: bool,
    /// The `drag.copy` role held: a dropped block is copied, not moved.
    pub copy: bool,
}

/// What a gesture asks of the app, or tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxOutcome {
    None,
    /// The panel's state or the project changed: show it again.
    Changed,
    /// A block was clicked (the preset browser follows it) and is now selected.
    Selected(Uuid),
    /// Open this device's editor.
    Edit(Uuid),
    /// This device was removed (its editor, if open, goes with it).
    Removed(Uuid),
    /// A "+" was clicked: offer a device to insert against `anchor` with `placement` -- a nil
    /// anchor appends to `tree`, the tree on screen. `at` is the "+" itself, in the graph's
    /// pixels, so the browser can be anchored to what was clicked.
    Insert {
        anchor: Uuid,
        placement: FxPlacement,
        tree: Uuid,
        at: Rect,
    },
    /// A tree chip was right-clicked: show its menu (`fx_tree_bar::tree_menu`).
    TreeMenu(usize),
}

/// A block pressed, and where the drag it may become is going.
#[derive(Clone, Copy, Debug)]
struct BlockDrag {
    device: i32,
    start: (i32, i32),
    dragging: bool,
    target: DropTarget,
}

#[derive(Debug, Default)]
pub struct FxChainPanel {
    track: Uuid,
    tree: usize,
    selected: Uuid,
    registry: Vec<DeviceInfo>,
    /// The devices running as stand-ins for ones this machine cannot make, as the runtime says.
    stand_ins: Vec<Uuid>,
    /// The track channels each device runs on, as the runtime says (`fx_channel_window`).
    run_widths: std::collections::HashMap<Uuid, i32>,
    /// The block ⌘C copied.
    clipboard: Option<FxClipboard>,
    size: (i32, i32),
    scroll_y: i32,
    content_h: i32,
    hovered: Option<usize>,
    drag: Option<BlockDrag>,
    /// The tree's devices by index, as its box lists them.
    order: Vec<Uuid>,
    layout: GraphLayout,
    bar: TreeBar,
}

impl FxChainPanel {
    /// Names the built-in devices the boxes hold by registry id.
    pub fn set_registry(&mut self, registry: Vec<DeviceInfo>) {
        self.registry = registry;
    }

    /// The names it uses for built-in devices.
    pub fn registry(&self) -> &[DeviceInfo] {
        &self.registry
    }

    /// The devices the runtime runs as stand-ins.
    pub fn set_stand_ins(&mut self, devices: Vec<Uuid>) {
        self.stand_ins = devices;
    }

    /// The track channels each device runs on, as the runtime says; a device not in it is taken
    /// to run as it is set.
    pub fn set_run_widths(&mut self, widths: std::collections::HashMap<Uuid, i32>) {
        self.run_widths = widths;
    }

    /// The graph's viewport, in pixels.
    pub fn set_size(&mut self, w: i32, h: i32) {
        self.size = (w, h);
    }

    pub fn track(&self) -> Uuid {
        self.track
    }

    /// The index of the tree on screen; 0 is the default one.
    pub fn tree(&self) -> usize {
        self.tree
    }

    pub fn selected(&self) -> Uuid {
        self.selected
    }

    pub fn tree_bar(&self) -> &TreeBar {
        &self.bar
    }

    /// Points the panel at `track` (nil: none) as the project now is, and lays it out. A tree
    /// index means nothing on a different track, and a track can lose trees under us (undo,
    /// another panel removing one), so it is reset or clamped rather than trusted.
    pub fn show(&mut self, project: &Project, track: Uuid) {
        if track != self.track {
            self.tree = 0;
            self.selected = Uuid::nil();
            self.scroll_y = 0;
            self.drag = None;
        }
        self.track = if project.caps(track).is_some() {
            track
        } else {
            Uuid::nil()
        };
        let trees = project.fx_tree_ids(self.track).len();
        self.tree = self.tree.min(trees.saturating_sub(1));
        self.relayout(project);
    }

    /// Shows the track's tree `index`; the selection belonged to the old one.
    pub fn select_tree(&mut self, project: &Project, index: usize) {
        if index != self.tree {
            self.tree = index;
            self.selected = Uuid::nil();
            self.scroll_y = 0;
        }
        self.show(project, self.track);
    }

    /// The box of the tree on screen, or nil.
    pub fn shown_tree(&self, project: &Project) -> Uuid {
        project
            .fx_tree_ids(self.track)
            .get(self.tree)
            .copied()
            .unwrap_or(Uuid::nil())
    }

    /// The shown tree's layout as the runtime plays it: the box's, completed.
    fn tree_layout(&self, project: &Project) -> (Vec<Uuid>, Node) {
        let tree = self.shown_tree(project);
        let Some(b) = project.graph().get_box(tree) else {
            return (Vec::new(), Node::default());
        };
        let order = schema::child_ids(b, key::FX);
        let mut root = fx_tree::value_to_index_tree(&b.get(key::FX_TREE), &order);
        fx_tree::complete(&mut root, order.len() as i32);
        (order, root)
    }

    fn relayout(&mut self, project: &Project) {
        let (order, root) = self.tree_layout(project);
        let (w, h) = self.size;
        self.content_h = graph_height(Some(&root), order.len());
        let scroll = self.content_h > h;
        let gw = if scroll { w - SCROLL_W } else { w };
        self.scroll_y = self.scroll_y.clamp(0, (self.content_h - h).max(0));
        let area = Rect::new(0, -self.scroll_y, gw, self.content_h.max(h));
        self.layout = if self.track.is_nil() {
            GraphLayout::default()
        } else {
            GraphLayout::new(&root, order.len(), area)
        };
        if !order.contains(&self.selected) {
            self.selected = Uuid::nil();
        }
        self.order = order;
        self.hovered = None;
    }

    /// The tree's chip labels, in tree order.
    pub fn tree_labels(&self, project: &Project) -> Vec<String> {
        project
            .fx_tree_ids(self.track)
            .into_iter()
            .map(|t| fx_tree_bar::tree_label(project, t))
            .collect()
    }

    /// Lays the tree bar into `row`, each chip as wide as its label's text (`label_widths`).
    pub fn layout_tree_bar(&mut self, row: Rect, label_widths: &[i32]) {
        self.bar = TreeBar::new(row, label_widths);
    }

    /// The track's chain cannot be edited (frozen): every control that would change it is dead.
    pub fn locked(&self, project: &Project) -> bool {
        !self.track.is_nil() && project.is_track_edit_locked(self.track)
    }

    fn box_of(&self, device: i32) -> Uuid {
        usize::try_from(device)
            .ok()
            .and_then(|i| self.order.get(i))
            .copied()
            .unwrap_or(Uuid::nil())
    }

    /// A press in the tree bar: a chip shows its tree (or, with `popup`, asks for its menu), the
    /// "+" adds a tree and shows it.
    pub fn press_tree_bar(
        &mut self,
        project: &mut Project,
        x: i32,
        y: i32,
        popup: bool,
    ) -> FxOutcome {
        if self.track.is_nil() || self.locked(project) {
            return FxOutcome::None;
        }
        if let Some(chip) = self.bar.chip_at(x, y) {
            if popup {
                return FxOutcome::TreeMenu(chip);
            }
            if chip == self.tree {
                return FxOutcome::None;
            }
            self.select_tree(project, chip);
            return FxOutcome::Changed;
        }
        if self.bar.add.contains(x, y) {
            // A new tree starts as a plain insert at pre-pan -- the safe anchoring, and the one the
            // user can then move. Anything else would rewire the channel on a single click.
            let t = project.add_fx_tree(self.track, PathPoint::PrePan, PathPoint::PrePan, 1.0);
            if !t.is_nil() {
                let n = project.fx_tree_ids(self.track).len();
                self.select_tree(project, n - 1);
                return FxOutcome::Changed;
            }
        }
        FxOutcome::None
    }

    /// Does the tree menu's choice on tree `index`.
    pub fn perform_tree_menu(&mut self, project: &mut Project, index: usize, id: u32) -> FxOutcome {
        match fx_tree_bar::perform_tree_menu(project, self.track, index, id) {
            TreeMenuDone::Nothing => FxOutcome::None,
            TreeMenuDone::Changed => {
                self.show(project, self.track);
                FxOutcome::Changed
            }
            TreeMenuDone::Removed => {
                // The tree it was showing may be gone.
                self.select_tree(project, 0);
                FxOutcome::Changed
            }
        }
    }

    /// A press in the graph.
    pub fn press(&mut self, project: &mut Project, x: i32, y: i32, press: FxPress) -> FxOutcome {
        self.drag = None;
        // Frozen: everything below edits the chain. Refused here as well as in the model, so a
        // drag never starts.
        if self.track.is_nil() || self.locked(project) || press.popup {
            return FxOutcome::None;
        }
        // A "+" first: it is painted over the connectors, so it is hit-tested over them too.
        if let Some(i) = self.layout.insert_at(x, y) {
            let ip = self.layout.inserts[i];
            return FxOutcome::Insert {
                anchor: self.box_of(ip.anchor),
                placement: ip.placement,
                tree: self.shown_tree(project),
                at: ip.bounds,
            };
        }
        let Some(device) = self.layout.block_at(x, y) else {
            return FxOutcome::None;
        };
        let id = self.box_of(device);
        if press.clicks >= 2 {
            // A double click opens the block's editor -- in a window, the only place one opens.
            return FxOutcome::Edit(id);
        }
        // A click on a badge toggles that flag (no select, no drag). A stand-in draws no badges,
        // so a click there only selects it.
        let block = self.layout.block_of(device).unwrap_or_default();
        if !self.stand_ins.contains(&id)
            && let Some(badge) = GraphLayout::badge_at(block, x, y)
        {
            let flag = |k: &str| {
                project
                    .graph()
                    .get_box(id)
                    .is_some_and(|b| b.get(k).to_bool())
            };
            match badge {
                Badge::Solo => project.set_effect_soloed(id, !flag(key::SOLOED)),
                Badge::Mute => project.set_effect_muted(id, !flag(key::MUTED)),
                Badge::Bypass => project.set_effect_bypassed(id, !flag(key::BYPASS)),
                Badge::Dry => project.set_effect_dry_muted(id, !flag(key::DRY_MUTE)),
            }
            return FxOutcome::Changed;
        }
        self.selected = id;
        // Arm a drag; it becomes one once the pointer moves.
        self.drag = Some(BlockDrag {
            device,
            start: (x, y),
            dragging: false,
            target: DropTarget::default(),
        });
        FxOutcome::Selected(id)
    }

    /// The pointer moved with a block held. True when what is drawn changed.
    pub fn drag(&mut self, x: i32, y: i32) -> bool {
        let Some(d) = self.drag.as_mut() else {
            return false;
        };
        let (dx, dy) = (x - d.start.0, y - d.start.1);
        if !d.dragging && dx * dx + dy * dy < DRAG_DISTANCE * DRAG_DISTANCE {
            return false;
        }
        d.dragging = true;
        let target = self.layout.drop_target_for(x, y);
        let changed = target != d.target;
        d.target = target;
        changed
    }

    /// The press ends: a drag drops its block -- moved (or, with `copy`, copied) to its target,
    /// or removed when it left the graph.
    pub fn release(&mut self, project: &mut Project, x: i32, y: i32, press: FxPress) -> FxOutcome {
        let Some(d) = self.drag.take() else {
            return FxOutcome::None;
        };
        if !d.dragging || self.locked(project) {
            return FxOutcome::None;
        }
        let target = self.layout.drop_target_for(x, y);
        let moved = self.box_of(d.device);
        if target.kind == DropKind::Remove {
            return self.remove(project, moved);
        }
        let anchor = self.box_of(target.anchor);
        if anchor.is_nil() || moved.is_nil() || moved == anchor || target.kind == DropKind::None {
            return FxOutcome::Changed;
        }
        let t = self.track;
        if press.copy {
            // Duplicated and placed in one undo step, from the running device's whole state.
            let Some(clip) = FxClipboard::of(project, moved) else {
                return FxOutcome::Changed;
            };
            let tree = self.shown_tree(project);
            let new = clip.place(project, t, anchor, target.kind.placement(), tree);
            return self.select_new(project, new);
        }
        match target.kind {
            DropKind::SerialAfter => project.move_effect_serial_after(t, moved, anchor),
            DropKind::Parallel => project.move_effect_parallel(t, moved, anchor),
            DropKind::AppendBranch => project.move_effect_to_branch_end(t, moved, anchor),
            DropKind::StageBefore => project.move_effect_stage_before(t, moved, anchor),
            DropKind::StageAfter => project.move_effect_stage_after(t, moved, anchor),
            DropKind::None | DropKind::Remove => {}
        }
        self.show(project, t);
        self.selected = moved;
        FxOutcome::Selected(moved)
    }

    /// A new block shown and selected; nothing when none was made.
    fn select_new(&mut self, project: &Project, new: Uuid) -> FxOutcome {
        if new.is_nil() {
            return FxOutcome::Changed;
        }
        self.show(project, self.track);
        self.selected = new;
        FxOutcome::Selected(new)
    }

    /// ⌘C: the selected block copied, for `paste`. False when it cannot be (none selected, a
    /// hosted plug-in, a device not running).
    pub fn copy_selected(&mut self, project: &Project) -> bool {
        match FxClipboard::of(project, self.selected) {
            Some(c) => {
                self.clipboard = Some(c);
                true
            }
            None => false,
        }
    }

    /// Copy FX Block can run: a block selected on a track (C++ `canCopyBlock`; a block that will
    /// not copy -- a hosted plug-in -- says so when it is tried).
    pub fn can_copy(&self) -> bool {
        !self.track.is_nil() && !self.selected.is_nil()
    }

    /// Paste FX Block can run: something copied and a track to put it on (C++ `canPasteBlock`).
    pub fn can_paste(&self) -> bool {
        self.clipboard.is_some() && !self.track.is_nil()
    }

    /// ⌘V: the copied block after the selection (none selected: at the end of the tree on
    /// screen, where somebody pasting into an empty one is looking), one undo step.
    pub fn paste(&mut self, project: &mut Project) -> FxOutcome {
        let Some(clip) = self.clipboard.clone() else {
            return FxOutcome::None;
        };
        if self.track.is_nil() || self.locked(project) {
            return FxOutcome::None;
        }
        let tree = self.shown_tree(project);
        let new = clip.place(
            project,
            self.track,
            self.selected,
            FxPlacement::SerialAfter,
            tree,
        );
        self.select_new(project, new)
    }

    /// Where a preset dropped at (`x`, `y`) lands (C++ `FxChainPanel::itemDropped`): at a "+",
    /// against its anchor; on a block, onto its device; anywhere else, into the chain. `append` is
    /// the `preset.append` role held.
    pub fn preset_drop_point(
        &self,
        project: &Project,
        x: i32,
        y: i32,
        append: bool,
    ) -> PresetDropPoint {
        let mut drop = PresetDropPoint {
            track: self.track,
            tree: self.shown_tree(project),
            into_chain: true,
            append,
            ..PresetDropPoint::default()
        };
        if let Some(i) = self.layout.insert_at(x, y) {
            let ip = self.layout.inserts[i];
            drop.anchor = self.box_of(ip.anchor);
            drop.placement = ip.placement;
        } else if let Some(device) = self.layout.block_at(x, y) {
            drop.onto_device = self.box_of(device);
        }
        drop
    }

    /// The pointer over the graph with nothing held: which "+" is lit. True when that changed.
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let h = self.layout.insert_at(x, y);
        let changed = h != self.hovered;
        self.hovered = h;
        changed
    }

    /// The pointer left the graph.
    pub fn leave(&mut self) -> bool {
        self.hovered.take().is_some()
    }

    /// Scrolls the graph by `dy` pixels (positive is down). True when it moved.
    pub fn scroll_by(&mut self, project: &Project, dy: i32) -> bool {
        self.scroll_to(project, self.scroll_y + dy)
    }

    /// Scrolls the graph to `y`. True when it moved.
    pub fn scroll_to(&mut self, project: &Project, y: i32) -> bool {
        let before = self.scroll_y;
        self.scroll_y = y.clamp(0, (self.content_h - self.size.1).max(0));
        if self.scroll_y == before {
            return false;
        }
        self.relayout(project);
        true
    }

    /// The Edit button: the selected block's editor.
    pub fn edit_selected(&self) -> FxOutcome {
        if self.selected.is_nil() {
            FxOutcome::None
        } else {
            FxOutcome::Edit(self.selected)
        }
    }

    /// The Remove button.
    pub fn remove_selected(&mut self, project: &mut Project) -> FxOutcome {
        self.remove(project, self.selected)
    }

    fn remove(&mut self, project: &mut Project, device: Uuid) -> FxOutcome {
        if device.is_nil() || self.locked(project) {
            return FxOutcome::None;
        }
        project.remove_effect(self.track, device);
        self.show(project, self.track);
        FxOutcome::Removed(device)
    }

    /// The whole chain bypassed, or not.
    pub fn set_chain_bypassed(&mut self, project: &mut Project, on: bool) {
        if !self.track.is_nil() && !self.locked(project) {
            project.set_fx_chain_bypassed(self.track, on);
        }
    }

    /// The selected block's mix, as a gesture leaves it.
    pub fn commit_mix(&mut self, project: &mut Project, mix: f32) {
        if !self.selected.is_nil() && !self.locked(project) {
            project.set_effect_mix(self.selected, mix.clamp(0.0, 1.0));
        }
    }

    /// The selected block's dry muted, or not -- the same flag as its D badge.
    pub fn set_dry_muted(&mut self, project: &mut Project, on: bool) {
        if !self.selected.is_nil() && !self.locked(project) {
            project.set_effect_dry_muted(self.selected, on);
        }
    }

    /// Choice `index` of the selected device's channel window (`fx_channel_window::choose`), one
    /// undo step.
    pub fn choose_window(&mut self, project: &mut Project, index: usize) {
        if !self.selected.is_nil() && !self.locked(project) {
            let width = project.track_channels(self.track);
            crate::fx_channel_window::choose(project, self.selected, width, index);
        }
    }

    /// The shown tree's return level, as a gesture leaves it. Deliberately not called "wet": the
    /// tap takes the signal off the path, so this scales what comes back and nothing survives
    /// beside it.
    pub fn commit_tree_level(&mut self, project: &mut Project, level: f32) {
        let tree = self.shown_tree(project);
        if !tree.is_nil() && !self.locked(project) {
            project.set_fx_tree_wet(tree, level.clamp(0.0, 1.0));
        }
    }

    pub(crate) fn parts(&self) -> PanelParts<'_> {
        PanelParts {
            track: self.track,
            tree: self.tree,
            selected: self.selected,
            registry: &self.registry,
            stand_ins: &self.stand_ins,
            run_widths: &self.run_widths,
            size: self.size,
            scroll_y: self.scroll_y,
            content_h: self.content_h,
            hovered: self.hovered,
            dragging: self
                .drag
                .filter(|d| d.dragging)
                .map(|d| (self.box_of(d.device), d.target)),
            order: &self.order,
            layout: &self.layout,
        }
    }
}

/// What the scene is built from.
pub(crate) struct PanelParts<'a> {
    pub track: Uuid,
    pub tree: usize,
    pub selected: Uuid,
    pub registry: &'a [DeviceInfo],
    pub stand_ins: &'a [Uuid],
    pub run_widths: &'a std::collections::HashMap<Uuid, i32>,
    pub size: (i32, i32),
    pub scroll_y: i32,
    pub content_h: i32,
    pub hovered: Option<usize>,
    pub dragging: Option<(Uuid, DropTarget)>,
    pub order: &'a [Uuid],
    pub layout: &'a GraphLayout,
}

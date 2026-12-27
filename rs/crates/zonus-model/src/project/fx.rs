//! FX trees and inserts, graph side (`ProjectFx.cpp`): which tree a device lives in, adding and
//! removing trees and hosted-plugin devices, and the layout moves. Every edit writes boxes; the
//! runtime chain follows them (P2).
//! A built-in device's insert is in `fx_native.rs`: its box is seeded from the device.

use zonus_box::Uuid;

use super::{Project, TrackCaps};
use crate::fx_tree::{self, Node};
use crate::plugin::{DeviceState, PluginRef};
use crate::schema::{self, key, types};

/// A point on a track's signal path an FX tree taps from or returns to (C++ `Track::PathPoint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PathPoint {
    PrePan = 0,
    PostPan = 1,
    PostFader = 2,
}

impl PathPoint {
    /// A stored value, clamped to the three points.
    pub fn from_stored(v: i32) -> Self {
        match v.clamp(0, 2) {
            0 => Self::PrePan,
            1 => Self::PostPan,
            _ => Self::PostFader,
        }
    }
}

/// What the runtime holds for a running device that its box may not: C++ `snapshotDeviceState`'s
/// answer, for the box's `state` (a hosted plug-in's whole one; a native device's state beyond its
/// parameters).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningState {
    pub state: DeviceState,
    /// The device runs as a stand-in for one this machine cannot make. Its box already holds what it
    /// carries, so the bulk snapshot skips it; removing one still writes it, as C++ does.
    pub stand_in: bool,
}

/// The runtime's side of the device state the model writes down before a device or its track goes
/// (P2 implements it; without one nothing is written, as with no device running).
pub trait DeviceRuntime: std::fmt::Debug {
    /// The state to write for `device`, or `None` when it is not running or holds nothing more.
    fn running_state(&self, device: &zonus_box::BoxData) -> Option<RunningState>;
    /// A running built-in device's WHOLE state (`getStateInformation`), what a chain carries for it;
    /// `None` when it is not running. A stand-in is reported as one: the chain then reads its box.
    fn whole_state(&self, device: &zonus_box::BoxData) -> Option<RunningState>;
    /// The axis a running device's parameter states, for automation (`automatableParamRange`,
    /// `isSwitchParameter`); `None` when the device is not running or has no such parameter.
    fn param_axis(&self, _device: &zonus_box::BoxData, _param: &str) -> Option<ParamAxis> {
        None
    }
    /// The parameter's own display name, as the running device calls it ("Cutoff" for `cutoff`);
    /// `None` when the device is not running or has no such parameter.
    fn param_name(&self, _device: &zonus_box::BoxData, _param: &str) -> Option<String> {
        None
    }
    /// The parameter's value right now, on that axis (`liveAutomationValue`).
    fn param_value(&self, _device: &zonus_box::BoxData, _param: &str) -> Option<f64> {
        None
    }
    /// Whether the device is running: `Some(false)` as itself, `Some(true)` as a stand-in for one
    /// this machine cannot make, `None` not at all.
    fn running(&self, _device: &zonus_box::BoxData) -> Option<bool> {
        None
    }
    /// What a running device's processor says of itself (its MIDI, audio inputs and output
    /// buses), for the chain roles and an instrument's outputs; `None` when it is not running.
    fn processor(&self, _device: &zonus_box::BoxData) -> Option<ProcessorFacts> {
        None
    }
}

/// One output bus of a processor: its name and its default layout's channel count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputBus {
    pub name: String,
    pub count: i32,
}

/// What a running processor says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessorFacts {
    /// What the processor calls itself (`getName`).
    pub name: String,
    pub accepts_midi: bool,
    pub produces_midi: bool,
    /// Its total input channels as the chain leaves it (0 for a processor with no input bus).
    pub audio_inputs: i32,
    pub outputs: Vec<OutputBus>,
    /// Its sidechain inputs, every input bus past the main one (C++ `getBusCount (true) - 1`).
    pub sidechain_inputs: Vec<SidechainInputFacts>,
}

/// One sidechain input of a running processor: the name a Zonus device gives it ("Band 3"; empty
/// for any other plug-in, which a picker numbers) and whether the device has it switched on to
/// listen (C++ `DeviceLibrary::sidechainInputName`, `isSidechainInputInUse`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidechainInputFacts {
    pub name: String,
    pub in_use: bool,
}

/// A parameter's own axis as automation reads it: its range, and whether it is a switch (a
/// boolean, or discrete with two steps).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamAxis {
    pub start: f64,
    pub end: f64,
    pub interval: f64,
    pub skew: f64,
    pub symmetric: bool,
    pub switch: bool,
}

/// Where an insert lands against its anchor (C++ `Project::FxPlacement`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxPlacement {
    SerialAfter,
    SerialBefore,
    Parallel,
    BranchEnd,
    StageBefore,
    StageAfter,
}

impl Project {
    /// The runtime the model asks for device state (C++ read it off its own engine tracks).
    pub fn set_device_runtime(&mut self, runtime: Option<Box<dyn DeviceRuntime>>) {
        self.device_runtime = runtime;
    }

    /// Writes a running device's state onto its box as view state, so an undo of its removal brings
    /// back what was there. `bulk` skips stand-ins, as the C++ bulk snapshot does.
    fn snapshot_device_state(&mut self, device: Uuid, bulk: bool) {
        let state = match (&self.device_runtime, self.graph.get_box(device)) {
            (Some(rt), Some(b)) => rt.running_state(b),
            _ => None,
        };
        // A stand-in with nothing saved has nothing to write: an empty state would be a key the box
        // never had, and an undo would not bring the document back as it was.
        if let Some(s) = state.filter(|s| !(s.stand_in && (bulk || s.state.is_empty()))) {
            self.graph
                .set_view_property(device, key::PLUGIN_STATE, s.state.to_value());
        }
    }

    /// Keep a live plugin's newly published state with its box, even when no parameter changed.
    pub fn snapshot_published_device_state(&mut self, device: Uuid) {
        self.snapshot_device_state(device, true);
    }

    /// Every device in every tree of the track (C++ `snapshotPluginStatesFor`): before the track is
    /// removed or duplicated, or the project saved.
    pub fn snapshot_plugin_states_for(&mut self, track: Uuid) {
        let devices: Vec<Uuid> = self
            .fx_tree_ids(track)
            .into_iter()
            .flat_map(|t| self.fx_order(t))
            .collect();
        for d in devices {
            self.snapshot_device_state(d, true);
        }
    }

    /// Every running device of every track (C++ `snapshotPluginStates`): before the project is
    /// written, so a state that changed with no parameter edit -- a preset switched inside a
    /// plug-in, a sample loaded, a setting only its editor has -- is saved as it is now.
    pub fn snapshot_plugin_states(&mut self) {
        for t in self.tracks() {
            self.snapshot_plugin_states_for(t);
        }
    }

    // --- where things are ------------------------------------------------------------------------

    /// The track's default tree, which every insert with nowhere else to go uses. Read-only: a read
    /// path that created boxes recursed in C++.
    pub(crate) fn fx_host(&self, track: Uuid) -> Option<Uuid> {
        self.graph
            .get_box(track)
            .and_then(|b| schema::child_ids(b, key::FX_TREES).first().copied())
    }

    /// The default tree, created if the track has none. Only from a write path, in a transaction.
    pub(crate) fn ensure_fx_host(&mut self, track: Uuid) -> Uuid {
        match self.fx_host(track) {
            Some(t) if self.graph.contains(t) => t,
            _ => schema::add_fx_tree(&mut self.graph, track, 0, 0, 1.0),
        }
    }

    /// The tree of `track` whose `fx` holds `device`.
    pub(crate) fn fx_tree_holding(&self, track: Uuid, device: Uuid) -> Option<Uuid> {
        if device.is_nil() {
            return None;
        }
        let tb = self.graph.get_box(track)?;
        schema::child_ids(tb, key::FX_TREES).into_iter().find(|t| {
            self.graph
                .get_box(*t)
                .is_some_and(|b| schema::child_ids(b, key::FX).contains(&device))
        })
    }

    /// Beside a device means in that device's tree; else the named tree if it is this track's; else
    /// the default one.
    pub(crate) fn fx_host_for_insert(&mut self, track: Uuid, anchor: Uuid, tree: Uuid) -> Uuid {
        if let Some(t) = self.fx_tree_holding(track, anchor) {
            return t;
        }
        let trees = self
            .graph
            .get_box(track)
            .map(|b| schema::child_ids(b, key::FX_TREES))
            .unwrap_or_default();
        if !tree.is_nil() && trees.contains(&tree) && self.graph.contains(tree) {
            return tree;
        }
        self.ensure_fx_host(track)
    }

    /// The device box, when `id` is one.
    pub(crate) fn device_box(&self, id: Uuid) -> Option<&zonus_box::BoxData> {
        self.graph
            .get_box(id)
            .filter(|b| b.box_type() == types::DEVICE)
    }

    /// The track any of whose trees holds the device.
    pub fn track_of_device(&self, device: Uuid) -> Option<Uuid> {
        self.tracks()
            .into_iter()
            .find(|t| self.fx_tree_holding(*t, device).is_some())
    }

    /// A frozen track's devices, in any of its trees, are not edited.
    pub fn is_device_edit_locked(&self, device: Uuid) -> bool {
        self.tracks()
            .into_iter()
            .any(|t| self.is_track_edit_locked(t) && self.fx_tree_holding(t, device).is_some())
    }

    pub fn is_fx_tree_edit_locked(&self, tree: Uuid) -> bool {
        self.tracks().into_iter().any(|t| {
            self.is_track_edit_locked(t)
                && self
                    .graph
                    .get_box(t)
                    .is_some_and(|b| schema::child_ids(b, key::FX_TREES).contains(&tree))
        })
    }

    pub(crate) fn track_allows_fx(&self, track: Uuid) -> bool {
        self.track_box(track)
            .is_none_or(|b| TrackCaps::of(b).allows_fx())
    }

    /// Device IDs in a tree's insertion order.
    pub fn fx_order(&self, tree: Uuid) -> Vec<Uuid> {
        self.graph
            .get_box(tree)
            .map(|b| schema::child_ids(b, key::FX))
            .unwrap_or_default()
    }

    /// The tree's serial and parallel layout indexed into its device order.
    pub fn fx_layout(&self, tree: Uuid, order: &[Uuid]) -> Node {
        let v = self
            .graph
            .get_box(tree)
            .map(|b| b.get(key::FX_TREE))
            .unwrap_or_default();
        fx_tree::value_to_index_tree(&v, order)
    }

    // --- trees -----------------------------------------------------------------------------------

    pub fn fx_tree_ids(&self, track: Uuid) -> Vec<Uuid> {
        self.track_box(track)
            .map(|b| schema::child_ids(b, key::FX_TREES))
            .unwrap_or_default()
    }

    /// The one rule the model turns on: a return may sit at or below its tap, never above it.
    pub fn is_legal_anchor_pair(tap: PathPoint, ret: PathPoint) -> bool {
        ret >= tap
    }

    /// Adds a tree, one undo step; nil when locked, not a track, or a feedback pair.
    pub fn add_fx_tree(&mut self, track: Uuid, tap: PathPoint, ret: PathPoint, wet: f32) -> Uuid {
        if self.is_track_edit_locked(track)
            || self.track_box(track).is_none()
            || !Self::is_legal_anchor_pair(tap, ret)
        {
            return Uuid::nil();
        }
        self.graph.begin_transaction();
        let tree = schema::add_fx_tree(
            &mut self.graph,
            track,
            tap as i32,
            ret as i32,
            f64::from(wet),
        );
        self.graph.commit_transaction();
        tree
    }

    /// Removes a tree and the devices it held, one step. The default tree is not removable: every
    /// insert path resolves to it.
    pub fn remove_fx_tree(&mut self, track: Uuid, tree: Uuid) {
        if self.is_track_edit_locked(track) || tree.is_nil() {
            return;
        }
        let trees = self.fx_tree_ids(track);
        if trees.first().is_none_or(|t| *t == tree) || !trees.contains(&tree) {
            return;
        }
        self.graph.begin_transaction();
        for d in self.fx_order(tree) {
            self.graph.delete_box(d);
        }
        schema::remove_child(&mut self.graph, track, key::FX_TREES, tree);
        self.graph.delete_box(tree);
        self.graph.commit_transaction();
    }

    fn set_on_tree(&mut self, tree: Uuid, values: &[(&str, zonus_box::Value)]) {
        if self.is_fx_tree_edit_locked(tree) || !self.graph.contains(tree) {
            return;
        }
        self.graph.begin_transaction();
        for (k, v) in values {
            self.graph.set(tree, k, v.clone());
        }
        self.graph.commit_transaction();
    }

    pub fn set_fx_tree_anchors(&mut self, tree: Uuid, tap: PathPoint, ret: PathPoint) {
        if !self.is_fx_tree_edit_locked(tree) && Self::is_legal_anchor_pair(tap, ret) {
            self.set_on_tree(
                tree,
                &[
                    (key::TAP, (tap as i32).into()),
                    (key::RET, (ret as i32).into()),
                ],
            );
        }
    }

    pub fn set_fx_tree_enabled(&mut self, tree: Uuid, enabled: bool) {
        self.set_on_tree(tree, &[(key::TREE_ENABLED, enabled.into())]);
    }

    pub fn set_fx_tree_wet(&mut self, tree: Uuid, wet: f32) {
        self.set_on_tree(tree, &[(key::WET, f64::from(wet.clamp(0.0, 1.0)).into())]);
    }

    /// A missing tree reads as the default one's anchoring: pre-pan in and out, on, fully wet.
    pub fn fx_tree_tap(&self, tree: Uuid) -> PathPoint {
        self.graph.get_box(tree).map_or(PathPoint::PrePan, |b| {
            PathPoint::from_stored(b.get(key::TAP).to_int())
        })
    }

    pub fn fx_tree_return(&self, tree: Uuid) -> PathPoint {
        self.graph.get_box(tree).map_or(PathPoint::PrePan, |b| {
            PathPoint::from_stored(b.get(key::RET).to_int())
        })
    }

    pub fn is_fx_tree_enabled(&self, tree: Uuid) -> bool {
        self.graph
            .get_box(tree)
            .filter(|b| b.has(key::TREE_ENABLED))
            .is_none_or(|b| b.get(key::TREE_ENABLED).to_bool())
    }

    pub fn fx_tree_wet(&self, tree: Uuid) -> f32 {
        self.graph
            .get_box(tree)
            .filter(|b| b.has(key::WET))
            .map_or(1.0, |b| b.get(key::WET).to_double() as f32)
    }

    // --- inserts ---------------------------------------------------------------------------------

    /// The devices of the track's default tree, in insertion order.
    pub fn effect_ids(&self, track: Uuid) -> Vec<Uuid> {
        self.track_box(track)
            .and(self.fx_host(track))
            .map(|t| self.fx_order(t))
            .unwrap_or_default()
    }

    /// Puts a device box already in `host`'s `fx` into its layout: a new top-level slot, then moved
    /// against the anchor. Shared by every insert path.
    pub(crate) fn place_device_leaf(
        &mut self,
        host: Uuid,
        new_id: Uuid,
        anchor: Uuid,
        placement: FxPlacement,
        has_anchor: bool,
    ) {
        let order = self.fx_order(host);
        let mut tree = self.fx_layout(host, &order);
        let new_idx = order
            .iter()
            .position(|u| *u == new_id)
            .map_or(-1, |i| i as i32);
        // Every device already there named first, as the engine plays them.
        let before = if new_idx >= 0 {
            new_idx
        } else {
            order.len() as i32
        };
        fx_tree::complete(&mut tree, before);
        fx_tree::append_device(&mut tree, new_idx);
        if has_anchor {
            let anchor_idx = order
                .iter()
                .position(|u| *u == anchor)
                .map_or(-1, |i| i as i32);
            if anchor_idx >= 0 && anchor_idx != new_idx {
                let op = match placement {
                    FxPlacement::SerialAfter => fx_tree::move_serial_after,
                    FxPlacement::SerialBefore => fx_tree::move_serial_before,
                    FxPlacement::Parallel => fx_tree::move_parallel,
                    FxPlacement::BranchEnd => fx_tree::place_at_branch_end,
                    FxPlacement::StageBefore => fx_tree::move_stage_before,
                    FxPlacement::StageAfter => fx_tree::move_stage_after,
                };
                op(&mut tree, new_idx, anchor_idx);
            }
        }
        self.graph.set(
            host,
            key::FX_TREE,
            fx_tree::index_tree_to_value(&tree, &order),
        );
    }

    pub fn add_plugin_effect(&mut self, track: Uuid, plugin: &PluginRef) -> Uuid {
        self.add_plugin_effect_at(
            track,
            plugin,
            Uuid::nil(),
            FxPlacement::SerialAfter,
            Uuid::nil(),
        )
    }

    /// A hosted plug-in's box, placed against `anchor` (nil: appended to `tree`, or the default
    /// tree), one undo step. The runtime instantiates it from the box, or stands in for it.
    pub fn add_plugin_effect_at(
        &mut self,
        track: Uuid,
        plugin: &PluginRef,
        anchor: Uuid,
        placement: FxPlacement,
        tree: Uuid,
    ) -> Uuid {
        if self.is_track_edit_locked(track)
            || !self.track_allows_fx(track)
            || self.track_box(track).is_none()
        {
            return Uuid::nil();
        }
        self.graph.begin_transaction();
        let id = self.add_plugin_effect_raw(track, plugin, anchor, placement, tree);
        self.graph.commit_transaction();
        id
    }

    pub(super) fn add_plugin_effect_raw(
        &mut self,
        track: Uuid,
        plugin: &PluginRef,
        anchor: Uuid,
        placement: FxPlacement,
        tree: Uuid,
    ) -> Uuid {
        if plugin.is_empty() {
            return Uuid::nil();
        }
        let id = self.graph.create_box(types::DEVICE);
        self.graph.set(id, key::PLUGIN, plugin.to_value());
        self.graph.set(id, key::NAME, plugin.name.as_str());
        self.graph.set(id, key::MIX, 1.0);
        self.graph.set(id, key::BYPASS, false);
        self.graph.set(id, key::MUTED, false);
        self.graph.set(id, key::SOLOED, false);
        let host = self.fx_host_for_insert(track, anchor, tree);
        schema::append_child(&mut self.graph, host, key::FX, id);
        self.place_device_leaf(host, id, anchor, placement, !anchor.is_nil());
        id
    }

    /// Removes a device from the tree that holds it, one undo step. The running device's state goes onto the box
    /// first, for the undo.
    pub fn remove_effect(&mut self, track: Uuid, device: Uuid) {
        if self.is_track_edit_locked(track) || self.track_box(track).is_none() || device.is_nil() {
            return;
        }
        let Some(host) = self.fx_tree_holding(track, device) else {
            return;
        };
        let order = self.fx_order(host);
        let Some(removed) = order.iter().position(|u| *u == device) else {
            return;
        };
        let mut tree = self.fx_layout(host, &order);
        fx_tree::complete(&mut tree, order.len() as i32); // the order heard, whatever the box left out
        fx_tree::detach_device(&mut tree, removed as i32);
        fx_tree::reindex_after_removal(&mut tree, removed as i32);
        let mut new_order = order;
        new_order.remove(removed);
        self.snapshot_device_state(device, false);

        self.graph.begin_transaction();
        schema::remove_child(&mut self.graph, host, key::FX, device);
        self.graph.set(
            host,
            key::FX_TREE,
            fx_tree::index_tree_to_value(&tree, &new_order),
        );
        self.graph.delete_box(device);
        self.graph.commit_transaction();
    }

    /// A layout move inside the tree holding `moved`; the anchor must be in the same tree.
    fn apply_fx_move(
        &mut self,
        track: Uuid,
        moved: Uuid,
        anchor: Uuid,
        op: fn(&mut Node, i32, i32),
    ) {
        if self.is_track_edit_locked(track) || self.track_box(track).is_none() {
            return;
        }
        let Some(host) = self.fx_tree_holding(track, moved) else {
            return;
        };
        let order = self.fx_order(host);
        let index = |id: Uuid| order.iter().position(|u| *u == id).map_or(-1, |i| i as i32);
        let (mi, ai) = (index(moved), index(anchor));
        if mi < 0 || ai < 0 || mi == ai {
            return;
        }
        let mut tree = self.fx_layout(host, &order);
        fx_tree::complete(&mut tree, order.len() as i32); // a left-out anchor is still where it plays
        op(&mut tree, mi, ai);
        self.graph.begin_transaction();
        self.graph.set(
            host,
            key::FX_TREE,
            fx_tree::index_tree_to_value(&tree, &order),
        );
        self.graph.commit_transaction();
    }

    pub fn move_effect_serial_after(&mut self, track: Uuid, moved: Uuid, anchor: Uuid) {
        self.apply_fx_move(track, moved, anchor, fx_tree::move_serial_after);
    }

    pub fn move_effect_parallel(&mut self, track: Uuid, moved: Uuid, anchor: Uuid) {
        self.apply_fx_move(track, moved, anchor, fx_tree::move_parallel);
    }

    pub fn move_effect_stage_before(&mut self, track: Uuid, moved: Uuid, anchor: Uuid) {
        self.apply_fx_move(track, moved, anchor, fx_tree::move_stage_before);
    }

    pub fn move_effect_stage_after(&mut self, track: Uuid, moved: Uuid, anchor: Uuid) {
        self.apply_fx_move(track, moved, anchor, fx_tree::move_stage_after);
    }

    pub fn move_effect_to_branch_end(&mut self, track: Uuid, moved: Uuid, anchor: Uuid) {
        self.apply_fx_move(track, moved, anchor, fx_tree::place_at_branch_end);
    }

    pub fn set_fx_chain_bypassed(&mut self, track: Uuid, bypassed: bool) {
        if !self.is_track_edit_locked(track) && self.track_box(track).is_some() {
            self.graph.set(track, key::FX_CHAIN_BYPASS, bypassed);
        }
    }
}

//! FX-chain presets, graph side (`ProjectFxChains.cpp`): a track's whole FX written as a chain, and
//! a chain applied to a track in place of its FX or after it, one undo step.

use zonus_box::{Object, Uuid, Value};

use super::Project;
use crate::fx_preset::{self, ChainTree};
use crate::fx_tree;
use crate::plugin::{self, DeviceState};
use crate::schema::{self, key, types};

/// What a template adds to a chain's device entry.
pub(crate) type DeviceExtra<'a> = dyn Fn(Object, &zonus_box::BoxData) -> Object + 'a;

const SERIAL: i32 = fx_tree::Kind::Serial as i32;

/// A layout's top-level slots: a serial root's children, or the root itself as one slot.
fn top_level_slots(tree: &Value) -> Vec<Value> {
    let Some(o) = tree.as_object() else {
        return Vec::new();
    };
    if o.get("k").map_or(SERIAL, Value::to_int) == SERIAL {
        o.get("c")
            .and_then(Value::as_array)
            .map(<[Value]>::to_vec)
            .unwrap_or_default()
    } else {
        vec![tree.clone()]
    }
}

fn serial_of(slots: Vec<Value>) -> Value {
    Object::new()
        .with("k", SERIAL)
        .with("c", Value::from(slots))
        .into()
}

/// `d` with the box's `state`, when there is one.
fn with_state(d: Object, state: Value) -> Object {
    if state.is_void() {
        d
    } else {
        d.with("state", state)
    }
}

/// What a chain carries beside the device itself: how it sits in the chain, nothing that names
/// another track or the session.
fn with_device_flags(d: Object, db: &zonus_box::BoxData) -> Object {
    let mut d = d
        .with(
            "mix",
            if db.has(key::MIX) {
                db.get(key::MIX).to_double()
            } else {
                1.0
            },
        )
        .with("bypass", db.get(key::BYPASS).to_bool())
        .with("muted", db.get(key::MUTED).to_bool())
        .with("soloed", db.get(key::SOLOED).to_bool())
        .with("dryMute", db.get(key::DRY_MUTE).to_bool());
    for (k, name) in [
        (key::CHANNEL_OFFSET, "channelOffset"),
        (key::CHANNEL_COUNT, "channels"),
        (key::PRESET_NAME, "preset"),
    ] {
        if db.has(k) {
            d = d.with(name, db.get(k));
        }
    }
    d
}

impl Project {
    /// The track's whole FX as a chain; void for no such track.
    pub fn fx_chain_to_value(&mut self, track: Uuid, name: &str, tags: &[String]) -> Value {
        if self.track_box(track).is_none() {
            return Value::Void;
        }
        self.snapshot_plugin_states_for(track);
        let tb = self.graph.get_box(track).unwrap();
        let bypass = tb.get(key::FX_CHAIN_BYPASS).to_bool();
        Object::new()
            .with("format", fx_preset::FORMAT)
            .with("version", fx_preset::VERSION)
            .with("name", name)
            .with(
                "tags",
                tags.iter()
                    .map(|t| Value::from(t.as_str()))
                    .collect::<Value>(),
            )
            .with("chainBypass", bypass)
            .with("trees", self.fx_trees_to_value(track))
            .into()
    }

    /// Every FX tree of the track with its devices, the layout by index into each tree's list. A
    /// built-in device with no running processor is left out, as C++ did; one running as a
    /// stand-in is carried from its box.
    pub fn fx_trees_to_value(&self, track: Uuid) -> Value {
        self.fx_trees_to_value_with(track, None)
    }

    /// The same, with `extra` adding to each device entry what a template carries beside a chain.
    pub(crate) fn fx_trees_to_value_with(&self, track: Uuid, extra: Option<&DeviceExtra>) -> Value {
        let Some(tb) = self.graph.get_box(track) else {
            return Value::Void;
        };
        let mut trees = Vec::new();
        for tree_id in schema::child_ids(tb, key::FX_TREES) {
            let Some(host) = self.graph.get_box(tree_id) else {
                continue;
            };
            let int_or = |k: &str| if host.has(k) { host.get(k).to_int() } else { 0 };
            let tv = Object::new()
                .with("tap", int_or(key::TAP))
                .with("return", int_or(key::RET))
                .with(
                    "enabled",
                    !host.has(key::TREE_ENABLED) || host.get(key::TREE_ENABLED).to_bool(),
                )
                .with(
                    "wet",
                    if host.has(key::WET) {
                        host.get(key::WET).to_double()
                    } else {
                        1.0
                    },
                );
            let order = schema::child_ids(host, key::FX);
            let mut devices = Vec::new();
            let mut written = Vec::new();
            for id in &order {
                let Some(db) = self.graph.get_box(*id) else {
                    continue;
                };
                let d = if plugin::is_hosted(db) {
                    let d = Object::new()
                        .with("plugin", db.get(key::PLUGIN))
                        .with("name", db.get(key::NAME).to_text().as_str());
                    with_state(d, db.get(key::PLUGIN_STATE))
                } else {
                    let device = db.get(key::DEVICE_ID).to_text();
                    let running = self
                        .device_runtime
                        .as_ref()
                        .and_then(|rt| rt.whole_state(db));
                    let (false, Some(running)) = (device.is_empty(), running) else {
                        continue;
                    };
                    let d = Object::new().with("device", device.as_str());
                    if running.stand_in {
                        let params: Object = db
                            .properties()
                            .filter_map(|(k, v)| {
                                k.strip_prefix(key::PARAM_PREFIX)
                                    .map(|p| (p.to_string(), v.clone()))
                            })
                            .fold(Object::new(), |o, (k, v)| o.with(k, v));
                        with_state(d.with("params", params), db.get(key::PLUGIN_STATE))
                    } else {
                        with_state(d, running.state.to_value())
                    }
                };
                let d = with_device_flags(d, db);
                devices.push(
                    match extra {
                        Some(f) => f(d, db),
                        None => d,
                    }
                    .into(),
                );
                written.push(*id);
            }
            let layout = fx_tree::value_to_index_tree(&host.get(key::FX_TREE), &written);
            trees.push(
                tv.with("tree", fx_preset::tree_to_value(&layout))
                    .with("devices", Value::from(devices))
                    .into(),
            );
        }
        Value::from(trees)
    }

    pub fn apply_fx_chain(&mut self, track: Uuid, chain: &Value) -> bool {
        self.apply_chain(track, chain, false)
    }

    pub fn append_fx_chain(&mut self, track: Uuid, chain: &Value) -> bool {
        self.apply_chain(track, chain, true)
    }

    /// Replaces the track's FX with the chain (every tree and device goes), or appends the chain's
    /// default tree after the track's in series and its other trees as trees of their own; one step.
    fn apply_chain(&mut self, track: Uuid, chain: &Value, append: bool) -> bool {
        if self.is_track_edit_locked(track)
            || !fx_preset::is_chain(chain)
            || self.track_box(track).is_none()
        {
            return false;
        }
        if !self.track_allows_fx(track) {
            return false; // a VCA carries no audio, so it holds no inserts (as add_effect_at)
        }
        let trees = fx_preset::trees_of(chain);
        if !append {
            self.snapshot_plugin_states_for(track); // the chain it replaces comes back whole with an undo
        }
        self.graph.begin_transaction();
        let host = self.ensure_fx_host(track);
        if !append {
            for id in self.fx_order(host) {
                self.graph.delete_box(id);
            }
            self.graph
                .set(host, key::FX, Value::from(Vec::<Value>::new()));
            let existing = self
                .graph
                .get_box(track)
                .map(|b| schema::child_ids(b, key::FX_TREES))
                .unwrap_or_default();
            for tree in existing.into_iter().skip(1) {
                for id in self.fx_order(tree) {
                    self.graph.delete_box(id);
                }
                schema::remove_child(&mut self.graph, track, key::FX_TREES, tree);
                self.graph.delete_box(tree);
            }
        }
        for (i, ct) in trees.iter().enumerate() {
            self.materialize_chain_tree(track, i, ct, append);
        }
        if !append {
            let bypass = chain
                .as_object()
                .and_then(|o| o.get("chainBypass"))
                .is_some_and(Value::to_bool);
            self.graph.set(track, key::FX_CHAIN_BYPASS, bypass);
        }
        self.graph.commit_transaction();
        true
    }

    pub(super) fn materialize_chain_tree(
        &mut self,
        track: Uuid,
        index: usize,
        ct: &ChainTree,
        append: bool,
    ) -> Vec<Uuid> {
        // The chain's default tree is the track's default tree; any other is a tree of its own.
        let tree = if index == 0 {
            self.ensure_fx_host(track)
        } else {
            schema::add_fx_tree(&mut self.graph, track, ct.tap, ct.ret, ct.wet)
        };
        if index > 0 || !append {
            self.graph.set(tree, key::TAP, ct.tap);
            self.graph.set(tree, key::RET, ct.ret);
            self.graph.set(tree, key::WET, ct.wet);
            self.graph.set(tree, key::TREE_ENABLED, ct.enabled);
        }
        let order = self.materialize_chain_devices(tree, track, &ct.devices);
        // Every device the chain made, in its order where its tree leaves one out (a chain without a
        // tree got an EMPTY layout), and none it did not make.
        let mut chain_layout = fx_preset::tree_from_value(&ct.tree);
        fx_tree::complete(&mut chain_layout, order.len() as i32);
        fx_tree::drop_devices(&mut chain_layout, &|d| order[d as usize].is_nil());
        let layout = fx_tree::index_tree_to_value(&chain_layout, &order);
        if index == 0 && append {
            // After what the track has, in series: its top-level slots follow the track's.
            let current = self
                .graph
                .get_box(tree)
                .map(|b| b.get(key::FX_TREE))
                .unwrap_or_default();
            let mut slots = top_level_slots(&current);
            slots.extend(top_level_slots(&layout));
            self.graph.set(tree, key::FX_TREE, serial_of(slots));
        } else {
            self.graph.set(tree, key::FX_TREE, layout);
        }
        order
    }

    /// A box per chain entry, in order (nil keeps the place of an entry that made none). A built-in
    /// this session cannot make keeps its box as the chain carried it, so applying a chain here does
    /// not drop it.
    fn materialize_chain_devices(&mut self, host: Uuid, track: Uuid, devices: &Value) -> Vec<Uuid> {
        let mut order = Vec::new();
        for dv in devices.as_array().unwrap_or(&[]) {
            let has = |k: &str| dv.has_property(k);
            let mix = if has("mix") {
                dv.get("mix").to_double() as f32
            } else {
                1.0
            };
            let flags = ["bypass", "muted", "soloed", "dryMute"].map(|k| dv.get(k).to_bool());
            let state = dv.get("state");
            let set_flags = |p: &mut Self, id: Uuid| {
                p.graph.set(id, key::MIX, f64::from(mix));
                p.graph.set(id, key::BYPASS, flags[0]);
                p.graph.set(id, key::MUTED, flags[1]);
                p.graph.set(id, key::SOLOED, flags[2]);
                p.graph.set(id, key::DRY_MUTE, flags[3]);
            };

            let plugin = dv.get("plugin");
            let device = dv.get("device").to_text();
            let mut id = Uuid::nil();
            if plugin.is_object() {
                id = self.graph.create_box(types::DEVICE);
                self.graph.set(id, key::PLUGIN, plugin.clone());
                self.graph
                    .set(id, key::NAME, dv.get("name").to_text().as_str());
                if !state.is_void() {
                    self.graph.set(id, key::PLUGIN_STATE, state.clone());
                }
                set_flags(self, id);
                schema::append_child(&mut self.graph, host, key::FX, id);
            } else if !device.is_empty() {
                let params = dv.get("params").as_object().cloned();
                if let Some(mut dev) = self.create_device(&device) {
                    let state = DeviceState::from_value(state).unwrap_or_default();
                    if !state.data().is_empty() {
                        dev.set_state(state.data());
                    }
                    if let Some(params) = &params {
                        // Carried from a box: its parameters over its state, in the device's order.
                        for (pid, _) in dev.params() {
                            if let Some(v) = params.get(&pid) {
                                dev.set_param(&pid, v.to_double() as f32);
                            }
                        }
                    }
                    self.widen_track_for(track, dev.as_ref());
                    id = self.materialize_device_box(host, &device, dev.as_ref(), mix, flags);
                } else {
                    id = self.graph.create_box(types::DEVICE);
                    self.graph.set(id, key::DEVICE_ID, device.as_str());
                    for (k, v) in params.iter().flat_map(Object::iter) {
                        self.graph.set(id, &schema::param_key(k), v.clone());
                    }
                    if !state.is_void() {
                        self.graph.set(id, key::PLUGIN_STATE, state.clone());
                    }
                    set_flags(self, id);
                    schema::append_child(&mut self.graph, host, key::FX, id);
                }
            }
            if self.graph.contains(id) {
                for (from, to) in [
                    ("channelOffset", key::CHANNEL_OFFSET),
                    ("channels", key::CHANNEL_COUNT),
                    ("preset", key::PRESET_NAME),
                ] {
                    if has(from) {
                        self.graph.set(id, to, dv.get(from).clone());
                    }
                }
            }
            order.push(id);
        }
        order
    }
}

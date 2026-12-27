//! Device presets applied from outside a device's own editor (`ProjectPresets.cpp`): which device
//! the preset browser loads into, loading one, and inserting a device set to one. A preset's values
//! come from the device catalog; only a device running as itself can take one (a stand-in cannot).

use std::collections::BTreeMap;

use zonus_box::Uuid;

use super::{FxPlacement, Project};
use crate::fx_tree;
use crate::schema::key;

impl Project {
    /// A device box's chain order across every tree: what the strip and the FX panel show (C++
    /// `inserts::flattenTrack` over the running layouts, which complete the boxes').
    pub fn chain_order(&self, track: Uuid) -> Vec<Uuid> {
        self.fx_tree_ids(track)
            .into_iter()
            .flat_map(|tree| self.chain_order_in_tree(tree))
            .collect()
    }

    /// One tree's device boxes in chain order (`inserts::flattenTree` over its running layout,
    /// which completes the box's).
    pub(super) fn chain_order_in_tree(&self, tree: Uuid) -> Vec<Uuid> {
        let order = self.fx_order(tree);
        let mut layout = self.fx_layout(tree, &order);
        fx_tree::complete(&mut layout, order.len() as i32);
        let mut idx = Vec::new();
        fx_tree::collect_devices(&layout, &mut idx);
        idx.into_iter()
            .filter_map(|i| usize::try_from(i).ok().and_then(|i| order.get(i)).copied())
            .collect()
    }

    /// The device of kind `device_id` on the track a preset goes into: the most recently opened of
    /// those whose editor is open, else the first in chain order; never a stand-in.
    pub fn preset_target_for(&self, track: Uuid, device_id: &str, open_editors: &[Uuid]) -> Uuid {
        if self.track_box(track).is_none() || device_id.is_empty() {
            return Uuid::nil();
        }
        let rt = self.device_runtime.as_ref();
        let of_kind: Vec<Uuid> = self
            .chain_order(track)
            .into_iter()
            .filter(|d| {
                self.graph.get_box(*d).is_some_and(|b| {
                    b.get(key::DEVICE_ID).to_text() == device_id
                        && rt.and_then(|r| r.running(b)) != Some(true)
                })
            })
            .collect();
        open_editors
            .iter()
            .rev()
            .find(|e| of_kind.contains(e))
            .copied()
            .or(of_kind.first().copied())
            .unwrap_or(Uuid::nil())
    }

    /// Loads a preset into a running device, one undo step; false when there is no such preset or
    /// nothing running that can take one.
    pub fn load_preset_into(&mut self, device: Uuid, preset: &str, user: bool) -> bool {
        if self.is_device_edit_locked(device) {
            return false;
        }
        let Some(b) = self.graph.get_box(device) else {
            return false;
        };
        let device_id = b.get(key::DEVICE_ID).to_text();
        let running_as_itself =
            self.device_runtime.as_ref().and_then(|r| r.running(b)) == Some(false);
        let values = (running_as_itself && !device_id.is_empty())
            .then(|| {
                self.device_catalog
                    .as_ref()?
                    .preset_values(&device_id, preset, user)
            })
            .flatten();
        let Some(values) = values else {
            return false;
        };
        self.apply_device_preset(device, preset, &values);
        true
    }

    /// A device inserted already set to a preset: the box is born with its values, one undo step.
    #[allow(clippy::too_many_arguments)]
    pub fn add_effect_with_preset_at(
        &mut self,
        track: Uuid,
        device_id: &str,
        preset: &str,
        user: bool,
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
        let Some(mut dev) = self.create_device(device_id) else {
            return Uuid::nil();
        };
        let values: Option<BTreeMap<String, f32>> = self
            .device_catalog
            .as_ref()
            .and_then(|c| c.preset_values(device_id, preset, user));
        let Some(values) = values else {
            return Uuid::nil();
        };
        for (pid, _) in dev.params() {
            if let Some(v) = values.get(&pid) {
                dev.set_param(&pid, *v);
            }
        }
        self.graph.begin_transaction();
        let host = self.fx_host_for_insert(track, anchor, tree);
        let id = self.materialize_device_box(host, device_id, dev.as_ref(), 1.0, [false; 4]);
        self.place_device_leaf(host, id, anchor, placement, !anchor.is_nil());
        self.widen_track_for(track, dev.as_ref());
        if self.graph.contains(id) {
            self.graph.set(id, key::PRESET_NAME, preset);
        }
        self.graph.commit_transaction();
        id
    }
}

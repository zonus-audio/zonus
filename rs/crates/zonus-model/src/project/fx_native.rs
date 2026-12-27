//! Built-in devices inserted, graph side (the native half of `ProjectFx.cpp`): a Device box seeded
//! from a live device's parameters, through the session's `DeviceCatalog`. Without a catalog there
//! are no built-in devices, as in a C++ build without the device library.

use zonus_box::Uuid;

use super::{FxPlacement, Project, fx_device::ALL_CHANNELS};
use crate::devices::{DeviceCatalog, DeviceInstance};
use crate::plugin::DeviceState;
use crate::schema::{self, key, types};
use crate::timeline::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS};

impl Project {
    pub fn set_device_catalog(&mut self, catalog: Option<Box<dyn DeviceCatalog>>) {
        self.device_catalog = catalog;
    }

    /// A built-in device, or `None` with no catalog or no such device (C++ `createDevice`).
    pub(crate) fn create_device(&self, device_id: &str) -> Option<Box<dyn DeviceInstance>> {
        self.device_catalog.as_ref()?.instantiate(device_id)
    }

    /// A Device box for `dev`, its parameters and any state they do not carry written from the
    /// device, appended to `host`'s `fx`. A device whose own default is wider than stereo works on
    /// the whole track from the start. No transaction of its own.
    pub(crate) fn materialize_device_box(
        &mut self,
        host: Uuid,
        device_id: &str,
        dev: &dyn DeviceInstance,
        mix: f32,
        flags: [bool; 4],
    ) -> Uuid {
        let [bypassed, muted, soloed, dry_muted] = flags;
        let id = self.graph.create_box(types::DEVICE);
        self.graph.set(id, key::DEVICE_ID, device_id);
        self.graph.set(id, key::MIX, f64::from(mix));
        self.graph.set(id, key::BYPASS, bypassed);
        self.graph.set(id, key::MUTED, muted);
        self.graph.set(id, key::SOLOED, soloed);
        self.graph.set(id, key::DRY_MUTE, dry_muted);
        for (pid, value) in dev.params() {
            self.graph.set(id, &schema::param_key(&pid), value);
        }
        if let Some(extra) = dev.state_beyond_params() {
            let state = DeviceState::of_data(extra).to_value();
            self.graph.set(id, key::PLUGIN_STATE, state);
        }
        if dev.default_output_width() > 2 {
            self.graph.set(id, key::CHANNEL_COUNT, ALL_CHANNELS);
        }
        schema::append_child(&mut self.graph, host, key::FX, id);
        id
    }

    fn materialize_and_place(
        &mut self,
        host: Uuid,
        device_id: &str,
        dev: &dyn DeviceInstance,
        mix: f32,
        anchor: Uuid,
        placement: FxPlacement,
    ) -> Uuid {
        let id = self.materialize_device_box(host, device_id, dev, mix, [false; 4]);
        self.place_device_leaf(host, id, anchor, placement, !anchor.is_nil());
        id
    }

    /// A device wider than its track widens the track to it, in the insert's own step; never
    /// narrows.
    pub(crate) fn widen_track_for(&mut self, track: Uuid, dev: &dyn DeviceInstance) {
        let wants = dev.default_output_width();
        let has = self
            .graph
            .get_box(track)
            .filter(|b| b.has(key::CHANNELS))
            .map_or(MIN_TRACK_CHANNELS, |b| b.get(key::CHANNELS).to_int());
        if wants > has {
            self.graph.set(
                track,
                key::CHANNELS,
                wants.clamp(MIN_TRACK_CHANNELS, MAX_TRACK_CHANNELS),
            );
        }
    }

    fn may_insert(&self, track: Uuid) -> bool {
        !self.is_track_edit_locked(track)
            && self.track_allows_fx(track)
            && self.track_box(track).is_some()
    }

    pub fn add_effect(&mut self, track: Uuid, device_id: &str) -> Uuid {
        self.add_effect_at(
            track,
            device_id,
            Uuid::nil(),
            FxPlacement::SerialAfter,
            Uuid::nil(),
        )
    }

    /// A built-in device placed against `anchor` (nil: appended to `tree`, or the default tree):
    /// create, place and widen are one undo step. Nil when there is no such device.
    pub fn add_effect_at(
        &mut self,
        track: Uuid,
        device_id: &str,
        anchor: Uuid,
        placement: FxPlacement,
        tree: Uuid,
    ) -> Uuid {
        if !self.may_insert(track) {
            return Uuid::nil();
        }
        self.graph.begin_transaction();
        let id = self.add_effect_raw(track, device_id, anchor, placement, tree);
        self.graph.commit_transaction();
        id
    }

    /// The body of `add_effect_at` with no transaction and no refusal of its own: create, place,
    /// widen. Nil when there is no such device.
    pub(super) fn add_effect_raw(
        &mut self,
        track: Uuid,
        device_id: &str,
        anchor: Uuid,
        placement: FxPlacement,
        tree: Uuid,
    ) -> Uuid {
        let Some(dev) = self.create_device(device_id) else {
            return Uuid::nil();
        };
        let host = self.fx_host_for_insert(track, anchor, tree);
        let id = self.materialize_and_place(host, device_id, dev.as_ref(), 1.0, anchor, placement);
        self.widen_track_for(track, dev.as_ref());
        id
    }

    pub fn add_effect_with_state(
        &mut self,
        track: Uuid,
        device_id: &str,
        state: &[u8],
        mix: f32,
    ) -> Uuid {
        self.add_effect_with_state_at(
            track,
            device_id,
            state,
            mix,
            Uuid::nil(),
            FxPlacement::SerialAfter,
            Uuid::nil(),
        )
    }

    /// A paste: the device given `state` first, so its parameters seed from it; one undo step.
    #[allow(clippy::too_many_arguments)]
    pub fn add_effect_with_state_at(
        &mut self,
        track: Uuid,
        device_id: &str,
        state: &[u8],
        mix: f32,
        anchor: Uuid,
        placement: FxPlacement,
        tree: Uuid,
    ) -> Uuid {
        if !self.may_insert(track) {
            return Uuid::nil();
        }
        let Some(mut dev) = self.create_device(device_id) else {
            return Uuid::nil();
        };
        dev.set_state(state);
        self.graph.begin_transaction();
        let host = self.fx_host_for_insert(track, anchor, tree);
        let id = self.materialize_and_place(host, device_id, dev.as_ref(), mix, anchor, placement);
        self.widen_track_for(track, dev.as_ref());
        self.graph.commit_transaction();
        id
    }

    /// The running built-in device's whole state (C++ `getStateInformation`), for a copy of
    /// its block (`add_effect_with_state_at`). None for a hosted plug-in, a stand-in, or a device
    /// not running: C++ copied only what the device library made.
    pub fn device_whole_state(&self, device: Uuid) -> Option<Vec<u8>> {
        let db = self.graph.get_box(device)?;
        if db.get(key::DEVICE_ID).to_text().is_empty() {
            return None;
        }
        let running = self.device_runtime.as_ref()?.whole_state(db)?;
        if running.stand_in {
            return None;
        }
        Some(running.state.data().to_vec())
    }
}

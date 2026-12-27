//! A track's devices built from its Device boxes (the device half of the C++
//! `Project::reconcileFx`, and `engine/MissingDevice`): every tree's `fx` list made through the
//! [`DeviceFactory`] the app hands the runtime, each instance given the box's saved state and then
//! its saved values (they are the truth), activated, and placed in the tree's layout with its flags;
//! then the sidechain feeds wired across every tree, the trees aligned, the chain bypass set.
//!
//! The engine may not name a plugin host, so it only ever asks the factory. What the factory
//! cannot make -- a plug-in this machine does not have, a built-in the bundle does not offer -- is a
//! **stand-in**: drawn and listed, never heard (`FxDeviceInfo::missing` prunes its leaf), keeping
//! what the device was so the next save writes it back.
//!
//! The instances live on the message thread in a [`DeviceSet`]; only their processors go into the
//! tracks. **A set outlives the tracks it was built with**: dropping an instance destroys the
//! plugin, and its processor must not be running then.
//!
//! A rebuild that hands in the previous set **keeps** every device whose box is still there and
//! still names the same device at the same rate and block size (C++ matches by box id): the instance
//! moves into the new set, its processor is shared with the new tracks ([`SharedProcessor`]), and
//! only the values its box changed are applied -- its state is not loaded again, an editor open in
//! it stays open. A stand-in stays a stand-in until it is retried (`retry_missing_devices`).
//! Everything else is made anew.

use zonus_box::{BoxData, Uuid, uuid_from_str};
use zonus_model::fx_tree;
use zonus_model::plugin::{self, DeviceState, PluginRef};
use zonus_model::project::{DeviceEdit, Project};
use zonus_model::schema::{self, key};
use zonus_plugin_api::devices::{
    DeviceFactory, DeviceRequest, SavedValues, apply_saved_params, plain_from_normalised,
};
use zonus_plugin_api::{
    AudioPort, AudioPortLayout, NotePorts, Notification, ParamId, ParamInfo, PluginError,
    PluginInstance, PluginProcessor, PluginResult, ProcessIo, ProcessSpec, ProcessStatus,
};

use crate::fx_graph::{FxDevice, FxDeviceInfo};
use crate::plugin_refs::{host_ref, host_state};
use crate::runtime::BuildOptions;
use crate::shared_processor::SharedProcessor;
use crate::track::{SendTap, Track};

/// A factory that makes nothing: every device is a stand-in (a build without devices).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDevices;

impl DeviceFactory for NoDevices {
    fn create(&mut self, request: &DeviceRequest<'_>) -> PluginResult<Box<dyn PluginInstance>> {
        Err(PluginError::NotFound(format!(
            "no device factory for {request:?}"
        )))
    }
}

/// A device this machine could not make, where it sits and what it carries (C++
/// `Project::MissingDeviceInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingDeviceInfo {
    pub device_box: Uuid,
    pub track: Uuid,
    pub track_name: String,
    /// The plug-in's name (its box's, else its reference's), or the built-in's registry id.
    pub name: String,
    /// The plug-in's key (`PluginRef::key`), or the built-in's registry id.
    pub identifier: String,
    /// The plug-in's maker; empty when unknown, and for a built-in.
    pub vendor: String,
    pub hosted: bool,
    /// The bytes of its saved state, kept untouched.
    pub kept_state_bytes: usize,
    /// Why it could not be made (the factory's answer).
    pub reason: String,
}

/// One device the runtime made, or a stand-in.
pub struct RuntimeDevice {
    pub device_box: Uuid,
    pub track: Uuid,
    /// Its tree's slot on the track, and its flat index in that tree's graph.
    pub tree: usize,
    pub index: usize,
    /// Hosted: its saved values and envelopes are normalised.
    pub hosted: bool,
    /// What its box asked for (`plugin`, else `deviceId`) and the rate and block it was activated
    /// for: a rebuild keeps it only while these hold.
    request: String,
    /// The edit of its saved state it was made after (`key::STATE_EDIT`): another one, or an undo
    /// of this one, makes it again from the box.
    state_edit: String,
    spec: (f64, usize),
    graph_latency: u32,
    /// The generation of the set that made it; None until a live handle numbers the set.
    made_in: Option<u64>,
    // Declared before the instance, so dropped first: a processor never outlives its plugin.
    shared: Option<SharedProcessor>,
    instance: Option<Box<dyn PluginInstance>>,
    params: Vec<ParamInfo>,
    /// Each parameter's plain value as the main thread last saw it, in `params` order: what an
    /// editor move reports it moved FROM (`pump`).
    seen: Vec<f64>,
    missing: Option<MissingDeviceInfo>,
}

impl RuntimeDevice {
    /// The running instance; none for a stand-in. Message thread.
    pub fn instance_mut(&mut self) -> Option<&mut (dyn PluginInstance + 'static)> {
        self.instance.as_deref_mut()
    }
    /// The running instance to read; none for a stand-in. Message thread.
    pub fn instance(&self) -> Option<&dyn PluginInstance> {
        self.instance.as_deref()
    }
    pub(crate) fn latency_needs_rebuild(&self) -> bool {
        self.instance
            .as_ref()
            .is_some_and(|instance| instance.latency_frames() != self.graph_latency)
    }

    /// Its parameters as the instance declared them when it was made.
    pub fn params(&self) -> &[ParamInfo] {
        &self.params
    }
    /// Read a live parameter in its plain units on the message thread.
    pub fn param_value(&self, id: ParamId) -> Option<f64> {
        self.instance.as_ref()?.param_value(id)
    }

    /// Converts a plain parameter value to the units stored on the device box.
    pub fn stored_param_value(&self, param: &ParamInfo, plain: f64) -> f64 {
        box_value(param, plain, self.hosted)
    }

    pub fn missing(&self) -> Option<&MissingDeviceInfo> {
        self.missing.as_ref()
    }
    /// The generation of the build that made this instance (0 offline): it stays while rebuilds
    /// keep the instance, so a window holding its editor open compares it, not the set's.
    pub fn made_in(&self) -> u64 {
        self.made_in.unwrap_or(0)
    }

    /// Its main-thread turn (`on_main_thread`: CLAP's callback request and timers) and what it said
    /// since -- every notification, and its own editor's parameter moves in its box's keys and
    /// units (`box_value`). Nothing for a stand-in. Message thread.
    pub(crate) fn pump(&mut self) -> (Vec<Notification>, Vec<DeviceEdit>) {
        let Some(instance) = self.instance.as_deref_mut() else {
            return Default::default();
        };
        instance.on_main_thread();
        let mut notes = Vec::new();
        instance.drain_notifications(&mut |n| notes.push(n));
        let mut edits = Vec::new();
        for n in &notes {
            match *n {
                Notification::ParamValue { id, value } => {
                    let Some(i) = self.params.iter().position(|p| p.id == id) else {
                        continue;
                    };
                    let p = &self.params[i];
                    let from = std::mem::replace(&mut self.seen[i], value);
                    edits.push(DeviceEdit::Value {
                        key: p.key.clone(),
                        value: box_value(p, value, self.hosted) as f32,
                        from: box_value(p, from, self.hosted) as f32,
                    });
                }
                Notification::ParamGesture { id, begin } => {
                    if let Some(p) = self.params.iter().find(|p| p.id == id) {
                        edits.push(DeviceEdit::Gesture {
                            key: p.key.clone(),
                            begin,
                        });
                    }
                }
                _ => {}
            }
        }
        (notes, edits)
    }
}

/// A parameter's plain value as its box keeps it: plain for a built-in device, normalised on its
/// range for a hosted plug-in (whose saved values and envelopes are normalised).
pub fn box_value(p: &ParamInfo, plain: f64, hosted: bool) -> f64 {
    let span = p.max - p.min;
    if hosted && span != 0.0 {
        (plain - p.min) / span
    } else {
        plain
    }
}

/// The sets of devices a live handle holds, by generation, oldest first; shared with the model's
/// [`crate::device_adapters::RunningDevices`]. Message thread.
#[derive(Clone, Default)]
pub struct DeviceSets(pub(crate) std::rc::Rc<std::cell::RefCell<Vec<(u64, DeviceSet)>>>);

impl DeviceSets {
    pub(crate) fn borrow(&self) -> std::cell::Ref<'_, Vec<(u64, DeviceSet)>> {
        self.0.borrow()
    }
    pub(crate) fn borrow_mut(&self) -> std::cell::RefMut<'_, Vec<(u64, DeviceSet)>> {
        self.0.borrow_mut()
    }
    pub(crate) fn try_borrow_mut(
        &self,
    ) -> Result<std::cell::RefMut<'_, Vec<(u64, DeviceSet)>>, std::cell::BorrowMutError> {
        self.0.try_borrow_mut()
    }
}

/// Every device of a built runtime, in build order (track, tree, the tree's `fx` order).
#[derive(Default)]
pub struct DeviceSet {
    devices: Vec<RuntimeDevice>,
    generation: u64,
    /// A rebuild from this set makes its stand-ins again instead of keeping them
    /// (`EngineHandle::retry_missing_devices`).
    pub(crate) retry_missing: bool,
}

impl DeviceSet {
    /// Every device deactivated and activated again, at the rate and block it runs at: a fresh
    /// processor, every delay line, voice and tail gone, its parameters and state kept (the panic's
    /// silence, `EngineHandle::panic`). How many would not activate again: those play silence (a
    /// stand-in's processor) until the next rebuild makes them anew. Message thread.
    ///
    /// # Safety
    /// The audio thread must be processing no device of this set (`Command::PauseDevices`
    /// acknowledged), until this returns.
    pub(crate) unsafe fn reactivate(&mut self, selected: impl Fn(Uuid) -> bool) -> usize {
        let mut failed = 0;
        for d in self.devices.iter_mut().filter(|d| selected(d.device_box)) {
            let (Some(shared), Some(instance)) = (d.shared.as_ref(), d.instance.as_deref_mut())
            else {
                continue;
            };
            // SAFETY: the caller's contract.
            let old = unsafe { shared.replace(Box::new(StandIn)) };
            instance.deactivate(old);
            let spec = ProcessSpec {
                sample_rate: d.spec.0,
                min_frames: 1,
                max_frames: d.spec.1 as u32,
            };
            match instance.activate(&spec) {
                // SAFETY: as above.
                Ok(p) => drop(unsafe { shared.replace(p) }),
                Err(e) => {
                    eprintln!("zonus: a device would not activate again: {e}");
                    failed += 1;
                }
            }
        }
        failed
    }

    /// Which build this set is: a new number for every set the live handle takes, 0 for a set
    /// built offline. Instances a rebuild kept carry the generation that made them
    /// ([`RuntimeDevice::made_in`]); a window holding an editor open compares that one.
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn len(&self) -> usize {
        self.devices.len()
    }
    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &RuntimeDevice> {
        self.devices.iter()
    }
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut RuntimeDevice> {
        self.devices.iter_mut()
    }
    /// The device of Device box `id`.
    pub fn get(&self, id: Uuid) -> Option<&RuntimeDevice> {
        self.devices.iter().find(|d| d.device_box == id)
    }
    pub fn get_mut(&mut self, id: Uuid) -> Option<&mut RuntimeDevice> {
        self.devices.iter_mut().find(|d| d.device_box == id)
    }
    /// Every stand-in, in build order (C++ `missingDevices`).
    pub fn missing(&self) -> Vec<MissingDeviceInfo> {
        self.devices
            .iter()
            .filter_map(|d| d.missing.clone())
            .collect()
    }
    pub(crate) fn set_generation(&mut self, generation: u64) {
        self.generation = generation;
        for d in &mut self.devices {
            d.made_in.get_or_insert(generation);
        }
    }
    /// The device of box `id` out of this set, when a rebuild may keep it.
    fn take_reusable(
        &mut self,
        id: Uuid,
        request: &str,
        state_edit: &str,
        spec: (f64, usize),
    ) -> Option<RuntimeDevice> {
        let i = self.devices.iter().position(|d| {
            d.device_box == id
                && d.request == request
                && d.state_edit == state_edit
                && d.spec == spec
                && !(self.retry_missing && d.missing.is_some())
        })?;
        Some(self.devices.remove(i))
    }
    /// Another set's devices after these (the tracks of both are played together).
    pub fn append(&mut self, other: DeviceSet) {
        self.devices.extend(other.devices);
    }
}

/// The stand-in's processor: it is never wired, so it never runs.
struct StandIn;

impl PluginProcessor for StandIn {
    fn process(&mut self, _io: &mut ProcessIo<'_>) -> ProcessStatus {
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

fn stand_in_info(name: &str) -> FxDeviceInfo {
    let port = |name: &str| AudioPort {
        name: name.into(),
        channels: 2,
        main: true,
        sidechain: false,
    };
    FxDeviceInfo {
        name: name.into(),
        ports: AudioPortLayout {
            inputs: vec![port("In")],
            outputs: vec![port("Out")],
        },
        note_ports: NotePorts::default(),
        latency: 0,
        missing: true,
    }
}

/// The box's `param.<key>` values, by key.
fn saved_values(db: &BoxData) -> Vec<(String, f64)> {
    db.properties()
        .filter_map(|(k, v)| {
            k.strip_prefix(key::PARAM_PREFIX)
                .map(|p| (p.to_string(), v.to_double()))
        })
        .collect()
}

/// The saved values that are not already in place (C++ `applyParamsFromBox` skips a value within
/// 1e-6 of the parameter's normalised value). It matters: a value a box saved is the device's own
/// read back through its range, and applying it again moves the parameter off its exact default --
/// a delay's 300 ms became 300.00003 and its first echo differed. CLAP gives a range but no skew,
/// so the distance is measured on the linear range: the skip is for read-back noise, far below
/// 1e-6 on either axis.
fn changed_values(
    instance: &dyn PluginInstance,
    values: Vec<(String, f64)>,
    kind: SavedValues,
) -> Vec<(String, f64)> {
    let params = instance.params();
    values
        .into_iter()
        .filter(|(k, v)| {
            let Some(p) = params.iter().find(|p| &p.key == k) else {
                return true; // not the device's: apply_saved_params skips it
            };
            let (Some(current), span) = (instance.param_value(p.id), p.max - p.min) else {
                return true;
            };
            if span == 0.0 {
                return true;
            }
            let now = (current - p.min) / span;
            let want = match kind {
                SavedValues::Plain => (*v - p.min) / span,
                SavedValues::Normalised => v.clamp(0.0, 1.0),
            };
            (now - want).abs() > 1.0e-6
        })
        .collect()
}

/// A device made: its instance, and the processor activated from it.
type Made = (Box<dyn PluginInstance>, Box<dyn PluginProcessor>);

/// What a Device box asks for: its plug-in (in the version it names), else its built-in id.
fn request_of(db: &BoxData) -> String {
    if plugin::is_hosted(db) {
        let plugin = PluginRef::of(db).unwrap_or_default();
        format!("{} {}", plugin.key(), plugin.version)
    } else {
        db.get(key::DEVICE_ID).to_text()
    }
}

fn kind_of(hosted: bool) -> SavedValues {
    if hosted {
        SavedValues::Normalised
    } else {
        SavedValues::Plain
    }
}

/// The box's values onto an instance not yet processing, skipping those already in place.
pub fn apply_changed_values(instance: &mut dyn PluginInstance, db: &BoxData, hosted: bool) {
    let kind = kind_of(hosted);
    let values = changed_values(instance, saved_values(db), kind);
    apply_saved_params(instance, values.iter().map(|(k, v)| (k.as_str(), *v)), kind);
}

/// The box's values that changed, for an instance a rebuild kept: by id and in the parameter's own
/// units, to go to its processor as events at the top of its next block -- a running plugin hears a
/// change inside a block, as an envelope reaches it, not as a call from this thread.
fn changed_events(
    instance: &dyn PluginInstance,
    db: &BoxData,
    hosted: bool,
) -> Vec<(ParamId, f64)> {
    let kind = kind_of(hosted);
    let params = instance.params();
    changed_values(instance, saved_values(db), kind)
        .into_iter()
        .filter_map(|(k, v)| {
            let p = params.iter().find(|p| p.key == k)?;
            let plain = match kind {
                SavedValues::Plain => v,
                SavedValues::Normalised => plain_from_normalised(p, v),
            };
            Some((p.id, plain))
        })
        .collect()
}

/// One Device box made: the instance with its state and values, activated; or the reason not.
fn make(
    db: &BoxData,
    opts: &BuildOptions,
    factory: &mut dyn DeviceFactory,
) -> Result<Made, String> {
    let hosted = plugin::is_hosted(db);
    let mut instance = if hosted {
        let stored = PluginRef::of(db).ok_or("the project does not say which plug-in it is")?;
        let plugin = host_ref(&stored).map_err(|e| e.to_string())?;
        factory.create(&DeviceRequest::Hosted { plugin: &plugin })
    } else {
        let device_id = db.get(key::DEVICE_ID).to_text();
        factory.create(&DeviceRequest::Native {
            device_id: &device_id,
        })
    }
    .map_err(|e| e.to_string())?;
    // Its saved state first -- a hosted plug-in's whole one, or what a native device's parameters
    // do not carry -- because the box's own parameters are applied over it, and they are the truth.
    let state = DeviceState::of(db).ok_or("its saved state is damaged")?;
    if !state.is_empty() {
        instance
            .load_state(&host_state(&state))
            .map_err(|e| e.to_string())?;
    }
    apply_changed_values(instance.as_mut(), db, hosted);
    let spec = ProcessSpec {
        sample_rate: opts.sample_rate,
        min_frames: 1,
        max_frames: opts.block as u32,
    };
    let processor = instance.activate(&spec).map_err(|e| e.to_string())?;
    // Hosts can queue parameter values and state changes while restoring the device. Consume
    // those before publishing the instance so the first editor pump cannot record them as edits.
    instance.drain_notifications(&mut |_| {});
    Ok((instance, processor))
}

fn missing_info(db: &BoxData, id: Uuid, track: &Track, reason: String) -> MissingDeviceInfo {
    let hosted = plugin::is_hosted(db);
    let plugin = PluginRef::of(db).unwrap_or_default();
    let box_name = db.get(key::NAME).to_text();
    let device_id = db.get(key::DEVICE_ID).to_text();
    let kept = DeviceState::of(db).unwrap_or_default();
    MissingDeviceInfo {
        device_box: id,
        track: track.box_id(),
        track_name: track.name().to_string(),
        name: match (hosted, box_name.is_empty()) {
            (true, false) => box_name,
            (true, true) => plugin.display_name(),
            (false, _) => device_id.clone(),
        },
        identifier: if hosted { plugin.key() } else { device_id },
        vendor: plugin.vendor,
        hosted,
        kept_state_bytes: kept.byte_len(),
        reason,
    }
}

/// Every tree's devices on `t`, from the trees `apply_fx_trees` laid out (slot k is the track's
/// k-th tree box), keeping what `previous` holds of them. Allocates and calls the factory: message
/// thread.
pub(crate) fn build_devices(
    t: &mut Track,
    project: &Project,
    track_box: &BoxData,
    opts: &BuildOptions,
    factory: &mut dyn DeviceFactory,
    set: &mut DeviceSet,
    mut previous: Option<&mut DeviceSet>,
) {
    let spec = (opts.sample_rate, opts.block);
    let trees = schema::child_ids(track_box, key::FX_TREES);
    let mut any = false;
    for (slot, tree_id) in trees.iter().enumerate() {
        let Some(host) = project.graph().get_box(*tree_id) else {
            continue;
        };
        let desired = schema::child_ids(host, key::FX);
        if desired.is_empty() || t.fx_tree_graph(slot).is_none() {
            continue; // nothing box-backed to build
        }
        any = true;
        for id in &desired {
            let Some(db) = project.graph().get_box(*id) else {
                continue;
            };
            let hosted = plugin::is_hosted(db);
            let request = request_of(db);
            let state_edit = db.get(key::STATE_EDIT).to_text();
            let kept = previous
                .as_deref_mut()
                .and_then(|p| p.take_reusable(*id, &request, &state_edit, spec));
            let mut changed = Vec::new();
            let mut made = match kept {
                Some(d) => {
                    if let Some(i) = d.instance.as_deref() {
                        changed = changed_events(i, db, hosted);
                    }
                    d
                }
                None => match make(db, opts, factory) {
                    Ok((instance, processor)) => RuntimeDevice {
                        device_box: *id,
                        track: t.box_id(),
                        tree: slot,
                        index: 0,
                        hosted,
                        request,
                        state_edit,
                        spec,
                        graph_latency: 0,
                        made_in: None,
                        shared: Some(SharedProcessor::new(processor)),
                        seen: instance
                            .params()
                            .iter()
                            .map(|p| instance.param_value(p.id).unwrap_or(p.default))
                            .collect(),
                        params: instance.params(),
                        instance: Some(instance),
                        missing: None,
                    },
                    Err(reason) => RuntimeDevice {
                        device_box: *id,
                        track: t.box_id(),
                        tree: slot,
                        index: 0,
                        hosted,
                        request,
                        state_edit,
                        spec,
                        graph_latency: 0,
                        made_in: None,
                        shared: None,
                        instance: None,
                        params: Vec::new(),
                        seen: Vec::new(),
                        missing: Some(missing_info(db, *id, t, reason)),
                    },
                },
            };
            let device = match (&made.shared, made.instance.as_deref(), &made.missing) {
                (Some(shared), Some(instance), _) => FxDevice {
                    processor: Box::new(shared.clone()),
                    info: FxDeviceInfo::of(instance),
                },
                (_, _, missing) => FxDevice {
                    processor: Box::new(StandIn),
                    info: stand_in_info(missing.as_ref().map_or("", |m| m.name.as_str())),
                },
            };
            made.graph_latency = device.info.latency;
            made.track = t.box_id();
            let graph = t.fx_tree_graph_mut(slot).expect("checked above");
            graph.add_effect(device, *id);
            made.tree = slot;
            made.index = graph.num_effects() - 1;
            for (param, value) in changed {
                graph.queue_box_param(made.index, param, value);
            }
            apply_flags(graph, made.index, db);
            set.devices.push(made);
        }
        // The layout tree, by flat index.
        if let Some(graph) = t.fx_tree_graph_mut(slot) {
            let order = graph.device_box_ids();
            let mut want = fx_tree::value_to_index_tree(&host.get(key::FX_TREE), &order);
            fx_tree::normalize(&mut want, true);
            graph.set_layout(&want);
        }
    }

    // The sidechain feeds, for every tree once every tree has its devices: the slots run across
    // the whole track, each tree's after the one before it, so they are laid out once and every
    // source is wired after that.
    if any {
        t.refresh_sidechain_slots();
        for (slot, tree_id) in trees.iter().enumerate() {
            let Some(host) = project.graph().get_box(*tree_id) else {
                continue;
            };
            for id in schema::child_ids(host, key::FX) {
                let Some(db) = project.graph().get_box(id) else {
                    continue;
                };
                let Some(i) = t
                    .fx_tree_graph(slot)
                    .map(|g| g.index_for_box_id(id))
                    .filter(|i| *i >= 0)
                else {
                    continue;
                };
                let first = t.sidechain_slot_for(slot, i as usize);
                if first < 0 {
                    continue;
                }
                for k in 0..t.num_sidechain_inputs_for(slot, i as usize) {
                    let src = db.get(&key::sidechain_src_for(k as i32)).to_text();
                    let tap_key = key::sidechain_tap_for(k as i32);
                    // Absent is pre-fader (`getDeviceSidechainTap`).
                    let tap = if db.has(&tap_key) {
                        db.get(&tap_key).to_int().clamp(0, 2)
                    } else {
                        1
                    };
                    let source = if src.is_empty() {
                        Uuid::nil()
                    } else {
                        uuid_from_str(&src)
                    };
                    t.set_sidechain_source(first as usize + k, source, SendTap::from_i32(tap));
                }
            }
        }
    }

    // Delay compensation across the banks, once every chain has its final latency. The whole
    // chain's bypass is a live parameter (`apply_live_params`), which the default tree reads.
    t.refresh_fx_tree_alignment();
}

/// The box's per-device flags and mix onto the graph's device `i`.
fn apply_flags(g: &mut crate::fx_graph::FxGraph, i: usize, db: &BoxData) {
    let has = |k: &str| db.has(k);
    g.set_mix(
        i,
        if has(key::MIX) {
            db.get(key::MIX).to_double() as f32
        } else {
            1.0
        },
    );
    g.set_bypassed(i, db.get(key::BYPASS).to_bool());
    g.set_muted(i, db.get(key::MUTED).to_bool());
    g.set_soloed(i, db.get(key::SOLOED).to_bool());
    g.set_dry_muted(i, db.get(key::DRY_MUTE).to_bool());
    g.set_channel_offset(
        i,
        if has(key::CHANNEL_OFFSET) {
            db.get(key::CHANNEL_OFFSET).to_int()
        } else {
            0
        },
    );
    g.set_channel_count(
        i,
        if has(key::CHANNEL_COUNT) {
            db.get(key::CHANNEL_COUNT).to_int()
        } else {
            0
        },
    );
    g.set_all_outputs(
        i,
        has(key::ALL_OUTPUTS) && db.get(key::ALL_OUTPUTS).to_bool(),
    );
}

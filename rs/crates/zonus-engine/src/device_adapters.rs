//! The model's two views of devices, answered from the plugin side:
//!
//! - [`RunningDevices`] is the model's `DeviceRuntime` over the devices a live handle plays (C++ read
//!   these off its own engine tracks): what to write down before a device goes, whether one runs as
//!   itself or a stand-in, what its processor says of itself, its parameters' axes and values.
//! - [`FactoryCatalog`] is the model's `DeviceCatalog` over a `DeviceFactory`: a fresh built-in
//!   device to seed a Device box from, and its presets (C++ `createDevice` through the device
//!   library).
//!
//! A parameter's axis is its range, linear: CLAP states a range and whether it is stepped, not a
//! skew. A hosted plug-in's axis is 0..1, its values being normalised (C++ `automatableParamRange`).
//! Message thread.

use std::cell::RefCell;
use std::collections::BTreeMap;

use zonus_box::{BoxData, Uuid};
use zonus_model::device_state;
use zonus_model::devices::{DeviceCatalog, DeviceInstance};
use zonus_model::plugin::DeviceState;
use zonus_model::project::{
    DeviceRuntime, OutputBus, ParamAxis, ProcessorFacts, RunningState, SidechainInputFacts,
};
use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::zonus::SidechainInput;
use zonus_plugin_api::{AudioPortLayout, ParamInfo, PluginInstance, PluginState};

use crate::plugin_refs::stored_state;
use crate::runtime_devices::{DeviceSets, RuntimeDevice};

/// A whole state as a project keeps it: none when it holds only parameters, which the project keeps
/// one by one, else all of it, also when it is not a state this version can read.
pub fn beyond_params(whole: Vec<u8>) -> Option<Vec<u8>> {
    if whole.is_empty() || device_state::only_params(&whole) {
        None
    } else {
        Some(whole)
    }
}

/// The bytes of a built-in device's state: its one part.
fn data_of(state: &PluginState) -> &[u8] {
    state.get(PluginState::DATA).unwrap_or_default()
}

fn whole_data(instance: &mut dyn PluginInstance) -> Vec<u8> {
    instance
        .save_state()
        .map_or_else(|_| Vec::new(), |s| data_of(&s).to_vec())
}

/// A parameter's axis as automation draws it.
pub fn axis(p: &ParamInfo, hosted: bool) -> ParamAxis {
    let (start, end) = if hosted { (0.0, 1.0) } else { (p.min, p.max) };
    let stepped = p.flags.stepped && !hosted;
    ParamAxis {
        start,
        end,
        interval: if stepped { 1.0 } else { 0.0 },
        skew: 1.0,
        symmetric: false,
        switch: p.flags.stepped && (p.max - p.min - 1.0).abs() < 1.0e-9,
    }
}

/// A processor's sidechain inputs: every input port past the main one (C++
/// `getBusCount (true) - 1`), each with the name and the switch a Zonus device gives through its
/// sidechain extension (`named`, in input order), and nothing for any other plug-in.
pub fn sidechain_facts(
    ports: &AudioPortLayout,
    named: &[SidechainInput],
) -> Vec<SidechainInputFacts> {
    (0..ports.inputs.len().saturating_sub(1))
        .map(|i| {
            named
                .get(i)
                .map_or_else(SidechainInputFacts::default, |s| SidechainInputFacts {
                    name: s.name.clone(),
                    in_use: s.in_use,
                })
        })
        .collect()
}

/// What a processor says of itself (C++ `getName`, `acceptsMidi`, the buses, the sidechains).
pub fn facts(instance: &mut (dyn PluginInstance + '_)) -> ProcessorFacts {
    let ports = instance.audio_ports();
    let notes = instance.note_ports();
    let named = instance
        .zonus()
        .map(|z| z.sidechain_inputs())
        .unwrap_or_default();
    ProcessorFacts {
        sidechain_inputs: sidechain_facts(&ports, &named),
        name: instance.descriptor().name.clone(),
        accepts_midi: notes.inputs > 0,
        produces_midi: notes.outputs > 0,
        audio_inputs: ports.inputs.iter().map(|p| p.channels as i32).sum(),
        outputs: ports
            .outputs
            .iter()
            .map(|p| OutputBus {
                name: p.name.clone(),
                count: p.channels as i32,
            })
            .collect(),
    }
}

/// The playing devices, as the model's `DeviceRuntime`. Answers nothing while a rebuild or the
/// GUI holds them.
#[derive(Clone)]
pub struct RunningDevices {
    sets: DeviceSets,
}

impl std::fmt::Debug for RunningDevices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RunningDevices")
    }
}

impl RunningDevices {
    pub(crate) fn new(sets: DeviceSets) -> Self {
        Self { sets }
    }

    /// `f` on the playing device of `device`'s box; None when it does not run or the sets are busy.
    fn with<R>(
        &self,
        device: &BoxData,
        f: impl FnOnce(&mut RuntimeDevice) -> Option<R>,
    ) -> Option<R> {
        self.with_id(device.id(), f)
    }

    /// `f` on the playing device of the box `device`; None when it does not run or the sets are
    /// busy.
    pub fn with_id<R>(
        &self,
        device: Uuid,
        f: impl FnOnce(&mut RuntimeDevice) -> Option<R>,
    ) -> Option<R> {
        let mut sets = self.sets.try_borrow_mut().ok()?;
        let (_, set) = sets.last_mut()?;
        f(set.get_mut(device)?)
    }

    /// Sets the playing device's parameter `key` to `plain` (clamped to its range) now, as a knob
    /// in its own editor does, without touching the project: a drag's live value, whose one
    /// undoable box write waits for the release (C++ `setValueNotifyingHost` inside a gesture). It
    /// reaches the device at its next block. A rebuild before that write puts the box's value back.
    /// False when the device does not play, has no such parameter, or the sets are busy. Message
    /// thread.
    pub fn set_param_live(&self, device: Uuid, key: &str, plain: f64) -> bool {
        self.with_id(device, |d| {
            let p = d.params().iter().find(|p| p.key == key)?.clone();
            d.instance_mut()?
                .set_param(p.id, plain.clamp(p.min.min(p.max), p.max.max(p.min)));
            Some(())
        })
        .is_some()
    }

    fn param<R>(
        &self,
        device: &BoxData,
        param: &str,
        f: impl FnOnce(&dyn PluginInstance, &ParamInfo, bool) -> Option<R>,
    ) -> Option<R> {
        self.with(device, |d| {
            let hosted = d.hosted;
            let p = d.params().iter().find(|p| p.key == param)?.clone();
            f(d.instance_mut()?, &p, hosted)
        })
    }
}

impl DeviceRuntime for RunningDevices {
    /// C++ `snapshotDeviceState`: a hosted plug-in's whole blob; a built-in device's state beyond
    /// its parameters; a stand-in's box already holds what it carries.
    fn running_state(&self, device: &BoxData) -> Option<RunningState> {
        self.with(device, |d| {
            if d.missing().is_some() {
                return Some(RunningState {
                    state: DeviceState::of(device).unwrap_or_default(),
                    stand_in: true,
                });
            }
            let hosted = d.hosted;
            let whole = d.instance_mut()?.save_state().ok()?;
            let state = if hosted {
                stored_state(&whole)
            } else {
                DeviceState::of_data(beyond_params(data_of(&whole).to_vec())?)
            };
            Some(RunningState {
                state,
                stand_in: false,
            })
        })
    }

    fn whole_state(&self, device: &BoxData) -> Option<RunningState> {
        self.with(device, |d| {
            if d.missing().is_some() {
                return Some(RunningState {
                    state: DeviceState::default(),
                    stand_in: true,
                });
            }
            if d.hosted {
                return None; // a built-in device's, as the model asks it
            }
            let whole = d.instance_mut()?.save_state().ok()?;
            Some(RunningState {
                state: stored_state(&whole),
                stand_in: false,
            })
        })
    }

    fn param_axis(&self, device: &BoxData, param: &str) -> Option<ParamAxis> {
        self.param(device, param, |_, p, hosted| Some(axis(p, hosted)))
    }

    fn param_name(&self, device: &BoxData, param: &str) -> Option<String> {
        self.param(device, param, |_, p, _| Some(p.name.clone()))
            .filter(|n| !n.is_empty())
    }

    fn param_value(&self, device: &BoxData, param: &str) -> Option<f64> {
        self.param(device, param, |i, p, hosted| {
            Some(crate::runtime_devices::box_value(
                p,
                i.param_value(p.id)?,
                hosted,
            ))
        })
    }

    fn running(&self, device: &BoxData) -> Option<bool> {
        self.with(device, |d| Some(d.missing().is_some()))
    }

    fn processor(&self, device: &BoxData) -> Option<ProcessorFacts> {
        self.with(device, |d| d.instance_mut().map(facts))
    }
}

/// The built-in devices a `DeviceFactory` makes, as the model's `DeviceCatalog`.
pub struct FactoryCatalog {
    factory: RefCell<Box<dyn DeviceFactory>>,
}

impl std::fmt::Debug for FactoryCatalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FactoryCatalog")
    }
}

impl FactoryCatalog {
    pub fn new(factory: Box<dyn DeviceFactory>) -> Self {
        Self {
            factory: RefCell::new(factory),
        }
    }

    fn create(&self, device_id: &str) -> Option<Box<dyn PluginInstance>> {
        self.factory
            .try_borrow_mut()
            .ok()?
            .create(&DeviceRequest::Native { device_id })
            .ok()
    }
}

impl DeviceCatalog for FactoryCatalog {
    fn instantiate(&self, device_id: &str) -> Option<Box<dyn DeviceInstance>> {
        let mut instance = self.create(device_id)?;
        let state = whole_data(instance.as_mut());
        Some(Box::new(CatalogDevice { instance, state }))
    }

    /// A factory preset, or the user's own, by name, from the device's Zonus extension.
    fn preset_values(
        &self,
        device_id: &str,
        preset: &str,
        user: bool,
    ) -> Option<BTreeMap<String, f32>> {
        let mut instance = self.create(device_id)?;
        let z = instance.zonus()?;
        let presets = if user {
            z.user_presets()
        } else {
            z.factory_presets()
        };
        presets
            .into_iter()
            .find(|p| p.name == preset)
            .map(|p| p.values.into_iter().map(|(k, v)| (k, v as f32)).collect())
    }
}

/// A fresh built-in device, as `materializeDeviceBox` reads one.
struct CatalogDevice {
    instance: Box<dyn PluginInstance>,
    /// Its whole state, read when it was made and after every `set_state` (the trait reads it
    /// through `&self`, and a plug-in gives its state only through `&mut`).
    state: Vec<u8>,
}

impl DeviceInstance for CatalogDevice {
    fn params(&self) -> Vec<(String, f64)> {
        self.instance
            .params()
            .into_iter()
            .filter_map(|p| Some((p.key.clone(), self.instance.param_value(p.id)?)))
            .collect()
    }

    fn set_state(&mut self, state: &[u8]) {
        let _ = (self.instance).load_state(&PluginState::new().with(PluginState::DATA, state));
        self.state = whole_data(self.instance.as_mut());
    }

    fn set_param(&mut self, id: &str, value: f32) {
        if let Some(p) = self.instance.params().into_iter().find(|p| p.key == id) {
            self.instance.set_param(p.id, f64::from(value));
        }
    }

    fn state_beyond_params(&self) -> Option<Vec<u8>> {
        beyond_params(self.state.clone())
    }

    fn default_output_width(&self) -> i32 {
        let ports = self.instance.audio_ports();
        ports
            .outputs
            .iter()
            .find(|p| p.main)
            .or(ports.outputs.first())
            .map_or(2, |p| p.channels as i32)
    }
}

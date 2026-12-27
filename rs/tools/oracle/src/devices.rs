//! The built-in devices of a project no engine plays: a script and a dump still ask what a device's
//! parameters are, what it answers for them and what its state is. Each question makes the device
//! from the app's bundle, gives it what its box holds, and drops it again.
//!
//! A hosted plug-in is always a stand-in here, so an answer never depends on what this computer has
//! installed.

use std::cell::RefCell;

use zonus_box::BoxData;
use zonus_engine::device_adapters::{axis, beyond_params, facts};
use zonus_engine::runtime_devices::apply_changed_values;
use zonus_model::plugin::{self, DeviceState};
use zonus_model::project::{DeviceRuntime, ParamAxis, ProcessorFacts, RunningState};
use zonus_model::schema::key;
use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::{ParamInfo, PluginInstance, PluginState};

pub struct IdleDevices(RefCell<Box<dyn DeviceFactory>>);

impl std::fmt::Debug for IdleDevices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IdleDevices")
    }
}

/// What stands for a device box.
enum Held {
    Device(Box<dyn PluginInstance>),
    StandIn,
}

impl IdleDevices {
    pub fn new(factory: Box<dyn DeviceFactory>) -> Self {
        Self(RefCell::new(factory))
    }

    /// The device of the box `device`, or none when the box asks for no device.
    fn held(&self, device: &BoxData) -> Option<Held> {
        if plugin::is_hosted(device) {
            return Some(Held::StandIn);
        }
        let device_id = device.get(key::DEVICE_ID).to_text();
        if device_id.is_empty() {
            return None;
        }
        let request = DeviceRequest::Native {
            device_id: &device_id,
        };
        let Ok(mut instance) = self.0.borrow_mut().create(&request) else {
            return Some(Held::StandIn);
        };
        let state = DeviceState::of(device).unwrap_or_default();
        if !state.is_empty() {
            let state = PluginState::new().with(PluginState::DATA, state.data());
            if instance.load_state(&state).is_err() {
                return Some(Held::StandIn);
            }
        }
        apply_changed_values(instance.as_mut(), device, false);
        Some(Held::Device(instance))
    }

    fn param(&self, device: &BoxData, id: &str) -> Option<(Box<dyn PluginInstance>, ParamInfo)> {
        let Held::Device(instance) = self.held(device)? else {
            return None;
        };
        let p = instance.params().into_iter().find(|p| p.key == id)?;
        Some((instance, p))
    }
}

fn whole(instance: &mut dyn PluginInstance) -> Option<Vec<u8>> {
    let state = instance.save_state().ok()?;
    Some(state.get(PluginState::DATA)?.to_vec())
}

impl DeviceRuntime for IdleDevices {
    fn running_state(&self, device: &BoxData) -> Option<RunningState> {
        match self.held(device)? {
            Held::StandIn => Some(RunningState {
                state: DeviceState::of(device).unwrap_or_default(),
                stand_in: true,
            }),
            Held::Device(mut d) => Some(RunningState {
                state: DeviceState::of_data(beyond_params(whole(d.as_mut())?)?),
                stand_in: false,
            }),
        }
    }

    fn whole_state(&self, device: &BoxData) -> Option<RunningState> {
        Some(match self.held(device)? {
            Held::StandIn => RunningState {
                state: DeviceState::default(),
                stand_in: true,
            },
            Held::Device(mut d) => RunningState {
                state: DeviceState::of_data(whole(d.as_mut())?),
                stand_in: false,
            },
        })
    }

    fn param_axis(&self, device: &BoxData, param: &str) -> Option<ParamAxis> {
        self.param(device, param).map(|(_, p)| axis(&p, false))
    }

    fn param_name(&self, device: &BoxData, param: &str) -> Option<String> {
        self.param(device, param)
            .map(|(_, p)| p.name)
            .filter(|n| !n.is_empty())
    }

    fn param_value(&self, device: &BoxData, param: &str) -> Option<f64> {
        let (instance, p) = self.param(device, param)?;
        instance.param_value(p.id)
    }

    fn running(&self, device: &BoxData) -> Option<bool> {
        self.held(device).map(|h| matches!(h, Held::StandIn))
    }

    fn processor(&self, device: &BoxData) -> Option<ProcessorFacts> {
        match self.held(device)? {
            Held::Device(mut d) => Some(facts(d.as_mut())),
            Held::StandIn => None,
        }
    }
}

//! Shared CLAP device test helpers.

use zonus_device_testkit::{Instance, Library};

pub(crate) use crate::bundles::rust_bundle;
pub(crate) use zonus_device_testkit::null::{BLOCK, RATE};

/// The CLAP id of the device with registry id `device`.
pub(crate) fn plugin_id(device: &str) -> String {
    zonus_device_sdk::plugin_id(device)
}

pub(crate) fn open(lib: &Library, device: &str) -> Instance {
    let mut i = lib.create(&plugin_id(device)).unwrap();
    i.activate(RATE, BLOCK as u32);
    i
}

/// A patch: parameter values by key.
pub(crate) type Patch = Vec<(&'static str, f64)>;

pub(crate) fn apply(inst: &mut Instance, patch: &Patch) {
    let ids: std::collections::HashMap<String, u32> = inst
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect();
    let values: Vec<(u32, f64)> = patch.iter().map(|(k, v)| (ids[*k], *v)).collect();
    inst.set_values(&values);
}

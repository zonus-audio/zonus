//! Shared helpers for the Rotary CLAP tests.

use zonus_device_testkit::{Instance, Library};

const RATE: f64 = 48_000.0;

pub(crate) fn make(lib: &Library, block: usize, patch: &[(&str, f64)]) -> Instance {
    let mut i = lib.create(&zonus_device_sdk::plugin_id("rotary")).unwrap();
    i.activate(RATE, block as u32);
    let ids = ids_of(&i);
    let values: Vec<(u32, f64)> = patch.iter().map(|(k, v)| (ids[*k], *v)).collect();
    i.set_values(&values);
    i
}

pub(crate) fn ids_of(i: &Instance) -> std::collections::HashMap<String, u32> {
    i.params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect()
}

// --- speed transitions --------------------------------------------------------------------------

//! Shared fixtures for the time effects.

use zonus_device_testkit::{Input, Instance};

use crate::null::{BLOCK, apply, open};

pub(crate) type Patch = Vec<(&'static str, f64)>;

pub(crate) fn make(lib: &zonus_device_testkit::Library, device: &str, patch: &Patch) -> Instance {
    let mut d = open(lib, device);
    apply(&mut d, patch);
    d
}

/// `x` on both channels through `d`, a block at a time.
pub(crate) fn through(d: &mut Instance, x: &[f32]) -> [Vec<f32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    let mut at = 0;
    while at < x.len() {
        let len = BLOCK.min(x.len() - at);
        let m = [x[at..at + len].to_vec(), x[at..at + len].to_vec()];
        let o = d
            .run(&Input {
                main: &m,
                sidechains: &[],
                params: &[],
                notes: &[],
                midi: &[],
            })
            .main;
        out[0].extend_from_slice(&o[0]);
        out[1].extend_from_slice(&o[1]);
        at += len;
    }
    out
}

pub(crate) fn presets(def: &'static zonus_device_sdk::DeviceDef) -> Vec<(String, Patch)> {
    let bank = zonus_device_sdk::EditorContext::detached_for(def).factory_presets();
    bank.into_iter()
        .map(|p| {
            let values = p
                .values
                .iter()
                .filter_map(|(k, v)| {
                    def.params
                        .iter()
                        .find(|s| s.key == k.as_str())
                        .map(|s| (s.key, *v))
                })
                .collect();
            (p.name, values)
        })
        .collect()
}

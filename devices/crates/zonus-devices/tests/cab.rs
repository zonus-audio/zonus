//! Native Cab state and latency.

use zonus_device_testkit::{Instance, Library};
use zonus_devices::cab;

use crate::null::{BLOCK, apply, rust_bundle};
use crate::time::Patch;

fn make_at(lib: &Library, rate: f64, patch: &Patch) -> Instance {
    let mut i = lib.create(&zonus_device_sdk::plugin_id("cab")).unwrap();
    i.activate(rate, BLOCK as u32);
    apply(&mut i, patch);
    i
}

#[test]
fn the_cab_carries_no_state_beyond_its_parameters_and_no_latency() {
    // The C++ cab synthesises its response: no file, no IR, nothing in its state but the
    // parameters, which `port.rs` holds both ways. A user IR is the IR player's.
    assert_eq!(cab::DEF.meter_slots, 0);
    let rust = rust_bundle();
    let d = make_at(&rust, 48_000.0, &vec![("dist2", 100.0), ("lvl2", 0.0)]);
    println!(
        "latency {} (C++ 0); params {}",
        d.latency(),
        cab::DEF.params.len()
    );
    assert_eq!(d.latency(), 0);
}

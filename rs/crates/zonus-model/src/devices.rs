//! What the model asks of a built-in device it is about to write down: the seam C++ crossed by
//! instantiating one (`Project::createDevice`). A new Device box is seeded from the live device's
//! own parameters, and a chain or a paste pushes saved state and values INTO a device first and reads
//! them back out, snapped as the device snaps them. The device host implements this (P2); the oracle
//! answers from what C++ wrote down.

use std::fmt::Debug;

/// The built-in devices this session can make.
pub trait DeviceCatalog: Debug {
    /// A fresh device, or `None` when there is no such device here (it then inserts as missing).
    fn instantiate(&self, device_id: &str) -> Option<Box<dyn DeviceInstance>>;
    /// A preset's parameter values by name: a factory one, or the user's own (`user`). `None` when
    /// the device has no preset of that name.
    fn preset_values(
        &self,
        _device_id: &str,
        _preset: &str,
        _user: bool,
    ) -> Option<std::collections::BTreeMap<String, f32>> {
        None
    }
    /// The registry's category for a device id ("Instrument", "MIDI", a family name; "" for an id
    /// it does not file). `None` when there is no registry to ask -- as in C++ with no device
    /// library set, which then guesses a device's role from its processor.
    fn category(&self, _device_id: &str) -> Option<String> {
        None
    }
}

/// One instantiated device, as `materializeDeviceBox` reads it.
pub trait DeviceInstance {
    /// Every ranged parameter in the device's own order: its id and its real value as a box stores
    /// it (`convertFrom0to1(getValue())`, widened).
    fn params(&self) -> Vec<(String, f64)>;
    /// `setStateInformation`.
    fn set_state(&mut self, state: &[u8]);
    /// One parameter by real value: `setValueNotifyingHost(convertTo0to1(value))`.
    fn set_param(&mut self, id: &str, value: f32);
    /// What its state holds beyond its parameters, as the whole state's bytes (`stateBeyondParams`);
    /// `None` when its parameters are all of it.
    fn state_beyond_params(&self) -> Option<Vec<u8>>;
    /// The main output bus's default channel count.
    fn default_output_width(&self) -> i32;
}

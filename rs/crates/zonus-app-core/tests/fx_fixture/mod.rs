//! A project with built-in devices, shared by the FX and preset tests: a device catalog that makes
//! "compressor", "eq" and "plate" (one "ratio" parameter each), and a runtime in which every
//! built-in device runs as itself.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use zonus_app_core::preset_catalog::DeviceInfo;
use zonus_box::{BoxData, Uuid};
use zonus_model::devices::{DeviceCatalog, DeviceInstance};
use zonus_model::project::{DeviceRuntime, Project, RunningState};

/// "compressor", "eq" and "plate", each with one parameter; the compressor's factory bank has
/// "Gentle Glue" (ratio 2), the plate's "Vocal Plate".
#[derive(Debug)]
pub struct Devices;
pub struct Dev(f32);

impl DeviceCatalog for Devices {
    fn instantiate(&self, id: &str) -> Option<Box<dyn DeviceInstance>> {
        ["compressor", "eq", "plate"]
            .contains(&id)
            .then(|| Box::new(Dev(4.0)) as Box<dyn DeviceInstance>)
    }
    fn preset_values(&self, id: &str, preset: &str, user: bool) -> Option<BTreeMap<String, f32>> {
        match (id, preset, user) {
            ("compressor", "Gentle Glue", false) => Some([("ratio".to_string(), 2.0)].into()),
            ("plate", "Vocal Plate", false) => Some([("ratio".to_string(), 1.0)].into()),
            _ => None,
        }
    }
}

impl DeviceInstance for Dev {
    fn params(&self) -> Vec<(String, f64)> {
        vec![("ratio".into(), f64::from(self.0))]
    }
    fn set_state(&mut self, _: &[u8]) {}
    fn set_param(&mut self, _: &str, v: f32) {
        self.0 = v;
    }
    fn state_beyond_params(&self) -> Option<Vec<u8>> {
        None
    }
    fn default_output_width(&self) -> i32 {
        2
    }
}

/// Every built-in device runs as itself, with an empty state.
#[derive(Debug)]
pub struct Running;

impl DeviceRuntime for Running {
    fn running_state(&self, _: &BoxData) -> Option<RunningState> {
        None
    }
    fn whole_state(&self, _: &BoxData) -> Option<RunningState> {
        // A few bytes, as a running device's state is: an empty one decodes to nothing.
        Some(RunningState {
            state: zonus_model::plugin::DeviceState::of_data([1, 2, 3]),
            stand_in: false,
        })
    }
    fn running(&self, _: &BoxData) -> Option<bool> {
        Some(false)
    }
}

/// A project with the catalog and the runtime, and its master track.
pub fn project() -> Project {
    let mut p = Project::new();
    p.set_device_catalog(Some(Box::new(Devices)));
    p.set_device_runtime(Some(Box::new(Running)));
    p.ensure_master_track();
    p
}

/// The registry the catalog's devices are named by.
pub fn registry() -> Vec<DeviceInfo> {
    [
        ("compressor", "Compressor", "Dynamics"),
        ("eq", "Parametric EQ", "EQ"),
        ("plate", "Plate", "Reverb"),
    ]
    .into_iter()
    .map(|(id, name, category)| DeviceInfo {
        id: id.into(),
        name: name.into(),
        category: category.into(),
    })
    .collect()
}

/// A folder of its own, removed with it.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(what: &str) -> Self {
        let p = std::env::temp_dir().join(format!("zonus-rs-{what}-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

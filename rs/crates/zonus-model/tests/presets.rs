//! Preset files (`PresetFile`, and the chain and template files on it) and device presets applied
//! from outside a device (`ProjectPresets.cpp`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use zonus_box::{BoxData, Uuid, Value};
use zonus_model::devices::{DeviceCatalog, DeviceInstance};
use zonus_model::project::{DeviceRuntime, FxPlacement, Project, RunningState};
use zonus_model::schema::{self, key};
use zonus_model::{fx_preset, preset_file, track_template};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("zonus-rs-presets-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_preset_file_is_named_written_read_and_renamed() {
    let dir = TempDir::new();
    let chain = zonus_box::json::parse(r#"{"format": "zonus-fx-chain", "version": 3, "name": "Warm: Vox?", "tags": ["vox", "warm"], "trees": []}"#).unwrap();
    let file = fx_preset::file_for(dir.path(), "  Warm: Vox?  ");
    assert_eq!(
        file.file_name().unwrap(),
        "Warm_ Vox_.fxchain",
        "a legal file name"
    );
    fx_preset::write_file(&file, &chain).unwrap();
    assert!(fx_preset::write_file(&file, &Value::from("not a chain")).is_err());
    let back = fx_preset::read_file(&file);
    assert!(
        fx_preset::name_of(&back, Some(&file)) == "Warm: Vox?"
            && fx_preset::tags_of(&back) == ["vox", "warm"]
    );
    assert!(
        track_template::read_file(&file).is_void(),
        "a chain is not a template"
    );

    let other = fx_preset::file_for(dir.path(), "Taken");
    fx_preset::write_file(&other, &chain).unwrap();
    assert!(
        fx_preset::rename_file(&file, "Taken").is_none(),
        "never written over"
    );
    assert!(fx_preset::rename_file(&file, "   ").is_none());
    let moved = fx_preset::rename_file(&file, " Bright ").unwrap();
    assert!(!file.exists() && fx_preset::name_of(&fx_preset::read_file(&moved), None) == "Bright");
    let unnamed = zonus_box::json::parse(r#"{"format": "zonus-fx-chain", "version": 3}"#).unwrap();
    assert_eq!(
        preset_file::name_of(&unnamed, Some(Path::new("/x/My Chain.fxchain"))),
        "My Chain"
    );
    let long = fx_preset::file_for(dir.path(), &"a".repeat(130));
    assert!(long.to_string_lossy().ends_with("aaa.fxchain"));
    assert_eq!(long.file_stem().unwrap().len(), 120);
}

/// "comp": one "ratio" parameter; its factory bank has "Punch" (ratio 8).
#[derive(Debug)]
struct Fake;
struct FakeComp(f32);

impl DeviceCatalog for Fake {
    fn instantiate(&self, id: &str) -> Option<Box<dyn DeviceInstance>> {
        (id == "comp").then(|| Box::new(FakeComp(4.0)) as Box<dyn DeviceInstance>)
    }
    fn preset_values(&self, id: &str, preset: &str, user: bool) -> Option<BTreeMap<String, f32>> {
        (id == "comp" && preset == "Punch" && !user)
            .then(|| [("ratio".to_string(), 8.0)].into_iter().collect())
    }
}

impl DeviceInstance for FakeComp {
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

#[derive(Debug)]
struct Running;
impl DeviceRuntime for Running {
    fn running_state(&self, _: &BoxData) -> Option<RunningState> {
        None
    }
    fn whole_state(&self, _: &BoxData) -> Option<RunningState> {
        None
    }
    fn running(&self, b: &BoxData) -> Option<bool> {
        Some(b.get(key::DEVICE_ID).to_text() != "comp")
    }
}

#[test]
fn a_device_preset_goes_into_the_right_device_in_one_step() {
    let mut p = Project::new();
    p.set_device_catalog(Some(Box::new(Fake)));
    p.set_device_runtime(Some(Box::new(Running)));
    let t = p.add_track("T", Uuid::nil());
    let a = p.add_effect(t, "comp");
    let b = p.add_effect(t, "comp");
    assert_eq!(
        p.preset_target_for(t, "comp", &[]),
        a,
        "the first in chain order"
    );
    assert_eq!(
        p.preset_target_for(t, "comp", &[b, a]),
        a,
        "the most recently opened editor"
    );
    assert!(p.load_preset_into(b, "Punch", false));
    let bb = p.graph().get_box(b).unwrap();
    assert!(
        bb.get(&schema::param_key("ratio")).to_double() == 8.0
            && bb.get(key::PRESET_NAME).to_text() == "Punch"
    );
    assert!(!p.load_preset_into(b, "Nope", false) && !p.load_preset_into(b, "Punch", true));
    p.undo();
    assert_eq!(
        p.graph()
            .get_box(b)
            .unwrap()
            .get(&schema::param_key("ratio"))
            .to_double(),
        4.0,
        "one step"
    );

    let c = p.add_effect_with_preset_at(
        t,
        "comp",
        "Punch",
        false,
        Uuid::nil(),
        FxPlacement::SerialAfter,
        Uuid::nil(),
    );
    let cb = p.graph().get_box(c).unwrap();
    assert!(
        cb.get(&schema::param_key("ratio")).to_double() == 8.0
            && cb.get(key::PRESET_NAME).to_text() == "Punch",
        "born with its values"
    );
    assert!(
        p.add_effect_with_preset_at(
            t,
            "comp",
            "Nope",
            false,
            Uuid::nil(),
            FxPlacement::SerialAfter,
            Uuid::nil()
        )
        .is_nil()
    );
}

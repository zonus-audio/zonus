//! Built-in devices through a `DeviceCatalog`, chains and duplicating a track: the model's side of
//! `Tests_FxBoxBacked`, `Tests_DuplicateTrack` and the chain blocks of `Tests_FxPresets`, against a
//! small fake catalog. (The oracle checks the same paths against C++ with every real device.)

use zonus_box::{Uuid, Value};
use zonus_model::devices::{DeviceCatalog, DeviceInstance};
use zonus_model::plugin::PluginRef;
use zonus_model::project::{FxPlacement, Project};
use zonus_model::schema::{self, key};

/// "gain" (one parameter, snapped to 0.5 steps) and "wide" (a 6-channel default output).
#[derive(Debug)]
pub(crate) struct Fake;

struct FakeDevice {
    gain: f32,
    width: i32,
}

impl DeviceCatalog for Fake {
    fn instantiate(&self, id: &str) -> Option<Box<dyn DeviceInstance>> {
        match id {
            "gain" => Some(Box::new(FakeDevice {
                gain: 1.0,
                width: 2,
            })),
            "wide" => Some(Box::new(FakeDevice {
                gain: 1.0,
                width: 6,
            })),
            _ => None,
        }
    }
}

impl DeviceInstance for FakeDevice {
    fn params(&self) -> Vec<(String, f64)> {
        vec![("gain".into(), f64::from(self.gain))]
    }
    fn set_state(&mut self, state: &[u8]) {
        if let Some(&b) = state.first() {
            self.gain = f32::from(b) / 2.0;
        }
    }
    fn set_param(&mut self, id: &str, value: f32) {
        if id == "gain" {
            self.gain = (value * 2.0).round() / 2.0;
        }
    }
    fn state_beyond_params(&self) -> Option<Vec<u8>> {
        None
    }
    fn default_output_width(&self) -> i32 {
        self.width
    }
}

pub(crate) fn project() -> Project {
    let mut p = Project::new();
    p.set_device_catalog(Some(Box::new(Fake)));
    p
}

fn param(p: &Project, d: Uuid) -> f64 {
    p.graph()
        .get_box(d)
        .unwrap()
        .get(&schema::param_key("gain"))
        .to_double()
}

#[test]
fn no_catalog_no_built_in_devices() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    assert!(p.add_effect(t, "gain").is_nil());
    let mut q = project();
    let t = q.add_track("T", Uuid::nil());
    assert!(q.add_effect(t, "nosuch").is_nil());
}

#[test]
fn an_insert_is_seeded_from_the_device_and_widens_its_track() {
    let mut p = project();
    let t = p.add_track("T", Uuid::nil());
    let g = p.add_effect(t, "gain");
    let b = p.graph().get_box(g).unwrap();
    assert!(
        b.get(key::DEVICE_ID).to_text() == "gain"
            && param(&p, g) == 1.0
            && b.get(key::MIX).to_double() == 1.0
    );
    let w = p.add_effect_at(t, "wide", g, FxPlacement::Parallel, Uuid::nil());
    assert_eq!(
        p.graph()
            .get_box(w)
            .unwrap()
            .get(key::CHANNEL_COUNT)
            .to_int(),
        -1,
        "the whole track"
    );
    assert_eq!(
        p.graph().get_box(t).unwrap().get(key::CHANNELS).to_int(),
        6,
        "widened"
    );
    p.undo();
    assert!(
        p.graph().get_box(t).unwrap().get(key::CHANNELS).is_void(),
        "one step: back to never widened (undo leaves the key void, as in C++)"
    );
    let pasted = p.add_effect_with_state(t, "gain", &[5], 0.5);
    assert!(
        param(&p, pasted) == 2.5
            && p.graph().get_box(pasted).unwrap().get(key::MIX).to_double() == 0.5
    );
}

#[test]
fn a_chain_round_trips_through_its_value() {
    let mut p = project();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let plug = p.add_plugin_effect(a, &PluginRef::new("vst3", "x", "X"));
    p.set_effect_bypassed(plug, true);
    p.set_fx_chain_bypassed(a, true);
    // A chain carrying a built-in device by its parameters, snapped by the device on the way in.
    let chain = zonus_box::json::parse(
        r#"{"format": "zonus-fx-chain", "version": 3, "trees": [{"devices": [ {"device": "gain", "params": {"gain": 1.3}, "mix": 0.25}, {"device": "gone", "params": {"q": 2}} ],
            "tree": {"k": 1, "c": [ {"k": 0, "d": 1}, {"k": 0, "d": 0} ]}}]}"#,
    )
    .unwrap();
    assert!(p.apply_fx_chain(b, &chain));
    let fx = p.effect_ids(b);
    assert!(
        fx.len() == 2 && param(&p, fx[0]) == 1.5,
        "snapped to the device's step"
    );
    let missing = p.graph().get_box(fx[1]).unwrap();
    assert!(
        missing.get(key::DEVICE_ID).to_text() == "gone"
            && missing.get(&schema::param_key("q")).to_int() == 2,
        "kept as carried"
    );
    let layout = p
        .graph()
        .get_box(p.fx_tree_ids(b)[0])
        .unwrap()
        .get(key::FX_TREE);
    assert_eq!(
        layout.get("c").as_array().unwrap()[0].get("d").to_text(),
        zonus_box::uuid_to_string(fx[1])
    );

    let v = p.fx_chain_to_value(a, "mine", &["t".into()]);
    assert!(v.get("chainBypass").to_bool() && v.get("trees").as_array().unwrap().len() == 1);
    assert!(p.append_fx_chain(b, &v));
    assert_eq!(p.effect_ids(b).len(), 3, "appended after what B had");
    assert!(!p.apply_fx_chain(b, &Value::from("not a chain")));
}

#[test]
fn a_duplicate_owns_its_children() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    let g = p.add_effect(t, "gain");
    let copy = p.duplicate_track(t);
    assert_eq!(p.track_name(copy), "Gtr copy");
    assert_eq!(p.tracks(), [t, copy], "right after the original");
    let theirs = p.effect_ids(copy);
    assert!(theirs.len() == 1 && theirs[0] != g, "its own device");
    let layout = p
        .graph()
        .get_box(p.fx_tree_ids(copy)[0])
        .unwrap()
        .get(key::FX_TREE);
    assert_eq!(
        layout.get("c").as_array().unwrap()[0].get("d").to_text(),
        zonus_box::uuid_to_string(theirs[0]),
        "its layout names its own device"
    );
    p.remove_effect(copy, theirs[0]);
    assert_eq!(p.effect_ids(t), [g], "the original keeps its own");
    p.ensure_master_track();
    assert!(p.duplicate_track(p.master_track().unwrap()).is_nil());
}

/// The box layout as a list of top-level box ids (all serial here).
fn slots(p: &Project, track: Uuid) -> Vec<String> {
    let tree = p
        .graph()
        .get_box(p.fx_tree_ids(track)[0])
        .unwrap()
        .get(key::FX_TREE);
    tree.get("c")
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(|c| c.get("d").to_text())
        .collect()
}

fn ids(list: &[Uuid]) -> Vec<String> {
    list.iter().map(|u| zonus_box::uuid_to_string(*u)).collect()
}

#[test]
fn a_layout_names_every_device_before_it_is_edited() {
    // `Tests_FxLayoutRepair`: a chain without a tree, and a project saved with an empty layout.
    let mut p = project();
    let t = p.add_track("A", Uuid::nil());
    let chain = zonus_box::json::parse(
        r#"{"format": "zonus-fx-chain", "version": 3, "trees": [{"devices": [ {"device": "gain"}, {"device": "wide"} ]}]}"#,
    )
    .unwrap();
    assert!(p.apply_fx_chain(t, &chain));
    let fx = p.effect_ids(t);
    assert_eq!(slots(&p, t), ids(&fx), "all serial, in the chain's order");
    let c = p.add_effect(t, "gain");
    assert_eq!(
        slots(&p, t),
        ids(&[fx[0], fx[1], c]),
        "an effect added at the end is at the end"
    );

    let mut q = project();
    let t = q.add_track("A", Uuid::nil());
    let (g, d) = (q.add_effect(t, "gain"), q.add_effect(t, "wide"));
    let tree = q.fx_tree_ids(t)[0];
    q.graph_mut().set(
        tree,
        key::FX_TREE,
        zonus_box::json::parse(r#"{"k": 1, "c": []}"#).unwrap(),
    );
    let c = q.add_effect(t, "gain");
    assert_eq!(
        slots(&q, t),
        ids(&[g, d, c]),
        "a stale layout is completed first"
    );
    q.move_effect_serial_after(t, g, d);
    assert_eq!(
        slots(&q, t),
        ids(&[d, g, c]),
        "a move anchored on a left-out device happens"
    );
    q.remove_effect(t, c);
    assert_eq!(
        slots(&q, t),
        ids(&[d, g]),
        "a removal leaves the rest named"
    );
}

#[test]
fn a_vca_takes_no_chain() {
    let mut p = project();
    let v = p.add_vca_track("V");
    let chain = zonus_box::json::parse(
        r#"{"format": "zonus-fx-chain", "version": 3, "trees": [{"devices": [ {"device": "gain"} ]}]}"#,
    )
    .unwrap();
    assert!(!p.apply_fx_chain(v, &chain) && !p.append_fx_chain(v, &chain));
    assert!(p.fx_tree_ids(v).is_empty(), "and gets no tree");
}

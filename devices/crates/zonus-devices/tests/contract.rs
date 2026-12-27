/// Holds the published native CLAP and SDK contracts to a recorded snapshot.
#[test]
fn native_device_contract() {
    use std::fmt::Write as _;
    use zonus_device_sdk::{State, plugin_id};

    let lib = crate::bundles::rust_bundle();
    let mut defs = zonus_devices::DEVICES.to_vec();
    defs.sort_by_key(|def| def.id);
    let mut expected_ids: Vec<_> = defs.iter().map(|def| plugin_id(def.id)).collect();
    expected_ids.sort();
    let mut found = lib.plugin_ids();
    found.sort();
    assert_eq!(found, expected_ids);
    assert_eq!(found.len(), 50);

    let mut out = String::new();
    for def in defs {
        let id = plugin_id(def.id);
        let mut instance = lib.create(&id).unwrap();
        let blob = instance.save_state();
        let state = State::from_bytes(&blob).unwrap();
        assert_eq!(state.device, def.id);
        assert!(instance.load_state(&blob), "{id}");
        assert_eq!(State::from_bytes(&instance.save_state()).unwrap(), state);
        writeln!(
            out,
            "{} {} state-v{}",
            def.id,
            id,
            zonus_device_sdk::STATE_VERSION
        )
        .unwrap();
        writeln!(out, "  extra {:?}", state.extra).unwrap();
        assert_eq!(state.parameters.len(), def.params.len());

        let params = instance.params();
        assert_eq!(params.len(), def.params.len(), "{id}");
        for (param, spec) in params.iter().zip(def.params) {
            assert_eq!(param.key.as_deref(), Some(spec.key), "{id}");
            let (key, saved) = (spec.key, state.value(spec.key).unwrap());
            writeln!(
                out,
                "  {key} id={} range={:?}..{:?} step={:?} skew={:?} default={:?} saved={saved:?} flags={:#x} labels={:?}",
                param.id, param.min, param.max, spec.step, spec.skew(), param.default, param.flags, spec.labels,
            )
            .unwrap();
        }
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/package-split/native.txt"
    );
    // A change meant to be: record it, and read its difference before keeping it.
    if std::env::var_os("ZONUS_CAPTURE_CONTRACT").is_some() {
        std::fs::write(path, &out).unwrap();
    }
    let expected = std::fs::read_to_string(path).unwrap();
    for (actual, expected) in out.lines().zip(expected.lines()) {
        assert_eq!(actual, expected);
    }
    assert_eq!(out.lines().count(), expected.lines().count());
}

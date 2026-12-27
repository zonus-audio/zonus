//! A REAPER FX entry found among the scanned plug-ins by the identity its format writes.

use std::path::PathBuf;

use zonus_app_core::reaper_fx::find;
use zonus_model::import::session::{FxFormat, ImportedFx};
use zonus_plugin_api::{Format, PluginDescriptor};

fn fx(format: FxFormat, key: &str) -> ImportedFx {
    ImportedFx {
        format,
        name: String::new(),
        display_name: String::new(),
        key: key.into(),
        bypassed: false,
        chunk: String::new(),
    }
}

fn plugin(format: Format, id: &str, path: &str) -> PluginDescriptor {
    PluginDescriptor {
        format,
        id: id.into(),
        name: id.into(),
        vendor: String::new(),
        version: String::new(),
        features: Vec::new(),
        description: String::new(),
        path: PathBuf::from(path),
    }
}

#[test]
fn each_format_is_found_by_its_own_identity_and_a_vst2_never() {
    let known = vec![
        plugin(
            Format::Vst3,
            "2046504473616C633172666400000000",
            "/V/Dragonfly.vst3",
        ),
        plugin(
            Format::Au,
            "aumu,Smpi,k331",
            "AudioUnit:Synths/aumu,Smpi,k331",
        ),
        plugin(Format::Clap, "com.u-he.Zebra2", "/C/Zebra2.clap"),
        plugin(
            Format::Jsfx,
            "/Users/x/Library/Application Support/REAPER/Effects/analysis/loudness_meter",
            "/Users/x/Library/Application Support/REAPER/Effects/analysis/loudness_meter",
        ),
    ];
    let id = |f: &ImportedFx| find(f, &known).map(|d| d.id.clone());
    // The class id's case is not part of it.
    assert_eq!(
        id(&fx(FxFormat::Vst3, "2046504473616c633172666400000000")).as_deref(),
        Some("2046504473616C633172666400000000")
    );
    assert_eq!(
        id(&fx(FxFormat::Au, "aumu,Smpi,k331")).as_deref(),
        Some("aumu,Smpi,k331")
    );
    assert_eq!(
        id(&fx(FxFormat::Au, "aumu,SgXT,VmbA")),
        None,
        "Surge is not here"
    );
    assert_eq!(
        id(&fx(FxFormat::Clap, "com.u-he.Zebra2")).as_deref(),
        Some("com.u-he.Zebra2")
    );
    assert!(
        id(&fx(FxFormat::Js, "analysis/loudness_meter")).is_some(),
        "by its Effects path"
    );
    assert_eq!(
        id(&fx(FxFormat::Js, "loudness_meter")),
        None,
        "not a suffix of a name"
    );
    assert_eq!(
        id(&fx(FxFormat::Vst2, "reaeq.vst.dylib")),
        None,
        "VST2 is never hosted"
    );
}

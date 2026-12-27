//! Where the corpus lives, and a fresh project with the built-in devices of the app's bundle.

use std::path::PathBuf;

use zonus_device_chain::ChainedDeviceFactory;
use zonus_engine::device_adapters::FactoryCatalog;
use zonus_model::project::Project;
use zonus_plugin_host::clap::HostTheme;

use crate::devices::IdleDevices;

/// Where the corpus and its recorded answers live: `ZONUS_ORACLE_ROOT`, else the folder
/// `zonus-oracle-corpus-4` beside the repository or beside a folder that holds it.
pub(crate) fn oracle_root() -> Option<PathBuf> {
    // An explicit root must still expose incomplete fixtures to the checks.
    std::env::var_os("ZONUS_ORACLE_ROOT")
        .map(PathBuf::from)
        .or_else(|| default_oracle_root(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))))
}

fn default_oracle_root(from: &std::path::Path) -> Option<PathBuf> {
    from.ancestors()
        .map(|d| d.join("zonus-oracle-corpus-4"))
        .find(|d| d.is_dir())
}

#[test]
fn the_default_corpus_is_optional_on_a_clean_checkout() {
    let home = std::env::temp_dir().join(format!(
        "zonus-oracle-home-{}",
        zonus_box::Uuid::new_v4().simple()
    ));
    let checkout = home.join("zonus/rs/tools/oracle");
    std::fs::create_dir_all(&checkout).unwrap();
    assert_eq!(default_oracle_root(&checkout), None);
    let corpus = home.join("zonus-oracle-corpus-4");
    std::fs::create_dir_all(&corpus).unwrap();
    assert_eq!(default_oracle_root(&checkout), Some(corpus));
    std::fs::remove_dir_all(home).unwrap();
}

/// A fresh project that knows the built-in devices. Without a bundle every device is a stand-in.
pub fn oracle_project() -> Project {
    let mut p = Project::new();
    let bundles: Vec<PathBuf> = crate::render::device_bundle().into_iter().collect();
    let factory = || {
        let chain = ChainedDeviceFactory::open(&bundles, &[], &HostTheme::default());
        assert!(chain.failures().is_empty(), "{:?}", chain.failures());
        Box::new(chain)
    };
    p.set_device_runtime(Some(Box::new(IdleDevices::new(factory()))));
    if !bundles.is_empty() {
        p.set_device_catalog(Some(Box::new(FactoryCatalog::new(factory()))));
    }
    p
}

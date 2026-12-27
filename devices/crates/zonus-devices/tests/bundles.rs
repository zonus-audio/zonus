//! The packaged Rust test bundle, or a fresh build with allocation counting.

use std::path::{Path, PathBuf};

use zonus_device_testkit::Library;

/// The Rust library, built now with the allocation guard (`rt-guard`), in a target directory of its
/// own so the shipped build is not rebuilt each time: `cargo test` builds a package's cdylib only on
/// a plain `cargo build`, so a test that loaded the file would load whatever the last build left.
/// `ZONUS_RUST_BUNDLE` holds a packaged bundle (`scripts/build-rust-bundle.sh`) to the same tests.
pub(crate) fn rust_bundle() -> Library {
    let path = rust_bundle_path();
    let open =
        || Library::open(&path).unwrap_or_else(|e| panic!("the Rust bundle did not open: {e}"));
    // The testkit's Instance can outlive the Library that created it. Keep the
    // shared object mapped until the test process exits, including on Linux.
    static KEEP_LOADED: std::sync::Once = std::sync::Once::new();
    KEEP_LOADED.call_once(|| std::mem::forget(open()));
    open()
}

/// The file [`rust_bundle`] opens (`ZONUS_RUST_BUNDLE`, else the library built with the allocation
/// guard, built here first when it has not been in this process): for a test that reads what the
/// library's own CLAP factory reports beyond what the testkit asks.
pub(crate) fn rust_bundle_path() -> PathBuf {
    if let Some(path) = std::env::var_os("ZONUS_RUST_BUNDLE") {
        return PathBuf::from(path);
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target = manifest.join("../../target/rt-guard");
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    static BUILT: std::sync::Once = std::sync::Once::new();
    BUILT.call_once(|| {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut cmd = std::process::Command::new(cargo);
        cmd.args(["build", "-p", "zonus-devices", "--features", "rt-guard"])
            .arg("--manifest-path")
            .arg(manifest.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target);
        if profile == "release" {
            cmd.arg("--release");
        }
        assert!(
            cmd.status().expect("cargo runs").success(),
            "the Rust bundle did not build"
        );
    });
    let name = format!(
        "{}zonus_devices.{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_EXTENSION
    );
    target.join(profile).join(name)
}

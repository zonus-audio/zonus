//! The native bundle, optional devices and hosted plug-ins. The first bundle to offer
//! a native device ID supplies it.

mod compatibility;
mod device_files;

pub use device_files::load_device_file;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::{PluginDescriptor, PluginError, PluginInstance, PluginRef, PluginResult};
use zonus_plugin_host::clap::{ClapLibrary, HostTheme};
use zonus_plugin_host::devices::BundleDeviceFactory;
use zonus_plugin_host::formats;

/// The Rust devices' bundle file name.
pub const RUST_BUNDLE_NAME: &str = "ZonusDevices.rust.clap";

pub const ZFX_BUNDLE_NAME: &str = "ZonusZfx.clap";

/// Discover the main bundle first, then the bundled or per-user Z-FX bundle.
pub fn find_bundles(exe_dir: &Path, app_data: &Path) -> Vec<PathBuf> {
    let override_path = std::env::var_os("ZONUS_RUST_DEVICES_CLAP").map(PathBuf::from);
    find_bundles_with_override(exe_dir, app_data, override_path)
}

fn find_bundles_with_override(
    exe_dir: &Path,
    app_data: &Path,
    override_path: Option<PathBuf>,
) -> Vec<PathBuf> {
    let bundled = |name| {
        [exe_dir.join(name), exe_dir.join("../PlugIns").join(name)]
            .into_iter()
            .find(|path| path.exists())
    };
    let native = override_path
        .filter(|path| path.exists())
        .or_else(|| bundled(RUST_BUNDLE_NAME));
    let zfx = bundled(ZFX_BUNDLE_NAME).or_else(|| {
        app_data
            .is_absolute()
            .then(|| app_data.join("Zonus").join("PlugIns").join(ZFX_BUNDLE_NAME))
            .filter(|path| path.exists())
    });
    [native, zfx].into_iter().flatten().collect()
}

/// The device factory over the bundles that opened, and the plug-ins a scan found.
pub struct ChainedDeviceFactory {
    factories: Vec<(PathBuf, BundleDeviceFactory)>,
    known: Vec<PluginDescriptor>,
    theme: HostTheme,
    failed: Vec<String>,
    duplicates: Vec<String>,
}

impl ChainedDeviceFactory {
    /// Opens `bundles`; one that does not open is reported (`failures`) and left out. Hosted
    /// plug-ins resolve among `known` either way. Instances get `theme` through `theme/1`, as the
    /// app wears it.
    pub fn open(bundles: &[PathBuf], known: &[PluginDescriptor], theme: &HostTheme) -> Self {
        let mut factories = Vec::new();
        let mut failed = Vec::new();
        let mut duplicates = Vec::new();
        let mut owners = BTreeMap::new();
        for bundle in bundles {
            let opened = BundleDeviceFactory::open(bundle)
                .map_err(|error| error.to_string())
                .and_then(|factory| {
                    compatibility::check(factory.library(), bundle)?;
                    Ok(factory)
                });
            match opened {
                Ok(factory) => {
                    for id in factory.device_ids() {
                        match owners.entry(id) {
                            std::collections::btree_map::Entry::Vacant(slot) => {
                                slot.insert(bundle);
                            }
                            std::collections::btree_map::Entry::Occupied(slot) => {
                                duplicates.push(format!(
                                    "Duplicate device {} in {}. Using {}.",
                                    slot.key(),
                                    bundle.display(),
                                    slot.get().display(),
                                ));
                            }
                        }
                    }
                    factories.push((bundle.clone(), factory.with_theme(theme.clone())));
                }
                Err(error) => failed.push(error),
            }
        }
        Self {
            factories,
            known: known.to_vec(),
            theme: theme.clone(),
            failed,
            duplicates,
        }
    }

    /// Why each bundle that did not open did not.
    pub fn failures(&self) -> &[String] {
        &self.failed
    }

    /// Duplicate IDs and the bundle supplying each one.
    pub fn duplicates(&self) -> &[String] {
        &self.duplicates
    }

    /// The bundles that opened, with their libraries (the devices' names are the descriptors').
    pub fn libraries(&self) -> Vec<(PathBuf, Arc<ClapLibrary>)> {
        self.factories
            .iter()
            .map(|(p, f)| (p.clone(), Arc::clone(f.library())))
            .collect()
    }

    /// The index of the bundle that makes `device_id`: the first one that has it.
    fn index_of(&self, device_id: &str) -> Option<usize> {
        self.factories
            .iter()
            .position(|(_, f)| f.device_ids().iter().any(|id| id == device_id))
    }

    /// The bundle that makes the built-in device `device_id` (the one `create` uses): the first of
    /// the chain that has it, or none when no bundle does.
    pub fn bundle_of(&self, device_id: &str) -> Option<&Path> {
        self.index_of(device_id)
            .and_then(|i| self.factories.get(i))
            .map(|(p, _)| p.as_path())
    }

    /// A hosted plug-in, found among the plug-ins of the last scan.
    fn create_hosted(&self, plugin: &PluginRef) -> PluginResult<Box<dyn PluginInstance>> {
        formats::instantiate(plugin.resolve(&self.known)?, Some(self.theme.clone()))
    }
}

impl DeviceFactory for ChainedDeviceFactory {
    fn create(&mut self, request: &DeviceRequest<'_>) -> PluginResult<Box<dyn PluginInstance>> {
        match *request {
            DeviceRequest::Native { device_id } => {
                let index = self.index_of(device_id).unwrap_or(0);
                match self.factories.get_mut(index) {
                    Some((_, f)) => f.create(request),
                    None => Err(PluginError::NotFound("no device bundle".into())),
                }
            }
            DeviceRequest::Hosted { plugin } => self.create_hosted(plugin),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bundle of this checkout's build, or the one the environment names; None when not built.
    fn built(env: &str, relative: &str) -> Option<PathBuf> {
        std::env::var_os(env)
            .map(PathBuf::from)
            .or_else(|| Some(Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)))
            .filter(|p| p.exists())
    }

    /// Checkpoint 2.12: `ChainedDeviceFactory` keeps working with one bundle — the Rust one alone,
    /// as the app ships it since the C++ bundle stopped shipping. Every device is made by it.
    #[test]
    fn the_rust_bundle_alone_makes_every_device() {
        let Some(rust) = built(
            "ZONUS_RUST_DEVICES_CLAP",
            "../../../devices/build-rust/ZonusDevices.clap",
        ) else {
            eprintln!("skipped: the Rust device bundle is not built");
            return;
        };
        let ids = BundleDeviceFactory::open(&rust).unwrap().device_ids();
        assert_eq!(ids.len(), 50);
        let mut chain =
            ChainedDeviceFactory::open(std::slice::from_ref(&rust), &[], &HostTheme::default());
        assert_eq!(chain.libraries().len(), 1);
        assert!(chain.failures().is_empty());
        let mut alone = BundleDeviceFactory::open(&rust).unwrap();
        for id in &ids {
            assert_eq!(
                chain.bundle_of(id),
                Some(rust.as_path()),
                "{id}: not made by the Rust bundle alone"
            );
            let made = |f: &mut dyn DeviceFactory| {
                let mut device = f
                    .create(&DeviceRequest::Native { device_id: id })
                    .unwrap_or_else(|e| panic!("{id}: {e}"));
                device.zonus().map_or(0, |z| z.factory_presets().len())
            };
            assert_eq!(
                made(&mut chain),
                made(&mut alone),
                "{id}: the chain and the bundle alone disagree"
            );
        }
    }

    #[test]
    fn discovery_prefers_the_installed_native_bundle_unless_the_override_exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("zonus-discovery-{}-{stamp}", std::process::id()));
        let exe_dir = root.join("app");
        let app_data = root.join("app-data");
        let native = exe_dir.join(RUST_BUNDLE_NAME);
        let optional = app_data.join("Zonus").join("PlugIns").join(ZFX_BUNDLE_NAME);
        let combined = root.join("old-combined.clap");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::create_dir_all(optional.parent().unwrap()).unwrap();
        std::fs::write(&native, []).unwrap();
        std::fs::write(&optional, []).unwrap();
        assert!(
            find_bundles_with_override(&exe_dir, &app_data, Some(combined.clone()))
                .starts_with(&[native.clone(), optional.clone()])
        );
        std::fs::write(&combined, []).unwrap();
        assert!(
            find_bundles_with_override(&exe_dir, &app_data, Some(combined.clone()))
                .starts_with(&[combined, optional.clone()])
        );
        // A local app uses the Z-FX binary it was built with, even if an older copy is installed.
        let bundled_zfx = exe_dir.join(ZFX_BUNDLE_NAME);
        std::fs::write(&bundled_zfx, []).unwrap();
        assert!(
            find_bundles_with_override(&exe_dir, &app_data, None)
                .starts_with(&[native.clone(), bundled_zfx.clone()])
        );
        std::fs::remove_file(&bundled_zfx).unwrap();
        let plugins = exe_dir.join("../PlugIns");
        std::fs::create_dir(&plugins).unwrap();
        let bundled_zfx = plugins.join(ZFX_BUNDLE_NAME);
        std::fs::write(&bundled_zfx, []).unwrap();
        assert!(
            find_bundles_with_override(&exe_dir, &app_data, None)
                .starts_with(&[native.clone(), bundled_zfx.clone()])
        );
        std::fs::remove_file(&bundled_zfx).unwrap();
        std::fs::remove_file(&optional).unwrap();
        let paths = find_bundles_with_override(&exe_dir, &app_data, None);
        assert!(paths.starts_with(&[native]));
        assert!(!paths.contains(&optional));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires packaged native, Z-FX and version-1 Z-FX CLAPs"]
    fn optional_bundles_keep_the_first_owner_and_one_of_an_old_version_is_refused() {
        let path = |name| PathBuf::from(std::env::var_os(name).expect(name));
        let native = path("ZONUS_RUST_DEVICES_CLAP");
        let optional = path("ZONUS_TEST_ZFX_BUNDLE");
        let old = path("ZONUS_TEST_OLD_ZFX_BUNDLE");
        let ids = ["zfxamp", "zfxcab", "zfxchorus", "zfxdrive", "zfxflanger"];
        let theme = HostTheme::default();

        let chain = ChainedDeviceFactory::open(&[native.clone(), optional.clone()], &[], &theme);
        assert!(chain.failures().is_empty(), "{:?}", chain.failures());
        assert!(chain.duplicates().is_empty());
        assert_eq!(chain.bundle_of("gain"), Some(native.as_path()));
        for id in ids {
            assert_eq!(chain.bundle_of(id), Some(optional.as_path()));
        }

        // The same package given twice: the first one supplies every device, the rest is reported.
        let chain = ChainedDeviceFactory::open(&[optional.clone(), optional.clone()], &[], &theme);
        assert!(chain.failures().is_empty(), "{:?}", chain.failures());
        assert_eq!(chain.duplicates().len(), ids.len());
        for id in ids {
            assert!(
                chain
                    .duplicates()
                    .iter()
                    .any(|message| message.contains(&format!("Duplicate device {id} ")))
            );
        }

        let mut chain = ChainedDeviceFactory::open(&[native.clone(), old], &[], &theme);
        assert_eq!(chain.libraries().len(), 1);
        assert_eq!(chain.failures().len(), 1);
        let reason = &chain.failures()[0];
        assert!(
            reason.contains("uses Zonus extensions version 1"),
            "{reason}"
        );
        assert!(reason.contains("needs version 2"), "{reason}");
        assert!(chain.bundle_of("zfxdrive").is_none());
        assert!(
            chain
                .create(&DeviceRequest::Native { device_id: "gain" })
                .is_ok()
        );
    }

    #[test]
    fn without_a_bundle_no_built_in_is_made_and_a_bad_bundle_is_reported() {
        let mut none = ChainedDeviceFactory::open(&[], &[], &HostTheme::default());
        assert!(none.libraries().is_empty() && none.failures().is_empty());
        assert!(
            none.create(&DeviceRequest::Native { device_id: "gain" })
                .is_err()
        );
        assert!(
            none.create(&DeviceRequest::Hosted {
                plugin: &PluginRef {
                    format: zonus_plugin_api::Format::Lv2,
                    id: "urn:nothing".into(),
                    name: "Nothing".into(),
                    vendor: String::new(),
                    version: String::new(),
                }
            })
            .is_err(),
            "a plug-in no scan found is not made"
        );
        let bad = ChainedDeviceFactory::open(
            &[PathBuf::from("/nonexistent/ZonusDevices.clap")],
            &[],
            &HostTheme::default(),
        );
        assert_eq!(bad.failures().len(), 1);
    }
}

use std::ffi::{CStr, c_char};
use std::path::Path;

use zonus_plugin_host::clap::ClapLibrary;

use crate::ZFX_BUNDLE_NAME;

const FACTORY_ID: &CStr = c"eu.zonus.bundle-compatibility/1";
/// Version 2 brought the device state of `docs/project-format.md`. A bundle of version 1 would refuse
/// every state this version saves, so it is not opened.
const EXTENSION_VERSION: u32 = 2;

#[repr(C)]
struct BundleCompatibility {
    required_extension_version: u32,
    bundle_id: Option<extern "C" fn() -> *const c_char>,
    bundle_version: Option<extern "C" fn() -> *const c_char>,
}

pub(super) fn check(library: &ClapLibrary, path: &Path) -> Result<(), String> {
    let named_zfx = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(ZFX_BUNDLE_NAME));
    let factory = library.factory(FACTORY_ID).cast::<BundleCompatibility>();
    // SAFETY: this factory ID identifies the v1 C layout. The library remains loaded
    // while we read its immutable metadata and call its accessors.
    let Some(metadata) = (unsafe { factory.as_ref() }) else {
        return if named_zfx {
            Err(format!(
                "{} does not declare its Zonus extension version. Zonus supports version {EXTENSION_VERSION}.",
                path.display(),
            ))
        } else {
            Ok(())
        };
    };
    let id = metadata.bundle_id.map_or(std::ptr::null(), |read| read());
    let version = metadata
        .bundle_version
        .map_or(std::ptr::null(), |read| read());
    if id.is_null() || version.is_null() {
        return Err(format!(
            "{} has incomplete bundle compatibility metadata.",
            path.display()
        ));
    }
    // SAFETY: the v1 getters return NUL-terminated strings owned by the loaded library.
    let (id, version) = unsafe { (CStr::from_ptr(id), CStr::from_ptr(version)) };
    if named_zfx && id != c"eu.zonus.zfx" {
        return Err(format!(
            "{} does not identify itself as the Z-FX bundle.",
            path.display()
        ));
    }
    check_version(path, version, metadata.required_extension_version)
}

fn check_version(path: &Path, version: &CStr, required: u32) -> Result<(), String> {
    if required == EXTENSION_VERSION {
        return Ok(());
    }
    let remedy = if required < EXTENSION_VERSION {
        "Install a newer version of the package."
    } else {
        "Update Zonus."
    };
    Err(format!(
        "{} (bundle {}) uses Zonus extensions version {required}. This version of Zonus needs version {EXTENSION_VERSION}. {remedy}",
        path.display(),
        version.to_string_lossy(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_mismatch_names_both_versions_and_the_bundle() {
        let path = Path::new("ZonusZfx.clap");
        assert!(check_version(path, c"0.2.0", 2).is_ok());
        for (required, remedy) in [(1, "newer version of the package"), (3, "Update Zonus")] {
            let error = check_version(path, c"0.1.0", required).unwrap_err();
            assert!(error.contains("ZonusZfx.clap (bundle 0.1.0)"), "{error}");
            assert!(error.contains(&format!("uses Zonus extensions version {required}")));
            assert!(error.contains("needs version 2"), "{error}");
            assert!(error.contains(remedy), "{error}");
        }
    }
}

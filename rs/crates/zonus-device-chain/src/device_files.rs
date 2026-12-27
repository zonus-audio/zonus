//! A file loaded into a built-in device's state by the bundle that makes the device, through its
//! device-files factory (`devices/crates/zonus-devices/src/device_files.rs` declares the same C
//! layout).

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::sync::Arc;

use zonus_plugin_host::clap::ClapLibrary;

const FACTORY_ID: &CStr = c"eu.zonus.device-files/1";

type Write = unsafe extern "C" fn(context: *mut c_void, bytes: *const u8, len: usize);

#[repr(C)]
struct DeviceFiles {
    load: Option<
        unsafe extern "C" fn(
            device_id: *const c_char,
            path: *const c_char,
            sample_rate: f64,
            state: *const u8,
            state_len: usize,
            write: Option<Write>,
            context: *mut c_void,
        ) -> bool,
    >,
}

unsafe extern "C" fn write(context: *mut c_void, bytes: *const u8, len: usize) {
    if bytes.is_null() || context.is_null() {
        return;
    }
    // SAFETY: `load_device_file` passes its own vector as the context and holds it for the call;
    // the bundle's bytes live until this returns.
    unsafe {
        (*context.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(bytes, len));
    }
}

/// `state` of the device `device_id` with the file at `path` loaded into it, for a device running at
/// `sample_rate`; or why the bundle did not. Reads the file: message thread or a worker.
pub fn load_device_file(
    library: &Arc<ClapLibrary>,
    device_id: &str,
    path: &Path,
    sample_rate: f64,
    state: &[u8],
) -> Result<Vec<u8>, String> {
    let factory = library.factory(FACTORY_ID).cast::<DeviceFiles>();
    // SAFETY: the ID names this C layout, and the library stays loaded while it is held.
    let load = unsafe { factory.as_ref() }
        .and_then(|factory| factory.load)
        .ok_or("This device takes no file.")?;
    let text =
        |text: &str| CString::new(text).map_err(|_| "The path is not valid text.".to_owned());
    let device_id = text(device_id)?;
    let path = text(path.to_str().ok_or("The path is not valid text.")?)?;
    let mut answer = Vec::<u8>::new();
    // SAFETY: every pointer outlives the call, and `write` is given the vector it expects.
    let loaded = unsafe {
        load(
            device_id.as_ptr(),
            path.as_ptr(),
            sample_rate,
            state.as_ptr(),
            state.len(),
            Some(write),
            std::ptr::from_mut(&mut answer).cast(),
        )
    };
    if loaded {
        Ok(answer)
    } else if answer.is_empty() {
        Err("The device could not load the file.".into())
    } else {
        Err(String::from_utf8_lossy(&answer).into_owned())
    }
}

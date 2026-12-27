//! Files loaded into a device without its editor: a factory of this bundle
//! ([`FACTORY_ID`]) that reads a file with the reader the device's editor uses and answers the
//! device's state with the content in it. The host keeps that state in the project and makes the
//! device from it; nothing here touches a running instance.
//!
//! The app's side is `rs/crates/zonus-device-chain/src/device_files.rs`; the two declare the same
//! C layout. Another layout needs another ID.

use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use zonus_device_sdk::State;

use crate::irplayer;

pub const FACTORY_ID: &CStr = c"eu.zonus.device-files/1";

/// Takes the answer's bytes, once.
pub type Write = unsafe extern "C" fn(context: *mut c_void, bytes: *const u8, len: usize);

#[repr(C)]
pub struct DeviceFiles {
    /// Loads the file at `path` (UTF-8) into `state`, a saved state of the device `device_id` (its
    /// registry ID) or nothing, for a device running at `sample_rate`. Answers through `write`:
    /// the new state when it returns true, the reason as UTF-8 when false. Any thread but the
    /// audio thread.
    pub load: Option<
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

pub static FACTORY: DeviceFiles = DeviceFiles { load: Some(load) };

/// The state of the device `id` with the file at `path` loaded, from the state it has now.
pub fn load_into_state(
    id: &str,
    path: &Path,
    sample_rate: f64,
    state: &[u8],
) -> Result<Vec<u8>, String> {
    if id != irplayer::DEF.id {
        return Err("This device takes no file.".into());
    }
    if !(sample_rate.is_finite() && sample_rate > 0.0) {
        return Err("The sample rate is unknown.".into());
    }
    let impulse = irplayer::load_file(path, sample_rate)?;
    let mut state = if state.is_empty() {
        State::new(id)
    } else {
        State::from_bytes_for(id, state).map_err(|why| format!("The device's state: {why}."))?
    };
    state
        .extra
        .insert(irplayer::impulse::KEY.into(), impulse.to_value());
    Ok(state.to_bytes())
}

unsafe extern "C" fn load(
    device_id: *const c_char,
    path: *const c_char,
    sample_rate: f64,
    state: *const u8,
    state_len: usize,
    write: Option<Write>,
    context: *mut c_void,
) -> bool {
    let Some(write) = write else {
        return false;
    };
    if device_id.is_null() || path.is_null() {
        return false;
    }
    // SAFETY: the caller's strings are NUL-terminated and its state holds `state_len` bytes, all
    // for the length of this call.
    let (id, path, state) = unsafe {
        (
            CStr::from_ptr(device_id),
            CStr::from_ptr(path),
            if state.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(state, state_len)
            },
        )
    };
    // A panic may not cross into the host.
    let answer = catch_unwind(AssertUnwindSafe(|| {
        let (Ok(id), Ok(path)) = (id.to_str(), path.to_str()) else {
            return Err("The path is not valid text.".to_owned());
        };
        load_into_state(id, Path::new(path), sample_rate, state)
    }))
    .unwrap_or_else(|_| Err("The file could not be read.".into()));
    let (loaded, bytes) = match answer {
        Ok(state) => (true, state),
        Err(reason) => (false, reason.into_bytes()),
    };
    // SAFETY: `write` and its context are the caller's, and `bytes` outlives the call.
    unsafe { write(context, bytes.as_ptr(), bytes.len()) };
    loaded
}

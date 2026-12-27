//! Microtuning from an MTS-ESP master (ODDSound's protocol): when the master's library is installed,
//! FM Six registers as a client and asks it each note's frequency; without it, or with no master
//! running, the tuning is equal temperament as always.
//!
//! The library is opened at run time by its published path and its C functions
//! (`MTS_RegisterClient`, `MTS_DeregisterClient`, `MTS_HasMaster`, `MTS_GetTuningTable`, as the
//! protocol's client source names them). Not tried against a running master here: none is installed
//! on the machine this was written on.

use std::path::PathBuf;

type Void = unsafe extern "C" fn();
type HasMaster = unsafe extern "C" fn() -> bool;
type Table = unsafe extern "C" fn() -> *const f64;

pub struct Mts {
    _lib: libloading::Library,
    deregister: Void,
    has_master: HasMaster,
    table: Table,
}

fn library_path() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some("/Library/Application Support/MTS-ESP/libMTS.dylib".into())
    } else if cfg!(target_os = "windows") {
        std::env::var_os("CommonProgramFiles").map(|c| PathBuf::from(c).join("MTS-ESP/LIBMTS.dll"))
    } else {
        Some("/usr/local/lib/libMTS.so".into())
    }
}

impl Mts {
    /// Opens the master's library and registers; `None` when it is not installed or lacks a
    /// function. Allocates: call it at activation, not on the audio thread.
    pub fn connect() -> Option<Self> {
        let path = library_path()?;
        if !path.exists() {
            return None;
        }
        // SAFETY: the library is the MTS-ESP master's, loaded by its published path; each symbol is
        // looked up with the signature the protocol gives it, and the library outlives the pointers.
        unsafe {
            let lib = libloading::Library::new(&path).ok()?;
            let register: Void = *lib.get(b"MTS_RegisterClient\0").ok()?;
            let deregister: Void = *lib.get(b"MTS_DeregisterClient\0").ok()?;
            let has_master: HasMaster = *lib.get(b"MTS_HasMaster\0").ok()?;
            let table: Table = *lib.get(b"MTS_GetTuningTable\0").ok()?;
            register();
            Some(Self {
                _lib: lib,
                deregister,
                has_master,
                table,
            })
        }
    }

    /// Note `note`'s frequency as the master tunes it, while a master runs.
    pub fn frequency(&self, note: i32) -> Option<f64> {
        // SAFETY: the functions are the library's; the table is the master's 128 frequencies.
        unsafe {
            if !(self.has_master)() {
                return None;
            }
            let t = (self.table)();
            (!t.is_null()).then(|| *t.add(note.clamp(0, 127) as usize))
        }
    }
}

impl Drop for Mts {
    fn drop(&mut self) {
        // SAFETY: registered in `connect`, the library still loaded.
        unsafe { (self.deregister)() }
    }
}

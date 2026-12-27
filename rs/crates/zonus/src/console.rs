//! The terminal a Windows app writes to: the one it was started from. Built for the Windows
//! subsystem (`main.rs`), the binary has no console of its own, so `zonus devices`, `zonus play`
//! and the app's traces would print nowhere; it takes its parent's, where there is one. Started
//! from Explorer there is none, and no window opens. A handle it was given (a pipe, a file: the
//! plug-in scan's child) stays as it is.

#[cfg(windows)]
pub(crate) fn attach() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    // SAFETY: plain Win32 calls with no pointers; a failure leaves the process as it was.
    unsafe {
        let unset = |h| GetStdHandle(h).is_null();
        if unset(STD_OUTPUT_HANDLE) && unset(STD_ERROR_HANDLE) {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// A console binary everywhere else.
#[cfg(not(windows))]
pub(crate) fn attach() {}

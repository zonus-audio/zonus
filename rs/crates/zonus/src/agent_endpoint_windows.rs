//! Windows agent pipe. The randomly named, local-only pipe is published in the settings folder.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, GENERIC_WRITE,
    INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::{
    Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
    PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_SHARE_READ,
    PIPE_ACCESS_DUPLEX, ReadFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_NOWAIT,
    PIPE_REJECT_REMOTE_CLIENTS,
};

use zonus_agent_protocol::WINDOWS_ADDRESS_FILE;

use super::{PublishedFile, random_hex};

struct OwnerSecurity(PSECURITY_DESCRIPTOR);

impl OwnerSecurity {
    fn new() -> io::Result<Self> {
        // A protected DACL gives only the owner and SYSTEM access; no Everyone or inherited ACEs.
        let sddl: Vec<u16> = "D:P(A;;GA;;;OW)(A;;GA;;;SY)"
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descriptor = null_mut();
        // SAFETY: the string is NUL terminated and descriptor is a valid out parameter.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(descriptor))
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

impl Drop for OwnerSecurity {
    fn drop(&mut self) {
        // SAFETY: the conversion API allocated this descriptor with LocalAlloc.
        unsafe { LocalFree(self.0) };
    }
}

pub(super) fn private_dir(path: &Path) -> io::Result<()> {
    if let Err(e) = fs::create_dir(path)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e);
    }
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

pub(super) fn create_private_file(path: &Path) -> io::Result<File> {
    let security = OwnerSecurity::new()?;
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: path is NUL terminated and the security descriptor lives through the call.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ,
            &security.attributes(),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateFileW returned a new, owned handle.
    Ok(unsafe { File::from_raw_handle(handle) })
}

pub(super) struct Listener {
    pipe: File,
    name: Vec<u16>,
    _address: PublishedFile,
}

impl Listener {
    pub fn bind(dir: &Path) -> io::Result<Self> {
        let address = format!(r"\\.\pipe\zonus-agent-{}", random_hex()?);
        let name: Vec<u16> = address.encode_utf16().chain([0]).collect();
        let pipe = listening_pipe(&name, FILE_FLAG_FIRST_PIPE_INSTANCE)?;
        let address = PublishedFile::write(dir.join(WINDOWS_ADDRESS_FILE), &address)?;
        Ok(Self {
            pipe,
            name,
            _address: address,
        })
    }

    pub fn accept(&mut self) -> io::Result<Option<Connection>> {
        let handle = self.pipe.as_raw_handle();
        // SAFETY: this is an owned, non-overlapped pipe, which takes a null OVERLAPPED pointer.
        if unsafe { ConnectNamedPipe(handle, null_mut()) } != 0 {
            // In PIPE_NOWAIT mode this means the instance is available, not connected.
            return Ok(None);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_PIPE_CONNECTED) => {
                let next = listening_pipe(&self.name, 0)?;
                Ok(Some(Connection(std::mem::replace(&mut self.pipe, next))))
            }
            Some(ERROR_PIPE_LISTENING) => Ok(None),
            Some(ERROR_NO_DATA) => {
                // SAFETY: the pipe handle is still owned, but its previous client has gone.
                unsafe { DisconnectNamedPipe(handle) };
                Ok(None)
            }
            _ => Err(error),
        }
    }
}

fn listening_pipe(name: &[u16], flags: u32) -> io::Result<File> {
    let security = OwnerSecurity::new()?;
    // SAFETY: the name is NUL terminated and the security descriptor lives through the call.
    // Allow an active call, a connection receiving a busy reply, and the next listener.
    let pipe = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | flags,
            PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            3,
            65536,
            65536,
            0,
            &security.attributes(),
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateNamedPipeW returned a new, owned handle.
    Ok(unsafe { File::from_raw_handle(pipe) })
}

pub(super) struct Connection(File);

impl Read for Connection {
    // Not `File::read`: it reports ERROR_NO_DATA, an empty pipe whose client is still there, as the
    // end of the file, the same as a client that has gone.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut count = 0;
        // SAFETY: an owned, non-overlapped pipe, a buffer of the length given and a valid out
        // parameter.
        let ok = unsafe {
            ReadFile(
                self.0.as_raw_handle(),
                buf.as_mut_ptr(),
                u32::try_from(buf.len()).unwrap_or(u32::MAX),
                &mut count,
                null_mut(),
            )
        };
        if ok != 0 {
            return Ok(count as usize);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_NO_DATA) => Err(io::ErrorKind::WouldBlock.into()),
            Some(ERROR_BROKEN_PIPE) => Ok(0),
            _ => Err(error),
        }
    }
}

impl Write for Connection {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        // Writes go to the pipe directly. FlushFileBuffers would wait for the client to read.
        Ok(())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: the connection owns this pipe instance; the handle is live until `File` drops.
        unsafe { DisconnectNamedPipe(self.0.as_raw_handle()) };
    }
}

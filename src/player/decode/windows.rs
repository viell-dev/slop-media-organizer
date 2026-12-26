//! A pipe that libmpv finds by its name.

use std::{
    fs::File,
    io::{self, Read},
    os::windows::io::{AsRawHandle, FromRawHandle},
};

use windows::{
    Win32::{
        Foundation::{ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, WIN32_ERROR},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_BYTE, PIPE_WAIT,
        },
    },
    core::HSTRING,
};

use crate::PROGRAM;

/// How many bytes of sound can wait to be read.
const WAITING: u32 = 1 << 18;

/// The end of the pipe that is read from.
pub(super) struct Source {
    pipe: File,
    /// Whether anything has opened the other end.
    connected: bool,
}

/// The name of the other end.
pub(super) struct Sink(String);

impl Sink {
    /// The path that libmpv can open it by.
    pub(super) fn path(&self) -> String {
        self.0.clone()
    }
}

impl Drop for Sink {
    /// Open the other end and close it again if libmpv never has. The reading waits for that.
    fn drop(&mut self) {
        // If libmpv has opened it, this fails, as only one can.
        let _ = File::options().write(true).open(&self.0);
    }
}

impl Read for Source {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if !self.connected {
            connect(&self.pipe)?;
            self.connected = true;
        }
        self.pipe.read(bytes)
    }
}

/// Make a pipe. What is read from it ends once libmpv has closed it, or if it had not opened it by
/// the time that the sink is gone.
#[expect(
    unsafe_code,
    reason = "the standard library makes only pipes without a name"
)]
pub(super) fn pipe() -> io::Result<(Source, Sink)> {
    let (process, number) = (std::process::id(), fastrand::u64(..));
    let path = format!(r"\\.\pipe\{PROGRAM}-{process}-{number:016x}");
    let kind = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    // SAFETY: The name ends in NUL and lives as long as the call.
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(&path),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            kind,
            1,
            0,
            WAITING,
            0,
            None,
        )
    };
    if handle.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The handle is a new one that nothing else has. Closing it is all that a pipe needs.
    let pipe = unsafe { File::from_raw_handle(handle.0) };
    let connected = false;
    Ok((Source { pipe, connected }, Sink(path)))
}

/// Wait until something opens the other end.
#[expect(
    unsafe_code,
    reason = "the standard library makes only pipes without a name"
)]
fn connect(pipe: &File) -> io::Result<()> {
    // SAFETY: The handle is open while `pipe` is borrowed.
    let result = unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) };
    // It can be open before this, or even closed again.
    let early = [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].map(WIN32_ERROR::to_hresult);
    match result {
        Err(error) if early.contains(&error.code()) => Ok(()),
        result => Ok(result?),
    }
}

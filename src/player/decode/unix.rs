//! A pipe that libmpv finds by its number.

use std::{
    io::{self, PipeReader, PipeWriter},
    os::fd::AsRawFd,
};

/// The end of the pipe that this program keeps for libmpv to write to.
pub(super) struct Sink(PipeWriter);

impl Sink {
    /// The path that libmpv can open it by.
    pub(super) fn path(&self) -> String {
        format!("/proc/self/fd/{}", self.0.as_raw_fd())
    }
}

/// Make a pipe. What is read from it ends once libmpv has closed it and the sink is gone.
pub(super) fn pipe() -> io::Result<(PipeReader, Sink)> {
    let (reader, writer) = io::pipe()?;
    Ok((reader, Sink(writer)))
}

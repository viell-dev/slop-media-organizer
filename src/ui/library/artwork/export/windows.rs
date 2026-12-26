//! Windows takes the picture itself, so that there are no files of it.

use gtk::glib;
use windows::{
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    core::Result,
};

/// What the desktop is given.
pub type Export = RandomAccessStreamReference;

pub(super) struct Exporter;

impl Exporter {
    pub(super) const fn new() -> Self {
        Self
    }

    #[expect(clippy::unused_self, reason = "other systems need a place for a file")]
    pub(super) fn keep(&self, picture: &glib::Bytes) -> Option<Kept> {
        in_memory(picture).ok().map(Kept)
    }
}

pub(super) struct Kept(RandomAccessStreamReference);

impl Kept {
    pub(super) fn export(&self) -> Export {
        self.0.clone()
    }
}

fn in_memory(picture: &[u8]) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(picture)?;
    writer.StoreAsync()?.join()?;
    // The writer would close it otherwise.
    writer.DetachStream()?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

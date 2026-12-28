//! Use the chapters that Lofty read for the index, but only alter original frames in a save.

use lofty::{
    config::WriteOptions,
    id3::v2::{Frame as ReadFrame, Id3v2Tag, Id3v2Version},
};

use super::{Error, Frame, Result, Tag};
use crate::subtracks::{
    SongEdits,
    chapters::{Binary, Kind, id3},
};

pub(in crate::tags) fn read(tag: &Id3v2Tag) -> Option<Binary> {
    let version = tag.original_version();
    let options = WriteOptions::new();
    let mut frames = Vec::new();
    let mut tables = Vec::new();
    for frame in tag {
        match frame {
            ReadFrame::Chapter(frame) => frames.push(frame.as_bytes(version, options).ok()?),
            ReadFrame::TableOfContents(table) => {
                tables.push(table.as_bytes(version, options).ok()?);
            }
            _ => {}
        }
    }
    let frames = frames.iter().map(Vec::as_slice);
    let tables = tables.iter().map(Vec::as_slice);
    let list = id3::read(frames, tables, version == Id3v2Version::V4)?;
    Some(Binary {
        kind: Kind::Id3,
        songs: list.songs,
    })
}

impl Tag {
    pub(super) fn edit_chapters(&mut self, edits: &SongEdits) -> Result<()> {
        let bodies = |id| {
            self.frames
                .iter()
                .filter(|frame| frame.id == id)
                .map(|frame| frame.content(self))
                .collect::<Result<Vec<_>>>()
        };
        let frames = bodies(*b"CHAP")?;
        let tables = bodies(*b"CTOC")?;
        let after = id3::edit(
            frames.iter().map(Vec::as_slice),
            tables.iter().map(Vec::as_slice),
            self.v4,
            edits,
        )
        .ok_or(Error::Id3Layout)?;
        let mut changes = frames.into_iter().zip(after);
        for index in 0..self.frames.len() {
            let frame = &self.frames[index];
            if frame.id != *b"CHAP" {
                continue;
            }
            let (before, after) = changes.next().ok_or(Error::Id3Layout)?;
            if before == after {
                continue;
            }
            self.check(frame)?;
            // A grouped or otherwise transformed frame needs its extra fields as well.
            if frame.flags[1] & if self.v4 { !2 } else { !0 } != 0 {
                return Err(Error::Id3Layout);
            }
            let mut replacement = Frame::new("CHAP", after, self).ok_or(Error::Id3Layout)?;
            replacement.flags[0] = frame.flags[0];
            self.frames[index] = replacement;
        }
        Ok(())
    }
}

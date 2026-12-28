//! Use the chapters that Lofty read for the index, but only alter original frames in a save.

use lofty::id3::v2::{Frame as ReadFrame, Id3v2Tag, Id3v2Version};

use super::{Error, Frame, Result, Tag};
use crate::{
    subtracks::{
        SongEdits,
        chapters::{Binary, Kind, Write, id3},
    },
    tags::{Field, SEPARATOR, TagKind, genre},
};

pub(in crate::tags) fn read(tag: &Id3v2Tag) -> Option<Binary> {
    let mut plain = true;
    let mut frames = Vec::new();
    let mut tables = Vec::new();
    for frame in tag {
        match frame {
            ReadFrame::Chapter(frame) => {
                plain &= !frame.flags().read_only;
                frames.push(&*frame.content);
            }
            ReadFrame::TableOfContents(table) => {
                plain &= !table.flags().read_only;
                tables.push(&*table.content);
            }
            _ => {}
        }
    }
    let v4 = tag.original_version() == Id3v2Version::V4;
    let list = id3::read(frames.into_iter(), tables.into_iter(), v4)?;
    Some(Binary {
        kind: Kind::Id3,
        replaceable: plain && list.replaceable,
        songs: list.songs,
    })
}

/// Predict what the reader finds after a save that changes the version of the tag. The text of a
/// frame is a single one in `ID3v2.3`, and both versions have their own form of a genre.
pub(in crate::tags) fn converted(list: &Binary, kind: TagKind) -> Binary {
    let mut after = list.clone();
    for song in &mut after.songs.songs {
        for (field, values) in &mut song.values {
            let texts = values.iter().map(String::as_str);
            *values = match (kind, field) {
                (TagKind::Id3v23, Field::Genre) => vec![genre::joined(texts)],
                (TagKind::Id3v23, _) => vec![values.join(SEPARATOR)],
                (_, Field::Genre) => genre::separate(texts)
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                _ => continue,
            };
        }
    }
    after
}

impl Frame {
    /// Whether a new frame can replace it. The length of the content may stand in front of it.
    fn is_replaceable(&self, tag: &Tag) -> bool {
        self.flags[1] & if tag.v4 { !3 } else { !0 } == 0
    }
}

impl Tag {
    pub(super) fn write_chapters(&mut self, write: &Write) -> Result<()> {
        let list = match write {
            Write::Edit(edits) => return self.edit_chapters(edits),
            Write::Id3(list) => list,
            _ => return Err(Error::Id3Layout),
        };
        let chapter = |frame: &Frame| matches!(&frame.id, b"CHAP" | b"CTOC");
        if self.frames.iter().any(chapter) {
            for frame in self.frames.iter().filter(|frame| chapter(frame)) {
                self.check(frame)?;
                if !frame.is_replaceable(self) {
                    return Err(Error::Id3Layout);
                }
            }
            let frames = self.bodies(*b"CHAP")?;
            let tables = self.bodies(*b"CTOC")?;
            let before = id3::read(
                frames.iter().map(Vec::as_slice),
                tables.iter().map(Vec::as_slice),
                self.v4,
            )
            .ok_or(Error::Id3Layout)?;
            if !before.replaceable {
                return Err(Error::Id3Layout);
            }
            self.frames.retain(|frame| !chapter(frame));
        }
        if let Some(list) = list {
            let table = Frame::new("CTOC", list.table.clone(), self).ok_or(Error::Id3Layout)?;
            self.frames.push(table);
            for body in &list.frames {
                let frame = Frame::new("CHAP", body.clone(), self).ok_or(Error::Id3Layout)?;
                self.frames.push(frame);
            }
        }
        Ok(())
    }

    fn bodies(&self, id: [u8; 4]) -> Result<Vec<Vec<u8>>> {
        self.frames
            .iter()
            .filter(|frame| frame.id == id)
            .map(|frame| frame.content(self))
            .collect()
    }

    fn edit_chapters(&mut self, edits: &SongEdits) -> Result<()> {
        let frames = self.bodies(*b"CHAP")?;
        let tables = self.bodies(*b"CTOC")?;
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
            if !frame.is_replaceable(self) {
                return Err(Error::Id3Layout);
            }
            let mut replacement = Frame::new("CHAP", after, self).ok_or(Error::Id3Layout)?;
            replacement.flags[0] = frame.flags[0];
            self.frames[index] = replacement;
        }
        Ok(())
    }
}

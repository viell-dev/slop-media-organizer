//! Pictures in frames of their own. One that an edit leaves alone keeps its frame with every byte.

use super::{Error, Frame, Result, Tag, leading_text, utf16};
use crate::tags::pictures::{Kind, List, Picture, damaged};
use lofty::picture::MimeType;

/// A frame with the picture in it, and how much is in front of the picture.
struct Stored {
    picture: Picture,
    content: Vec<u8>,
    start: usize,
    frame: Option<Frame>,
}

impl Frame {
    /// The picture that the frame holds, and where that starts in its content. There is none if the
    /// frame is encrypted or cannot be read.
    fn picture(&self, tag: &Tag) -> Option<(Picture, Vec<u8>, usize)> {
        if self.id != *b"APIC" {
            return None;
        }
        let content = self.decompressed(tag)?;
        let (&encoding, rest) = content.split_first()?;
        let end = rest.iter().position(|&byte| byte == 0)?;
        let mime: String = rest[..end].iter().copied().map(char::from).collect();
        let mime = (!mime.is_empty()).then(|| MimeType::from_str(&mime));
        let (&kind, rest) = rest[end + 1..].split_first()?;
        let end = if matches!(encoding, 1 | 2) {
            let mut units = rest.as_chunks::<2>().0.iter();
            2 * units.position(|unit| *unit == [0, 0])? + 2
        } else {
            rest.iter().position(|&byte| byte == 0)? + 1
        };
        let (description, bytes) = rest.split_at(end);
        let description = leading_text(encoding, description)?;
        let damaged = damaged(encoding, &description, bytes);
        let is_damaged = damaged.is_some();
        let (description, bytes) = damaged.unwrap_or((description, bytes));
        let kind = Kind::of_code(kind);
        let mime = mime.as_ref().map(MimeType::as_str);
        let mut picture = Picture::new(kind, &description, mime, bytes);
        picture.is_damaged = is_damaged;
        let start = content.len() - bytes.len();
        Some((picture, content, start))
    }

    /// When Windows changes any other tag of the file, it puts a description in UTF-8, or in Latin-1
    /// with more than ASCII, in front of the picture, which no program can show then.
    fn of_picture(picture: &Picture, bytes: &[u8], tag: &Tag) -> Option<Self> {
        let description = format!("{}\0", picture.description);
        let (encoding, description) = if description.is_ascii() {
            (0, description.into_bytes())
        } else {
            (1, utf16(&description))
        };
        let mime = picture.mime().chars().map(|c| u8::try_from(c).ok());
        let mut body = vec![encoding];
        body.extend(mime.collect::<Option<Vec<_>>>()?);
        body.extend([0, picture.kind.code()]);
        body.extend(description);
        body.extend(bytes);
        Self::new("APIC", body, tag)
    }
}

impl Tag {
    /// Put the pictures that a list is to have in the place of those that it had.
    pub(super) fn write_pictures(&mut self, list: &List) -> Result<()> {
        let mut stored = Vec::new();
        let mut frames = Vec::new();
        let mut place = None;
        for frame in std::mem::take(&mut self.frames) {
            match frame.picture(self) {
                Some((picture, content, start)) if list.before.contains(&picture) => {
                    place.get_or_insert(frames.len());
                    stored.push(Stored {
                        picture,
                        content,
                        start,
                        frame: Some(frame),
                    });
                }
                // Pictures that the app cannot read come first, as in a list without the others.
                None if frame.id == *b"APIC" => {
                    frames.push(frame);
                    place = Some(frames.len());
                }
                _ => frames.push(frame),
            }
        }
        let mut after = Vec::new();
        for picture in &list.after {
            let mut same = stored
                .iter_mut()
                .filter(|stored| stored.picture == *picture);
            if let Some(frame) = same.find_map(|stored| stored.frame.take()) {
                after.push(frame);
                continue;
            }
            let data = stored.iter();
            let data = data.map(|stored| (&stored.picture, &stored.content[stored.start..]));
            let frame = Frame::of_picture(picture, picture.data(data)?, self);
            after.push(frame.ok_or(Error::Id3Layout)?);
        }
        for frame in stored.iter().filter_map(|stored| stored.frame.as_ref()) {
            self.check(frame)?;
        }
        let place = place.unwrap_or(frames.len());
        frames.splice(place..place, after);
        self.frames = frames;
        Ok(())
    }
}

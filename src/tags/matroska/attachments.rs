//! Pictures are files attached to the segment, alongside fonts and other documents. A scan needs
//! only their labels. The names, media types and descriptions can follow the file data.

use std::io::{self, Read, Seek};

use lofty::picture::{MimeType, Picture, PictureType};

use super::{Element, MANY, MOST, MOST_ATTACHED, Matroska, binary, content, ebml, id};
use crate::tags::pictures::Kind;

impl Matroska {
    pub(super) fn attachments(
        &mut self,
        reader: &mut (impl Read + Seek),
        list: &Element,
        read_art: bool,
    ) -> io::Result<()> {
        let mut headers = MOST;
        let mut left = MOST_ATTACHED;
        let mut files = MANY;
        ebml::visit(reader, list, |reader, file| {
            if file.id != id::ATTACHED_FILE {
                return Ok(());
            }
            files = files.checked_sub(1).ok_or(io::ErrorKind::InvalidData)?;
            let mut name = String::new();
            let mut mime = String::new();
            let mut description = String::new();
            let mut data = None;
            ebml::visit(reader, file, |reader, part| {
                let field = match part.id {
                    id::FILE_NAME => &mut name,
                    id::FILE_TYPE => &mut mime,
                    id::FILE_DESCRIPTION => &mut description,
                    id::FILE_DATA => {
                        data = Some(*part);
                        return Ok(());
                    }
                    _ => return Ok(()),
                };
                let bytes = content(reader, part, headers)?;
                headers -= bytes.len() as u64;
                *field = ebml::text(&bytes);
                Ok(())
            })?;
            let image = mime
                .get(..6)
                .is_some_and(|s| s.eq_ignore_ascii_case("image/"));
            let Some(data) = data.filter(|_| image) else {
                return Ok(());
            };
            let kind = kind(&name);
            if read_art {
                let bytes = content(reader, &data, left)?;
                left -= bytes.len() as u64;
                let picture = Picture::unchecked(bytes)
                    .pic_type(kind)
                    .mime_type(MimeType::from_str(&mime))
                    .description(description);
                self.pictures.push(picture.build());
            } else {
                self.skipped_pictures
                    .push(binary::caption(kind, &description));
            }
            Ok(())
        })
    }
}

/// Matroska calls the main picture `cover`. Its small and landscape variants are separate
/// pictures. Recognize the other names that Save As suggests, also with a number for duplicates.
fn kind(name: &str) -> PictureType {
    let Some((stem, _)) = name.rsplit_once('.') else {
        return PictureType::Other;
    };
    let numbered = stem
        .rsplit_once('-')
        .filter(|(_, suffix)| suffix.parse::<u32>().is_ok_and(|number| number >= 2));
    let stem = numbered.map_or(stem, |(stem, _)| stem);
    let kind = Kind::all().find(|kind| stem.eq_ignore_ascii_case(&kind.file_name()));
    kind.map_or(PictureType::Other, |kind| PictureType::from_u8(kind.code()))
}

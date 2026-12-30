//! Pictures are files attached to the segment, alongside fonts and other documents. A scan needs
//! only their labels. The names, media types and descriptions can follow the file data.

use std::{
    collections::HashSet,
    io::{self, Read, Seek},
};

use lofty::picture::{MimeType, Picture, PictureType};

use super::{
    Element, MANY, MOST, MOST_ATTACHED, Matroska, Part, Tag, binary, content,
    ebml::{self, build, parts},
    id,
    write::element_with,
};
use crate::tags::pictures::{self, Kind, List};
use crate::tags::{Error, Result as TagResult};
use crate::{tr, tr_mark};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::tags) struct Attachment {
    pub(in crate::tags) name: String,
    pub(super) uid: u64,
}

/// What an edit needs from the headers, even when the file has no pictures yet.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::tags) struct Attached {
    pub(in crate::tags) webm: bool,
    pub(in crate::tags) pictures: Vec<Attachment>,
    others: Vec<Attachment>,
    links: Vec<u64>,
    pub(super) targets: Vec<Vec<u64>>,
    ambiguous: bool,
}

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
            let mut uid = None;
            ebml::visit(reader, file, |reader, part| {
                let field = match part.id {
                    id::FILE_NAME => &mut name,
                    id::FILE_TYPE => &mut mime,
                    id::FILE_DESCRIPTION => &mut description,
                    id::FILE_UID => {
                        self.attached.ambiguous |= uid.is_some();
                        let bytes = content(reader, part, 8)?;
                        uid = Some(bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b)));
                        return Ok(());
                    }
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
            let file = Attachment {
                name,
                uid: uid.unwrap_or_default(),
            };
            let Some(data) = data.filter(|_| image) else {
                self.attached.others.push(file);
                return Ok(());
            };
            let kind = kind(&file.name);
            self.attached.pictures.push(file);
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

impl Matroska {
    /// Older files can refer to an attachment from a track, for example to name a font.
    pub(super) fn links(
        &mut self,
        reader: &mut (impl Read + Seek),
        tracks: &Element,
    ) -> io::Result<()> {
        ebml::visit(reader, tracks, |reader, track| {
            if track.id != id::TRACK {
                return Ok(());
            }
            ebml::visit(reader, track, |reader, part| {
                if part.id == id::ATTACHMENT_LINK {
                    let bytes = content(reader, part, 8)?;
                    self.attached
                        .links
                        .push(bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b)));
                }
                Ok(())
            })
        })
    }
}

/// What a save removes. A replacement keeps the same UID.
fn removed(list: &List) -> HashSet<u64> {
    let ids = |pictures: &[pictures::Picture]| {
        pictures
            .iter()
            .filter_map(|picture| picture.attachment.as_ref().map(|file| file.uid))
            .collect::<HashSet<_>>()
    };
    let mut gone = ids(&list.before);
    let stays = ids(&list.after);
    gone.retain(|uid| !stays.contains(uid));
    gone
}

pub(in crate::tags) const WEBM: &str = tr_mark!(
    "The WebM guidelines do not support attachments. You can only remove pictures from WebM files"
);

impl Attached {
    pub(super) fn is_empty(&self) -> bool {
        !self.webm && self.pictures.is_empty() && self.others.is_empty() && self.links.is_empty()
    }

    /// Plan file names and UIDs once, so the final read can check both as well as the pictures.
    pub(in crate::tags) fn prepare(&self, list: &mut List) -> Result<(), &'static str> {
        if self.webm && !list.difference().1.is_empty() {
            return Err(WEBM);
        }
        let mut ids = HashSet::new();
        let mut files = self.pictures.iter().chain(&self.others);
        if self.ambiguous || files.any(|file| file.uid == 0 || !ids.insert(file.uid)) {
            return Err(tr_mark!(
                "The attached files need distinct, nonzero numbers"
            ));
        }
        // A new picture must not acquire an old link whose destination no longer exists.
        ids.extend(self.links.iter().chain(self.targets.iter().flatten()));
        let gone = removed(list);
        if self.links.iter().any(|uid| gone.contains(uid)) {
            return Err(tr_mark!(
                "A track refers to a picture that would be removed"
            ));
        }
        let mut names: HashSet<_> = self
            .others
            .iter()
            .map(|file| file.name.to_lowercase())
            .collect();
        let mut renames = Vec::new();
        for picture in &mut list.after {
            let Some(file) = &picture.attachment else {
                let mut uid = fastrand::u64(1..);
                while !ids.insert(uid) {
                    uid = fastrand::u64(1..);
                }
                renames.push((picture, uid, None));
                continue;
            };
            let old = list
                .before
                .iter()
                .find(|old| old.attachment == picture.attachment);
            let old = old.ok_or(tr_mark!("The attached pictures have changed"))?;
            if old.kind == picture.kind && old.encoding() == picture.encoding() {
                names.insert(file.name.to_lowercase());
                continue;
            }
            let stem = (old.kind == picture.kind).then(|| {
                file.name
                    .rsplit_once('.')
                    .map_or(&*file.name, |(stem, _)| stem)
                    .to_owned()
            });
            let uid = file.uid;
            renames.push((picture, uid, stem));
        }
        for (picture, uid, stem) in renames {
            let stem = stem.unwrap_or_else(|| picture.kind.file_name());
            let extension = picture.encoding().extension();
            let mut name = format!("{stem}.{extension}");
            let mut number = 1;
            while !names.insert(name.to_lowercase()) {
                number += 1;
                name = format!("{stem}-{number}.{extension}");
            }
            picture.attachment = Some(Attachment { name, uid });
        }
        Ok(())
    }

    /// The tags that lose all their attachment targets go as well. Zero stands for all attachments,
    /// so it does not count as one that is left.
    pub(in crate::tags) fn losses(&self, list: &List) -> Vec<String> {
        let gone = removed(list);
        let mut losses = Vec::new();
        for targets in &self.targets {
            if !targets.iter().any(|uid| gone.contains(uid)) {
                continue;
            }
            let loss = if targets.iter().all(|uid| *uid == 0 || gone.contains(uid)) {
                tr!("Tag about a removed picture")
            } else {
                tr!("Link from a tag to a removed picture")
            };
            losses.push(loss.to_owned());
        }
        losses
    }
}

impl Matroska {
    /// Rebuild only the list that changes, leaving fonts, documents and unfamiliar fields intact.
    pub(super) fn rewritten(&self, before: &[u8], list: &List) -> TagResult<Vec<u8>> {
        let files = parts(before)?;
        let mut originals = std::collections::HashMap::new();
        for file in files.iter().filter(|file| file.id == id::ATTACHED_FILE) {
            let uid = file_uid(file)?;
            originals.insert(uid, file.whole);
        }
        let mut old = std::collections::HashMap::new();
        for picture in &list.before {
            let uid = picture.attachment.as_ref().ok_or(Error::Verification)?.uid;
            old.insert(uid, picture);
        }
        let mut pictures = list.after.iter().map(|picture| {
            let uid = picture.attachment.as_ref().ok_or(Error::Verification)?.uid;
            let previous = old.get(&uid).copied();
            let raw = originals.get(&uid).copied().unwrap_or_default();
            if previous == Some(picture) {
                return Ok(std::borrow::Cow::Borrowed(raw));
            }
            let bytes = changed(raw, previous, picture)?;
            Ok::<_, Error>(std::borrow::Cow::Owned(bytes))
        });
        let mut bytes = Vec::new();
        let mut sum = false;
        for file in files {
            match file.id {
                id::CRC => sum = true,
                id::ATTACHED_FILE if old.contains_key(&file_uid(&file)?) => {
                    if let Some(picture) = pictures.next() {
                        bytes.extend_from_slice(&picture?);
                    }
                }
                _ => bytes.extend(file.whole),
            }
        }
        for picture in pictures {
            bytes.extend_from_slice(&picture?);
        }
        if list.after.is_empty()
            && self.attached.others.is_empty()
            && parts(&bytes)?.iter().all(|part| part.id == id::VOID)
        {
            return Ok(Vec::new());
        }
        if bytes.len() as u64 > MOST_ATTACHED {
            return Err(Error::MatroskaLayout(tr_mark!(
                // Translators: In “The Matroska file cannot take the tags: {reason}”.
                // “Its” refers to the file.
                "its attached files would be too large"
            )));
        }
        Ok(element_with(id::ATTACHMENTS, &bytes, sum))
    }

    /// Keep a tag as long as it still has an attachment target. Otherwise it would become a tag
    /// about the whole recording, or about the other kinds of targets alone.
    pub(super) fn remove_targets(&mut self, list: &List) -> io::Result<()> {
        let gone = removed(list);
        let mut keep = Vec::new();
        for mut tag in self.tags.drain(..) {
            if tag.retarget(&gone)? {
                keep.push(tag);
            }
        }
        self.tags = keep;
        Ok(())
    }
}

impl Tag {
    fn retarget(&mut self, gone: &HashSet<u64>) -> io::Result<bool> {
        if !self.attachments.iter().any(|uid| gone.contains(uid)) {
            return Ok(true);
        }
        self.attachments.retain(|uid| !gone.contains(uid));
        if self.attachments.iter().all(|uid| *uid == 0) {
            return Ok(false);
        }
        for bytes in &mut self.others {
            let part = &parts(bytes)?[0];
            if part.id == id::TARGETS {
                let targets = parts(part.content)?;
                let sum = targets.iter().any(|p| p.id == id::CRC);
                let mut kept = Vec::new();
                for target in targets {
                    let removed = target.id == id::TAG_ATTACHMENT_UID
                        && target.number().is_some_and(|uid| gone.contains(&uid));
                    if !removed && target.id != id::CRC {
                        kept.extend(target.whole);
                    }
                }
                *bytes = element_with(id::TARGETS, &kept, sum);
            }
        }
        Ok(true)
    }
}

fn file_uid(file: &Part<'_>) -> TagResult<u64> {
    let parts = parts(file.content)?;
    let uid = parts.iter().find(|p| p.id == id::FILE_UID);
    uid.and_then(Part::number).ok_or(Error::Verification)
}

/// Only the fields the user changed are new. In particular a description alone leaves the image,
/// media type and file name byte for byte as they were.
fn changed(
    raw: &[u8],
    old: Option<&pictures::Picture>,
    picture: &pictures::Picture,
) -> TagResult<Vec<u8>> {
    let file = picture.attachment.as_ref().ok_or(Error::Verification)?;
    let rename = old.and_then(|old| old.attachment.as_ref()) != Some(file);
    let describe = old.is_none_or(|old| old.description != picture.description);
    let replace =
        old.is_none_or(|old| old.digest() != picture.digest() || old.mime() != picture.mime());
    let mut bytes = Vec::new();
    let mut sum = false;
    if let Some(original) = parts(raw)?.first() {
        for part in parts(original.content)? {
            match part.id {
                id::CRC => sum = true,
                id::FILE_NAME if rename => {}
                id::FILE_DESCRIPTION if describe => {}
                id::FILE_TYPE | id::FILE_DATA if replace => {}
                _ => bytes.extend(part.whole),
            }
        }
    } else {
        bytes.extend(build(id::FILE_UID, &ebml::number_bytes(file.uid, 1)));
    }
    if describe && !picture.description.is_empty() {
        bytes.extend(build(id::FILE_DESCRIPTION, picture.description.as_bytes()));
    }
    if rename {
        bytes.extend(build(id::FILE_NAME, file.name.as_bytes()));
    }
    if replace {
        bytes.extend(build(id::FILE_TYPE, picture.mime().as_bytes()));
        bytes.extend(build(
            id::FILE_DATA,
            picture.bytes().ok_or(Error::Verification)?,
        ));
    }
    Ok(element_with(id::ATTACHED_FILE, &bytes, sum))
}

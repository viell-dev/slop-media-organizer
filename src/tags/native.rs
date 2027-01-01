//! The metadata that a file has, as Lofty or one of the app's own readers holds it.

use std::{borrow::Cow, collections::BTreeSet, fs::File, path::Path};

use lofty::{
    ape::{ApeItem, ApeTag},
    config::WriteOptions,
    file::FileType,
    id3::v2::{AttachedPictureFrame, Frame, Id3v2Tag, Id3v2Version},
    iff::{
        aiff::{AiffTextChunks, Comment},
        wav::RiffInfoList,
    },
    mp4::{Atom, AtomData, AtomIdent, DataType, Ilst},
    ogg::{OggPictureStorage, tag::VorbisComments},
    picture::{Picture, PictureHeader, PictureInformation},
    tag::{Accessor, ItemValue, TagExt},
};

use super::{
    Error,
    ItemContent::{Description, Value},
    Items, Result, TagKind, aac, asf, avi, binary, dsd, id3, id3v1, lyrics3,
    matroska::Matroska,
    musicians, pictures,
    plan::{Edits, Step},
    rf64,
    text::{CREDIT, FLAG, MP4_PAIRS, PICTURE, mp4_bytes, mp4_integer, role},
    tta,
};

/// How much space a FLAC file gets for later edits if it has too little, as the `flac` encoder does.
/// Its audio is after the tags, and often has 20 MB or more to be moved.
const FLAC_PADDING: u32 = 8192;

pub(super) enum Native {
    Id3(Id3v2Tag),
    Vorbis(VorbisComments),
    Mp4(Ilst),
    Asf(asf::Tag),
    Matroska(Matroska),
    Ape(ApeTag),
    Riff(RiffInfoList),
    Aiff(AiffTextChunks),
    Dsdiff(dsd::Text),
    /// What was read of it, as it can only be removed.
    Lyrics3(Items),
    Id3v1(id3v1::Tag),
}

impl Native {
    pub(super) fn kind(&self) -> TagKind {
        match self {
            Self::Id3(tag) => match tag.original_version() {
                Id3v2Version::V2 => TagKind::Id3v22,
                Id3v2Version::V3 => TagKind::Id3v23,
                Id3v2Version::V4 => TagKind::Id3v24,
            },
            Self::Riff(_) => TagKind::Riff,
            Self::Aiff(_) => TagKind::Aiff,
            Self::Dsdiff(_) => TagKind::Dsdiff,
            Self::Vorbis(tag) if tag.legacy_text => TagKind::VorbisLegacy,
            Self::Vorbis(_) => TagKind::Vorbis,
            Self::Ape(tag) if tag.was_v1 => TagKind::ApeV1,
            Self::Mp4(tag) if tag.upgraded_genre => TagKind::Mp4Gnre,
            Self::Ape(_) => TagKind::Ape,
            Self::Mp4(_) => TagKind::Mp4,
            Self::Asf(_) => TagKind::Asf,
            Self::Matroska(tag) => tag.kind(),
            Self::Lyrics3(_) => TagKind::Lyrics3,
            Self::Id3v1(_) => TagKind::Id3v1,
        }
    }

    /// Metadata that the file does not have yet.
    pub(super) fn empty(kind: TagKind) -> Self {
        match kind {
            TagKind::Id3v22 | TagKind::Id3v23 | TagKind::Id3v24 => Self::Id3(Id3v2Tag::default()),
            TagKind::VorbisLegacy | TagKind::Vorbis => Self::Vorbis(VorbisComments::default()),
            TagKind::Mp4Gnre | TagKind::Mp4 => Self::Mp4(Ilst::default()),
            TagKind::Asf => Self::Asf(asf::Tag::default()),
            TagKind::MatroskaAudio | TagKind::MatroskaVideo => Self::Matroska(Matroska::new(kind)),
            TagKind::ApeV1 | TagKind::Ape => Self::Ape(ApeTag::default()),
            TagKind::Riff => Self::Riff(RiffInfoList::default()),
            TagKind::Aiff => Self::Aiff(AiffTextChunks::default()),
            TagKind::Dsdiff => Self::Dsdiff(dsd::Text::default()),
            TagKind::Lyrics3 => Self::Lyrics3(Items::default()),
            TagKind::Id3v1 => Self::Id3v1(id3v1::Tag::new()),
        }
    }

    /// Write new texts, chapters and pictures to the metadata of a file, and give it the version of
    /// the step.
    pub(super) fn save(
        mut self,
        path: &Path,
        format: FileType,
        step: &Step,
        edits: &Edits,
    ) -> Result<()> {
        let (chapters, pictures) = (step.chapters.as_ref(), step.pictures.as_ref());
        if let Self::Asf(_) = self {
            return asf::save(path, Some(edits), pictures);
        }
        if let Self::Id3(_) = self {
            let version = if step.kind == TagKind::Id3v23 {
                id3::Version::V3
            } else {
                id3::Version::V4
            };
            let edits = edits.iter();
            let edits = edits.map(|(key, texts)| {
                let text = (!texts.is_empty()).then(|| texts.join("\0"));
                (key.clone(), text)
            });
            let edits = edits.collect();
            let content = id3::Content {
                edits: &edits,
                version,
                chapters,
                pictures,
            };
            return id3::save(path, format, &content);
        }
        if chapters.is_none() || pictures.is_some() || !edits.is_empty() {
            self.edit(edits)?;
            if let Self::Matroska(mut tag) = self {
                return tag.save_with(path, pictures);
            }
            if let Some(list) = pictures {
                self.set_pictures(list)?;
            }
            self.write(path, format)?;
        }
        if let Some(chapters) = chapters {
            super::mp4::chapters::write(path, chapters)?;
        }
        Ok(())
    }

    fn write(&self, path: &Path, format: FileType) -> Result<()> {
        let options = WriteOptions::new()
            .implicit_truncation(false)
            .lossy_text_encoding(false);
        match self {
            Self::Vorbis(tag) if format == FileType::Flac => {
                tag.save_to_path(path, options.preferred_padding(FLAC_PADDING))?;
            }
            Self::Vorbis(tag) => tag.save_to_path(path, options)?,
            Self::Mp4(tag) => tag.save_to_path(path, options)?,
            Self::Ape(tag) => {
                let mut file = File::options().read(true).write(true).open(path)?;
                // AAC and TTA keep APE tags in the same place as MPEG audio.
                let format = if matches!(format, aac::AAC | tta::TTA) {
                    FileType::Mpeg
                } else {
                    format
                };
                tag.save_to_format(&mut file, format, options)?;
            }
            Self::Riff(tag) if format == rf64::RF64 => {
                let mut bytes = Vec::new();
                tag.dump_to(&mut bytes, options)
                    .map_err(|error| Error::Write(error.into()))?;
                let file = File::options().read(true).write(true).open(path)?;
                let wave = rf64::Wave::read(&file)?;
                wave.put(&file, wave.info.as_ref(), &bytes)?;
            }
            Self::Riff(tag) => tag.save_to_path(path, options)?,
            Self::Aiff(tag) => tag.save_to_path(path, options)?,
            Self::Dsdiff(text) => text.save(path)?,
            Self::Id3v1(tag) => tag.save(path)?,
            Self::Id3(_) | Self::Asf(_) | Self::Matroska(_) | Self::Lyrics3(_) => {
                unreachable!("these have their own writers")
            }
        }
        Ok(())
    }

    /// Take the metadata out of a file, unless something would be lost that the user does not know
    /// of.
    pub(super) fn remove(
        self,
        path: &Path,
        format: FileType,
        pictures: Option<&pictures::List>,
    ) -> Result<()> {
        match self {
            Self::Ape(tag) if tag.read_only || (&tag).into_iter().any(|item| item.read_only) => {
                Err(Error::ReadOnly(TagKind::Ape))
            }
            Self::Asf(_) => asf::save(path, None, None),
            Self::Riff(_) if format == avi::AVI => avi::remove(path),
            Self::Id3(_) => id3::remove(path, format),
            Self::Lyrics3(_) => lyrics3::remove(path),
            Self::Id3v1(_) => Ok(id3v1::Tag::remove(path)?),
            Self::Matroska(mut tag) => {
                tag.clear();
                tag.save_with(path, pictures)
            }
            // Writing it without any items removes it, after the same checks as any other save.
            _ => Self::empty(self.kind()).write(path, format),
        }
    }

    /// The pictures that were read, without the damage by Windows.
    pub(super) fn pictures(&self) -> Vec<Cow<'_, Picture>> {
        match self {
            Self::Id3(tag) => id3_pictures(tag)
                .map(|frame| match damaged(frame) {
                    Some((description, bytes)) => {
                        let mut picture = Picture::unchecked(bytes.to_vec())
                            .pic_type(frame.picture.pic_type())
                            .description(description);
                        if let Some(mime) = frame.picture.mime_type() {
                            picture = picture.mime_type(mime.clone());
                        }
                        Cow::Owned(picture.build())
                    }
                    None => Cow::Borrowed(&*frame.picture),
                })
                .collect(),
            Self::Vorbis(tag) => {
                let pictures = tag.pictures().iter();
                pictures
                    .map(|(picture, _)| Cow::Borrowed(picture))
                    .collect()
            }
            Self::Mp4(tag) => {
                let data = tag.into_iter().flat_map(Atom::data);
                data.filter_map(|data| match data {
                    AtomData::Picture(picture) => Some(Cow::Borrowed(picture)),
                    _ => None,
                })
                .collect()
            }
            Self::Asf(tag) => tag.pictures.iter().map(Cow::Borrowed).collect(),
            Self::Matroska(tag) => tag.pictures().iter().map(Cow::Borrowed).collect(),
            Self::Ape(tag) => {
                let items = tag.into_iter();
                items.filter_map(ape_picture).map(Cow::Owned).collect()
            }
            Self::Riff(_) | Self::Aiff(_) | Self::Dsdiff(_) | Self::Lyrics3(_) | Self::Id3v1(_) => {
                Vec::new()
            }
        }
    }

    /// The same, as an edit has them.
    pub(super) fn listed(&self) -> Vec<pictures::Picture> {
        let pictures = self.pictures();
        let pictures = pictures.iter();
        pictures
            .enumerate()
            .map(|(index, picture)| self.describe(index, picture))
            .collect()
    }

    pub(super) fn describe(&self, index: usize, picture: &Picture) -> pictures::Picture {
        let mut result = pictures::Picture::of(picture);
        match self {
            Self::Matroska(tag) => {
                result.attachment = tag.attached.pictures.get(index).cloned();
            }
            Self::Id3(tag) => {
                let mut frames = id3_pictures(tag);
                result.is_damaged = frames.nth(index).and_then(damaged).is_some();
            }
            _ => {}
        }
        result
    }

    /// Have the pictures that a list is to have, and leave those alone that stay.
    fn set_pictures(&mut self, list: &pictures::List) -> Result<()> {
        let stored = self.listed();
        match self {
            Self::Vorbis(tag) => {
                let old = tag.remove_pictures();
                let mut left: Vec<_> = (0..old.len()).collect();
                for picture in &list.after {
                    let place = left.iter().position(|place| stored[*place] == *picture);
                    let (new, information) = if let Some(place) = place {
                        old[left.remove(place)].clone()
                    } else {
                        let bytes = old.iter().map(|(picture, _)| picture.data());
                        let new = picture.build(picture.data(stored.iter().zip(bytes))?.to_vec());
                        // One that only gets another type still has the same size.
                        let mut same = stored.iter().zip(&old);
                        let same = same.find(|(own, _)| own.digest() == picture.digest());
                        let information = same.map_or_else(
                            || PictureInformation::from_picture(&new).unwrap_or_default(),
                            |(_, (_, information))| *information,
                        );
                        (new, information)
                    };
                    tag.insert_picture(new, Some(information))
                        .map_err(|error| Error::Write(error.into()))?;
                }
            }
            Self::Mp4(tag) => {
                let old = (&*tag).into_iter().flat_map(Atom::data);
                let old = old.filter_map(|data| match data {
                    AtomData::Picture(picture) => Some(picture.clone()),
                    _ => None,
                });
                let old: Vec<_> = old.collect();
                tag.remove_pictures();
                for picture in &list.after {
                    let place = stored.iter().position(|own| own == picture);
                    tag.insert_picture(if let Some(place) = place {
                        old[place].clone()
                    } else {
                        let old = old.iter().map(Picture::data);
                        picture.build(picture.data(stored.iter().zip(old))?.to_vec())
                    });
                }
            }
            Self::Ape(tag) => {
                let old = (&*tag).into_iter();
                let old = old.filter_map(|item| Some((item.clone(), ape_picture(item)?)));
                let old: Vec<_> = old.collect();
                for (own, (item, _)) in stored.iter().zip(&old) {
                    if list.after.contains(own) {
                        continue;
                    }
                    if tag.read_only || item.read_only {
                        return Err(Error::ReadOnly(TagKind::Ape));
                    }
                    tag.remove(item.key());
                }
                for picture in &list.after {
                    if stored.contains(picture) {
                        continue;
                    }
                    let old = old.iter().map(|(_, picture)| picture.data());
                    let data = picture.data(stored.iter().zip(old))?;
                    let (key, bytes) =
                        pictures::to_ape(picture, data).ok_or(Error::Verification)?;
                    if tag.read_only {
                        return Err(Error::ReadOnly(TagKind::Ape));
                    }
                    let item = ApeItem::new(key.into(), ItemValue::Binary(bytes));
                    tag.insert(item.map_err(|error| Error::Write(error.into()))?);
                }
            }
            _ => unreachable!("these have their own ways, or no pictures"),
        }
        Ok(())
    }

    /// APE stores each type under a different key. The index puts those keys in order.
    pub(super) fn first_picture(&self) -> Option<Cow<'_, Picture>> {
        if let Self::Ape(tag) = self {
            let item = tag
                .into_iter()
                .filter(|item| super::keys::binary(super::Location::Ape, item.key()))
                .min_by(|a, b| a.key().cmp(b.key()))?;
            return ape_picture(item).map(Cow::Owned);
        }
        self.pictures().into_iter().next()
    }

    /// Native values and descriptions, including a description for each picture.
    #[cfg(test)]
    pub(super) fn items(&self) -> Items {
        self.items_with(binary::picture)
    }

    /// Edit Tag shows format and size. After a save the grid needs the same name as on a scan.
    pub(super) fn items_with(&self, describe: fn(&Picture) -> String) -> Items {
        match self {
            Self::Id3(tag) => id3_items(tag, describe),
            Self::Vorbis(tag) => {
                let items = tag
                    .items()
                    .map(|(key, value)| (key.to_ascii_uppercase(), value.to_owned(), Value));
                let pictures = tag
                    .pictures()
                    .iter()
                    .map(|(picture, _)| (PICTURE.to_owned(), describe(picture), Description));
                let skipped = tag
                    .skipped_pictures
                    .iter()
                    .map(|header| skipped_picture(PICTURE, header));
                items.chain(pictures).chain(skipped).collect()
            }
            Self::Ape(tag) => {
                let mut items = Vec::new();
                for item in tag {
                    let key = item.key();
                    if let ItemValue::Binary(bytes) = item.value() {
                        let text = ape_picture(item)
                            .as_ref()
                            .map_or_else(|| binary::data(bytes.len()), describe);
                        items.push((key, text, Description));
                    } else {
                        items.extend(
                            item.text_values()
                                .into_iter()
                                .flatten()
                                .map(|text| (key, text.to_owned(), Value)),
                        );
                    }
                }
                items.extend(tag.skipped_pictures.iter().map(|(key, name)| {
                    let caption = pictures::ape_caption(key, name);
                    (key.as_str(), caption, Description)
                }));
                items.into_iter().collect()
            }
            Self::Mp4(tag) => mp4_items(tag, describe),
            Self::Asf(tag) if !tag.pictures.is_empty() => {
                let mut pictures = tag.pictures.iter();
                tag.items
                    .entries()
                    .map(|(key, value, kind)| {
                        let picture = kind == Description && key.eq_ignore_ascii_case("WM/Picture");
                        let text = if picture {
                            pictures.next().map(describe)
                        } else {
                            None
                        };
                        (key, text.unwrap_or_else(|| value.to_owned()), kind)
                    })
                    .collect()
            }
            Self::Asf(tag) => tag.items.clone(),
            Self::Matroska(tag) => tag.items(describe),
            Self::Riff(tag) => tag.into_iter().map(|(key, text)| (key, text)).collect(),
            Self::Aiff(tag) => {
                let single = [
                    ("NAME", &tag.name),
                    ("AUTH", &tag.author),
                    ("(c) ", &tag.copyright),
                ];
                let single = single.into_iter();
                let notes = tag.annotations.iter().flatten();
                let comments = tag.comments.iter().flatten();
                single
                    .filter_map(|(key, value)| Some((key, value.as_ref()?)))
                    .chain(notes.map(|text| ("ANNO", text)))
                    .chain(comments.map(|comment| ("COMT", &comment.text)))
                    .collect()
            }
            Self::Dsdiff(text) => text.items(),
            Self::Lyrics3(items) => items.clone(),
            Self::Id3v1(tag) => tag.items(),
        }
    }

    /// Give items other texts, or take those without any out.
    fn edit(&mut self, edits: &Edits) -> Result<()> {
        if let Self::Id3v1(tag) = self {
            // The track takes the end of the comment.
            let (comment, others): (Vec<_>, Vec<_>) =
                edits.iter().partition(|(key, _)| key == id3v1::COMMENT);
            for (key, texts) in others.into_iter().chain(comment) {
                tag.set(key, &texts.concat());
            }
            return Ok(());
        }
        for (key, texts) in edits {
            self.replace(key, texts)?;
        }
        Ok(())
    }

    fn replace(&mut self, key: &str, texts: &[String]) -> Result<()> {
        let first = || texts.first().cloned();
        match self {
            Self::Vorbis(tag) if key == PICTURE => {
                drop(tag.remove_pictures());
            }
            Self::Vorbis(tag) => {
                // Removal matches exact spelling, unlike lookup.
                let stored = tag.items().map(|(stored, _)| stored);
                let stored = stored.filter(|stored| stored.eq_ignore_ascii_case(key));
                let spellings: BTreeSet<_> = stored.map(str::to_owned).collect();
                for spelling in spellings {
                    drop(tag.remove(&spelling));
                }
                for text in texts {
                    tag.push(key.into(), text.clone());
                }
            }
            Self::Ape(tag) => {
                if tag.read_only || tag.get(key).is_some_and(|item| item.read_only) {
                    return Err(Error::ReadOnly(TagKind::Ape));
                }
                tag.remove(key);
                if !texts.is_empty() {
                    let item = ApeItem::new(key.into(), ItemValue::Text(texts.join("\0")));
                    tag.insert(item.map_err(|error| Error::Write(error.into()))?);
                }
            }
            Self::Mp4(tag) => replace_mp4(tag, key, texts),
            Self::Matroska(tag) => tag.replace(key, texts)?,
            Self::Riff(tag) => {
                // Each call removes one item.
                while tag.remove(key).is_some() {}
                if let Some(text) = first() {
                    tag.insert(key.into(), text);
                }
            }
            Self::Aiff(tag) => match key {
                "NAME" => tag.name = first(),
                "AUTH" => tag.author = first(),
                "(c) " => tag.copyright = first(),
                "ANNO" => tag.annotations = Some(texts.to_vec()).filter(|texts| !texts.is_empty()),
                _ => {
                    tag.comments = first().map(|text| {
                        vec![Comment {
                            timestamp: 0,
                            marker_id: 0,
                            text,
                        }]
                    });
                }
            },
            Self::Dsdiff(text) => text.replace(key, first()),
            Self::Id3(_) | Self::Asf(_) | Self::Lyrics3(_) | Self::Id3v1(_) => {
                unreachable!("these have their own ways")
            }
        }
        Ok(())
    }
}

fn id3_pictures(tag: &Id3v2Tag) -> impl Iterator<Item = &AttachedPictureFrame<'static>> {
    tag.into_iter().filter_map(|frame| match frame {
        Frame::Picture(frame) => Some(frame),
        _ => None,
    })
}

fn damaged<'a>(frame: &'a AttachedPictureFrame<'_>) -> Option<(String, &'a [u8])> {
    let picture = &frame.picture;
    let description = picture.description().unwrap_or_default();
    pictures::damaged(frame.encoding as u8, description, picture.data())
}

/// The frames of an ID3 tag. A comment, lyrics or link frame with a description has it in its key,
/// and a user text frame always does. Frames with owners include them in the key.
fn id3_items(tag: &Id3v2Tag, describe: fn(&Picture) -> String) -> Items {
    let mut items: Vec<_> = tag
        .skipped_pictures
        .iter()
        .map(|header| skipped_picture("APIC", header))
        .collect();
    let described = |id: &str, description: &str| {
        if description.is_empty() {
            id.to_owned()
        } else {
            format!("{id}:{description}")
        }
    };
    for frame in tag {
        let mut add = |key: String, text: &str| items.push((key, text.to_owned(), Value));
        let id = frame.id_str();
        match frame {
            Frame::Text(text) => {
                for value in text.value.split('\0') {
                    add(id.to_owned(), value);
                }
            }
            Frame::UserText(text) => {
                // A description is part of the key even when it is empty.
                for value in text.content.split('\0') {
                    add(format!("{id}:{}", text.description), value);
                }
            }
            Frame::KeyValue(list) => {
                let list = list.key_value_pairs.iter();
                for (what, name) in list {
                    if id == musicians::LIST {
                        add(id.to_owned(), &musicians::item(what, name));
                    } else {
                        add(format!("{CREDIT}{}", role(what)), name);
                    }
                }
            }
            Frame::Timestamp(time) => add(id.to_owned(), &time.timestamp.to_string()),
            Frame::Comment(comment) => {
                add(described(id, &comment.description), &comment.content);
            }
            Frame::UnsynchronizedText(lyrics) => {
                add(described(id, &lyrics.description), &lyrics.content);
            }
            Frame::Url(link) => add(id.to_owned(), link.url()),
            Frame::UserUrl(link) => add(format!("{id}:{}", link.description), &link.content),
            _ => items.push(binary::frame(frame, tag.original_version(), describe)),
        }
    }
    items.into_iter().collect()
}

fn ape_picture(item: &ApeItem) -> Option<Picture> {
    match item.value() {
        ItemValue::Binary(bytes) => pictures::of_ape(item.key(), bytes),
        _ => None,
    }
}

fn skipped_picture(key: &str, header: &PictureHeader) -> (String, String, super::ItemContent) {
    (
        key.to_owned(),
        binary::caption(header.kind, &header.description),
        Description,
    )
}

fn mp4_items(tag: &Ilst, describe: fn(&Picture) -> String) -> Items {
    let mut items: Vec<_> = (0..tag.skipped_pictures)
        .map(|_| ("covr".to_owned(), "Image".to_owned(), Description))
        .collect();
    let number = |n: Option<u32>| n.filter(|n| *n != 0).map(|n| n.to_string());
    for (key, n, total) in [
        ("trkn", tag.track(), tag.track_total()),
        ("disk", tag.disk(), tag.disk_total()),
    ] {
        let (n, total) = (number(n), number(total));
        if n.is_some() || total.is_some() {
            let (n, total) = (n.unwrap_or_default(), total.unwrap_or_default());
            items.push((key.to_owned(), format!("{n}/{total}"), Value));
        }
    }
    for atom in tag {
        let key = mp4_key(atom.ident());
        if MP4_PAIRS.contains(&key.as_str()) {
            continue;
        }
        for value in atom.data() {
            let (text, kind) = match value {
                AtomData::Picture(pic) => (describe(pic), Description),
                _ => match mp4_text(&key, value) {
                    Some(text) => (text, Value),
                    None => match value {
                        AtomData::Unknown { data, .. } => (binary::data(data.len()), Description),
                        AtomData::Bool(_) => (binary::data(1), Description),
                        _ => ("Binary data".into(), Description),
                    },
                },
            };
            items.push((key.clone(), text, kind));
        }
    }
    items.into_iter().collect()
}

/// The key of an atom: its four characters, with bytes above ASCII as Latin-1 so that `0xA9`
/// reads as `©`, or `----:mean:name`.
fn mp4_key(ident: &AtomIdent<'_>) -> String {
    match ident {
        AtomIdent::Fourcc(bytes) => bytes.iter().map(|&byte| char::from(byte)).collect(),
        AtomIdent::Freeform { mean, name } => format!("----:{mean}:{name}"),
    }
}

fn mp4_ident(key: &str) -> Option<AtomIdent<'static>> {
    if let Some(rest) = key.strip_prefix("----:") {
        let (mean, name) = rest.split_once(':')?;
        return Some(AtomIdent::Freeform {
            mean: mean.to_owned().into(),
            name: name.to_owned().into(),
        });
    }
    mp4_bytes(key).map(AtomIdent::Fourcc)
}

/// The text of one value of an atom. Pictures and data of other types have none.
fn mp4_text(key: &str, data: &AtomData) -> Option<String> {
    let text_atoms = ["sonm", "soar", "soal", "soaa", "soco", "sutr"];
    match data {
        AtomData::UTF8(text) | AtomData::UTF16(text) => Some(text.clone()),
        AtomData::SignedInteger(n) => Some(n.to_string()),
        AtomData::UnsignedInteger(n) => Some(n.to_string()),
        AtomData::Unknown { data, .. } if key == "plID" => {
            Some(u64::from_be_bytes(data.as_slice().try_into().ok()?).to_string())
        }
        AtomData::Bool(set) if key == FLAG || key == "pgap" => Some(u8::from(*set).to_string()),
        // Sort orders and XML lists can be text without a type. In other atoms a missing type
        // can stand for binary data.
        AtomData::Unknown {
            code: DataType::Reserved,
            data,
        } if text_atoms.contains(&key) => str::from_utf8(data).ok().map(str::to_owned),
        _ => None,
    }
}

/// Give an atom other texts, which [fit](super::text::fit) there.
fn replace_mp4(tag: &mut Ilst, key: &str, texts: &[String]) {
    let Some(id) = mp4_ident(key) else {
        return;
    };
    let text = texts.first().map_or("", String::as_str);
    let old = tag.remove(&id).next();
    if MP4_PAIRS.contains(&key) {
        let (number, total) = text.split_once('/').unwrap_or((text, ""));
        let [number, total] = [number, total].map(|text| text.parse().unwrap_or(0));
        let track = key == "trkn";
        match number {
            0 => {}
            _ if track => tag.set_track(number),
            _ => tag.set_disk(number),
        }
        match total {
            0 => {}
            _ if track => tag.set_track_total(total),
            _ => tag.set_disk_total(total),
        }
        return;
    }
    let data = if texts.is_empty() {
        Vec::new()
    } else if key == FLAG {
        vec![AtomData::Bool(text == "1")]
    } else if mp4_integer(key) {
        // Two bytes, as other taggers write the atoms. Lofty's own integer type would use one
        // for a small value.
        vec![AtomData::Unknown {
            code: DataType::BeSignedInteger,
            data: text.parse().unwrap_or(0_i16).to_be_bytes().to_vec(),
        }]
    } else if key == "sutr" {
        // Keep the type of each list, including an unspecified one.
        let mut types = old.iter().flat_map(Atom::data).map(AtomData::data_type);
        let lists = texts.iter().map(|text| {
            let code = types.next().unwrap_or(DataType::Utf8);
            let data = match code {
                DataType::Reserved => text.as_bytes().to_vec(),
                DataType::Utf16 => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                _ => return AtomData::UTF8(text.clone()),
            };
            AtomData::Unknown { code, data }
        });
        lists.collect()
    } else {
        // Other programs can expect a number where the atom had one.
        let number = |text: &str| match old.as_ref().and_then(|atom| atom.data().next()) {
            Some(AtomData::SignedInteger(_)) => text.parse().ok().map(AtomData::SignedInteger),
            Some(AtomData::UnsignedInteger(_)) => text.parse().ok().map(AtomData::UnsignedInteger),
            _ => None,
        };
        let texts = texts.iter().map(|text| {
            let same = |number: &AtomData| mp4_text(key, number).as_ref() == Some(text);
            let number = number(text).filter(same);
            number.unwrap_or_else(|| AtomData::UTF8(text.clone()))
        });
        texts.collect()
    };
    if let Some(atom) = Atom::from_collection(id, data) {
        tag.insert(atom);
    }
}

use super::{
    Field::{
        self, Album, AlbumArtist, AlbumArtistSort, AlbumSort, Artist, ArtistSort, Comment,
        Composer, ComposerSort, Date, DiscNumber, DiscTotal, Genre, Title, TitleSort, TrackNumber,
        TrackTotal,
    },
    Fields, Result,
};
use lofty::{
    TextEncoding,
    ape::{ApeItem, ApeTag},
    config::WriteOptions,
    id3::v2::{Frame, FrameId, Id3v2Tag, Id3v2Version, TextInformationFrame, TimestampFrame},
    iff::{aiff::AiffTextChunks, wav::RiffInfoList},
    mp4::{Atom, AtomData, AtomIdent, Ilst},
    ogg::tag::VorbisComments,
    tag::{Accessor, ItemValue, TagExt, items::Timestamp},
};
use std::path::Path;

pub(super) enum Native {
    Id3(Id3v2Tag),
    Vorbis(VorbisComments),
    Mp4(Ilst),
    Ape(ApeTag),
    Riff(RiffInfoList),
    Aiff(AiffTextChunks),
}

// Picard Appendix A. Empty RIFF keys are unsupported. Combined pairs
// share a key and are processed together, including one-sided edits.
struct Keys(
    Field,
    &'static str,
    &'static str,
    &'static str,
    [u8; 4],
    &'static str,
);

#[rustfmt::skip]
const KEYS: &[Keys] = &[
    //   Field            ID3     Vorbis             APE                MP4         RIFF
    Keys(Title,           "TIT2", "TITLE",           "Title",           *b"\xa9nam", "INAM"),
    Keys(Artist,          "TPE1", "ARTIST",          "Artist",          *b"\xa9ART", "IART"),
    Keys(Album,           "TALB", "ALBUM",           "Album",           *b"\xa9alb", "IPRD"),
    Keys(AlbumArtist,     "TPE2", "ALBUMARTIST",     "Album Artist",    *b"aART",    ""),
    Keys(TrackNumber,     "TRCK", "TRACKNUMBER",     "Track",           *b"trkn",    "ITRK"),
    Keys(TrackTotal,      "TRCK", "TRACKTOTAL",      "Track",           *b"trkn",    ""),
    Keys(DiscNumber,      "TPOS", "DISCNUMBER",      "Disc",            *b"disk",    ""),
    Keys(DiscTotal,       "TPOS", "DISCTOTAL",       "Disc",            *b"disk",    ""),
    Keys(Date,            "TDRC", "DATE",            "Year",            *b"\xa9day", "ICRD"),
    Keys(Genre,           "TCON", "GENRE",           "Genre",           *b"\xa9gen", "IGNR"),
    Keys(Composer,        "TCOM", "COMPOSER",        "Composer",        *b"\xa9wrt", "IMUS"),
    Keys(Comment,         "COMM", "COMMENT",         "Comment",         *b"\xa9cmt", "ICMT"),
    Keys(TitleSort,       "TSOT", "TITLESORT",       "Titlesort",       *b"sonm",    ""),
    Keys(ArtistSort,      "TSOP", "ARTISTSORT",      "Artistsort",      *b"soar",    ""),
    Keys(AlbumSort,       "TSOA", "ALBUMSORT",       "Albumsort",       *b"soal",    ""),
    Keys(AlbumArtistSort, "TSO2", "ALBUMARTISTSORT", "Albumartistsort", *b"soaa",    ""),
    Keys(ComposerSort,    "TSOC", "COMPOSERSORT",    "Composersort",    *b"soco",    ""),
];

fn alias(field: Field) -> Option<&'static str> {
    match field {
        TrackTotal => Some("TOTALTRACKS"),
        DiscTotal => Some("TOTALDISCS"),
        _ => None,
    }
}

fn single(values: &[String]) -> Result<Option<&str>> {
    match values {
        [] => Ok(None),
        [value] => Ok(Some(value)),
        _ => Err("Expected at most one value".into()),
    }
}

fn pair(field: Field) -> Option<(Field, Field)> {
    match field {
        TrackNumber | TrackTotal => Some((TrackNumber, TrackTotal)),
        DiscNumber | DiscTotal => Some((DiscNumber, DiscTotal)),
        _ => None,
    }
}

impl Native {
    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let mut options = WriteOptions::new()
            .implicit_truncation(false)
            .lossy_text_encoding(false);
        match self {
            Self::Id3(tag) => {
                let v3 = tag.original_version() == Id3v2Version::V3;
                // Lofty's v2.3 encoder silently discards these v2.4 frames.
                if v3
                    && tag.into_iter().any(|frame| {
                        matches!(
                            frame.id_str(),
                            "ASPI"
                                | "EQU2"
                                | "RVA2"
                                | "SEEK"
                                | "SIGN"
                                | "TDEN"
                                | "TDRL"
                                | "TDTG"
                                | "TMOO"
                                | "TPRO"
                                | "TSOA"
                                | "TSOP"
                                | "TSOT"
                                | "TSST"
                        )
                    })
                {
                    return Err("ID3v2.3 cannot preserve a v2.4-only frame".into());
                }
                tag.save_to_path(path, options.use_id3v23(v3))?;
            }
            Self::Vorbis(tag) => tag.save_to_path(path, options)?,
            Self::Mp4(tag) => tag.save_to_path(path, options)?,
            Self::Ape(tag) => tag.save_to_path(path, options)?,
            Self::Riff(tag) => tag.save_to_path(path, options)?,
            Self::Aiff(tag) => tag.save_to_path(path, options)?,
        }
        Ok(())
    }

    pub(super) fn fields(&self) -> Fields {
        let mut fields = Fields::new();
        for keys in KEYS {
            let field = keys.0;
            if matches!(self, Self::Id3(_) | Self::Ape(_))
                && let Some((number, total)) = pair(field)
            {
                if field == number
                    && let Some(value) = self.values(keys).first()
                {
                    let mut parts = value.splitn(2, '/');
                    for key in [number, total] {
                        if let Some(part) = parts.next().filter(|s| !s.is_empty()) {
                            fields.insert(key, vec![part.to_owned()]);
                        }
                    }
                }
                continue;
            }
            let values = self.values(keys);
            if !values.is_empty() {
                fields.insert(field, values);
            }
        }
        fields
    }

    fn values(&self, &Keys(field, id, vorbis, ape, mp4, riff): &Keys) -> Vec<String> {
        match self {
            Self::Id3(tag) => match field {
                Date => tag.date().map(|d| d.to_string()).into_iter().collect(),
                Comment => tag
                    .comment()
                    .map(std::borrow::Cow::into_owned)
                    .into_iter()
                    .collect(),
                _ => tag
                    .get_texts(&FrameId::Valid(id.into()))
                    .into_iter()
                    .flatten()
                    .map(String::from)
                    .collect(),
            },
            Self::Vorbis(tag) => {
                let key = alias(field)
                    .filter(|_| tag.get(vorbis).is_none())
                    .unwrap_or(vorbis);
                tag.get_all(key).map(String::from).collect()
            }
            Self::Ape(tag) => tag
                .get(ape)
                .and_then(ApeItem::text_values)
                .into_iter()
                .flatten()
                .map(String::from)
                .collect(),
            Self::Mp4(tag) => mp4_values(tag, field, mp4),
            Self::Riff(tag) => tag.get(riff).map(String::from).into_iter().collect(),
            Self::Aiff(tag) => match field {
                Title => tag.name.iter().cloned().collect(),
                Artist => tag.author.iter().cloned().collect(),
                Comment => tag.annotations.clone().unwrap_or_default(),
                _ => Vec::new(),
            },
        }
    }

    pub(super) fn apply(&mut self, changes: &Fields) -> Result<()> {
        let mut edits = changes.clone();
        for (&field, values) in changes {
            if values.iter().any(|v| v.is_empty() || v.contains('\0')) {
                return Err(format!("Empty or NUL-containing {field:?} value").into());
            }
        }
        if matches!(self, Self::Id3(_) | Self::Ape(_)) {
            let current = self.fields();
            for (number, total) in [(TrackNumber, TrackTotal), (DiscNumber, DiscTotal)] {
                if !changes.contains_key(&number) && !changes.contains_key(&total) {
                    continue;
                }
                let get = |key| {
                    changes
                        .get(&key)
                        .or_else(|| current.get(&key))
                        .map_or(Ok(None), |v| single(v))
                };
                let combined = match (get(number)?, get(total)?) {
                    (None, None) => vec![],
                    (Some(n), t) if !n.contains('/') && !t.is_some_and(|s| s.contains('/')) => {
                        vec![t.map_or_else(|| n.to_owned(), |t| format!("{n}/{t}"))]
                    }
                    _ => return Err(format!("Invalid {number:?} and {total:?} pair").into()),
                };
                edits.insert(number, combined);
                edits.remove(&total);
            }
        }
        for keys in KEYS {
            if let Some(values) = edits.get(&keys.0) {
                self.replace(keys, values)
                    .map_err(|e| format!("{:?}: {e}", keys.0))?;
            }
        }
        Ok(())
    }

    fn replace(
        &mut self,
        &Keys(field, id, vorbis, ape, mp4, riff): &Keys,
        values: &[String],
    ) -> Result<()> {
        match self {
            Self::Id3(tag) => replace_id3(tag, field, id, values)?,
            Self::Vorbis(tag) => {
                for key in std::iter::once(vorbis).chain(alias(field)) {
                    // Removal matches exact spelling, unlike lookup.
                    let spellings: std::collections::BTreeSet<_> = tag
                        .items()
                        .filter(|(k, _)| k.eq_ignore_ascii_case(key))
                        .map(|(k, _)| k.to_owned())
                        .collect();
                    for spelling in spellings {
                        drop(tag.remove(&spelling));
                    }
                    for value in values {
                        tag.push(key.into(), value.clone());
                    }
                }
            }
            Self::Ape(tag) => {
                if tag.read_only || tag.get(ape).is_some_and(|item| item.read_only) {
                    return Err("Read-only APE metadata".into());
                }
                tag.remove(ape);
                if !values.is_empty() {
                    tag.insert(ApeItem::new(
                        ape.into(),
                        ItemValue::Text(values.join("\0")),
                    )?);
                }
            }
            Self::Mp4(tag) => replace_mp4(tag, field, mp4, values)?,
            Self::Riff(tag) if !riff.is_empty() => {
                tag.remove(riff);
                if let Some(value) = single(values)? {
                    tag.insert(riff.into(), value.into());
                }
            }
            Self::Aiff(tag) => match field {
                Title => tag.name = single(values)?.map(String::from),
                Artist => tag.author = single(values)?.map(String::from),
                Comment => tag.annotations = (!values.is_empty()).then(|| values.to_vec()),
                _ => return Err("Unsupported AIFF field".into()),
            },
            Self::Riff(_) => return Err("Unsupported RIFF field".into()),
        }
        Ok(())
    }
}

fn replace_id3(
    tag: &mut Id3v2Tag,
    field: Field,
    key: &'static str,
    values: &[String],
) -> Result<()> {
    let v3 = tag.original_version() == Id3v2Version::V3;
    if v3 && values.len() > 1 {
        return Err("Multiple values are ambiguous in ID3v2.3".into());
    }
    if (&*tag)
        .into_iter()
        .any(|frame| frame.id_str() == key && frame.flags().read_only)
    {
        return Err("Read-only ID3 frame".into());
    }
    if field == Comment {
        if tag.comments().count() > 1 {
            return Err("Ambiguous ID3 comments in multiple languages".into());
        }
        if let Some(value) = single(values)? {
            tag.set_comment(value.into());
        } else {
            tag.remove_comment();
        }
        return Ok(());
    }
    let id = FrameId::Valid(key.into());
    drop(tag.remove(&id));
    if values.is_empty() {
        return Ok(());
    }
    let encoding = if v3 {
        TextEncoding::UTF16
    } else {
        TextEncoding::UTF8
    };
    let frame = if field == Date {
        let value = single(values)?.ok_or("Missing date")?;
        let timestamp: Timestamp = value.parse()?;
        if !matches!(value.len(), 4 | 7 | 10)
            || timestamp.to_string() != value
            || timestamp.month.is_some_and(|m| !(1..=12).contains(&m))
            || timestamp.day.is_some_and(|d| !(1..=31).contains(&d))
            || (v3 && value.len() == 7)
        {
            return Err("Unrepresentable ID3 date".into());
        }
        Frame::Timestamp(TimestampFrame::new(id, encoding, timestamp))
    } else {
        Frame::Text(TextInformationFrame::new(id, encoding, values.join("\0")))
    };
    tag.insert(frame);
    Ok(())
}

fn mp4_values(tag: &Ilst, field: Field, key: [u8; 4]) -> Vec<String> {
    let number = match field {
        TrackNumber => tag.track(),
        TrackTotal => tag.track_total(),
        DiscNumber => tag.disk(),
        DiscTotal => tag.disk_total(),
        _ => {
            return tag
                .get(&AtomIdent::Fourcc(key))
                .into_iter()
                .flat_map(Atom::data)
                .filter_map(|data| match data {
                    AtomData::UTF8(s) | AtomData::UTF16(s) => Some(s.clone()),
                    _ => None,
                })
                .collect();
        }
    };
    number
        .filter(|n| *n != 0)
        .map(|n| n.to_string())
        .into_iter()
        .collect()
}

fn replace_mp4(tag: &mut Ilst, field: Field, key: [u8; 4], values: &[String]) -> Result<()> {
    let id = AtomIdent::Fourcc(key);
    if pair(field).is_some() {
        let n = single(values)?
            .map(str::parse::<std::num::NonZeroU16>)
            .transpose()?
            .map_or(0, |v| u32::from(v.get()));
        match field {
            TrackNumber => tag.set_track(n),
            TrackTotal => tag.set_track_total(n),
            DiscNumber => tag.set_disk(n),
            DiscTotal => tag.set_disk_total(n),
            _ => return Err("Invalid pair".into()),
        }
        if n == 0
            && match field {
                TrackNumber | TrackTotal => {
                    tag.track().unwrap_or_default() == 0
                        && tag.track_total().unwrap_or_default() == 0
                }
                _ => {
                    tag.disk().unwrap_or_default() == 0 && tag.disk_total().unwrap_or_default() == 0
                }
            }
        {
            drop(tag.remove(&id));
        }
    } else {
        drop(tag.remove(&id));
        if let Some(atom) =
            Atom::from_collection(id, values.iter().cloned().map(AtomData::UTF8).collect())
        {
            tag.insert(atom);
        }
    }
    Ok(())
}

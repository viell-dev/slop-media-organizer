use super::{
    Error,
    Field::{
        self, Album, AlbumArtist, AlbumArtistSort, AlbumSort, Artist, ArtistSort, Comment,
        Composer, ComposerSort, Date, DiscNumber, DiscTotal, Genre, Title, TitleSort, TrackNumber,
        TrackTotal,
    },
    Fields, Result, id3,
};
use lofty::{
    TextEncoding,
    ape::{ApeItem, ApeTag},
    config::WriteOptions,
    id3::v1::GENRES,
    id3::v2::{
        CommentFrame, Frame, FrameId, Id3v2Tag, Id3v2Version, TextInformationFrame, TimestampFrame,
    },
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

pub(super) fn from_legacy(legacy: Option<lofty::id3::v1::Id3v1Tag>) -> Native {
    let mut tag = Id3v2Tag::new();
    if let Some(old) = legacy {
        if let Some(genre) = old.genre() {
            tag.set_genre(genre.into_owned());
        }
        if let Some(title) = old.title {
            tag.set_title(title);
        }
        if let Some(artist) = old.artist {
            tag.set_artist(artist);
        }
        if let Some(album) = old.album {
            tag.set_album(album);
        }
        if let Some(comment) = old.comment {
            tag.set_comment(comment);
        }
        if let Some(track) = old.track_number {
            tag.set_track(track.into());
        }
        if let Some(year) = old.year {
            tag.insert(Frame::Timestamp(TimestampFrame::new(
                FrameId::Valid("TDRC".into()),
                TextEncoding::UTF8,
                Timestamp {
                    year,
                    ..Timestamp::default()
                },
            )));
        }
    }
    Native::Id3(tag)
}

// Mirrors Lofty's private FRAMES_TO_DISCARD in id3/v2/write/frame.rs.
// Recheck this list on every Lofty upgrade.
const V24_ONLY: &[&str] = &[
    "ASPI", "EQU2", "RVA2", "SEEK", "SIGN", "TDEN", "TDRL", "TDTG", "TMOO", "TPRO", "TSOA", "TSOP",
    "TSOT", "TSST",
];

/// Native tag selected for display and editing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TagKind {
    /// ID3v2.2, upgraded to ID3v2.4 on write.
    Id3v22,
    /// ID3v2.3, retained on write.
    Id3v23,
    /// ID3v2.4, including new MPEG tags.
    Id3v24,
    /// Vorbis comments in FLAC, Vorbis or Opus.
    Vorbis,
    /// MP4 item list.
    Mp4,
    /// APE items.
    Ape,
    /// RIFF INFO.
    Riff,
    /// AIFF text chunks.
    Aiff,
}

impl TagKind {
    pub(crate) fn multiple(self, field: Field) -> bool {
        match self {
            Self::Id3v23 | Self::Riff => false,
            Self::Id3v22 | Self::Id3v24 => {
                !matches!(field, Comment | Date) && pair(field).is_none()
            }
            Self::Aiff => field == Comment,
            Self::Mp4 | Self::Ape => pair(field).is_none(),
            Self::Vorbis => true,
        }
    }

    fn text_error(self, field: Field, value: &str) -> Option<&'static str> {
        if value.is_empty() {
            return Some("Text contains an empty value");
        }
        if value.contains('\0') {
            return Some("Text contains a NUL character");
        }
        if matches!(self, Self::Id3v22 | Self::Id3v23 | Self::Id3v24)
            && field == Genre
            && genre(value) != value
        {
            return Some("ID3 reads this as a genre number. Enter the name");
        }
        None
    }

    /// Check one component of an edit without opening the file. Other constraints,
    /// such as the number paired with a total, need the complete change set.
    pub(crate) fn value_error(self, field: Field, value: &str) -> Option<&'static str> {
        self.text_error(field, value).or_else(|| match self {
            Self::Id3v22 | Self::Id3v23 | Self::Id3v24 if field == Date => {
                id3_date(value, self == Self::Id3v23).err()
            }
            Self::Mp4 if pair(field).is_some() => mp4_number(value).err(),
            _ => None,
        })
    }

    pub(super) fn supports(self, field: Field) -> bool {
        KEYS.iter().any(|keys| {
            keys.field == field
                && match self {
                    Self::Id3v22 | Self::Id3v24 | Self::Vorbis | Self::Mp4 | Self::Ape => true,
                    Self::Id3v23 => !V24_ONLY.contains(&keys.id),
                    Self::Riff => keys.riff.is_some(),
                    Self::Aiff => matches!(field, Title | Artist | Comment),
                }
        })
    }
}

// Picard Appendix A. Combined pairs share a key and are processed together.
struct Keys {
    field: Field,
    id: &'static str,
    vorbis: &'static str,
    ape: &'static str,
    mp4: [u8; 4],
    riff: Option<&'static str>,
}

#[rustfmt::skip]
const KEYS: &[Keys] = &[
    Keys { field: Title,           id: "TIT2", vorbis: "TITLE",            ape: "Title",           mp4: *b"\xa9nam", riff: Some("INAM") },
    Keys { field: Artist,          id: "TPE1", vorbis: "ARTIST",           ape: "Artist",          mp4: *b"\xa9ART", riff: Some("IART") },
    Keys { field: Album,           id: "TALB", vorbis: "ALBUM",            ape: "Album",           mp4: *b"\xa9alb", riff: Some("IPRD") },
    Keys { field: AlbumArtist,     id: "TPE2", vorbis: "ALBUMARTIST",      ape: "Album Artist",    mp4: *b"aART",   riff: None },
    Keys { field: TrackNumber,     id: "TRCK", vorbis: "TRACKNUMBER",      ape: "Track",           mp4: *b"trkn",   riff: Some("ITRK") },
    Keys { field: TrackTotal,      id: "TRCK", vorbis: "TRACKTOTAL",       ape: "Track",           mp4: *b"trkn",   riff: None },
    Keys { field: DiscNumber,      id: "TPOS", vorbis: "DISCNUMBER",       ape: "Disc",            mp4: *b"disk",   riff: None },
    Keys { field: DiscTotal,       id: "TPOS", vorbis: "DISCTOTAL",        ape: "Disc",            mp4: *b"disk",   riff: None },
    Keys { field: Date,            id: "TDRC", vorbis: "DATE",             ape: "Year",            mp4: *b"\xa9day", riff: Some("ICRD") },
    Keys { field: Genre,           id: "TCON", vorbis: "GENRE",            ape: "Genre",           mp4: *b"\xa9gen", riff: Some("IGNR") },
    Keys { field: Composer,        id: "TCOM", vorbis: "COMPOSER",         ape: "Composer",        mp4: *b"\xa9wrt", riff: Some("IMUS") },
    Keys { field: Comment,         id: "COMM", vorbis: "COMMENT",          ape: "Comment",         mp4: *b"\xa9cmt", riff: Some("ICMT") },
    Keys { field: TitleSort,       id: "TSOT", vorbis: "TITLESORT",        ape: "Titlesort",       mp4: *b"sonm",   riff: None },
    Keys { field: ArtistSort,      id: "TSOP", vorbis: "ARTISTSORT",       ape: "Artistsort",      mp4: *b"soar",   riff: None },
    Keys { field: AlbumSort,       id: "TSOA", vorbis: "ALBUMSORT",        ape: "Albumsort",       mp4: *b"soal",   riff: None },
    Keys { field: AlbumArtistSort, id: "TSO2", vorbis: "ALBUMARTISTSORT",  ape: "Albumartistsort", mp4: *b"soaa",   riff: None },
    Keys { field: ComposerSort,    id: "TSOC", vorbis: "COMPOSERSORT",     ape: "Composersort",    mp4: *b"soco",   riff: None },
];

fn alias(field: Field) -> Option<&'static str> {
    match field {
        TrackTotal => Some("TOTALTRACKS"),
        DiscTotal => Some("TOTALDISCS"),
        _ => None,
    }
}

fn single(field: Field, values: &[String]) -> Result<Option<&str>> {
    match values {
        [] => Ok(None),
        [value] => Ok(Some(value)),
        _ => Err(Error::invalid(field, "Expected at most one value")),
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
    pub(super) fn kind(&self) -> TagKind {
        match self {
            Self::Id3(tag) => match tag.original_version() {
                Id3v2Version::V2 => TagKind::Id3v22,
                Id3v2Version::V3 => TagKind::Id3v23,
                Id3v2Version::V4 => TagKind::Id3v24,
            },
            Self::Riff(_) => TagKind::Riff,
            Self::Aiff(_) => TagKind::Aiff,
            Self::Vorbis(_) => TagKind::Vorbis,
            Self::Ape(_) => TagKind::Ape,
            Self::Mp4(_) => TagKind::Mp4,
        }
    }

    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let mut options = WriteOptions::new()
            .implicit_truncation(false)
            .lossy_text_encoding(false);
        match self {
            Self::Id3(tag) => {
                let v3 = tag.original_version() == Id3v2Version::V3;
                if v3 {
                    let lost: Vec<_> = tag
                        .into_iter()
                        .filter(|frame| V24_ONLY.contains(&frame.id_str()))
                        .map(|frame| frame.id_str().to_owned())
                        .collect();
                    if !lost.is_empty() {
                        return Err(Error::Id3v23Incompatible(lost));
                    }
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

    /// The text of every `ID3v2.3` or `ID3v2.4` frame that stores an edited field.
    pub(super) fn id3_edits(&self, changes: &Fields) -> Option<id3::Edits> {
        matches!(self.kind(), TagKind::Id3v23 | TagKind::Id3v24).then(|| {
            KEYS.iter()
                .filter(|keys| changes.contains_key(&keys.field))
                .map(|keys| (keys.id, self.values(keys).join("\0")))
                .collect()
        })
    }

    pub(super) fn fields(&self) -> Fields {
        let mut fields = Fields::new();
        for keys in KEYS {
            let field = keys.field;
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
            let mut values = self.values(keys);
            if matches!(self, Self::Vorbis(_))
                && let Some((number, total)) = pair(field)
                && field == number
            {
                let mut totals = Vec::new();
                for value in &mut values {
                    if let Some((n, t)) = value.split_once('/') {
                        if !t.is_empty() {
                            totals.push(t.to_owned());
                        }
                        value.truncate(n.len());
                    }
                }
                // A separate total key later in KEYS takes precedence.
                if !totals.is_empty() {
                    fields.insert(total, totals);
                }
            }
            // Some taggers write an empty item for a blank field.
            values.retain(|value| !value.is_empty());
            if !values.is_empty() {
                fields.insert(field, values);
            }
        }
        fields
    }

    fn values(
        &self,
        &Keys {
            field,
            id,
            vorbis,
            ape,
            mp4,
            riff,
        }: &Keys,
    ) -> Vec<String> {
        match self {
            Self::Id3(tag) => match field {
                // Some ID3v2.4 tags still have the year frame from ID3v2.3.
                Date => tag
                    .date()
                    .map(|date| date.to_string())
                    .or_else(|| {
                        tag.get_text(&FrameId::Valid("TYER".into()))
                            .map(String::from)
                    })
                    .into_iter()
                    .collect(),
                Comment => tag
                    .comment()
                    .map(std::borrow::Cow::into_owned)
                    .into_iter()
                    .collect(),
                _ => tag
                    .get_texts(&FrameId::Valid(id.into()))
                    .into_iter()
                    .flatten()
                    .map(|text| if field == Genre { genre(text) } else { text })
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
            Self::Riff(tag) => riff
                .and_then(|key| tag.get(key))
                .map(String::from)
                .into_iter()
                .collect(),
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
            for value in values {
                if let Some(reason) = self.kind().text_error(field, value) {
                    return Err(Error::invalid(field, reason));
                }
            }
        }
        if let Self::Vorbis(tag) = &*self {
            // Materialize both halves only when editing a combined pair.
            for (key, number, total) in [
                ("TRACKNUMBER", TrackNumber, TrackTotal),
                ("DISCNUMBER", DiscNumber, DiscTotal),
            ] {
                if (changes.contains_key(&number) || changes.contains_key(&total))
                    && tag.get_all(key).any(|s| s.contains('/'))
                {
                    let current = self.fields();
                    for field in [number, total] {
                        edits
                            .entry(field)
                            .or_insert_with(|| current.get(&field).cloned().unwrap_or_default());
                    }
                }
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
                        .map_or(Ok(None), |v| single(key, v))
                };
                let combined = match (get(number)?, get(total)?) {
                    (None, None) => vec![],
                    (Some(n), t) if !n.contains('/') && !t.is_some_and(|s| s.contains('/')) => {
                        vec![t.map_or_else(|| n.to_owned(), |t| format!("{n}/{t}"))]
                    }
                    _ => {
                        return Err(Error::invalid(
                            if changes.contains_key(&number) {
                                number
                            } else {
                                total
                            },
                            "Supply a number with a total and omit slashes",
                        ));
                    }
                };
                edits.insert(number, combined);
                edits.remove(&total);
            }
        }
        for keys in KEYS {
            if let Some(values) = edits.get(&keys.field) {
                self.replace(keys, values)?;
            }
        }
        Ok(())
    }

    fn replace(
        &mut self,
        &Keys {
            field,
            id,
            vorbis,
            ape,
            mp4,
            riff,
        }: &Keys,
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
                    return Err(Error::invalid(field, "Read-only APE metadata"));
                }
                tag.remove(ape);
                if !values.is_empty() {
                    tag.insert(
                        ApeItem::new(ape.into(), ItemValue::Text(values.join("\0")))
                            .map_err(|_| Error::invalid(field, "Invalid APE item"))?,
                    );
                }
            }
            Self::Mp4(tag) => replace_mp4(tag, field, mp4, values)?,
            Self::Riff(tag) => {
                let riff = riff.ok_or(Error::UnsupportedField(field))?;
                tag.remove(riff);
                if let Some(value) = single(field, values)? {
                    tag.insert(riff.into(), value.into());
                }
            }
            Self::Aiff(tag) => match field {
                Title => tag.name = single(field, values)?.map(String::from),
                Artist => tag.author = single(field, values)?.map(String::from),
                Comment => tag.annotations = (!values.is_empty()).then(|| values.to_vec()),
                _ => return Err(Error::UnsupportedField(field)),
            },
        }
        Ok(())
    }
}

/// Name a genre stored as an `ID3v1` number, such as `(17)` or `17`.
fn genre(text: &str) -> &str {
    let number = text
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'))
        .unwrap_or(text);
    number
        .parse()
        .ok()
        .and_then(|id: usize| GENRES.get(id).copied())
        .unwrap_or(text)
}

fn id3_date(value: &str, v3: bool) -> std::result::Result<Timestamp, &'static str> {
    let reason = if v3 {
        "Use YYYY or YYYY-MM-DD for ID3v2.3"
    } else {
        "Use YYYY, YYYY-MM or YYYY-MM-DD"
    };
    let timestamp: Timestamp = value.parse().map_err(|_| reason)?;
    if !matches!(value.len(), 4 | 7 | 10)
        || timestamp.to_string() != value
        || timestamp.month.is_some_and(|m| !(1..=12).contains(&m))
        || timestamp.day.is_some_and(|d| !(1..=31).contains(&d))
        || (v3 && value.len() == 7)
    {
        return Err(reason);
    }
    Ok(timestamp)
}

fn replace_id3(
    tag: &mut Id3v2Tag,
    field: Field,
    key: &'static str,
    values: &[String],
) -> Result<()> {
    let v3 = tag.original_version() == Id3v2Version::V3;
    if v3 && values.len() > 1 {
        return Err(Error::invalid(
            field,
            "Multiple values are ambiguous in ID3v2.3",
        ));
    }
    if (&*tag)
        .into_iter()
        .any(|frame| frame.id_str() == key && frame.flags().read_only)
    {
        return Err(Error::invalid(field, "Read-only ID3 frame"));
    }
    let encoding = if v3 {
        TextEncoding::UTF16
    } else {
        TextEncoding::UTF8
    };
    if field == Comment {
        if tag.comments().count() > 1 {
            return Err(Error::invalid(
                field,
                "Ambiguous ID3 comments in multiple languages",
            ));
        }
        let language = tag
            .comments()
            .next()
            .map_or(*b"XXX", |frame| frame.language);
        tag.remove_comment();
        if let Some(value) = single(field, values)? {
            tag.insert(Frame::Comment(CommentFrame::new(
                encoding,
                language,
                "",
                value.to_owned(),
            )));
        }
        return Ok(());
    }
    let id = FrameId::Valid(key.into());
    drop(tag.remove(&id));
    if field == Date {
        drop(tag.remove(&FrameId::Valid("TYER".into())));
    }
    if values.is_empty() {
        return Ok(());
    }
    let frame = if field == Date {
        let [value] = values else {
            return Err(Error::invalid(field, "Supply one date"));
        };
        let timestamp = id3_date(value, v3).map_err(|reason| Error::invalid(field, reason))?;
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

fn mp4_number(value: &str) -> std::result::Result<u32, &'static str> {
    if value.starts_with('+') || (value.starts_with('0') && value.len() > 1) {
        return Err("M4A stores numbers without leading zeros or signs");
    }
    value
        .parse::<std::num::NonZeroU16>()
        .map(|v| u32::from(v.get()))
        .map_err(|_| "Use an integer from 1 to 65535")
}

fn replace_mp4(tag: &mut Ilst, field: Field, key: [u8; 4], values: &[String]) -> Result<()> {
    let id = AtomIdent::Fourcc(key);
    if pair(field).is_some() {
        let value = single(field, values)?;
        let n = value
            .map_or(Ok(0), mp4_number)
            .map_err(|reason| Error::invalid(field, reason))?;
        match field {
            TrackNumber => tag.set_track(n),
            TrackTotal => tag.set_track_total(n),
            DiscNumber => tag.set_disk(n),
            DiscTotal => tag.set_disk_total(n),
            _ => return Err(Error::invalid(field, "Invalid pair")),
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

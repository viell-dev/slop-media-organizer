//! The tags of Matroska and `WebM` files. Lofty does not know these files.
//!
//! A tag there has a name, and it is about something: a level, such as 30 for a song and 50 for the
//! album or the film, or a single track, chapter or attachment. The app only shows and changes
//! those about the whole file. Beside them, the file itself has a title and attached pictures.
//! Removing a picture takes its number out of the tags about it.

use std::{
    collections::{HashMap, VecDeque},
    fmt::{self, Display, Formatter},
    fs::File,
    io::{self, BufReader, Read, Seek},
    path::Path,
};

use lofty::picture::Picture;

use super::{
    ItemContent::{Description, Value},
    Items, Result, TagKind, binary,
    mp4::Tracks,
};
use crate::{languages, tr};
use ebml::{Element, Part, content, element, id, parts};

mod attachments;
pub(super) use attachments::{Attached, Attachment};
mod ebml;
#[cfg(test)]
mod tests;
mod write;

/// The key of the title of the file itself.
pub(super) const TITLE: &str = "INFO:TITLE";
/// A label for each attached picture in the index, separate from the simple tags.
pub(super) const PICTURE: &str = "ATTACHMENTS:PICTURE";

/// The most bytes that the tags of a file, or anything else of it but pictures, are read with. A
/// size beyond that is damaged.
const MOST: u64 = 1 << 24;
/// The same for the number of elements on the first level that are not sound and picture. Real
/// files have a handful.
const MANY: usize = 1000;
/// The same for all attached files, which can be fonts too.
const MOST_ATTACHED: u64 = 1 << 28;

/// The tags of a file, and what else the app reads of it.
pub(super) struct Matroska {
    kind: TagKind,
    /// The title of the file itself.
    title: Option<String>,
    tags: Vec<Tag>,
    pictures: Vec<Picture>,
    skipped_pictures: Vec<String>,
    pub(super) attached: Box<Attached>,
}

/// What the standard calls level 50. The number is the default one, so `MKVToolNix` leaves it out.
const LEVEL_50: [&[u8]; 5] = [b"ALBUM", b"OPERA", b"CONCERT", b"MOVIE", b"EPISODE"];

/// Tags that are about the same thing.
struct Tag {
    /// The level, if the tag says it.
    level: Option<u64>,
    /// Whether it is about the file as a whole.
    whole: bool,
    /// What it is about, and everything else that the app does not know.
    others: Vec<Vec<u8>>,
    attachments: Vec<u64>,
    simple: Vec<Simple>,
}

/// One value with its name.
#[derive(Clone)]
struct Simple {
    name: String,
    value: Content,
    language: String,
    /// Whether it is one in the main language, if the file says so.
    main: Option<bool>,
    bytes: Vec<u8>,
}

#[derive(Clone)]
enum Content {
    Text(String),
    Data(usize),
}

impl Simple {
    /// A value in the main language, or in another one.
    fn new(name: &str, language: Option<&str>, text: &str) -> Self {
        let mut parts = ebml::build(id::TAG_NAME, name.as_bytes());
        let code = language.unwrap_or(UNKNOWN).to_lowercase();
        if language.is_some() {
            // The older kind of language only has codes with three letters, and one of them is for
            // all others. FFmpeg does not know the newer kind.
            let main = code.split('-').next().filter(|main| main.len() == 3);
            let older = languages::long(&code).or(main).unwrap_or("mis");
            parts.extend(ebml::build(id::TAG_LANGUAGE, older.as_bytes()));
            if older != code {
                parts.extend(ebml::build(id::TAG_LANGUAGE_BCP47, code.as_bytes()));
            }
            parts.extend(ebml::build(id::TAG_DEFAULT, &[0]));
        }
        parts.extend(ebml::build(id::TAG_STRING, text.as_bytes()));
        Self {
            name: name.to_owned(),
            value: Content::Text(text.to_owned()),
            language: code,
            main: Some(language.is_none()),
            bytes: ebml::build(id::SIMPLE_TAG, &parts),
        }
    }

    fn read(part: &Part) -> io::Result<Self> {
        let mut simple = Self {
            name: String::new(),
            value: Content::Text(String::new()),
            language: UNKNOWN.to_owned(),
            main: None,
            bytes: part.whole.to_vec(),
        };
        let (mut newer, mut mark) = (None, None);
        for part in parts(part.content)? {
            match part.id {
                id::TAG_NAME => simple.name = part.text(),
                id::TAG_STRING => simple.value = Content::Text(part.text()),
                id::TAG_BINARY => simple.value = Content::Data(part.content.len()),
                id::TAG_LANGUAGE => simple.language = part.text(),
                id::TAG_LANGUAGE_BCP47 => newer = Some(part.text()),
                id::TAG_DEFAULT => mark = part.number(),
                _ => {}
            }
        }
        // A program that knows the newer kind of language uses only that one.
        simple.language = one_code(&newer.unwrap_or(simple.language));
        let without = (simple.language == UNKNOWN).then_some(true);
        simple.main = mark.map(|mark| mark != 0).or(without);
        Ok(simple)
    }

    /// Another value of the same name in the same language.
    fn another(&self, text: &str) -> io::Result<Self> {
        let whole = parts(&self.bytes)?;
        let same = [
            id::TAG_NAME,
            id::TAG_LANGUAGE,
            id::TAG_LANGUAGE_BCP47,
            id::TAG_DEFAULT,
        ];
        let kept = parts(whole[0].content)?.into_iter();
        let kept = kept
            .filter(|part| same.contains(&part.id))
            .map(|part| part.whole);
        let mut new = self.clone();
        new.bytes = ebml::build(id::SIMPLE_TAG, &kept.collect::<Vec<_>>().concat());
        new.set(text)?;
        Ok(new)
    }

    fn is_title(&self) -> bool {
        self.name.eq_ignore_ascii_case("TITLE")
    }

    fn has(&self, text: &str) -> bool {
        matches!(&self.value, Content::Text(now) if now == text)
    }

    /// Give it another text and leave the rest, such as its language and tags inside it.
    fn set(&mut self, text: &str) -> io::Result<()> {
        let value = ebml::build(id::TAG_STRING, text.as_bytes());
        self.put(&[id::TAG_STRING, id::TAG_BINARY], &value)?;
        self.value = Content::Text(text.to_owned());
        Ok(())
    }

    /// Mark it as one that is not in the main language.
    fn set_aside(&mut self) -> io::Result<()> {
        if self.main == Some(false) {
            return Ok(());
        }
        self.put(&[id::TAG_DEFAULT], &ebml::build(id::TAG_DEFAULT, &[0]))?;
        self.main = Some(false);
        Ok(())
    }

    /// Put an element in the place of the one with any of these IDs.
    fn put(&mut self, ids: &[u32], element: &[u8]) -> io::Result<()> {
        let whole = parts(&self.bytes)?;
        let mut element = Some(element);
        let mut bytes = Vec::new();
        for part in parts(whole[0].content)? {
            if ids.contains(&part.id) {
                bytes.extend(element.take().unwrap_or_default());
            } else if part.id != id::CRC {
                // A checksum would be wrong now, and none is needed.
                bytes.extend(part.whole);
            }
        }
        bytes.extend(element.unwrap_or_default());
        self.bytes = ebml::build(id::SIMPLE_TAG, &bytes);
        Ok(())
    }
}

impl Tag {
    /// A tag about a level of the file.
    fn new(level: Option<u64>, kind: TagKind) -> Self {
        let mut target = Vec::new();
        if let Some(level) = level {
            let number = ebml::number_bytes(level, 1);
            target.extend(ebml::build(id::TARGET_LEVEL, &number));
        }
        // Players that know no levels take the title of the album for that of the song otherwise.
        if (level, kind) == (Some(50), TagKind::MatroskaAudio) {
            target.extend(ebml::build(id::TARGET_TYPE, b"ALBUM"));
        }
        Self {
            level,
            attachments: Vec::new(),
            whole: true,
            others: vec![ebml::build(id::TARGETS, &target)],
            simple: Vec::new(),
        }
    }

    fn read(part: &Part) -> io::Result<Self> {
        let mut tag = Self {
            level: None,
            attachments: Vec::new(),
            whole: true,
            others: Vec::new(),
            simple: Vec::new(),
        };
        for part in parts(part.content)? {
            match part.id {
                id::SIMPLE_TAG => {
                    tag.simple.push(Simple::read(&part)?);
                    continue;
                }
                // The tag is put together anew.
                id::CRC => continue,
                id::TARGETS => {
                    for target in parts(part.content)? {
                        // Zero stands for everything there is of the kind.
                        let one = id::TARGET_PARTS.contains(&target.id);
                        tag.whole &= !one || target.number() == Some(0);
                        match target.id {
                            id::TAG_ATTACHMENT_UID => tag.attachments.extend(target.number()),
                            id::TARGET_LEVEL => tag.level = target.number(),
                            id::TARGET_TYPE if LEVEL_50.contains(&target.content) => {
                                tag.level = tag.level.or(Some(50));
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            tag.others.push(part.whole.to_vec());
        }
        Ok(tag)
    }

    fn bytes(&self) -> Vec<u8> {
        let simple = self.simple.iter().map(|simple| simple.bytes.as_slice());
        let others = self.others.iter().map(Vec::as_slice);
        ebml::build(id::TAG, &others.chain(simple).collect::<Vec<_>>().concat())
    }
}

/// What a value has as its language if nobody said which one it is.
const UNKNOWN: &str = "und";

/// What a key stands for, such as `50:TITLE@GER`.
#[derive(Clone, Copy)]
struct Key<'a> {
    level: Option<u64>,
    name: &'a str,
    /// `None` for the main language of the file.
    language: Option<&'a str>,
}

impl<'a> Key<'a> {
    fn new(key: &'a str) -> Self {
        let level = key.split_once(':');
        let level = level.and_then(|(level, name)| Some((Some(level.parse().ok()?), name)));
        let (level, name) = level.unwrap_or((None, key));
        let language = name.rsplit_once('@');
        let language = language.filter(|(_, language)| is_language(language));
        let (name, language) = language.map_or((name, None), |(name, own)| (name, Some(own)));
        Self {
            level,
            name,
            language,
        }
    }

    /// Whether it is a name alone.
    fn is_plain(self) -> bool {
        self.level.is_none() && self.language.is_none()
    }
}

/// A field with lyrics, also at another level or in another language.
pub(super) fn lyrics(name: &str) -> bool {
    Key::new(name).name.eq_ignore_ascii_case("LYRICS")
}

impl Display for Key<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if let Some(level) = self.level {
            write!(f, "{level}:")?;
        }
        write!(f, "{}", self.name.to_uppercase())?;
        if let Some(language) = self.language {
            write!(f, "@{}", language.to_uppercase())?;
        }
        Ok(())
    }
}

/// The one of several codes for a language that the app uses, such as `ger` for `de`. Those with a
/// region stay.
fn one_code(code: &str) -> String {
    let long = languages::long(code).filter(|_| !code.contains('-'));
    long.map_or_else(|| code.to_lowercase(), str::to_owned)
}

/// Whether this can be the code of a language, such as `ger` or `de-AT`.
fn is_language(code: &str) -> bool {
    let mut parts = code.split('-');
    let first = parts
        .next()
        .is_some_and(|first| (2..=3).contains(&first.len()));
    first
        && code.len() <= 35
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Check a key as typed and return it as the app has it, or say which rule it breaks.
pub(super) fn normalize(typed: &str) -> std::result::Result<String, &'static str> {
    if typed.chars().any(char::is_control) {
        return Err(tr!("The name cannot contain control characters."));
    }
    if typed.eq_ignore_ascii_case(TITLE) {
        return Ok(TITLE.to_owned());
    }
    let mut key = Key::new(typed);
    let language = key.language.map(one_code);
    key.language = language.as_deref();
    key.name = key.name.trim();
    let level = key.level;
    if key.name.is_empty() || level.is_some_and(|level| !(1..=255).contains(&level)) {
        return Err(tr!(
            // Translators: 30:MOOD is an example of a Matroska field key.
            "Enter a level, a colon and a name, such as 30:MOOD, or only a name."
        ));
    }
    if !Key::new(key.name).is_plain() || key.name.to_uppercase().starts_with("INFO:") {
        return Err(tr!(
            // Translators: INFO: and INFO:TITLE are literal keys.
            "Enter one level before the name. INFO: only has INFO:TITLE."
        ));
    }
    Ok(key.to_string())
}

impl Matroska {
    /// The tags of a file without any.
    pub(super) fn new(kind: TagKind) -> Self {
        Self {
            kind,
            title: None,
            tags: Vec::new(),
            pictures: Vec::new(),
            skipped_pictures: Vec::new(),
            attached: Box::default(),
        }
    }

    /// Read the tags of a file, or `None` if it has none.
    pub(super) fn read(path: &Path, kind: TagKind, read_art: bool) -> Result<Option<Self>> {
        let mut reader = BufReader::new(File::open(path)?);
        let mut found = Self::new(kind);
        let elements = match index(&mut reader) {
            Ok(index) => {
                found.attached.webm = index.webm;
                index.elements
            }
            // The player can still open a recording with a damaged start.
            Err(error) if error.kind() == io::ErrorKind::InvalidData => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let info = elements.iter().find(|element| element.id == id::INFO);
        if let Some(info) = info {
            let info = content(&mut reader, info, MOST)?;
            let title = parts(&info)?.into_iter().find(|part| part.id == id::TITLE);
            found.title = title
                .map(|title| title.text())
                .filter(|title| !title.is_empty());
        }
        let mut left = MOST;
        for element in &elements {
            match element.id {
                id::TAGS => {
                    let bytes = content(&mut reader, element, left)?;
                    left -= bytes.len() as u64;
                    for part in parts(&bytes)? {
                        // A checksum and fillers can be between them.
                        if part.id == id::TAG {
                            found.tags.push(Tag::read(&part)?);
                        }
                    }
                }
                id::TRACKS => found.links(&mut reader, element)?,
                id::ATTACHMENTS => found.attachments(&mut reader, element, read_art)?,
                _ => {}
            }
        }
        // Even a file with only a font attached has names and IDs to reserve for edits.
        let empty = found.title.is_none() && found.tags.is_empty() && found.attached.is_empty();
        found.attached.targets = found
            .tags
            .iter()
            .filter(|tag| !tag.attachments.is_empty())
            .map(|tag| tag.attachments.clone())
            .collect();
        Ok((!empty).then_some(found))
    }

    pub(super) fn kind(&self) -> TagKind {
        self.kind
    }

    pub(super) fn pictures(&self) -> &[Picture] {
        &self.pictures
    }

    /// The key of each value in each tag. There is none for those that are not about the whole
    /// file, and for those that the app could not tell from others by their key, such as one with
    /// the name `30:A`.
    ///
    /// The first main value of a name says which language that is, as some programs mark all values
    /// as main ones. The key of any other language has its code. By the standard, a value without a
    /// mark is a main one too, but `FFmpeg` does not mark translations. So it only counts without
    /// another one, and not for titles, as the main one is that of the file itself.
    fn keys(&self) -> Vec<Vec<Option<String>>> {
        let plain = |level, simple: &Simple| {
            let (name, language) = (simple.name.as_str(), None);
            Key {
                level,
                name,
                language,
            }
            .to_string()
        };
        let mut main = HashMap::new();
        for wanted in [Some(true), None] {
            for tag in self.tags.iter().filter(|tag| tag.whole) {
                let simple = tag.simple.iter().filter(|simple| simple.main == wanted);
                for simple in simple.filter(|simple| wanted.is_some() || !simple.is_title()) {
                    let first = main.entry(plain(tag.level, simple));
                    first.or_insert(&simple.language);
                }
            }
        }
        let key = |level, simple: &Simple| {
            let plain = plain(level, simple);
            // The app could not tell it from others.
            if !Key::new(&simple.name).is_plain() || matches!(plain.as_str(), TITLE | PICTURE) {
                return None;
            }
            if simple.main != Some(false) && main.get(&plain) == Some(&&simple.language) {
                return Some(plain);
            }
            let language = is_language(&simple.language).then(|| simple.language.to_uppercase());
            Some(format!("{plain}@{}", language?))
        };
        let keys = self.tags.iter().map(|tag| {
            let simple = tag.simple.iter();
            let keys = simple.map(|simple| tag.whole.then(|| key(tag.level, simple)).flatten());
            keys.collect()
        });
        keys.collect()
    }

    pub(super) fn items(&self, describe: fn(&Picture) -> String) -> Items {
        let title = self.title.iter();
        let title = title.map(|title| (TITLE.to_owned(), title.clone(), Value));
        let simple = self.tags.iter().flat_map(|tag| &tag.simple);
        let tags = self.keys().into_iter().flatten().zip(simple);
        let tags = tags.filter_map(|(key, simple)| {
            let (text, kind) = match &simple.value {
                Content::Text(text) => (text.clone(), Value),
                Content::Data(size) => (binary::data(*size), Description),
            };
            Some((key?, text, kind))
        });
        let pictures = self.pictures.iter().map(describe);
        let names = pictures.chain(self.skipped_pictures.iter().cloned());
        let pictures = names.map(|name| (PICTURE.to_owned(), name, Description));
        title.chain(tags).chain(pictures).collect()
    }

    /// Give a key other texts, or take it out if there are none. Texts that stay keep what else
    /// belongs to them, and the others get that of those that go.
    pub(super) fn replace(&mut self, name: &str, texts: &[String]) -> io::Result<()> {
        if name == TITLE {
            self.title = texts.first().cloned();
            return Ok(());
        }
        let key = Key::new(name);
        let keys = self.keys();
        let is_own = |key: &Option<String>| key.as_deref() == Some(name);
        let simple = self.tags.iter().flat_map(|tag| &tag.simple);
        let old = keys.iter().flatten().zip(simple);
        let old = old.filter(|(key, _)| is_own(key));
        let mut old: VecDeque<_> = old.map(|(_, simple)| simple.clone()).collect();
        let first = old.front().cloned();
        let same = texts.iter().map(|text| {
            let place = old.iter().position(|simple| simple.has(text))?;
            old.remove(place)
        });
        let same: Vec<_> = same.collect();
        let new = same.into_iter().zip(texts).map(|(same, text)| {
            if let Some(same) = same {
                return Ok(same);
            }
            if let Some(mut other) = old.pop_front() {
                other.set(text)?;
                return Ok(other);
            }
            match &first {
                Some(first) => first.another(text),
                None => Ok(Simple::new(key.name, key.language, text)),
            }
        });
        let mut new = new.collect::<io::Result<Vec<_>>>()?.into_iter();

        // Where the last value is, behind which further ones go.
        let mut last = None;
        for (index, (tag, keys)) in self.tags.iter_mut().zip(&keys).enumerate() {
            let mut kept = Vec::new();
            for (simple, own) in tag.simple.drain(..).zip(keys) {
                if !is_own(own) {
                    kept.push(simple);
                } else if let Some(simple) = new.next() {
                    kept.push(simple);
                    last = Some((index, kept.len()));
                }
            }
            tag.simple = kept;
        }
        if new.len() > 0 {
            let (tag, at) = last.unwrap_or_else(|| {
                let tag = self.tag(key.level);
                (tag, self.tags[tag].simple.len())
            });
            self.tags[tag].simple.splice(at..at, new);
        }
        if texts.is_empty() && key.language.is_none() {
            self.set_others_aside(key)?;
        }
        self.tags.retain(|tag| !tag.whole || !tag.simple.is_empty());
        Ok(())
    }

    /// Mark what there is of a name as not in the main language. Otherwise the next one would take
    /// the place of a value that the user has removed.
    fn set_others_aside(&mut self, key: Key<'_>) -> io::Result<()> {
        let name = key.name.to_uppercase();
        let tags = self.tags.iter_mut();
        let tags = tags.filter(|tag| tag.whole && tag.level == key.level);
        let others = tags.flat_map(|tag| &mut tag.simple);
        for other in others.filter(|other| other.name.to_uppercase() == name) {
            other.set_aside()?;
        }
        Ok(())
    }

    /// Where the tag about a level is. A new one goes before those about a lower level, as players
    /// that know no levels show the last value of a name.
    fn tag(&mut self, level: Option<u64>) -> usize {
        let whole = |tag: &Tag| tag.whole;
        let same = |tag: &Tag| whole(tag) && tag.level == level;
        if let Some(found) = self.tags.iter().position(same) {
            return found;
        }
        let lower = |tag: &Tag| whole(tag) && tag.level < level;
        let place = self.tags.iter().position(lower).unwrap_or(self.tags.len());
        self.tags.insert(place, Tag::new(level, self.kind));
        place
    }

    /// Take out everything that the app shows of the tags.
    pub(super) fn clear(&mut self) {
        let keys = self.keys();
        for (tag, keys) in self.tags.iter_mut().zip(keys) {
            let mut keys = keys.into_iter();
            tag.simple.retain(|_| keys.next().flatten().is_none());
        }
        self.tags.retain(|tag| !tag.whole || !tag.simple.is_empty());
        self.title = None;
    }
}

/// The parts of a file that players look at before its sound and picture.
struct Index {
    webm: bool,
    /// Everything but the header is in here.
    segment: Element,
    elements: Vec<Element>,
}

/// Find the parts of a file that come before its sound and picture, and those that they say are
/// elsewhere. A file that is still being written, or is cut off, has those that are there.
fn index(reader: &mut (impl Read + Seek)) -> io::Result<Index> {
    let size = reader.seek(io::SeekFrom::End(0))?;
    let mut segment = element(reader, 0)?;
    if segment.id != id::HEADER {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let header = content(reader, &segment, MOST)?;
    let webm = parts(&header)?
        .iter()
        .any(|part| part.id == id::NAME && part.text() == "webm");
    while segment.id != id::SEGMENT {
        segment = element(reader, segment.end.ok_or(io::ErrorKind::InvalidData)?)?;
    }
    let end = segment.end.unwrap_or(size).min(size);
    let mut elements: Vec<Element> = Vec::new();
    let complete = |element: &Element| element.end.is_some_and(|own| own <= end);
    let mut next = segment.content;
    while next < end {
        let Some(found) = element(reader, next).ok().filter(complete) else {
            break;
        };
        if found.id == id::CLUSTER {
            break;
        }
        elements.push(found);
        next = found.end.unwrap_or(end);
        few(&elements)?;
    }
    let mut looked = 0;
    while let Some(list) = elements.get(looked).copied() {
        looked += 1;
        if list.id != id::SEEK_HEAD {
            continue;
        }
        let bytes = content(reader, &list, MOST)?;
        for (listed, position) in entries(&bytes)? {
            let start = segment.content.saturating_add(position);
            let known = elements.iter().any(|element| element.start == start);
            // The list of positions for each second of a film can be long, and nothing here needs
            // it.
            if known || start >= end || matches!(listed, id::CLUSTER | id::CUES) {
                continue;
            }
            let found = element(reader, start).ok().filter(complete);
            elements.extend(found.filter(|found| found.id == listed));
            few(&elements)?;
        }
    }
    elements.sort_by_key(|element| element.start);
    // None can be in another one. What a list says to be there is not an element of its own, and would
    // be read twice.
    elements.dedup_by(|inner, outer| Some(inner.start) < outer.end);
    Ok(Index {
        webm,
        segment,
        elements,
    })
}

/// Check that there are not more elements than any real file has.
fn few(elements: &[Element]) -> io::Result<()> {
    if elements.len() > MANY {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

/// What a list of contents has: the ID of each part, and where it starts in the segment.
fn entries(list: &[u8]) -> io::Result<Vec<(u32, u64)>> {
    let mut entries = Vec::new();
    for seek in parts(list)? {
        if seek.id == id::SEEK {
            entries.extend(entry(&seek)?);
        }
    }
    Ok(entries)
}

fn entry(seek: &Part) -> io::Result<Option<(u32, u64)>> {
    let parts = parts(seek.content)?;
    let number = |id| parts.iter().find(|part| part.id == id)?.number();
    let id = number(id::SEEK_ID).and_then(|id| u32::try_from(id).ok());
    Ok(id.zip(number(id::SEEK_POSITION)))
}

/// What a file that starts like this calls its kind, such as `matroska` or `webm`.
pub(super) fn name(start: &[u8]) -> Option<String> {
    let mut reader = io::Cursor::new(start);
    let header = element(&mut reader, 0).ok()?;
    let header = content(&mut reader, &header, MOST).ok()?;
    let name = parts(&header).ok()?.into_iter();
    let mut name = name.filter(|part| part.id == id::NAME);
    name.next().map(|name| name.text())
}

struct Track {
    kind: Option<u64>,
    /// How it is encoded.
    codec: String,
    /// The bits of each sample.
    bits: Option<u64>,
}

fn track_list(path: &Path) -> io::Result<Vec<Track>> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut found = Vec::new();
    let elements = index(&mut reader)?.elements;
    for list in elements.iter().filter(|part| part.id == id::TRACKS) {
        for track in parts(&content(&mut reader, list, MOST)?)? {
            if track.id == id::TRACK {
                let known = parts(track.content)?;
                let part = |id| known.iter().find(|part| part.id == id);
                let sound = part(id::AUDIO).map(|sound| parts(sound.content));
                let sound = sound.transpose()?.unwrap_or_default();
                let bits = sound.iter().find(|part| part.id == id::BIT_DEPTH);
                found.push(Track {
                    kind: part(id::TRACK_TYPE).and_then(Part::number),
                    codec: part(id::CODEC).map_or_default(Part::text),
                    bits: bits.and_then(Part::number),
                });
            }
        }
    }
    Ok(found)
}

const VIDEO: Option<u64> = Some(1);
const SOUND: Option<u64> = Some(2);

/// Which kinds of tracks a file has. One without a list of them, or with a broken one, has none.
pub(super) fn tracks(path: &Path) -> io::Result<Tracks> {
    let list = match track_list(path) {
        Err(error) if error.kind() == io::ErrorKind::InvalidData => Vec::new(),
        list => list?,
    };
    Ok(Tracks {
        sound: list.iter().any(|track| track.kind == SOUND),
        video: list.iter().any(|track| track.kind == VIDEO),
    })
}

/// Whether the sound of a file is lossless. `None` if it has none, or if its kind can be either.
pub(super) fn has_lossless_sound(path: &Path) -> io::Result<Option<bool>> {
    const LOSSLESS: [&str; 7] = [
        "A_FLAC",
        "A_ALAC",
        "A_PCM/",
        "A_TRUEHD",
        "A_MLP",
        "A_TTA",
        "A_WAVPACK",
    ];
    let sound = sound(path)?.map(|track| track.codec);
    let sound = sound.filter(|codec| !codec.starts_with("A_DTS") && codec != "A_MS/ACM");
    Ok(sound.map(|codec| LOSSLESS.iter().any(|name| codec.starts_with(name))))
}

/// The bits of each sample of the sound in a file, if it says so.
pub(super) fn bits(path: &Path) -> io::Result<Option<u8>> {
    let bits = sound(path)?.and_then(|track| track.bits);
    Ok(bits.and_then(|bits| u8::try_from(bits).ok()))
}

/// The first track with sound.
fn sound(path: &Path) -> io::Result<Option<Track>> {
    let mut list = track_list(path)?.into_iter();
    Ok(list.find(|track| track.kind == SOUND))
}

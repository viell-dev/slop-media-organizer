//! The pictures in the metadata of a file, and edits that add, change and remove them.
//!
//! An [`Edit`] has the pictures of each kind of metadata as they were and as they are to be. A picture
//! that a file has is known by a hash of its bytes, so that the edit of a thousand files needs no more
//! memory than its new pictures. A save compares the first list with the file, writes the second one,
//! and compares that with what it reads back.

mod room;

use std::{borrow::Cow, fs::File, io::Read, path::Path, sync::Arc};

use gtk::glib::{Checksum, ChecksumType};
use lofty::picture::{self as lofty_picture, MimeType, PictureType};

use super::{
    Error, Fields, Format, InFile, ItemContent, Items, Kept, Location, Metadata, Others, Plan,
    TagKind, Use, binary, plan_with, text::PICTURE, values::within,
};
use crate::{tr, tr_count, tr_in, tr_mark, tr_mark_in, translation};
pub use room::has_room;

/// The most bytes that a new picture can have. An Ogg file stores it as text, which is a third longer,
/// and the app reads no item of more than 16 MiB.
pub const LIMIT: usize = 12_000_000;

/// The most characters of a new description, which `ID3v2` limits.
pub const DESCRIPTION: usize = 64;

/// The most bytes that all comments of an Ogg FLAC file can have, less some for the texts.
const OGG_FLAC: usize = (1 << 24) - (1 << 16);

/// What a link to a picture has in place of a format.
const LINK: &str = "-->";

/// How far to look for the start of a picture that Windows has damaged. `ID3v2` allows 64 characters
/// for the description before it, but some programs write more.
const DAMAGE: usize = 1024;

/// Show the text of the **Pictures** column in the selected language. The column and the index keep
/// the English names of the types, as the app finds and sorts files by them.
#[must_use]
pub fn display_text(text: &str) -> Cow<'_, str> {
    // Other pictures than the first one are only counted, as in “Cover (front) (+2)”.
    let (first, others) = text.split_at(text.rfind(" (+").unwrap_or(text.len()));
    let shown = translation::lookup("picture type", first, None, false);
    if shown == first {
        return text.into();
    }
    format!("{shown}{others}").into()
}

/// Why an edit cannot change a picture that goes with the next save of the file anyway.
pub(crate) const REMOVED: &str = tr_mark!(
    // Translators: “it” is a picture that the user cannot edit.
    "A save removes it, as the settings say"
);

const TWO_OF_A_TYPE: &str = tr_mark!("An APE tag can only have one picture of each type");
const TWO_ICONS: &str =
    tr_mark!("A file can only have one picture of each of the two types for icons");
const OGG_FLAC_FULL: &str = tr_mark!("The pictures are too large for an Ogg FLAC file together");

/// What a picture shows, by the number that `ID3v2` and FLAC files store.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Kind(u8);

impl Kind {
    /// Something else, or not known.
    pub const OTHER: Self = Self(0);
    /// The front cover.
    pub const FRONT: Self = Self(3);
    const ICONS: [Self; 2] = [Self(1), Self(2)];

    /// Every kind, with the front cover first and those that are nothing in particular last.
    pub fn all() -> impl Iterator<Item = Self> {
        (3..=20).chain([1, 2, 0]).map(Self)
    }

    /// What it is called.
    #[must_use]
    pub fn title(self) -> String {
        translation::find_in("picture type", self.english_title()).to_owned()
    }

    /// The stable name used for file names, column values and generated ID3 descriptions.
    pub(super) fn english_title(self) -> &'static str {
        match PictureType::from_u8(self.0) {
            PictureType::Other => tr_mark_in!("picture type", "Other"),
            PictureType::Icon => tr_mark_in!("picture type", "Png Icon"),
            PictureType::OtherIcon => tr_mark_in!("picture type", "Icon"),
            PictureType::CoverFront => tr_mark_in!("picture type", "Cover (front)"),
            PictureType::CoverBack => tr_mark_in!("picture type", "Cover (back)"),
            PictureType::Leaflet => tr_mark_in!("picture type", "Leaflet"),
            PictureType::Media => tr_mark_in!("picture type", "Media"),
            PictureType::LeadArtist => tr_mark_in!("picture type", "Lead Artist"),
            PictureType::Artist => tr_mark_in!("picture type", "Artist"),
            PictureType::Conductor => tr_mark_in!("picture type", "Conductor"),
            PictureType::Band => tr_mark_in!("picture type", "Band"),
            PictureType::Composer => tr_mark_in!("picture type", "Composer"),
            PictureType::Lyricist => tr_mark_in!("picture type", "Lyricist"),
            PictureType::RecordingLocation => tr_mark_in!("picture type", "Recording Location"),
            PictureType::DuringRecording => tr_mark_in!("picture type", "During Recording"),
            PictureType::DuringPerformance => tr_mark_in!("picture type", "During Performance"),
            PictureType::ScreenCapture => tr_mark_in!("picture type", "Video Capture"),
            PictureType::BrightFish => tr_mark_in!("picture type", "Fish"),
            PictureType::Illustration => tr_mark_in!("picture type", "Illustration"),
            PictureType::BandLogo => tr_mark_in!("picture type", "Band Logotype"),
            PictureType::PublisherLogo => tr_mark_in!("picture type", "Publisher Logotype"),
            _ => tr_mark_in!("picture type", "Image"),
        }
    }

    /// The text for a picture of this kind with a description in the **Pictures** column.
    fn caption(self, description: &str) -> String {
        binary::caption(PictureType::from_u8(self.0), description)
    }

    /// The key of the item that an APE tag has for it.
    fn ape_key(self) -> Option<&'static str> {
        let keys = &lofty_picture::APE_PICTURE_TYPES;
        keys.get(usize::from(self.0)).copied()
    }

    fn of_ape_key(key: &str) -> Option<Self> {
        let mut keys = lofty_picture::APE_PICTURE_TYPES.iter();
        let place = keys.position(|name| name.eq_ignore_ascii_case(key))?;
        u8::try_from(place).ok().map(Self)
    }

    /// The name of a file with such a picture, without its ending.
    #[must_use]
    pub fn file_name(self) -> String {
        if self == Self::FRONT {
            return "cover".to_owned();
        }
        let title = self.english_title().to_lowercase();
        let title = title.strip_prefix("cover (").unwrap_or(&title);
        title.trim_end_matches(')').replace(' ', "-")
    }

    pub(super) fn code(self) -> u8 {
        self.0
    }

    pub(super) const fn of_code(code: u8) -> Self {
        Self(code)
    }
}

impl From<PictureType> for Kind {
    fn from(kind: PictureType) -> Self {
        Self(kind.as_u8())
    }
}

/// The format of a picture, as its first bytes show it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Encoding {
    /// A JPEG image.
    Jpeg,
    /// A PNG image.
    Png,
    /// A GIF image.
    Gif,
    /// A Windows bitmap.
    Bmp,
    /// A TIFF image.
    Tiff,
    /// A WebP image.
    WebP,
    /// Something that the app does not know.
    Unknown,
}

impl Encoding {
    fn of(bytes: &[u8]) -> Self {
        match bytes {
            [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Self::Png,
            [0xff, 0xd8, ..] => Self::Jpeg,
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Self::Gif,
            [b'B', b'M', ..] => Self::Bmp,
            [b'I', b'I', b'*', 0, ..] | [b'M', b'M', 0, b'*', ..] => Self::Tiff,
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => Self::WebP,
            _ => Self::Unknown,
        }
    }

    /// What it is called.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Unknown => tr!("Unknown format"),
            _ => self.english_title(),
        }
    }

    const fn english_title(self) -> &'static str {
        match self {
            Self::Jpeg => "JPEG",
            Self::Png => "PNG",
            Self::Gif => "GIF",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::WebP => "WebP",
            Self::Unknown => "Unknown format",
        }
    }

    /// The ending for the name of such a file.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Tiff => "tif",
            Self::WebP => "webp",
            Self::Unknown => "bin",
        }
    }

    const fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::Tiff => "image/tiff",
            Self::WebP => "image/webp",
            Self::Unknown => "",
        }
    }
}

/// What tells the bytes of a picture from those of any other one.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Digest {
    hash: [u8; 32],
    size: usize,
}

impl Digest {
    /// For a picture whose bytes do not matter.
    const NONE: Self = Self {
        hash: [0; 32],
        size: 0,
    };

    fn of(bytes: &[u8]) -> Self {
        let mut hash = Checksum::new(ChecksumType::Sha256).expect("GLib knows SHA-256");
        hash.update(bytes);
        let hash = hash.digest().try_into();
        Self {
            hash: hash.expect("SHA-256 has 32 bytes"),
            size: bytes.len(),
        }
    }
}

/// A picture as one kind of metadata has it, or a new one.
///
/// Two are the same if everything about them is, whether or not their bytes are at hand.
#[derive(Clone)]
pub struct Picture {
    /// What it shows.
    pub kind: Kind,
    /// Its description, which can be empty.
    pub description: String,
    /// The format that the metadata states.
    mime: String,
    pub(super) attachment: Option<super::matroska::Attachment>,
    /// Whether it is stored as Windows [leaves it](damaged). The rest is about the picture itself.
    pub(super) is_damaged: bool,
    digest: Digest,
    encoding: Encoding,
    /// Only a new picture has its bytes.
    bytes: Option<Arc<[u8]>>,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        let parts = |picture: &Self| (picture.kind, picture.digest);
        parts(self) == parts(other)
            && self.description == other.description
            && self.mime == other.mime
            && self.attachment == other.attachment
            && self.is_damaged == other.is_damaged
    }
}

impl Eq for Picture {}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind.english_title())?;
        if let Some(name) = self.attachment_name() {
            write!(f, " ({name})")?;
        }
        let description = self.own_description();
        if !description.is_empty() {
            write!(f, " “{description}”")?;
        }
        let encoding = if self.is_link() {
            "Link"
        } else {
            self.encoding.english_title()
        };
        write!(f, ", {encoding}, {}", size(self.size()))?;
        if self.is_damaged {
            f.write_str(", damaged by Windows")?;
        }
        write!(f, " {:02x?}", &self.digest.hash[..4])
    }
}

impl Picture {
    /// A picture that a file has.
    pub(super) fn new(kind: Kind, description: &str, mime: Option<&str>, bytes: &[u8]) -> Self {
        Self {
            kind,
            description: description.to_owned(),
            mime: mime.unwrap_or_default().to_owned(),
            attachment: None,
            is_damaged: false,
            digest: Digest::of(bytes),
            encoding: Encoding::of(bytes),
            bytes: None,
        }
    }

    pub(super) fn of(picture: &lofty_picture::Picture) -> Self {
        Self::new(
            picture.pic_type().into(),
            picture.description().unwrap_or_default(),
            picture.mime_type().map(MimeType::as_str),
            picture.data(),
        )
    }

    /// Read a file with a new picture, which is a front cover without a description at first.
    ///
    /// # Errors
    /// Returns why the app cannot take it, as a sentence.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        let file = File::open(path);
        let limit = LIMIT as u64 + 1;
        file.and_then(|file| file.take(limit).read_to_end(&mut bytes))
            .map_err(|error| tr!("Cannot read the picture: {error}.", error))?;
        Self::with(&bytes)
    }

    /// The same for the bytes of such a file.
    ///
    /// # Errors
    /// Returns why the app cannot take it, as a sentence.
    pub fn with(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > LIMIT {
            return Err(tr!("The picture has more than 12 MB. Make it smaller first.").to_owned());
        }
        let encoding = Encoding::of(bytes);
        if !matches!(encoding, Encoding::Jpeg | Encoding::Png) {
            return Err(
                tr!("Only JPEG and PNG files can be added, as every player shows them.").into(),
            );
        }
        let mime = Some(encoding.mime());
        Ok(Self {
            bytes: Some(bytes.into()),
            ..Self::new(Kind::FRONT, "", mime, bytes)
        })
    }

    /// A replacement keeps the identity of the attached file, even in a selection of many files.
    #[must_use]
    pub(crate) fn replacing(&self, old: &Self) -> Self {
        Self {
            attachment: old.attachment.clone(),
            ..self.clone()
        }
    }

    /// The original file name helps distinguish covers that all have the type Other.
    pub(crate) fn attachment_name(&self) -> Option<&str> {
        self.attachment
            .as_ref()
            .filter(|_| self.kind == Kind::OTHER)
            .map(|file| file.name.as_str())
    }

    /// The same picture with another kind and description. A save writes all of it again, so it is not
    /// damaged any more.
    #[must_use]
    pub fn described(&self, kind: Kind, description: &str) -> Self {
        Self {
            kind,
            description: description.to_owned(),
            is_damaged: false,
            ..self.clone()
        }
    }

    /// Whether Windows has damaged it in the file. The app can still read it, but most programs cannot.
    #[must_use]
    pub fn is_damaged(&self) -> bool {
        self.is_damaged
    }

    /// The same picture as it was before the damage.
    #[must_use]
    pub fn repaired(&self) -> Self {
        self.described(self.kind, &self.description)
    }

    /// Whether it is a picture that no file has yet.
    #[must_use]
    pub fn is_new(&self) -> bool {
        self.bytes.is_some()
    }

    /// The bytes of a new picture.
    #[must_use]
    pub fn bytes(&self) -> Option<&Arc<[u8]>> {
        self.bytes.as_ref()
    }

    /// What tells its bytes from others.
    #[must_use]
    pub fn digest(&self) -> Digest {
        self.digest
    }

    /// How many bytes it has.
    #[must_use]
    pub fn size(&self) -> usize {
        self.digest.size
    }

    /// The format that its bytes are in.
    #[must_use]
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Whether the metadata only says where the picture is.
    #[must_use]
    pub fn is_link(&self) -> bool {
        self.mime == LINK
    }

    /// What it is called in the list of pictures, such as `Cover (back) “Tray”`.
    #[must_use]
    pub fn name(&self) -> String {
        let kind = self.kind.title();
        match (self.attachment_name(), self.own_description()) {
            (None, "") => kind,
            (None, description) => tr!("{kind} “{description}”", kind, description),
            (Some(file), "") => tr!("{kind} ({file})", kind, file),
            (Some(file), description) => {
                tr!("{kind} ({file}) “{description}”", kind, file, description)
            }
        }
    }

    /// What **Info** says about it, such as `Cover (front), JPEG, 240 kB`.
    #[must_use]
    pub fn about(&self) -> String {
        let picture = self.name();
        let format = self.format();
        if self.is_damaged {
            tr!(
                // Translators: A picture in the file, e.g. “Cover (front), JPEG, 240 kB, damaged by Windows”.
                "{picture}, {format}, damaged by Windows",
                picture,
                format
            )
        } else {
            tr!("{picture}, {format}", picture, format)
        }
    }

    /// The description in the place for it. That of a damaged one is not there.
    fn stored_description(&self) -> &str {
        if self.is_damaged {
            ""
        } else {
            &self.description
        }
    }

    /// The text for it in the **Pictures** column.
    fn label(&self) -> String {
        self.kind.caption(self.stored_description())
    }

    /// The same for a picture in this kind of metadata, as MP4 files have only the picture itself.
    #[must_use]
    pub fn about_in(&self, location: Location) -> String {
        if location == Location::Mp4 {
            self.format()
        } else {
            self.about()
        }
    }

    /// The format and the size, such as `JPEG, 240 kB`.
    #[must_use]
    pub fn format(&self) -> String {
        self.facts(None).join(", ")
    }

    /// The format, the width and height if they are known, and the size.
    #[must_use]
    pub fn facts(&self, pixels: Option<(i32, i32)>) -> Vec<String> {
        let encoding = if self.is_link() {
            tr_in!("picture stored as a link", "Link")
        } else {
            self.encoding.title()
        };
        let pixels = pixels.map(|(width, height)| format!("{width} × {height}"));
        let bytes = self.size();
        let length = if bytes < 1000 {
            tr_count!("{bytes} byte", "{bytes} bytes", bytes)
        } else {
            size(bytes)
        };
        let facts = [Some(encoding.to_owned()), pixels, Some(length)];
        facts.into_iter().flatten().collect()
    }

    /// The description, unless the app made it up as `ID3v2` wants a different one for each picture.
    #[must_use]
    pub fn own_description(&self) -> &str {
        let description = self.description.trim();
        let made_up = |title: &str| {
            description.strip_prefix(title).is_some_and(|rest| {
                let number = rest
                    .strip_prefix(" (")
                    .and_then(|rest| rest.strip_suffix(')'));
                rest.is_empty() || number.is_some_and(|number| number.parse::<u32>().is_ok())
            })
        };
        if made_up(self.kind.english_title()) {
            ""
        } else {
            description
        }
    }

    /// The picture as another kind of metadata gets it. What states the format is right then, and a
    /// description that the app made up stays behind.
    pub(super) fn moved(&self) -> Self {
        Self {
            mime: self.encoding.mime().to_owned(),
            ..self.described(self.kind, self.own_description())
        }
    }

    /// Give a picture that comes from another kind of metadata its bytes.
    pub(super) fn fill(&mut self, bytes: &[u8]) {
        self.bytes = Some(bytes.into());
    }

    /// Its key in this kind of metadata, if that can hold a picture of this kind.
    pub(super) fn key(&self, location: Location) -> Option<&'static str> {
        key(location, self.kind)
    }

    /// Give a stored picture the kind and description of this one.
    pub(super) fn build(&self, bytes: Vec<u8>) -> lofty_picture::Picture {
        let mut picture =
            lofty_picture::Picture::unchecked(bytes).pic_type(PictureType::from_u8(self.kind.0));
        if !self.mime.is_empty() {
            picture = picture.mime_type(MimeType::from_str(&self.mime));
        }
        if !self.description.is_empty() {
            picture = picture.description(self.description.clone());
        }
        picture.build()
    }

    pub(super) fn mime(&self) -> &str {
        &self.mime
    }

    /// Its bytes, which are those of a stored picture if it is not new.
    pub(super) fn data<'a>(
        &'a self,
        mut stored: impl Iterator<Item = (&'a Self, &'a [u8])>,
    ) -> Result<&'a [u8], Error> {
        if let Some(bytes) = &self.bytes {
            return Ok(bytes);
        }
        let found = stored.find(|(picture, _)| picture.digest == self.digest);
        found.map(|(_, bytes)| bytes).ok_or(Error::PicturesChanged)
    }
}

/// How large something is, in the units that file managers show.
fn size(bytes: usize) -> String {
    match bytes {
        1 => "1 byte".to_owned(),
        0..1000 => format!("{bytes} bytes"),
        1000..999_500 => format!("{} kB", (bytes + 500) / 1000),
        _ => {
            let tenths = (bytes + 50_000) / 100_000;
            format!("{}.{} MB", tenths / 10, tenths % 10)
        }
    }
}

/// Whether this kind of metadata can hold pictures that the app writes.
#[must_use]
pub const fn holds(location: Location) -> bool {
    matches!(
        location,
        Location::Id3 | Location::Vorbis | Location::Ape | Location::Mp4 | Location::Asf
    ) || location.is_matroska()
}

/// The key of pictures of a kind in a kind of metadata.
fn key(location: Location, kind: Kind) -> Option<&'static str> {
    match location {
        Location::Id3 => Some("APIC"),
        Location::Vorbis => Some(PICTURE),
        Location::Ape => kind.ape_key(),
        Location::Mp4 => Some("covr"),
        Location::Asf => Some("WM/Picture"),
        Location::MatroskaAudio | Location::MatroskaVideo => Some(super::matroska::PICTURE),
        _ => None,
    }
}

/// The picture in a frame of an `ID3v2` tag that Windows has damaged, with its description. `None` if
/// it is not damaged like that.
///
/// When another tag of an MP3 file is changed in the **Properties** window, a description in UTF-8, or
/// in Latin-1 with more than ASCII, goes from its place to the start of the picture. It keeps its bytes
/// and the zero byte at its end, also if there is nothing else of it.
pub(super) fn damaged<'a>(
    encoding: u8,
    description: &str,
    bytes: &'a [u8],
) -> Option<(String, &'a [u8])> {
    // Two letters at the start of a description are enough to look like a BMP image.
    let is_picture = !matches!(Encoding::of(bytes), Encoding::Unknown | Encoding::Bmp);
    if encoding != 0 || !description.is_empty() || is_picture {
        return None;
    }
    let end = bytes.iter().take(DAMAGE).position(|byte| *byte == 0)?;
    let (description, picture) = (&bytes[..end], &bytes[end + 1..]);
    if Encoding::of(picture) == Encoding::Unknown {
        return None;
    }
    let latin = || description.iter().copied().map(char::from).collect();
    let description = str::from_utf8(description).map_or_else(|_| latin(), ToOwned::to_owned);
    Some((description, picture))
}

/// The picture in an item of an APE tag, which does not state its format.
pub(super) fn of_ape(key: &str, bytes: &[u8]) -> Option<lofty_picture::Picture> {
    let kind = Kind::of_ape_key(key)?;
    let end = bytes.iter().position(|byte| *byte == 0)?;
    let name = String::from_utf8_lossy(&bytes[..end]);
    let data = &bytes[end + 1..];
    let encoding = Encoding::of(data);
    let picture = Picture {
        kind,
        description: ape_description(key, &name).to_owned(),
        mime: encoding.mime().to_owned(),
        digest: Digest::NONE,
        attachment: None,
        is_damaged: false,
        encoding,
        bytes: None,
    };
    Some(picture.build(data.to_vec()))
}

/// What an item of an APE tag gets for a picture.
pub(super) fn to_ape(picture: &Picture, data: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let key = picture.kind.ape_key()?;
    Some((
        key,
        [ape_name(key, picture).as_bytes(), &[0], data].concat(),
    ))
}

/// The text in the **Pictures** column for a picture in an APE tag.
pub(super) fn ape_caption(key: &str, name: &str) -> String {
    let kind = Kind::of_ape_key(key).unwrap_or_default();
    kind.caption(ape_description(key, name))
}

/// The description in an APE tag, which is the name of a file. One that is only the key with an ending
/// says nothing.
fn ape_description<'a>(key: &str, name: &'a str) -> &'a str {
    let start = name.get(..key.len());
    let rest = start.filter(|start| start.eq_ignore_ascii_case(key));
    let ending = rest.and_then(|_| name[key.len()..].strip_prefix('.'));
    let is_ending = |ending: &str| {
        (1..=4).contains(&ending.len()) && ending.bytes().all(|byte| byte.is_ascii_alphanumeric())
    };
    if ending.is_some_and(is_ending) {
        ""
    } else {
        name
    }
}

/// The name of a file for a picture in an APE tag. `FFmpeg` takes the format of the picture from its
/// ending.
fn ape_name(key: &str, picture: &Picture) -> String {
    if picture.description.is_empty() {
        return format!("{key}.{}", picture.encoding.extension());
    }
    picture.description.clone()
}

/// The pictures of one kind of metadata before and after an edit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct List {
    /// The kind of metadata.
    pub location: Location,
    /// Those that the file had when it was read.
    pub before: Vec<Picture>,
    /// Those that it is to have.
    pub after: Vec<Picture>,
}

impl List {
    /// Whether it is to have others.
    #[must_use]
    pub fn changes(&self) -> bool {
        self.before != self.after
    }

    /// Whether the user has given a picture that was there already this description.
    pub(super) fn describes(&self, picture: &Picture) -> bool {
        let own = self.before.iter();
        let own = own.filter(|own| own.digest() == picture.digest());
        let mut own = own.peekable();
        own.peek().is_some() && own.all(|own| own.description != picture.description)
    }

    /// The pictures that go, and those that come.
    #[must_use]
    pub fn difference(&self) -> (Vec<&Picture>, Vec<&Picture>) {
        let without = |one: &'_ [Picture], other: &[Picture]| -> Vec<usize> {
            let mut other: Vec<_> = other.iter().collect();
            let places = one.iter().enumerate().filter(|(_, picture)| {
                let found = other.iter().position(|other| other == picture);
                found.map(|place| other.remove(place)).is_none()
            });
            places.map(|(place, _)| place).collect()
        };
        let gone = without(&self.before, &self.after).into_iter();
        let new = without(&self.after, &self.before).into_iter();
        (
            gone.map(|place| &self.before[place]).collect(),
            new.map(|place| &self.after[place]).collect(),
        )
    }
}

/// An edit of the pictures in one file, with a list for each kind of metadata that has any or is to
/// get some.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Edit {
    /// The lists, with those that stay as they are.
    pub lists: Vec<List>,
}

impl Edit {
    /// Whether it leaves everything as it is.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.lists.iter().any(List::changes)
    }

    /// What the **Pictures** column shows for the file after a save of the edit. The library has `kept`
    /// for it, if anything.
    #[must_use]
    pub fn label(&self, data: &Metadata, kept: Option<&Kept>) -> String {
        let plan = self.planned(data, kept);
        let after = plan.as_ref().and_then(Plan::tags);
        after.unwrap_or(&data.tags).picture_text().into_owned()
    }

    /// The picture that the link in the cell opens, which is the first one that the label names.
    #[must_use]
    pub fn first(&self, data: &Metadata, kept: Option<&Kept>) -> Option<Picture> {
        let plan = self.planned(data, kept);
        let edit = plan.as_ref().map_or(self, |plan| &plan.pictures);
        let lists = edit.lists.iter().filter(|list| !list.after.is_empty());
        let list = lists.min_by_key(|list| list.location)?;
        let mut pictures = list.after.iter();
        // An APE tag has them in the order of their keys.
        let first = if list.location == Location::Ape {
            pictures.min_by_key(|picture| picture.key(Location::Ape))
        } else {
            pictures.next()
        };
        first.cloned()
    }

    /// What a save makes of it, unless it refuses the edit.
    fn planned(&self, data: &Metadata, kept: Option<&Kept>) -> Option<Plan> {
        let others = Others {
            pictures: Some(self),
            ..Others::default()
        };
        plan_with(data, &Fields::new(), kept, &others).ok()
    }
}

/// Whether a save can move pictures from one kind of metadata to another, now or with other settings,
/// so that it has to know them. The kind that comes first in such a file usually has all of them.
pub(super) fn can_move(file: InFile<'_>) -> bool {
    let usual = file
        .format
        .metadata()
        .first()
        .map(|(location, _)| *location);
    file.tags.iter().any(|(kind, items)| {
        let location = kind.location();
        if location.is_matroska() {
            return attached_use(file, location) == Use::Remove
                && captions(location, items).next().is_some();
        }
        let goes = file.custom.rules().of(file.format, location) == Use::Take;
        holds(location)
            && (goes || usual != Some(location))
            && captions(location, items).next().is_some()
    })
}

/// The name of each picture in a kind of metadata, with its key.
pub(super) fn captions(location: Location, items: &Items) -> impl Iterator<Item = (&str, &str)> {
    let entries = items.entries().filter(move |(key, _, content)| {
        *content == ItemContent::Description && pictured(location, key)
    });
    entries.map(|(key, name, _)| (key, name))
}

/// The key of each picture that the metadata has but the app cannot read, such as encrypted ones.
pub(super) fn unread<'a>(list: &List, items: &'a Items) -> Vec<&'a str> {
    let location = list.location;
    let mut unread = Vec::new();
    for name in items.keys().filter(|name| pictured(location, name)) {
        let same = |key: &str| super::keys::same_key(location, key, name);
        let stored = captions(location, items);
        let stored = stored.filter(|(key, _)| *key == name).count();
        let known = list
            .before
            .iter()
            .filter_map(|picture| picture.key(location));
        let known = known.filter(|key| same(key)).count();
        unread.extend((known..stored).map(|_| name));
    }
    unread
}

/// The items of a kind of metadata with the pictures of a list in place of those that it has.
pub(super) fn replaced(list: &List, items: &Items) -> Items {
    let location = list.location;
    let is_picture = |(key, _, content): &(&str, &str, ItemContent)| {
        *content == ItemContent::Description && pictured(location, key)
    };
    // Those that could not be read stay.
    let unread = unread(list, items).into_iter();
    let unread = unread.map(|name| (name, Cow::Borrowed("Image")));
    let after = list.after.iter().filter_map(|picture| {
        let caption = picture.label();
        let key = picture.key(location)?;
        // One that stays keeps the capitals and small letters of its key.
        let same = |name: &&str| super::keys::same_key(location, key, name);
        let own = items.keys().find(same);
        let own = own.filter(|_| list.before.contains(picture));
        Some((own.unwrap_or(key), Cow::Owned(caption)))
    });
    let others = items.entries().filter(|entry| !is_picture(entry));
    let others = others.map(|(key, text, content)| (key, Cow::Borrowed(text), content));
    let pictures = unread.chain(after);
    let pictures = pictures.map(|(key, text)| (key, text, ItemContent::Description));
    others.chain(pictures).collect()
}

/// Whether a key holds a picture, not only something about one.
pub(super) fn pictured(location: Location, key: &str) -> bool {
    match location {
        Location::Id3 => key == "APIC",
        Location::Vorbis => key == PICTURE,
        Location::Ape
        | Location::Asf
        | Location::Mp4
        | Location::MatroskaAudio
        | Location::MatroskaVideo => super::keys::binary(location, key),
        _ => false,
    }
}

/// What the settings say about a field with pictures, whatever they say about its kind of metadata.
pub(super) fn chosen(file: InFile<'_>, tag: TagKind, key: &str) -> Use {
    let mut owners = file.custom.owners(tag, key);
    match owners.next() {
        Some((_, slot)) => slot.key.usage,
        None if file.custom.rules().remove_unmapped => Use::Remove,
        None => Use::Ignore,
    }
}

/// Attachments are outside Matroska tags. Only an explicit choice for Pictures removes them.
pub(super) fn attached_use(file: InFile<'_>, location: Location) -> Use {
    let mut keys = file.custom.slots(super::Field::Pictures).iter();
    let key = keys.find(|slot| slot.key.is(location, super::matroska::PICTURE));
    key.map_or(Use::Ignore, |slot| slot.key.usage)
}

/// Whether the header identifies a `WebM` file, including an audio-only one.
#[must_use]
pub(crate) fn webm(file: InFile<'_>) -> bool {
    file.tags.attached.as_ref().is_some_and(|files| files.webm)
}

/// What the settings say about edits in one place. Attachments are separate from the tags.
#[must_use]
pub(crate) fn edit_use(file: InFile<'_>, location: Location) -> Use {
    if location.is_matroska() {
        return attached_use(file, location);
    }
    file.custom.rules().of(file.format, location)
}

/// What a save does with a picture in metadata with this use.
pub(super) fn usage_in(metadata: Use, file: InFile<'_>, tag: TagKind, picture: &Picture) -> Use {
    let key = picture.key(tag.location());
    key.map_or(Use::Ignore, |key| within(metadata, chosen(file, tag, key)))
}

/// What the settings have a save do with a picture in a kind of metadata of a file.
fn usage(file: InFile<'_>, location: Location, picture: &Picture) -> Use {
    if location.is_matroska() {
        return attached_use(file, location);
    }
    let before = file.tags.get(location).map(|(kind, _)| kind);
    let metadata = file.custom.rules().of(file.format, location);
    usage_in(metadata, file, file.kind_after(location, before), picture)
}

/// Whether an edit can change a picture in a kind of metadata of a file, or add it there. Nothing is
/// added to metadata that is only updated.
#[must_use]
pub fn writable(file: InFile<'_>, location: Location, picture: &Picture) -> bool {
    holds(location) && file.format.writes(location) && usage(file, location, picture).writes()
}

/// Whether a save moves a picture from this kind of metadata to another one. An edit can change it
/// before that.
#[must_use]
pub fn moves(file: InFile<'_>, location: Location, picture: &Picture) -> bool {
    holds(location) && !location.is_matroska() && usage(file, location, picture) == Use::Take
}

/// Why an edit cannot change a picture that a file has in a kind of metadata, if so.
#[must_use]
pub fn lock(file: InFile<'_>, location: Location, picture: &Picture) -> Option<&'static str> {
    if writable(file, location, picture) || moves(file, location, picture) {
        return None;
    }
    let rules = file.custom.rules();
    let goes =
        rules.of(file.format, location).removes() || usage(file, location, picture).removes();
    Some(if goes {
        REMOVED
    } else {
        tr_mark!(
            // Translators: “it” is a picture that the user cannot edit.
            "The settings leave it alone"
        )
    })
}

/// Whether a file gets new pictures in this kind of metadata, also if it has none yet.
#[must_use]
pub fn takes_new(file: InFile<'_>, location: Location) -> bool {
    !webm(file) && edit_use(file, location) == Use::Write
}

/// What a list becomes in a file, or why the file cannot have such a list. That is about its new and
/// changed pictures only, as those that are there already can stay.
///
/// # Errors
/// Returns the reason, without a full stop.
pub fn fit(
    format: Format,
    location: Location,
    before: &[Picture],
    mut after: Vec<Picture>,
) -> Result<Vec<Picture>, &'static str> {
    match location {
        // These have neither a type nor a description.
        Location::Mp4 => {
            for picture in &mut after {
                *picture = picture.described(Kind::OTHER, "");
            }
            return Ok(after);
        }
        Location::Ape => {
            for picture in &mut after {
                if before.contains(picture) || picture.description.is_empty() {
                    continue;
                }
                let ending = format!(".{}", picture.encoding.extension());
                if !picture.description.to_lowercase().ends_with(&ending) {
                    picture.description.push_str(&ending);
                }
                let key = picture.key(location).unwrap_or_default();
                if ape_description(key, &picture.description).is_empty() {
                    picture.description.clear();
                }
            }
            for (place, picture) in after.iter().enumerate() {
                if after[..place]
                    .iter()
                    .any(|other| other.kind == picture.kind)
                {
                    return Err(TWO_OF_A_TYPE);
                }
            }
            return Ok(after);
        }
        Location::Id3 => distinguish(before, &mut after),
        Location::Vorbis if format == Format::OggFlac => {
            let sizes = after.iter().map(|picture| {
                let texts = picture.description.len() + picture.mime.len();
                (picture.size() + texts + 64).div_ceil(3) * 4
            });
            if sizes.sum::<usize>() > OGG_FLAC && after != before {
                return Err(OGG_FLAC_FULL);
            }
        }
        _ => {}
    }
    if matches!(location, Location::Id3 | Location::Vorbis) {
        for kind in Kind::ICONS {
            let count = |list: &[Picture]| list.iter().filter(|icon| icon.kind == kind).count();
            if count(&after) > 1 && count(&after) > count(before) {
                return Err(TWO_ICONS);
            }
        }
    }
    Ok(after)
}

/// Give the new and changed pictures of an `ID3v2` tag other descriptions than the rest, as some
/// programs only keep one of several that have the same.
fn distinguish(before: &[Picture], after: &mut [Picture]) {
    // The same picture can be there once more than before.
    let mut known: Vec<_> = before.iter().collect();
    let stays = after.iter().map(|picture| {
        let place = known.iter().position(|known| *known == picture);
        place.map(|place| known.swap_remove(place)).is_some()
    });
    let stays: Vec<_> = stays.collect();
    for place in 0..after.len() {
        if stays[place] {
            continue;
        }
        let picture = &after[place];
        let taken = |name: &str| {
            let mut others = after
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != place);
            // An earlier one has its description by now, and a later one still gets another.
            others.any(|(other, picture)| {
                picture.stored_description() == name && (other < place || stays[other])
            })
        };
        if !taken(&picture.description) {
            continue;
        }
        let title = if picture.description.is_empty() {
            picture.kind.english_title().to_owned()
        } else {
            picture.description.clone()
        };
        let numbered = (2..).map(|number| {
            let number = format!(" ({number})");
            let start = title.chars().take(DESCRIPTION - number.len());
            start.chain(number.chars()).collect()
        });
        let mut names = std::iter::once(title.clone()).chain(numbered);
        let name = names
            .find(|name| !taken(name))
            .expect("there is always another number");
        after[place].description = name;
    }
}

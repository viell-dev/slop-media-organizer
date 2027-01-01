//! What the user decided about tags: tags of their own, the fields in which files store any tag, and
//! what a save does to the metadata of files.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::{Arc, LazyLock},
};

use super::{
    Field, Format, Id3Version, Items, Location, TagKind, Use, dsd,
    keys::{
        R128_ALBUM_GAIN, R128_TRACK_GAIN, RELEASE, binary, built_in, pair, rating_scale,
        release_key, same_key,
    },
    matroska, musicians,
    rating::Scale,
    text,
};
use crate::{order, subtracks, tr};

mod defaults;

/// Stable identity of a custom tag.
///
/// It is never given to another tag, so a column setting that names it survives a rename and
/// cannot come to mean a later tag.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CustomId(pub u32);

/// ID3 text and link frames that hold something other than plain text, or that are stored together
/// with others.
const SPECIAL_FRAMES: [&str; 13] = [
    "WXXX", "TXXX", "TCON", "TRCK", "TPOS", "TIPL", "TDEN", "TDTG", "TYER", "TDAT", "TIME", "TRDA",
    "TORY",
];

/// The MP4 atom for the date of a song. It is text, which another tag can have.
const MP4_DATE: &str = "©day";

impl Location {
    /// The key a new tag with this name gets, if one is filled in.
    fn default_for(self, name: &str) -> Option<String> {
        match self {
            Self::Id3 => Some(format!("TXXX:{name}")),
            Self::Vorbis => Some(name.to_uppercase()),
            Self::Asf | Self::Ape => Some(name.to_owned()),
            Self::Mp4 => Some(format!("----:com.apple.iTunes:{name}")),
            Self::MatroskaAudio | Self::MatroskaVideo => {
                Some(name.to_uppercase().replace(' ', "_"))
            }
            Self::Riff | Self::Aiff | Self::Dsdiff | Self::Lyrics3 | Self::Id3v1 => None,
        }
    }

    /// Check a key as typed and return it as stored, or say which rule it breaks. One that the app
    /// does not take text from and does not store any in can be of any item.
    fn normalize(self, typed: &str, usage: Use) -> Result<String, &'static str> {
        let text = usage.reads();
        match self {
            Self::Id3 => normalize_id3(typed, text),
            Self::Vorbis => {
                if !typed.chars().all(|c| matches!(c, ' '..='}') && c != '=') {
                    return Err(tr!(
                        "Use only ASCII letters, digits, spaces and punctuation, without = or ~."
                    ));
                }
                let key = typed.to_ascii_uppercase();
                if text && binary(self, &key) {
                    return Err(tr!(
                        "This field holds a picture. It can only be ignored or removed."
                    ));
                }
                Ok(key)
            }
            Self::Asf => {
                if typed.contains('\0') || !(1..32767).contains(&typed.encode_utf16().count()) {
                    return Err(tr!(
                        "Use a name that fits in 65,534 bytes of UTF-16 including its end."
                    ));
                }
                if text && binary(self, typed) {
                    return Err(tr!(
                        "This field holds a picture. It can only be ignored or removed."
                    ));
                }
                Ok(fixed(typed, &super::asf::FIXED).unwrap_or_else(|| typed.to_owned()))
            }
            Self::Ape => {
                if !(2..=255).contains(&typed.len()) {
                    return Err(tr!("Use 2 to 255 characters."));
                }
                if !typed.chars().all(|c| matches!(c, ' '..='~')) {
                    return Err(tr!(
                        "Use only ASCII letters, digits, spaces and punctuation."
                    ));
                }
                if ["ID3", "TAG", "OGGS", "MP+"]
                    .iter()
                    .any(|reserved| reserved.eq_ignore_ascii_case(typed))
                {
                    return Err(tr!("APE tags reserve this key."));
                }
                if text && binary(self, typed) {
                    return Err(tr!(
                        "This field holds a picture. It can only be ignored or removed."
                    ));
                }
                Ok(typed.to_owned())
            }
            Self::Mp4 => normalize_mp4(typed, text),
            Self::MatroskaAudio | Self::MatroskaVideo => matroska::normalize(typed),
            Self::Riff => {
                if typed.len() != 4 || !typed.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(tr!(
                        "Use exactly four ASCII letters or digits, such as ISBJ."
                    ));
                }
                Ok(typed.to_ascii_uppercase())
            }
            Self::Aiff => fixed(typed, &text::AIFF).ok_or_else(|| {
                tr!(
                    // Translators: Keep the five chunk IDs as written, including (c).
                    "AIFF files only have the text chunks NAME, AUTH, (c), ANNO and COMT."
                )
            }),
            Self::Dsdiff => fixed(typed, &dsd::Text::FIELDS).ok_or_else(|| {
                tr!(
                    "DSDIFF files only have the fields DITI and DIAR, for the title and the artist."
                )
            }),
            Self::Lyrics3 => fixed(typed, &text::LYRICS3).ok_or_else(|| {
                tr!("Lyrics3 tags only have the fields ETT, EAR, EAL, AUT, INF, LYR and IMG.")
            }),
            Self::Id3v1 => fixed(typed, &text::ID3V1).ok_or_else(|| {
                tr!(
                    // Translators: The seven field names are literal keys. Keep them in English.
                    "ID3v1 tags only have the fields Title, Artist, Album, Year, Comment, Track \
                     and Genre."
                )
            }),
        }
    }
}

/// One of the few fields that a kind of metadata has.
fn fixed(typed: &str, known: &[&str]) -> Option<String> {
    let mut known = known.iter();
    let known = known.find(|key| key.trim().eq_ignore_ascii_case(typed));
    known.map(|&key| key.to_owned())
}

fn normalize_mp4(typed: &str, text: bool) -> Result<String, &'static str> {
    if typed.chars().any(char::is_control) {
        return Err(tr!("The atom cannot contain control characters."));
    }
    if (!text || super::binary::readable(Location::Mp4, typed)) && text::mp4_bytes(typed).is_some()
    {
        return Ok(typed.to_owned());
    }
    if typed.eq_ignore_ascii_case(MP4_DATE) {
        return Ok(MP4_DATE.to_owned());
    }
    let (mean, name) = typed
        .strip_prefix("----:")
        .and_then(|rest| rest.split_once(':'))
        .ok_or_else(|| {
            tr!(
                // Translators: Keep the ----: prefix, colons and the example key as written.
                "Use ----:namespace:name, such as ----:com.apple.iTunes:MOOD."
            )
        })?;
    if mean.is_empty() || name.is_empty() {
        return Err(tr!("Enter both a namespace and a name after ----:"));
    }
    Ok(typed.to_owned())
}

fn normalize_id3(typed: &str, text: bool) -> Result<String, &'static str> {
    let after = |prefix: &str| {
        let start = typed.get(..prefix.len())?;
        start
            .eq_ignore_ascii_case(prefix)
            .then(|| &typed[prefix.len()..])
    };
    let control = |text: &str| text.chars().any(char::is_control);
    for id in super::binary::FAMILIES {
        if let Some(owner) = after(id).and_then(|tail| tail.strip_prefix(':')) {
            if control(owner) {
                return Err(tr!("The owner cannot contain control characters."));
            }
            return Ok(format!("{id}:{owner}"));
        }
    }
    for prefix in ["TXXX:", "WXXX:", "COMM:", "USLT:"] {
        let Some(description) = after(prefix) else {
            continue;
        };
        if description.is_empty() {
            return Err(tr!(
                "Enter the description of the frame after its ID and the colon."
            ));
        }
        if control(description) {
            return Err(tr!("The description cannot contain control characters."));
        }
        return Ok(format!("{prefix}{description}"));
    }
    if let Some(credited) = after(text::CREDIT) {
        if credited.is_empty() {
            return Err(tr!("Enter the role of the people after TIPL:"));
        }
        if control(credited) {
            return Err(tr!("The role cannot contain control characters."));
        }
        return Ok(format!("{}{}", text::CREDIT, text::role(credited)));
    }
    if after("TMCL:").is_some() {
        return Err(tr!(
            "A tag has all musicians or none. Enter TMCL without an instrument."
        ));
    }
    let frame = typed.to_ascii_uppercase();
    // The app has each user text or web address with its description, and each credit with its
    // role.
    match frame.as_str() {
        "TXXX" | "WXXX" => {
            return Err(tr!(
                "Enter a colon and the description of the frame after its ID."
            ));
        }
        "TIPL" | "IPLS" => {
            return Err(tr!(
                // Translators: TIPL: is a literal frame identifier followed by a colon.
                "Enter TIPL: and the role of the people."
            ));
        }
        _ => {}
    }
    if frame.len() != 4 || !frame.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(tr!(
            // Translators: TXXX: and TRSO are literal frame identifiers.
            "Use TXXX: and a description, or the ID of a frame, such as TRSO."
        ));
    }
    // Only ordinary T and W frames can be assigned as text to an arbitrary tag.
    // Other text formats such as MVIN need their own built-in mapping.
    if text
        && frame != "PCNT"
        && (!frame.starts_with(['T', 'W']) || SPECIAL_FRAMES.contains(&frame.as_str()))
    {
        return Err(tr!(
            "This frame does not hold plain text, so it can only be ignored or removed. Use TXXX: \
             and a description for text."
        ));
    }
    Ok(frame)
}

/// A field in which files store a tag.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct NativeKey {
    /// The kind of metadata it is in.
    pub location: Location,
    /// The key as the metadata names it.
    pub name: String,
    /// What the app does with it.
    pub usage: Use,
    /// Whether the user leaves the use to the app, so that it follows what a later version does with
    /// it. Only a [field that a standard tag has by default](Self::usual) can.
    pub default: bool,
}

impl NativeKey {
    /// A key to read and write, or only to read where the app cannot write.
    #[must_use]
    pub fn new(location: Location, name: impl Into<String>) -> Self {
        let written = location != Location::Lyrics3;
        Self {
            location,
            name: name.into(),
            usage: if written { Use::Write } else { Use::Read },
            default: false,
        }
    }

    /// The key for a text of this name that belongs to no tag, if this kind of metadata can have one.
    pub(super) fn named(location: Location, name: &str) -> Option<Self> {
        let key = location.normalize(&location.default_for(name)?, Use::Write);
        Some(Self::new(location, key.ok()?))
    }

    /// The same key with a use that the user chose.
    #[must_use]
    pub fn with(self, usage: Use) -> Self {
        Self {
            usage,
            default: false,
            ..self
        }
    }

    /// What the app does with this key of a tag by default, if the tag has it then. Custom tags have
    /// no defaults.
    #[must_use]
    pub fn usual(&self, field: Field) -> Option<Use> {
        self.usual_of(field).map(|usual| usual.usage)
    }

    fn usual_of(&self, field: Field) -> Option<&'static Self> {
        built_in(field).iter().find(|usual| usual.same(self))
    }

    /// The same text can have timing marks, line breaks and semicolons in any lyrics field.
    pub(super) fn lyrics(&self) -> bool {
        match self.location {
            Location::Id3 if self.name.starts_with("USLT:") => true,
            Location::MatroskaAudio | Location::MatroskaVideo => matroska::lyrics(&self.name),
            _ => self.usual(Field::Lyrics).is_some(),
        }
    }

    /// Whether it is a role in the list of all people that ID3 has.
    pub(crate) fn is_role(&self) -> bool {
        self.location == Location::Id3 && self.name.starts_with(text::CREDIT)
    }

    /// Whether it is the list of musicians that ID3 has.
    pub(crate) fn is_musicians(&self) -> bool {
        self.is(Location::Id3, musicians::LIST)
    }

    /// The frame ID of an individually named owner.
    #[must_use]
    pub(crate) fn family(&self) -> Option<&str> {
        (self.location == Location::Id3)
            .then(|| super::binary::family(&self.name))
            .flatten()
    }

    /// The frame ID alone when the field names an empty owner.
    #[must_use]
    pub fn empty_owner(&self) -> Option<&str> {
        self.family().filter(|id| self.name.len() == id.len() + 1)
    }

    /// A catch-all covers only the owners that have no entry of their own.
    #[must_use]
    pub fn catch_all(&self) -> bool {
        self.location == Location::Id3 && super::binary::FAMILIES.contains(&self.name.as_str())
    }

    /// Whether Edit Tag can move one key past the other without changing read priority.
    #[must_use]
    pub fn can_move_past(&self, other: &Self) -> bool {
        !self.catch_all() && self.order() == other.order()
    }

    pub(super) fn order(&self) -> (bool, bool) {
        (self.catch_all(), self.usage == Use::Read)
    }

    /// Whether this item is managed as a unit without a text value.
    #[must_use]
    pub fn is_binary(&self) -> bool {
        binary(self.location, &self.name)
    }

    /// Whether this item is a picture that the app can write, if it is one of the pictures of a file.
    #[must_use]
    pub fn holds_picture(&self) -> bool {
        super::pictures::pictured(self.location, &self.name)
    }

    /// Some MP4 atoms give a number but need a specific binary layout to write one.
    #[must_use]
    pub fn accepts_text(&self) -> bool {
        if self.is(Location::Id3, super::binary::MUSICBRAINZ) {
            return true;
        }
        !(self.is_binary()
            || super::binary::readable(self.location, &self.name)
            || self.location == Location::Mp4
                && matches!(
                    self.name.as_str(),
                    "cnID" | "atID" | "cmID" | "geID" | "sfID"
                ))
    }

    /// Whether a stored field belongs to this key, including older ID3 date frames.
    pub(super) fn names(&self, kind: TagKind, stored: &str) -> bool {
        self.location == kind.location() && text::names(self.location, &self.name, stored)
    }

    /// The choices that are valid for this field of this tag. A custom tag can have an
    /// arbitrary frame or atom for removal, even if the app has no reader for it.
    #[must_use]
    pub fn uses(&self, field: Field) -> &'static [Use] {
        let allowed = |usage| Custom::normalized(field, &self.clone().with(usage)).is_ok();
        if field == Field::Pictures && self.holds_picture() {
            &[Use::Write, Use::Remove, Use::Ignore]
        } else if field == Field::Subtracks && allowed(Use::Update) {
            // Where a new list goes is no matter of the field.
            &Use::ALL[1..]
        } else if self.accepts_text() && allowed(Use::Write) {
            &Use::ALL
        } else if allowed(Use::Read) {
            &[Use::Read, Use::Take, Use::Remove, Use::Ignore]
        } else {
            &[Use::Remove, Use::Ignore]
        }
    }

    /// Whether two keys name the same item.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        self.is(other.location, &other.name)
    }

    /// Whether this is the key of an item.
    pub(crate) fn is(&self, location: Location, name: &str) -> bool {
        self.location == location && same_key(location, &self.name, name)
    }
}

/// A field that rules out a bulk choice can only have two or three uses.
fn restricted(tag: &str, field: &str, choices: &[Use]) -> String {
    match choices {
        [first, second] => tr!(
            // Translators: {field} is a key like COVERARTMIME. The choices are menu labels.
            "{tag} ({field}) only allows {first} or {second}. Use Edit Tag to set individual \
             fields.",
            tag,
            field,
            first = first.title(),
            second = second.title()
        ),
        [first, second, third] => tr!(
            // Translators: {field} is a key like APIC. The choices are menu labels.
            "{tag} ({field}) only allows {first}, {second} or {third}. Use Edit Tag to set \
             individual fields.",
            tag,
            field,
            first = first.title(),
            second = second.title(),
            third = third.title()
        ),
        _ => unreachable!("the longer lists include every bulk choice"),
    }
}

/// Put the keys that are only read behind the others, so that a new value is the one that shows.
fn in_order(mut keys: Vec<NativeKey>) -> Vec<NativeKey> {
    keys.sort_by_key(NativeKey::order);
    keys
}

/// A tag defined by the user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomTag {
    /// The tag's stable identity.
    pub id: CustomId,
    /// The name as entered, without any extra text that tells the column apart.
    pub name: String,
    /// The keys of all kinds of metadata in the order they are tried.
    pub keys: Vec<NativeKey>,
}

impl CustomTag {
    /// A new definition with the usual keys for a name, as typed. They still need a
    /// [check](Custom::checked).
    #[must_use]
    pub fn named(id: CustomId, name: &str) -> Self {
        let name = name.trim();
        let locations = Location::ALL.into_iter().filter(|_| !name.is_empty());
        let keys = locations.filter_map(|location| Some((location, location.default_for(name)?)));
        Self {
            id,
            name: name.to_owned(),
            keys: keys
                .map(|(location, key)| NativeKey::new(location, key))
                .collect(),
        }
    }
}

/// What a save does to the metadata of files, whatever is in it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rules {
    /// The uses of the kinds of metadata in each format that the user chose.
    chosen: BTreeMap<(Format, Location), Use>,
    foreign: Use,
    /// The version of `ID3v2` that a save writes.
    pub id3: Id3Version,
    /// Whether a save takes every item out of the metadata that it writes that is in the list of
    /// no tag.
    pub remove_unmapped: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            chosen: BTreeMap::new(),
            foreign: Use::Read,
            id3: Id3Version::default(),
            remove_unmapped: false,
        }
    }
}

impl Rules {
    /// What the app does with a kind of metadata in files of a format. One that does not
    /// [belong](Format::metadata) there has the use that is the same for all of those.
    #[must_use]
    pub fn of(&self, format: Format, location: Location) -> Use {
        let mut own = format.metadata().iter();
        let Some((_, usual)) = own.find(|(own, _)| *own == location) else {
            return self.foreign;
        };
        let chosen = self.chosen.get(&(format.settings(), location));
        let chosen = chosen.filter(|usage| !usage.writes() || format.writes(location));
        *chosen.unwrap_or(usual)
    }

    /// Choose what the app does with a kind of metadata in files of a format.
    pub fn choose(&mut self, format: Format, location: Location, usage: Use) {
        if usage == Self::default().of(format, location) {
            self.chosen.remove(&(format.settings(), location));
        } else {
            self.chosen.insert((format.settings(), location), usage);
        }
    }

    /// The uses that differ from the usual ones.
    pub fn chosen(&self) -> impl Iterator<Item = (Format, Location, Use)> {
        let chosen = self.chosen.iter();
        chosen.map(|(&(format, location), &usage)| (format, location, usage))
    }

    /// What the app does with metadata that does not belong in the format of its file.
    #[must_use]
    pub fn foreign(&self) -> Use {
        self.foreign
    }

    /// Choose what the app does with metadata that does not belong. It is never written.
    pub fn choose_foreign(&mut self, usage: Use) {
        if !usage.writes() {
            self.foreign = usage;
        }
    }
}

/// What a key holds of its field.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Form {
    /// All of it.
    Text,
    /// A date, which can have other separators than the app writes.
    Date,
    /// A rating on this scale.
    Rating(Scale),
    /// Gain in units of 1/256 dB relative to -23 LUFS.
    R128,
    /// A split with bars around the names.
    Bars,
    /// Musicians with their instruments.
    Musicians,
    /// A release type, status or medium from a shared field.
    Release(Field),
    /// A number, perhaps with its total after a slash.
    Number,
    /// The total after the slash behind its number.
    Total,
}

/// A key in the list of a field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Slot {
    pub(super) key: NativeKey,
    pub(super) form: Form,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Definitions {
    /// In the order of their identities, which is the order they were created in.
    tags: Vec<CustomTag>,
    /// Longer labels for custom tags that have the name of a built-in tag in this language.
    /// The language stays the same until the next start.
    longer: BTreeMap<CustomId, String>,
    /// The keys of the standard tags that the user changed, of [every part](Field::panels) of such a
    /// tag. Those of the others are the default ones.
    ///
    /// Such a list also has the default keys that another tag was given, which has them instead. An
    /// index that another version wrote can lack [some](Custom::completed).
    chosen: BTreeMap<Field, Vec<NativeKey>>,
    /// Every field once, in the order that the user wants to see them.
    order: Vec<Field>,
    hidden: BTreeSet<Field>,
    rules: Rules,
    /// Whether a save [leaves](Custom::leaving_lists) the lists of subtracks where they are.
    lists_stay: bool,
    /// The keys of every field, which follow from the definitions.
    slots: BTreeMap<Field, Vec<Slot>>,
}

impl Definitions {
    fn new() -> Self {
        let mut definitions = Self {
            tags: Vec::new(),
            longer: BTreeMap::new(),
            chosen: BTreeMap::new(),
            order: Field::ALL.into(),
            hidden: Field::ALL
                .into_iter()
                .filter(|f| f.starts_hidden() && f.has_column())
                .collect(),
            rules: Rules::default(),
            lists_stay: false,
            slots: BTreeMap::new(),
        };
        definitions.list();
        definitions
    }

    /// The keys that the user gave to a field, or `None` if it has the default ones.
    fn chosen(&self, field: Field) -> Option<&[NativeKey]> {
        match field {
            Field::Custom(id) => {
                let tag = self.tags.iter().find(|tag| tag.id == id);
                Some(tag.map_or(&[], |tag| &tag.keys))
            }
            _ => self.chosen.get(&field).map(Vec::as_slice),
        }
    }

    /// Give a field these keys, or with `None` the default ones.
    fn choose(&mut self, field: Field, keys: Option<Vec<NativeKey>>) {
        let mut keys = keys.unwrap_or_else(|| built_in(field).to_vec());
        for key in &mut keys {
            key.default &= key.usual(field) == Some(key.usage);
        }
        keys.sort_by_key(NativeKey::order);
        if let Field::Custom(id) = field {
            if let Some(tag) = self.tags.iter_mut().find(|tag| tag.id == id) {
                tag.keys = keys;
            }
            return;
        }
        self.chosen.insert(field, keys);
        self.gather(field.companion_of().unwrap_or(field));
    }

    /// The same for a change by the user, which goes for every tag that shares the key.
    fn change(&mut self, field: Field, keys: Option<Vec<NativeKey>>) {
        if !RELEASE.contains(&field) {
            return self.choose(field, keys);
        }
        let before = self.chosen(field).unwrap_or_else(|| built_in(field));
        let before = before.to_vec();
        self.choose(field, keys);
        let after = self.chosen(field).unwrap_or_else(|| built_in(field));
        let changed = after.iter().filter(|key| !before.contains(key));
        self.share(field, &changed.cloned().collect::<Vec<_>>());
    }

    /// Have the other release tags use these keys of a field as it does, as far as they share them. The
    /// one item cannot be removed for one of its tags and left for another.
    fn share(&mut self, field: Field, shared: &[NativeKey]) {
        if !RELEASE.contains(&field) {
            return;
        }
        let shared = shared.iter();
        let shared: Vec<_> = shared
            .filter(|key| release_key(key.location, &key.name))
            .collect();
        for other in RELEASE.into_iter().filter(|other| *other != field) {
            let keys = self.chosen(other).unwrap_or_else(|| built_in(other));
            let mut keys = keys.to_vec();
            for key in &shared {
                let Some(index) = keys.iter().position(|listed| listed.same(key)) else {
                    continue;
                };
                let key = NativeKey::clone(key);
                if key.default {
                    keys.remove(index);
                    defaults::place(&mut keys, other, key);
                } else {
                    keys[index] = key;
                }
            }
            self.choose(other, Some(keys));
        }
    }

    /// Have the lists of every part of a tag if any of them is not the default one, or of none.
    fn gather(&mut self, tag: Field) {
        let mut parts = tag.panels();
        let changed = parts.any(|part| {
            let keys = self.chosen.get(&part);
            keys.is_some_and(|keys| keys != built_in(part))
        });
        for part in tag.panels() {
            if changed {
                let keys = self.chosen.entry(part);
                keys.or_insert_with(|| built_in(part).to_vec());
            } else {
                self.chosen.remove(&part);
            }
        }
    }

    /// Find out the keys of every field. A default key goes to another tag that was given it.
    fn list(&mut self) {
        let custom = self.tags.iter().map(|tag| Field::Custom(tag.id));
        let fields: Vec<_> = Field::ALL.into_iter().chain(custom).collect();
        let given = fields.iter().flat_map(|&field| {
            let keys = self.chosen(field).unwrap_or_default().iter();
            let given = keys.filter(move |key| key.usual_of(field).is_none());
            given.map(move |key| (field, key))
        });
        let given: Vec<_> = given.collect();
        let keys = |field| -> Vec<_> {
            let keys = self.chosen(field).unwrap_or_else(|| built_in(field));
            let taken = |key: &NativeKey| {
                let mut given = given.iter();
                given.any(|(other, taken)| {
                    taken.same(key) && !together(*other, field, key.location, &key.name)
                })
            };
            let keys = keys.iter();
            keys.filter(|key| key.usual_of(field).is_none() || !taken(key))
                .cloned()
                .collect()
        };
        let lists: BTreeMap<_, _> = fields.iter().map(|&field| (field, keys(field))).collect();
        let slots = lists.iter().map(|(&field, keys)| {
            let form = |key: &NativeKey| match pair(field) {
                _ if key.is_musicians() => Form::Musicians,
                _ if field == Field::Rating => Form::Rating(rating_scale(key.location, &key.name)),
                _ if key.family() == Some(super::binary::RATING) => Form::Rating(Scale::Number),
                Some((number, total)) if total == field => {
                    // The number is in such a key even if its tag no longer has that.
                    let mut numbers = lists[&number].iter().chain(built_in(number));
                    if numbers.any(|number| number.same(key)) {
                        Form::Total
                    } else {
                        Form::Text
                    }
                }
                Some(_) => Form::Number,
                None if key.location == Location::Vorbis
                    && matches!(
                        (field, key.name.as_str()),
                        (Field::ReplayGainTrackGain, R128_TRACK_GAIN)
                            | (Field::ReplayGainAlbumGain, R128_ALBUM_GAIN)
                    ) =>
                {
                    Form::R128
                }
                None if field == Field::ArtistSplit && super::barred(key) => Form::Bars,
                None if RELEASE.contains(&field) && release_key(key.location, &key.name) => {
                    Form::Release(field)
                }
                None if field.is_date() => Form::Date,
                None => Form::Text,
            };
            let slots = keys.iter().map(|key| Slot {
                form: form(key),
                key: key.clone(),
            });
            (field, slots.collect())
        });
        self.slots = slots.collect();
    }
}

/// Whether two tags may share this key. A number and its total can share any of their
/// keys. Release type, status and medium share only the keys with Helium's numbers.
fn together(one: Field, other: Field, location: Location, name: &str) -> bool {
    one == other
        || pair(one).is_some_and(|(number, total)| [number, total].contains(&other))
        || RELEASE.contains(&one) && RELEASE.contains(&other) && release_key(location, name)
}

/// The user's definitions: custom tags, in the order they were created, the keys chosen for
/// standard fields, the order in which to list all of them, and the [`Rules`].
///
/// A tag reads the first of its keys that has a value, and a save does with each what its [`Use`]
/// says. A key of a standard field [follows the app](NativeKey::default) until the user chooses what
/// to do with it. If no key of a tag has room for a value in a file, only the library keeps that.
///
/// Cloning shares the definitions, so every file's metadata can carry the set it was read with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Custom(Arc<Definitions>);

impl Default for Custom {
    fn default() -> Self {
        static USUAL: LazyLock<Arc<Definitions>> = LazyLock::new(|| Definitions::new().into());
        Self(Arc::clone(&USUAL))
    }
}

impl Custom {
    fn change(&mut self, change: impl FnOnce(&mut Definitions)) {
        let definitions = Arc::make_mut(&mut self.0);
        change(definitions);
        definitions.list();
    }

    /// The custom tags in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &CustomTag> {
        self.0.tags.iter()
    }

    /// Every field there is: the standard ones and then these tags. Lists of them for the user have
    /// an [order](Self::order) of their own.
    pub fn fields(&self) -> impl Iterator<Item = Field> {
        let custom = self.iter().map(|tag| Field::Custom(tag.id));
        Field::ALL.into_iter().chain(custom)
    }

    /// Every field there is, in the order that the user wants to see them.
    #[must_use]
    pub fn order(&self) -> &[Field] {
        &self.0.order
    }

    /// The tags with columns, in the chosen order.
    pub fn columns(&self) -> impl Iterator<Item = Field> {
        let order = self.order().iter().copied();
        order.filter(|field| !self.hidden(*field))
    }

    /// The columns that can supply text for search and names.
    pub fn text_columns(&self) -> impl Iterator<Item = Field> {
        self.columns().filter(|field| field.has_text_column())
    }

    /// Hidden tags keep their fields and values, but are unavailable as columns and choices.
    #[must_use]
    pub fn hidden(&self, field: Field) -> bool {
        !field.has_column() || self.0.hidden.contains(&field)
    }

    /// Change whether a tag with a column is offered outside Tag Mapping.
    pub fn set_hidden(&mut self, field: Field, hidden: bool) {
        if field.has_column() && self.hidden(field) != hidden {
            let definitions = Arc::make_mut(&mut self.0);
            if hidden {
                definitions.hidden.insert(field);
            } else {
                definitions.hidden.remove(&field);
            }
        }
    }

    /// List the fields in another order. Those it lacks come where they usually are.
    pub fn reorder(&mut self, order: impl IntoIterator<Item = Field>) {
        let all: Vec<_> = self.fields().collect();
        let complete = order::complete(order, &all);
        // Earlier orders could interleave groups. Gather each at its first member.
        let mut groups = BTreeSet::new();
        let mut order = Vec::with_capacity(all.len());
        for &field in &complete {
            if let Some(group) = field.group() {
                if groups.insert(group) {
                    order.extend(complete.iter().filter(|f| f.group() == Some(group)));
                }
            } else {
                order.push(field);
            }
        }
        Arc::make_mut(&mut self.0).order = order;
    }

    /// Move a field to another position in the order.
    pub fn move_field(&mut self, from: usize, to: usize) {
        let mut order = self.order().to_vec();
        let field = order.remove(from);
        order.insert(to, field);
        self.reorder(order);
    }

    /// The number of custom tags.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.tags.len()
    }

    /// Whether there are no custom tags.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.tags.is_empty()
    }

    /// The custom tag with this identity.
    #[must_use]
    pub fn get(&self, id: CustomId) -> Option<&CustomTag> {
        self.0.tags.iter().find(|tag| tag.id == id)
    }

    /// The custom tag at a position in creation order.
    #[must_use]
    pub fn at(&self, position: usize) -> Option<&CustomTag> {
        self.0.tags.get(position)
    }

    /// The position of a custom tag in creation order.
    #[must_use]
    pub fn position(&self, id: CustomId) -> Option<usize> {
        self.0.tags.iter().position(|tag| tag.id == id)
    }

    /// The stable English name for placeholders and comparisons. A custom tag keeps its
    /// own name, or an empty string if removed. For labels use [`Self::display_name`].
    #[must_use]
    pub fn english_name(&self, field: Field) -> &str {
        match field {
            Field::Custom(id) => self.get(id).map_or("", |tag| tag.name.as_str()),
            _ => field.english_name(),
        }
    }

    /// The label to show, distinguishing a custom tag from a built-in one with the same name.
    /// For editing the name, placeholders and comparisons use [`Self::english_name`].
    #[must_use]
    pub fn display_name(&self, field: Field) -> &str {
        match field {
            Field::Custom(id) => self
                .0
                .longer
                .get(&id)
                .map_or_else(|| self.english_name(field), String::as_str),
            _ => field.display_name(),
        }
    }

    /// What a save does to the metadata of files.
    #[must_use]
    pub fn rules(&self) -> &Rules {
        &self.0.rules
    }

    /// Change what a save does to the metadata of files.
    pub fn set_rules(&mut self, rules: Rules) {
        Arc::make_mut(&mut self.0).rules = rules;
    }

    /// The keys of a field if the user changed its tag, or `None` if that has the default ones, which
    /// a custom tag never has. Unlike its [keys](Self::keys), they include default ones that another
    /// tag was given.
    #[must_use]
    pub fn chosen(&self, field: Field) -> Option<&[NativeKey]> {
        self.0.chosen(field)
    }

    /// A named owner takes precedence over the rest in every tag.
    pub(super) fn mapped_key<'a>(&self, location: Location, name: &'a str) -> &'a str {
        if location == Location::Id3
            && let Some(id) = super::binary::family(name)
            && !self
                .0
                .slots
                .values()
                .flatten()
                .any(|slot| slot.key.is(location, name))
        {
            return id;
        }
        name
    }

    /// The fields that belong to a catch-all after accounting for individually named owners.
    pub(super) fn covered<'a>(
        &self,
        items: &'a Items,
        key: &NativeKey,
    ) -> impl Iterator<Item = &'a str> {
        items
            .keys()
            .filter(move |name| self.mapped_key(key.location, name) == key.name)
    }

    /// Tags that use this item, in field order, with the part that each reads.
    pub(super) fn owners(&self, kind: TagKind, key: &str) -> impl Iterator<Item = (Field, &Slot)> {
        let key = self.mapped_key(kind.location(), key);
        self.0.slots.iter().filter_map(move |(&field, slots)| {
            Some((field, slots.iter().find(|slot| slot.key.names(kind, key))?))
        })
    }

    /// What the app does with a key that can have a list of subtracks, as the tag that has it says.
    /// It never moves one for another tag, which has only the text.
    pub(super) fn list_use(&self, location: Location, name: &str) -> Option<Use> {
        let slots = self.0.slots.iter();
        let slots = slots.flat_map(|(field, slots)| slots.iter().map(move |slot| (*field, slot)));
        let (field, slot) = slots
            .filter(|(_, slot)| slot.key.is(location, name))
            .min_by_key(|(field, _)| *field != Field::Subtracks)?;
        Some(match slot.key.usage {
            Use::Take if field != Field::Subtracks => Use::Read,
            usage => usage,
        })
    }

    /// The same for a save that the user does not see beforehand, such as that of a rating in the
    /// player. It takes no list of subtracks out of a file: one that is to be read and removed is
    /// updated, and one that is to be removed is ignored.
    #[must_use]
    pub fn leaving_lists(&self) -> Self {
        let mut custom = self.clone();
        Arc::make_mut(&mut custom.0).lists_stay = true;
        custom
    }

    pub(super) fn leaves_lists(&self) -> bool {
        self.0.lists_stay
    }

    /// Whether the same lists of subtracks count with other definitions.
    #[must_use]
    pub fn lists_alike(&self, other: &Self) -> bool {
        let same = |location| {
            let mut names = subtracks::keys(location);
            names.all(|name| self.list_use(location, name) == other.list_use(location, name))
        };
        self.rules() == other.rules()
            && self.keys(Field::Subtracks).eq(other.keys(Field::Subtracks))
            && Location::ALL.into_iter().all(same)
    }

    /// Add new forms to a version 5 list without restoring ordinary keys the user left out.
    pub(crate) fn add_converted_keys(&mut self, field: Field) {
        let Some(chosen) = self.chosen(field) else {
            return;
        };
        // Resolve the defaults with all other choices in place, including shared uses.
        let mut defaults = self.clone();
        defaults.change(|definitions| {
            definitions.chosen.remove(&field);
        });
        let mut keys = chosen.to_vec();
        for slot in defaults.slots(field) {
            if matches!(slot.form, Form::Bars | Form::R128 | Form::Release(_))
                && !keys.iter().any(|key| key.same(&slot.key))
            {
                let shared = self.shared(field, &slot.key);
                keys.push(shared.unwrap_or(&slot.key).clone());
            }
        }
        self.choose(field, Some(keys));
    }

    /// The values that version 5 saw, so an index upgrade can distinguish a change of
    /// mapping from a change another program made to the file.
    pub(crate) fn before_conversions(&self) -> Self {
        let mut old = self.clone();
        let definitions = Arc::make_mut(&mut old.0);
        let chosen = definitions.chosen.contains_key(&Field::ReleaseType);
        for slots in definitions.slots.values_mut() {
            slots.retain_mut(|slot| match slot.form {
                Form::Release(Field::ReleaseType) if chosen => {
                    slot.form = Form::Text;
                    true
                }
                Form::R128 | Form::Bars | Form::Release(_) => false,
                _ => true,
            });
        }
        old
    }

    /// The ratings that version 6 saw, for the same purpose: the texts of all fields but `POPM`, in
    /// another order.
    pub(crate) fn before_stars(&self) -> Self {
        const ORDER: [&str; 6] = [
            "rate",
            "RATING",
            "Rating",
            "FMPS_RATING",
            "FMPS_Rating",
            "rating",
        ];
        let mut old = self.clone();
        let definitions = Arc::make_mut(&mut old.0);
        let chosen = definitions.chosen.contains_key(&Field::Rating);
        let Some(slots) = definitions.slots.get_mut(&Field::Rating) else {
            return old;
        };
        for slot in slots.iter_mut() {
            slot.form = match slot.form {
                Form::Rating(Scale::Byte) => Form::Rating(Scale::Number),
                _ => Form::Text,
            };
        }
        if !chosen {
            let place = |slot: &Slot| {
                let name = slot.key.name.rsplit(':').next();
                ORDER.iter().position(|other| Some(*other) == name)
            };
            slots.retain(|slot| place(slot).is_some());
            slots.sort_by_key(|slot| (slot.key.location, place(slot)));
            for slot in slots {
                slot.key.usage = Use::Read;
            }
        }
        old
    }

    /// The keys of a field, chosen or built in, in the order they are tried. One that another field
    /// was given is not among them.
    pub fn keys(&self, field: Field) -> impl ExactSizeIterator<Item = &NativeKey> {
        self.slots(field).iter().map(|slot| &slot.key)
    }

    /// The same with what each holds of the field.
    pub(super) fn slots(&self, field: Field) -> &[Slot] {
        self.0.slots.get(&field).map_or(&[], Vec::as_slice)
    }

    /// Add a custom tag, or replace the one with its identity.
    pub fn insert(&mut self, mut tag: CustomTag) {
        tag.keys = in_order(tag.keys);
        self.change(|definitions| {
            if built_in_label(&tag.name) {
                let label = tr!(
                    // Translators: A custom tag that has the same name as a translated tag.
                    "{name} (custom tag)",
                    name = tag.name
                );
                definitions.longer.insert(tag.id, label);
            } else {
                definitions.longer.remove(&tag.id);
            }
            let tags = &mut definitions.tags;
            match tags.binary_search_by_key(&tag.id, |tag| tag.id) {
                Ok(position) => tags[position] = tag,
                Err(position) => {
                    definitions.order.push(Field::Custom(tag.id));
                    tags.insert(position, tag);
                }
            }
        });
    }

    /// Forget a custom tag. Files keep the values stored in them.
    pub fn remove(&mut self, id: CustomId) {
        self.change(|definitions| {
            definitions.tags.retain(|tag| tag.id != id);
            definitions.longer.remove(&id);
            definitions.hidden.remove(&Field::Custom(id));
            definitions
                .order
                .retain(|field| *field != Field::Custom(id));
        });
    }

    /// Store a field under these keys, or with `None` under the default ones. A custom tag has no
    /// default ones, so no file stores it then. Those that are only read go behind the others.
    ///
    /// The default keys that another tag was given are not among its [keys](Self::keys), and stay as
    /// they are.
    pub fn choose(&mut self, field: Field, keys: Option<Vec<NativeKey>>) {
        let keys = keys.map(|keys| self.with_taken(field, keys));
        self.change(|definitions| definitions.change(field, keys));
    }

    /// Check the choice for all fields before changing any of them.
    ///
    /// # Errors
    /// Returns why the choice is unavailable, naming the first tag that rules it out.
    pub fn check_bulk_use(&self, fields: &[Field], usage: Use) -> Result<(), String> {
        if !Use::BULK.contains(&usage) {
            return Err(tr!("Choose fields to write in Edit Tag").to_owned());
        }
        let mut any = false;
        for field in fields.iter().copied().flat_map(Field::panels) {
            for key in self.keys(field) {
                any = true;
                let choices = key.uses(field);
                if !choices.contains(&usage) {
                    let tag = self.display_name(field.companion_of().unwrap_or(field));
                    return Err(restricted(tag, &key.name, choices));
                }
            }
        }
        if !any {
            return Err(match fields.first() {
                Some(&field) => tr!(
                    "{tag} has no fields. Use Edit Tag to add one.",
                    tag = self.display_name(field)
                ),
                None => tr!("The selection has no fields. Use Edit Tag to add one.").to_owned(),
            });
        }
        Ok(())
    }

    /// Set all fields of the selected tags to the same use. Rebuild ownership only after
    /// all choices are in place.
    ///
    /// # Errors
    /// Returns the reason from [`Self::check_bulk_use`] without changing any definitions.
    pub fn choose_for_all(&mut self, fields: &[Field], usage: Use) -> Result<(), String> {
        self.check_bulk_use(fields, usage)?;
        let fields = fields.iter().copied().flat_map(Field::panels);
        let changes = fields.map(|field| {
            let keys = self.keys(field).map(|key| key.clone().with(usage));
            let keys: Vec<_> = keys.collect();
            (field, self.with_taken(field, keys.clone()), keys)
        });
        let changes: Vec<_> = changes.collect();
        self.change(|definitions| {
            for (field, all, chosen) in changes {
                definitions.choose(field, Some(all));
                // Another tag can have a key otherwise that has this use here already.
                definitions.share(field, &chosen);
            }
        });
        Ok(())
    }

    /// Have these lists as they are, such as when opening an index, and rebuild the slots once.
    pub(crate) fn choose_many(
        &mut self,
        changes: impl IntoIterator<Item = (Field, Vec<NativeKey>)>,
    ) {
        let mut changes = changes.into_iter().peekable();
        if changes.peek().is_some() {
            self.change(|definitions| {
                for (field, keys) in changes {
                    definitions.choose(field, Some(keys));
                }
            });
        }
    }

    /// Define a field as `other` does, which can be not at all.
    pub fn adopt(&mut self, field: Field, other: &Self) {
        match field {
            Field::Custom(id) => match other.get(id) {
                Some(tag) => self.insert(tag.clone()),
                None => self.remove(id),
            },
            _ => self.change(|definitions| {
                for part in field.panels() {
                    definitions.change(part, other.chosen(part).map(<[NativeKey]>::to_vec));
                }
            }),
        }
    }

    /// These definitions with the default keys for every standard field, as far as no custom tag has
    /// them. Custom tags stay as they are.
    #[must_use]
    pub fn with_default_keys(&self) -> Self {
        let mut reset = self.clone();
        reset.change(|definitions| definitions.chosen.clear());
        reset
    }

    /// Custom tags claim keys in creation order before the standard ones.
    fn custom_first(&self) -> impl Iterator<Item = Field> {
        self.iter()
            .map(|tag| Field::Custom(tag.id))
            .chain(Field::ALL)
    }

    /// The other tag that has a key. Owner names are exact, even when only their case differs. A
    /// default key that the user has a tag ignore is free for any other tag.
    #[must_use]
    pub fn other_owner(&self, field: Field, location: Location, key: &str) -> Option<Field> {
        self.owned_elsewhere(field, location, key)
            .map(|(owner, _)| owner)
    }

    /// The same with the key as that tag has it.
    fn owned_elsewhere(
        &self,
        field: Field,
        location: Location,
        key: &str,
    ) -> Option<(Field, &NativeKey)> {
        let owned = |taken: &NativeKey, other| {
            let same = if taken.family().is_some() {
                taken.is(location, key)
            } else {
                taken.location == location && taken.name.eq_ignore_ascii_case(key)
            };
            let free = !taken.default && taken.usage == Use::Ignore;
            same && !(free && taken.usual_of(other).is_some())
        };
        self.custom_first()
            .filter(|other| !together(*other, field, location, key))
            .find_map(|other| {
                let mut keys = self.keys(other);
                Some((other, keys.find(|taken| owned(taken, other))?))
            })
    }

    /// Check a name typed for a custom tag and return it as stored.
    ///
    /// # Errors
    /// Returns why the name cannot be used, as a sentence.
    fn check_name(&self, id: CustomId, text: &str) -> Result<String, String> {
        let name = text.trim();
        if name.is_empty() {
            return Err(tr!("Enter a name.").into());
        }
        if name.chars().any(char::is_control) {
            return Err(tr!("The name cannot contain control characters.").into());
        }
        let lower = name.to_lowercase();
        let same = |other: &str| other.to_lowercase() == lower;
        if built_in_label(name)
            || Field::ALL.iter().any(|field| same(field.english_name()))
            || self.iter().any(|tag| tag.id != id && same(&tag.name))
        {
            return Err(tr!("Another tag is already named {name}.", name));
        }
        Ok(name.to_owned())
    }

    /// Check a key typed for a field against the rules of its kind of metadata and the keys of the
    /// other tags, and return it as stored.
    ///
    /// # Errors
    /// Returns why the key cannot be used, as a sentence.
    fn check_key(&self, field: Field, key: &NativeKey) -> Result<NativeKey, String> {
        let checked = Self::normalized(field, key)?;
        let name = &checked.name;
        match self.owned_elsewhere(field, checked.location, name) {
            Some((other @ Field::Custom(_), _)) => Err(tr!(
                "{name} already stores the custom tag {tag}.",
                name,
                tag = self.display_name(other)
            )),
            // It can be one that only differs in case.
            Some((other, taken)) if taken.usual_of(other).is_some() => Err(tr!(
                // Translators: {field} is a key in the file. Ignore is a choice in Tag Mapping.
                "{field} already stores {tag}. Choose Ignore for it in that tag first.",
                field = taken.name,
                tag = other.display_name()
            )),
            Some((other, _)) => Err(tr!(
                "{name} already stores {tag}.",
                name,
                tag = other.display_name()
            )),
            None => Ok(checked),
        }
    }

    /// Check the spelling and use of a key independently of who owns it.
    fn normalized(field: Field, key: &NativeKey) -> Result<NativeKey, String> {
        let typed = key.name.trim();
        let location = key.location;
        if typed.is_empty() {
            return Err(tr!("Enter a field.").into());
        }
        if key.usage.writes() && location == Location::Lyrics3 {
            return Err(tr!("The app cannot write Lyrics3 tags.").into());
        }
        // The field's own frame or atom need not be one that another tag could use.
        // Those with a description or a name are case-sensitive, and others can use them.
        let typed = if location == Location::Vorbis && typed.eq_ignore_ascii_case("COVERART") {
            // The app reads the old field as the usual one, and a save writes its picture there.
            text::PICTURE
        } else {
            typed
        };
        let own = built_in(field).iter().find(|own| {
            own.location == location
                && !own.name.contains(':')
                && own.name.trim().eq_ignore_ascii_case(typed)
        });
        let name = match own {
            Some(own) => own.name.clone(),
            None => location.normalize(typed, key.usage)?,
        };
        if field == Field::Subtracks && subtracks::is_chapter(location, &name) {
            return Err(tr!(
                "The app already reads {name} as part of the chapters.",
                name
            ));
        }
        let checked = NativeKey {
            name,
            ..key.clone()
        };
        if field == Field::Pictures && checked.holds_picture() {
            // Nothing else can have it.
            return if checked.uses(field).contains(&checked.usage) {
                Ok(checked)
            } else {
                Err(tr!("This field can only be read and written, ignored or removed.").to_owned())
            };
        }
        if checked.usage.writes()
            && RELEASE.contains(&field)
            && release_key(location, &checked.name)
        {
            return Err(tr!("The app cannot write a shared release number.").into());
        }
        if checked.usage.writes() && field == Field::ArtistSplit && super::barred(&checked) {
            return Err(tr!(
                // Translators: Bars are vertical bars separating the names of artists.
                "The app cannot write a split with bars."
            )
            .into());
        }
        if checked.usage.reads()
            && (checked.is_binary() || checked.family().is_some() && !field.has_text_column())
        {
            return Err(tr!("This field can only be ignored or removed.").to_owned());
        }
        if checked.usage.writes() && !checked.accepts_text() {
            return Err(tr!("This field cannot store text.").to_owned());
        }
        Ok(checked)
    }

    /// Check a key that is to be added to a field. One that holds no text, such as a picture, can
    /// only be ignored or removed, so it is ignored at first.
    ///
    /// # Errors
    /// Returns why the key cannot be used, as a sentence.
    pub fn check_new_key(&self, field: Field, key: &NativeKey) -> Result<NativeKey, String> {
        if field == Field::Subtracks {
            return self.check_key(field, &key.clone().with(Use::Read));
        }
        let reason = match self.check_key(field, key) {
            Ok(key) => return Ok(key),
            Err(reason) => reason,
        };
        // A key that could be read is wrong for another reason, such as being in Lyrics3.
        let read = self.check_key(field, &key.clone().with(Use::Read));
        if read
            .as_ref()
            .is_ok_and(|key| super::binary::readable(key.location, &key.name))
        {
            return read;
        }
        if key.usage == Use::Ignore || read.is_ok() {
            return Err(reason);
        }
        // Which tag has it already says more than what it holds.
        self.check_key(field, &key.clone().with(Use::Ignore))
    }

    /// Check a key typed for a field and add it: one that is only read at the end, and another one
    /// behind those of the same kind of metadata. Returns its position.
    ///
    /// # Errors
    /// Returns why the key cannot be used, as a sentence.
    pub fn add_key(&mut self, field: Field, key: &NativeKey) -> Result<usize, String> {
        let key = self.check_new_key(field, key)?;
        let mut keys: Vec<_> = self.keys(field).cloned().collect();
        if keys.iter().any(|listed| listed.same(&key)) {
            return Err(tr!("{field} is in the list already.", field = key.name));
        }
        let alike =
            |listed: &NativeKey| (listed.order(), listed.location) <= (key.order(), key.location);
        let position = keys.iter().rposition(alike).map_or(0, |last| last + 1);
        keys.insert(position, key);
        self.choose(field, Some(keys));
        Ok(position)
    }

    /// Check what differs from `before` and return the definitions as they are stored, with every
    /// default key. What was accepted once does not stand in the way of another change.
    ///
    /// # Errors
    /// Returns the first part that has to change.
    pub fn checked(&self, before: &Self) -> Result<Self, Invalid> {
        self.check(before, true)
    }

    /// The same for several changes together, each of which was [checked](Self::checked). A tag can
    /// have been given a default key of another one that went back to its defaults since. That gives
    /// way, as it does in a stored index.
    ///
    /// # Errors
    /// Returns the first part that has to change.
    pub fn checked_together(&self, before: &Self) -> Result<Self, Invalid> {
        self.check(before, false)
    }

    fn check(&self, before: &Self, alone: bool) -> Result<Self, Invalid> {
        let mut checked = self.clone();
        let mut listed = self.clone();
        if !alone {
            // The default keys give way, also those that only differ in case.
            let given = Field::ALL.into_iter().map(|field| {
                let mut keys = self.chosen(field).unwrap_or_default().to_vec();
                keys.retain(|key| key.usual_of(field).is_none());
                (field, keys)
            });
            listed.choose_many(given);
        }
        for field in self.fields() {
            let invalid = |(part, reason)| Invalid {
                field,
                tag: self.display_name(field).to_owned(),
                part,
                reason,
            };
            if let Field::Custom(id) = field
                && let Some(tag) = self.get(id)
                && before.get(id).is_none_or(|old| old.name != tag.name)
            {
                let name = self.check_name(id, &tag.name);
                let name = name.map_err(|reason| invalid((Part::Name, reason)))?;
                checked.insert(CustomTag {
                    name,
                    ..tag.clone()
                });
            }
            if self
                .chosen(field)
                .is_some_and(|keys| before.chosen(field) != Some(keys))
            {
                let keys: Vec<_> = self.keys(field).cloned().collect();
                let mut others = listed.clone();
                if alone {
                    // Default keys that this tag has are in the list of their own tag then.
                    others.choose(field, Some(Vec::new()));
                }
                let keys = others.check_keys(field, &keys, before.slots(field));
                checked.choose(field, Some(keys.map_err(invalid)?));
            }
        }
        Ok(checked.completed())
    }

    /// Check the keys of a field against those that the other tags have here, and return them as they
    /// are stored. Any of the `old` ones can stay.
    fn check_keys(
        &self,
        field: Field,
        keys: &[NativeKey],
        old: &[Slot],
    ) -> Result<Vec<NativeKey>, (Part, String)> {
        let mut checked: Vec<NativeKey> = Vec::new();
        for (index, key) in keys.iter().enumerate() {
            let invalid = |reason| (Part::Key(index), reason);
            // An earlier build may have let this tag take a key that another one has by default
            // now. Changing its use does not give the key back to that other tag.
            let previous = old.iter().find(|slot| slot.key.same(key));
            let key = match previous {
                Some(slot) if slot.key == *key => key.clone(),
                Some(_) => Self::normalized(field, key).map_err(invalid)?,
                None => self.check_key(field, key).map_err(invalid)?,
            };
            if checked.iter().any(|earlier| earlier.same(&key)) {
                return Err(invalid(tr!("{field} is listed twice.", field = key.name)));
            }
            checked.push(key);
        }
        Ok(checked)
    }

    /// The tags that take their values from elsewhere, or store them in another way, in `later`,
    /// which has them too. What was read or edited under a tag's keys here does not belong to its
    /// keys there.
    pub fn rekeyed<'a>(&'a self, later: &'a Self) -> impl Iterator<Item = Field> + 'a {
        // Whether the user chose a use or left it to the app makes no difference to files.
        let alike = |(one, other): (&Slot, &Slot)| {
            one.form == other.form && one.key.same(&other.key) && one.key.usage == other.key.usage
        };
        self.0.slots.iter().filter_map(move |(&field, slots)| {
            let later = later.0.slots.get(&field)?;
            let same = slots.len() == later.len() && slots.iter().zip(later).all(alike);
            (!same).then_some(field)
        })
    }
}

fn built_in_label(name: &str) -> bool {
    let lower = name.to_lowercase();
    Field::ALL
        .iter()
        .any(|field| field.display_name().to_lowercase() == lower)
}

impl FromIterator<CustomTag> for Custom {
    fn from_iter<T: IntoIterator<Item = CustomTag>>(tags: T) -> Self {
        let mut custom = Self::default();
        for tag in tags {
            custom.insert(tag);
        }
        custom
    }
}

/// The part of a rejected definition that has to change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    /// The name.
    Name,
    /// The key at this position.
    Key(usize),
}

/// Why a definition was rejected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invalid {
    /// The tag to select, even if two display names are the same.
    pub field: Field,
    /// The name of the tag.
    pub tag: String,
    /// The part to correct.
    pub part: Part,
    /// What is wrong with it, as a sentence.
    pub reason: String,
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.part {
            Part::Name => f.write_str(&self.reason),
            Part::Key(_) => f.write_str(&tr!(
                // Translators: The name of a tag and why its field was rejected.
                "{tag}: {reason}",
                tag = self.tag,
                reason = self.reason
            )),
        }
    }
}

impl std::error::Error for Invalid {}

#[cfg(test)]
mod tests;

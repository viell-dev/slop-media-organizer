//! What the user decided about tags: tags of their own, and the native keys of any tag.

use std::{collections::BTreeMap, fmt, sync::Arc};

use super::{Field, native};
use crate::order;

/// Stable identity of a custom tag.
///
/// It is never given to another tag, so a column setting that names it survives a rename and
/// cannot come to mean a later tag.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CustomId(pub u32);

/// A tag format in which the keys of a tag can be chosen.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Location {
    /// A frame of an ID3 tag: its ID, `TXXX:` and the description of a user text frame, or `TIPL:`
    /// and the role of the people in the list of credits.
    Id3,
    /// A Vorbis comment field in FLAC, Ogg Vorbis or Opus.
    Vorbis,
    /// An APE item.
    Ape,
    /// An MP4 atom, written as its four characters, or as `----:`, its namespace, a colon and
    /// its name.
    Mp4,
    /// A RIFF INFO chunk ID.
    Riff,
}

/// ID3 text and link frames that hold something other than plain text, or that are stored together
/// with others.
const SPECIAL_FRAMES: [&str; 17] = [
    "WXXX", "TXXX", "TCON", "TRCK", "TPOS", "TIPL", "TMCL", "TDRC", "TDOR", "TDRL", "TDEN", "TDTG",
    "TYER", "TDAT", "TIME", "TRDA", "TORY",
];

impl Location {
    /// Every location, in the order a definition lists them.
    pub const ALL: [Self; 5] = [Self::Id3, Self::Vorbis, Self::Ape, Self::Mp4, Self::Riff];

    /// The location's name with the file formats that use it.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Id3 => "ID3 (MP3, WAV, AIFF)",
            Self::Vorbis => "Vorbis comment (FLAC, Ogg, Opus)",
            Self::Ape => "APE (WavPack, Monkey's Audio)",
            Self::Mp4 => "MP4 (M4A)",
            Self::Riff => "RIFF INFO (WAV)",
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Id3 => "id3",
            Self::Vorbis => "vorbis",
            Self::Ape => "ape",
            Self::Mp4 => "mp4",
            Self::Riff => "riff",
        }
    }

    /// The location with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|location| location.code() == code)
    }

    /// The key a new tag with this name gets, empty where none is filled in.
    #[must_use]
    pub fn default_for(self, name: &str) -> String {
        let name = name.trim();
        if name.is_empty() {
            return String::new();
        }
        match self {
            Self::Id3 => format!("TXXX:{name}"),
            Self::Vorbis => name.to_uppercase(),
            Self::Ape => name.to_owned(),
            Self::Mp4 => format!("----:com.apple.iTunes:{name}"),
            Self::Riff => String::new(),
        }
    }

    /// Check a key as typed and return it as stored, or say which rule it breaks.
    fn normalize(self, text: &str) -> Result<String, &'static str> {
        let control = |text: &str| text.chars().any(char::is_control);
        match self {
            Self::Id3 => normalize_id3(text),
            Self::Vorbis => {
                if !text.chars().all(|c| matches!(c, ' '..='}') && c != '=') {
                    return Err(
                        "Use only ASCII letters, digits, spaces and punctuation, without = or ~.",
                    );
                }
                let key = text.to_ascii_uppercase();
                if ["METADATA_BLOCK_PICTURE", "COVERART", "COVERARTMIME"].contains(&key.as_str()) {
                    return Err("This field holds a picture.");
                }
                Ok(key)
            }
            Self::Ape => {
                if !(2..=255).contains(&text.len()) {
                    return Err("Use 2 to 255 characters.");
                }
                if !text.chars().all(|c| matches!(c, ' '..='~')) {
                    return Err("Use only ASCII letters, digits, spaces and punctuation.");
                }
                if ["ID3", "TAG", "OGGS", "MP+"]
                    .iter()
                    .any(|reserved| reserved.eq_ignore_ascii_case(text))
                {
                    return Err("APE tags reserve this key.");
                }
                Ok(text.to_owned())
            }
            Self::Mp4 => {
                let (mean, name) = text
                    .strip_prefix("----:")
                    .and_then(|rest| rest.split_once(':'))
                    .ok_or("Use ----:namespace:name, such as ----:com.apple.iTunes:MOOD.")?;
                if mean.is_empty() || name.is_empty() {
                    return Err("Enter both a namespace and a name after ----:");
                }
                if control(text) {
                    return Err("The atom cannot contain control characters.");
                }
                Ok(text.to_owned())
            }
            Self::Riff => {
                if text.len() != 4 || !text.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err("Use exactly four ASCII letters or digits, such as ISBJ.");
                }
                Ok(text.to_ascii_uppercase())
            }
        }
    }
}

fn normalize_id3(text: &str) -> Result<String, &'static str> {
    let description = text
        .get(..5)
        .filter(|prefix| prefix.eq_ignore_ascii_case("TXXX:"))
        .map(|_| &text[5..]);
    if let Some(description) = description {
        if description.is_empty() {
            return Err("Enter the frame's description after TXXX:");
        }
        if description.chars().any(char::is_control) {
            return Err("The description cannot contain control characters.");
        }
        return Ok(format!("TXXX:{description}"));
    }
    let credited = text
        .get(..native::CREDIT.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(native::CREDIT))
        .map(|prefix| &text[prefix.len()..]);
    if let Some(credited) = credited {
        if credited.is_empty() {
            return Err("Enter the role of the people after TIPL:");
        }
        if credited.chars().any(char::is_control) {
            return Err("The role cannot contain control characters.");
        }
        return Ok(format!("{}{}", native::CREDIT, native::role(credited)));
    }
    let frame = text.to_ascii_uppercase();
    let text_frame = frame.len() == 4
        && frame.starts_with(['T', 'W'])
        && frame.chars().all(|c| c.is_ascii_alphanumeric());
    if !text_frame {
        return Err("Use TXXX: and a description, or the ID of a text frame, such as TRSO.");
    }
    if SPECIAL_FRAMES.contains(&frame.as_str()) {
        return Err("This frame does not hold plain text. Use TXXX: and a description.");
    }
    Ok(frame)
}

/// What the app does with a native key of a tag.
///
/// The keys that an edit can write are always tried before the others, so that the new value is
/// the one that shows.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Use {
    /// Every edit of the tag is stored under it.
    Write,
    /// An edit changes it where it has the value that the tag shows, which would otherwise
    /// contradict the new one, and removes it with the tag.
    Update,
    /// It gives the tag its value where the other keys have none, and is never changed.
    Read,
}

impl Use {
    /// Every use, in the order the dialog of a tag offers them.
    pub const ALL: [Self; 3] = [Self::Write, Self::Update, Self::Read];

    /// What the use is called.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Write => "Read and write",
            Self::Update => "Read and update",
            Self::Read => "Read only",
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Update => "update",
            Self::Read => "read",
        }
    }

    /// The use with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|usage| usage.code() == code)
    }
}

/// A native key chosen for a tag.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKey {
    /// The key as the format names it.
    pub name: String,
    /// What the app does with it.
    pub usage: Use,
}

/// A key that every edit writes.
impl<T: Into<String>> From<T> for NativeKey {
    fn from(name: T) -> Self {
        Self {
            name: name.into(),
            usage: Use::Write,
        }
    }
}

/// A tag defined by the user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomTag {
    /// The tag's stable identity.
    pub id: CustomId,
    /// The column title.
    pub name: String,
    /// The native keys in each format, by [`Location`] order, in the order they are tried. A
    /// format without any does not store the tag.
    pub keys: [Vec<NativeKey>; 5],
}

impl CustomTag {
    /// A new definition with the usual keys for a name, as typed. They still need a
    /// [check](Custom::check_key).
    #[must_use]
    pub fn named(id: CustomId, name: &str) -> Self {
        let keys = Location::ALL.map(|location| {
            let key = location.default_for(name);
            if key.is_empty() {
                Vec::new()
            } else {
                vec![key.into()]
            }
        });
        Self {
            id,
            name: name.trim().to_owned(),
            keys,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Definitions {
    /// In the order of their identities, which is the order they were created in.
    tags: Vec<CustomTag>,
    /// The keys chosen for standard fields, which can be none. The others have their built-in ones.
    chosen: BTreeMap<(Field, Location), Vec<NativeKey>>,
    /// Every field once, in the order that the user wants to see them.
    order: Vec<Field>,
}

impl Default for Definitions {
    fn default() -> Self {
        Self {
            tags: Vec::new(),
            chosen: BTreeMap::new(),
            order: Field::ALL.into(),
        }
    }
}

/// The user's definitions: custom tags, in the order they were created, the native keys chosen for
/// standard fields, and the order in which to list all of them.
///
/// A tag reads the first of its keys in a format that has a value, and an edit does with each what
/// its [`Use`] says. A standard field without chosen keys follows the built-in mapping. A tag
/// without any key in a format has no place in such files, and only the library keeps its values.
///
/// Cloning shares the definitions, so every file's metadata can carry the set it was read with.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Custom(Arc<Definitions>);

impl Custom {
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

    /// The same without those that only say how another field is split, which have no columns.
    pub fn columns(&self) -> impl Iterator<Item = Field> {
        let order = self.order().iter().copied();
        order.filter(|field| field.companion_of().is_none())
    }

    /// List the fields in another order. Those it lacks come where they usually are.
    pub fn reorder(&mut self, order: impl IntoIterator<Item = Field>) {
        let all: Vec<_> = self.fields().collect();
        Arc::make_mut(&mut self.0).order = order::complete(order, &all);
    }

    /// Move a field to another position in the order.
    pub fn move_field(&mut self, from: usize, to: usize) {
        let order = &mut Arc::make_mut(&mut self.0).order;
        let field = order.remove(from);
        order.insert(to, field);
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

    /// The name of a field, empty for a custom tag that is not defined.
    #[must_use]
    pub fn name(&self, field: Field) -> &str {
        match field {
            Field::Custom(id) => self.get(id).map_or("", |tag| tag.name.as_str()),
            _ => field.title(),
        }
    }

    /// The keys chosen for standard fields.
    pub fn chosen_keys(&self) -> impl Iterator<Item = (Field, Location, &[NativeKey])> {
        let chosen = self.0.chosen.iter();
        chosen.map(|(&(field, location), keys)| (field, location, keys.as_slice()))
    }

    /// The keys chosen for a field in a format, or `None` where it has the built-in ones. A
    /// custom tag has no others, and none at all in a format that does not store it.
    #[must_use]
    pub fn chosen(&self, field: Field, location: Location) -> Option<&[NativeKey]> {
        match field {
            Field::Custom(id) => Some(
                self.get(id)
                    .map_or(&[], |tag| &tag.keys[location as usize][..]),
            ),
            _ => self.0.chosen.get(&(field, location)).map(Vec::as_slice),
        }
    }

    /// The keys of a field in a format, chosen or built in, in the order they are tried.
    pub fn keys(&self, field: Field, location: Location) -> impl Iterator<Item = (&str, Use)> {
        native::keys(field, Some(location), self)
    }

    /// Add a custom tag, or replace the one with its identity.
    pub fn insert(&mut self, tag: CustomTag) {
        let Definitions { tags, order, .. } = Arc::make_mut(&mut self.0);
        match tags.binary_search_by_key(&tag.id, |tag| tag.id) {
            Ok(position) => tags[position] = tag,
            Err(position) => {
                order.push(Field::Custom(tag.id));
                tags.insert(position, tag);
            }
        }
    }

    /// Forget a custom tag. Files keep the values stored in them.
    pub fn remove(&mut self, id: CustomId) {
        let definitions = Arc::make_mut(&mut self.0);
        definitions.tags.retain(|tag| tag.id != id);
        definitions
            .order
            .retain(|field| *field != Field::Custom(id));
    }

    /// Store a field under these keys in a format, or with `None` under the built-in ones. A
    /// custom tag has no built-in ones, so the format no longer stores it then. Those that are only
    /// read go behind the others.
    pub fn choose(&mut self, field: Field, location: Location, mut keys: Option<Vec<NativeKey>>) {
        let definitions = Arc::make_mut(&mut self.0);
        if let Some(keys) = &mut keys {
            keys.sort_by_key(|key| key.usage == Use::Read);
        }
        if let Field::Custom(id) = field {
            if let Some(tag) = definitions.tags.iter_mut().find(|tag| tag.id == id) {
                tag.keys[location as usize] = keys.unwrap_or_default();
            }
        } else if let Some(keys) = keys {
            definitions.chosen.insert((field, location), keys);
        } else {
            definitions.chosen.remove(&(field, location));
        }
    }

    /// Define a field as `other` does, which can be not at all.
    pub fn adopt(&mut self, field: Field, other: &Self) {
        if let Field::Custom(id) = field {
            match other.get(id) {
                Some(tag) => self.insert(tag.clone()),
                None => self.remove(id),
            }
            return;
        }
        for location in Location::ALL {
            let keys = other.chosen(field, location).map(<[NativeKey]>::to_vec);
            self.choose(field, location, keys);
        }
    }

    /// These definitions in the usual order, with the built-in keys for every standard field as far
    /// as no other tag has them. Custom tags stay as they are.
    #[must_use]
    pub fn reset(&self) -> Self {
        let mut reset = self.clone();
        reset.reorder([]);
        Arc::make_mut(&mut reset.0).chosen.clear();
        loop {
            // A field that keeps its keys can have those of another one, which does too then.
            let taken = |field, location| reset.check_keys(field, location, &[]).is_err();
            let kept: Vec<_> = self
                .chosen_keys()
                .filter(|(field, location, _)| reset.chosen(*field, *location).is_none())
                .filter(|(field, location, _)| taken(*field, *location))
                .collect();
            if kept.is_empty() {
                return reset;
            }
            for (field, location, keys) in kept {
                reset.choose(field, location, Some(keys.to_vec()));
            }
        }
    }

    /// Every key that was chosen, with what it stores.
    fn claims(&self) -> impl Iterator<Item = (Field, Location, &str)> {
        let custom = self.iter().flat_map(|tag| {
            Location::ALL.into_iter().flat_map(move |location| {
                let keys = tag.keys[location as usize].iter();
                keys.map(move |key| (Field::Custom(tag.id), location, &*key.name))
            })
        });
        let standard = self.chosen_keys().flat_map(|(field, location, keys)| {
            let keys = keys.iter();
            keys.map(move |key| (field, location, &*key.name))
        });
        custom.chain(standard)
    }

    /// Whether some tag was given this key, so that no built-in mapping reads it.
    pub(super) fn claimed(&self, location: Location, key: &str) -> bool {
        self.claims().any(|(_, claimed, taken)| {
            claimed == location && native::same_key(location, taken, key)
        })
    }

    /// The field other than `field` that has a key, compared without regard to ASCII case as
    /// most readers do. A built-in key counts until other keys are chosen for its field.
    #[must_use]
    pub fn other_owner(&self, field: Field, location: Location, key: &str) -> Option<Field> {
        let custom = self.iter().map(|tag| Field::Custom(tag.id));
        custom.chain(Field::ALL).find(|&other| {
            let same = |taken: &str| taken.eq_ignore_ascii_case(key);
            other != field
                && match self.chosen(other, location) {
                    Some(keys) => keys.iter().any(|taken| same(&taken.name)),
                    None => native::built_in(other, location).any(|(taken, _)| same(taken)),
                }
        })
    }

    /// Check a name typed for a custom tag and return it as stored.
    ///
    /// # Errors
    /// Returns why the name cannot be used, as a sentence.
    pub fn check_name(&self, id: CustomId, text: &str) -> Result<String, String> {
        let name = text.trim();
        if name.is_empty() {
            return Err("Enter a name.".into());
        }
        if name.chars().any(char::is_control) {
            return Err("The name cannot contain control characters.".into());
        }
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        if Field::ALL.iter().any(|field| same(field.title()))
            || self.iter().any(|tag| tag.id != id && same(&tag.name))
        {
            return Err(format!("Another tag is already named {name}."));
        }
        Ok(name.to_owned())
    }

    /// Check a key typed for a field against the format's rules and the keys of the other tags,
    /// and return it as stored.
    ///
    /// # Errors
    /// Returns why the key cannot be used, as a sentence.
    pub fn check_key(
        &self,
        field: Field,
        location: Location,
        text: &str,
    ) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Enter a field.".into());
        }
        if let Some(reason) = native::combined(field, location) {
            return Err(reason.into());
        }
        // The field's own frame or atom need not be one that another tag could use.
        // Those with a description or a name are case-sensitive, and others can use them.
        let own = native::built_in(field, location)
            .map(|(own, _)| own)
            .find(|own| !own.contains(':') && own.eq_ignore_ascii_case(text));
        let key = match own {
            Some(own) => own.to_owned(),
            None => location.normalize(text)?,
        };
        match self.other_owner(field, location, &key) {
            Some(Field::Custom(id)) => Err(format!(
                "{key} already stores the custom tag {}.",
                self.name(Field::Custom(id))
            )),
            Some(other) => Err(format!("{key} already stores {}.", other.title())),
            None => Ok(key),
        }
    }

    /// Check a key typed for a field and add it after those that edits of the field write in a
    /// format. Built-in keys are chosen ones from then on.
    ///
    /// # Errors
    /// Returns why the key cannot be used, as a sentence.
    pub fn add_key(&mut self, field: Field, location: Location, text: &str) -> Result<(), String> {
        let key = self.check_key(field, location, text)?;
        let mut keys = self.to_vec(field, location);
        if keys
            .iter()
            .any(|listed| native::same_key(location, &listed.name, &key))
        {
            return Err(format!("{key} is in the list already."));
        }
        keys.push(key.into());
        self.choose(field, location, Some(keys));
        Ok(())
    }

    /// The keys of a field in a format as ones to choose.
    #[must_use]
    pub fn to_vec(&self, field: Field, location: Location) -> Vec<NativeKey> {
        let keys = self.keys(field, location).map(|(name, usage)| NativeKey {
            name: name.to_owned(),
            usage,
        });
        keys.collect()
    }

    /// Check what differs from `before` and return the definitions as they are stored. What was
    /// accepted once does not stand in the way of another change.
    ///
    /// # Errors
    /// Returns the first part that has to change.
    pub fn checked(&self, before: &Self) -> Result<Self, Invalid> {
        let mut checked = self.clone();
        for field in self.fields() {
            let invalid = |part, reason| Invalid {
                tag: self.name(field).to_owned(),
                part,
                reason,
            };
            if let Field::Custom(id) = field
                && let Some(tag) = self.get(id)
                && before.get(id) != Some(tag)
            {
                let mut tag = tag.clone();
                if before.get(id).is_none_or(|old| old.name != tag.name) {
                    let name = self.check_name(id, &tag.name);
                    tag.name = name.map_err(|reason| invalid(Part::Name, reason))?;
                }
                checked.insert(tag);
            }
            for location in Location::ALL {
                let old = before.chosen(field, location);
                if self.chosen(field, location) != old {
                    let keys = self.check_keys(field, location, old.unwrap_or_default());
                    let keys = keys.map_err(|reason| invalid(Part::Keys(location), reason))?;
                    checked.choose(field, location, keys);
                }
            }
        }
        Ok(checked)
    }

    /// Check the keys of a field in a format and return the chosen ones as they are stored. Any of
    /// the `old` ones can stay.
    fn check_keys(
        &self,
        field: Field,
        location: Location,
        old: &[NativeKey],
    ) -> Result<Option<Vec<NativeKey>>, String> {
        let Some(keys) = self.chosen(field, location) else {
            // The other built-in keys give way to a tag that was given one. The own one does not.
            if native::combined(field, location).is_none()
                && let Some(own) = native::own_key(field, location)
            {
                self.check_key(field, location, own)?;
            }
            return Ok(None);
        };
        if let Some(reason) = native::combined(field, location) {
            return Err(reason.into());
        }
        let mut checked: Vec<NativeKey> = Vec::new();
        for NativeKey { name, usage } in keys {
            let name = if old.iter().any(|old| old.name == *name) {
                name.clone()
            } else {
                self.check_key(field, location, name)?
            };
            if checked
                .iter()
                .any(|earlier| native::same_key(location, &earlier.name, &name))
            {
                return Err(format!("{name} is listed twice."));
            }
            let usage = *usage;
            checked.push(NativeKey { name, usage });
        }
        Ok(Some(checked))
    }

    /// The tags with other keys or uses of them in `later`, which has them too. What was read or
    /// edited under such a tag's keys here does not belong to its keys there.
    pub fn rekeyed<'a>(&'a self, later: &'a Self) -> impl Iterator<Item = Field> + 'a {
        let custom = self.iter().map(|tag| tag.id);
        let custom = custom.filter(|id| later.get(*id).is_some());
        let fields = Field::ALL.into_iter().chain(custom.map(Field::Custom));
        let moved = |field, location| !self.keys(field, location).eq(later.keys(field, location));
        fields.filter(move |&field| {
            // In Vorbis comments a number's field can have the total too.
            let pair = native::pair(Some(Location::Vorbis), field);
            let pair = pair.map(|(number, total)| [number, total]);
            let mut pair = pair.into_iter().flatten();
            pair.any(|field| moved(field, Location::Vorbis))
                || Location::ALL
                    .into_iter()
                    .any(|location| moved(field, location))
        })
    }

    /// These definitions with every key left to one tag, for an index that another build may
    /// have changed.
    ///
    /// A key that was free when it was chosen can be a standard field's own in a later build.
    /// That field shows its values, and two fields of one key could not be saved. An earlier
    /// build, which does not know the keys chosen for standard fields, may have given one of them
    /// to a custom tag, and that is the later choice.
    ///
    /// An earlier build also knows only the first key of a custom tag, so it may have given a
    /// further one to another.
    #[must_use]
    pub fn settled(mut self) -> Self {
        // A field that gets its own key back can take it from a tag that had it meanwhile.
        loop {
            let settled = self.clone().settle();
            if settled == self {
                return settled;
            }
            self = settled;
        }
    }

    fn settle(mut self) -> Self {
        let custom = self.iter().map(|tag| Field::Custom(tag.id));
        let custom = custom.flat_map(|tag| Location::ALL.map(|location| (tag, location)));
        let claims: Vec<_> = custom.chain(self.0.chosen.keys().copied()).collect();
        let mut taken: Vec<(Field, Location, String)> = Vec::new();
        let is_taken = |taken: &[(Field, Location, String)], field, location, key: &str| {
            let mut others = taken
                .iter()
                .filter(|(other, at, _)| *other != field && *at == location);
            others.any(|(_, _, other)| other.eq_ignore_ascii_case(key))
        };
        let customs = claims.iter().copied();
        for (field, location) in customs.filter(|(field, _)| matches!(field, Field::Custom(_))) {
            let key = self.chosen(field, location).and_then(<[NativeKey]>::first);
            if let Some(key) = key.filter(|key| !is_taken(&taken, field, location, &key.name)) {
                taken.push((field, location, key.name.clone()));
            }
        }
        for (field, location) in claims {
            let keys = self.chosen(field, location).unwrap_or_default();
            if keys.is_empty() {
                continue;
            }
            let mut kept: Vec<NativeKey> = Vec::new();
            for key in keys {
                let name = &key.name;
                let free = !is_taken(&taken, field, location, name)
                    && !self.is_standard(location, name, field)
                    && !kept
                        .iter()
                        .any(|kept| native::same_key(location, &kept.name, name));
                if free {
                    kept.push(key.clone());
                }
            }
            let names = kept.iter().map(|key| key.name.clone());
            taken.extend(names.map(|name| (field, location, name)));
            self.choose(field, location, (!kept.is_empty()).then_some(kept));
        }
        self
    }

    /// Whether a standard field other than `field` has exactly this key for its own, and reads it
    /// first as no other keys were chosen.
    fn is_standard(&self, location: Location, key: &str, field: Field) -> bool {
        Field::ALL.into_iter().any(|other| {
            other != field
                && !self.0.chosen.contains_key(&(other, location))
                && native::own_key(other, location)
                    .is_some_and(|own| native::same_key(location, own, key))
        })
    }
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
    /// The keys in one format.
    Keys(Location),
}

/// Why a definition was rejected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invalid {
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
            Part::Keys(location) => {
                write!(f, "{}, {}: {}", self.tag, location.title(), self.reason)
            }
        }
    }
}

impl std::error::Error for Invalid {}

#[cfg(test)]
mod tests;

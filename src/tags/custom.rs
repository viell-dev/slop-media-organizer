//! Tags the user defines: a name, and where each tag format stores the value.

use std::{fmt, sync::Arc};

use super::native;

/// Stable identity of a custom tag.
///
/// It is never given to another tag, so a column setting that names it survives a rename and
/// cannot come to mean a later tag.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CustomId(pub u32);

/// A tag format in which a custom tag can be stored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Location {
    /// A `TXXX` frame of an ID3 tag, written as `TXXX:` and the frame's description.
    Id3,
    /// A Vorbis comment field in FLAC, Ogg Vorbis or Opus.
    Vorbis,
    /// An APE item.
    Ape,
    /// A freeform MP4 atom, written as `----:`, its namespace, a colon and its name.
    Mp4,
    /// A RIFF INFO chunk ID.
    Riff,
}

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

    /// The location a new tag with this name gets, empty where none is filled in.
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

    /// Check a location as typed and return it as stored, or say which rule it breaks.
    fn normalize(self, text: &str) -> Result<String, &'static str> {
        let control = |text: &str| text.chars().any(char::is_control);
        match self {
            Self::Id3 => {
                let description = text
                    .get(..5)
                    .filter(|prefix| prefix.eq_ignore_ascii_case("TXXX:"))
                    .map(|_| &text[5..])
                    .ok_or("Start with TXXX: and follow it with the frame's description.")?;
                if description.is_empty() {
                    return Err("Enter the frame's description after TXXX:");
                }
                if control(description) {
                    return Err("The description cannot contain control characters.");
                }
                Ok(format!("TXXX:{description}"))
            }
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

/// A tag defined by the user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomTag {
    /// The tag's stable identity.
    pub id: CustomId,
    /// The column title.
    pub name: String,
    /// The native key in each format, by [`Location`] order. `None` leaves the tag out of the
    /// format.
    pub locations: [Option<String>; 5],
}

impl CustomTag {
    /// The native key that stores the tag in a format, if any.
    #[must_use]
    pub fn location(&self, location: Location) -> Option<&str> {
        self.locations[location as usize].as_deref()
    }

    /// The definition as text to edit.
    #[must_use]
    pub fn draft(&self) -> Draft {
        Draft {
            name: self.name.clone(),
            locations: self.locations.clone().map(Option::unwrap_or_default),
        }
    }
}

/// The custom tags, in the order they were created.
///
/// Cloning shares the definitions, so every file's metadata can carry the set it was read with.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Custom(Arc<[CustomTag]>);

impl Custom {
    /// The definitions in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &CustomTag> {
        self.0.iter()
    }

    /// The number of definitions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no definitions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The definition with this identity.
    #[must_use]
    pub fn get(&self, id: CustomId) -> Option<&CustomTag> {
        self.0.iter().find(|tag| tag.id == id)
    }

    /// The definition at a position in creation order.
    #[must_use]
    pub fn at(&self, position: usize) -> Option<&CustomTag> {
        self.0.get(position)
    }

    /// The tags whose native keys differ in `later`, which has them too. What was read or
    /// edited under such a tag's keys here does not belong to its keys there.
    pub fn rekeyed<'a>(&'a self, later: &'a Self) -> impl Iterator<Item = CustomId> + 'a {
        self.iter()
            .filter(|tag| {
                later
                    .get(tag.id)
                    .is_some_and(|now| now.locations != tag.locations)
            })
            .map(|tag| tag.id)
    }

    /// The position of a definition in creation order.
    #[must_use]
    pub fn position(&self, id: CustomId) -> Option<usize> {
        self.0.iter().position(|tag| tag.id == id)
    }
}

impl FromIterator<CustomTag> for Custom {
    fn from_iter<T: IntoIterator<Item = CustomTag>>(tags: T) -> Self {
        let mut tags: Vec<_> = tags.into_iter().collect();
        tags.sort_by_key(|tag| tag.id);
        Self(tags.into())
    }
}

/// A definition as typed. An empty location leaves the tag out of that format.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Draft {
    /// The column title.
    pub name: String,
    /// The location text by [`Location`] order.
    pub locations: [String; 5],
}

/// What a rejected definition has to change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    /// The name.
    Name,
    /// One format's location.
    Location(Location),
    /// The locations together.
    Locations,
}

/// Why a definition was rejected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invalid {
    /// The part to correct.
    pub part: Part,
    /// What is wrong with it, as a sentence.
    pub reason: String,
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.part {
            Part::Name => write!(f, "Name: {}", self.reason),
            Part::Location(location) => write!(f, "{}: {}", location.title(), self.reason),
            Part::Locations => f.write_str(&self.reason),
        }
    }
}

impl std::error::Error for Invalid {}

impl Draft {
    /// A new definition with the usual locations for a name.
    #[must_use]
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            locations: Location::ALL.map(|location| location.default_for(name)),
        }
    }

    /// Check the definition against each format's rules, the standard fields and the other
    /// custom tags, and return its name and locations as they are stored.
    ///
    /// `editing` is the tag this definition replaces, which it does not conflict with.
    ///
    /// # Errors
    /// Returns the first part that has to change.
    pub fn check(
        &self,
        custom: &Custom,
        editing: Option<CustomId>,
    ) -> Result<(String, [Option<String>; 5]), Invalid> {
        let invalid = |part, reason: String| Invalid { part, reason };
        let name = self.name.trim();
        if name.is_empty() {
            return Err(invalid(Part::Name, "Enter a name.".into()));
        }
        if name.chars().any(char::is_control) {
            return Err(invalid(
                Part::Name,
                "The name cannot contain control characters.".into(),
            ));
        }
        let others = || custom.iter().filter(|tag| Some(tag.id) != editing);
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        if super::Field::ALL
            .iter()
            .any(|field| same(field.title(), name))
            || others().any(|tag| same(&tag.name, name))
        {
            return Err(invalid(
                Part::Name,
                format!("Another tag is already named {name}."),
            ));
        }

        let mut locations = [const { None }; 5];
        for location in Location::ALL {
            let text = self.locations[location as usize].trim();
            if text.is_empty() {
                continue;
            }
            let part = Part::Location(location);
            let key = location
                .normalize(text)
                .map_err(|reason| invalid(part, reason.into()))?;
            let owner = native::standard_claim(location, &key)
                .map(|field| field.title().to_owned())
                .or_else(|| {
                    others()
                        .find(|tag| {
                            tag.location(location)
                                .is_some_and(|taken| taken.eq_ignore_ascii_case(&key))
                        })
                        .map(|tag| format!("the custom tag {}", tag.name))
                });
            if let Some(owner) = owner {
                return Err(invalid(part, format!("{key} already stores {owner}.")));
            }
            locations[location as usize] = Some(key);
        }
        if locations.iter().all(Option::is_none) {
            return Err(invalid(
                Part::Locations,
                "Enter at least one location to store the tag in.".into(),
            ));
        }
        Ok((name.to_owned(), locations))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(id: u32, name: &str) -> CustomTag {
        let (name, locations) = Draft::named(name).check(&Custom::default(), None).unwrap();
        CustomTag {
            id: CustomId(id),
            name,
            locations,
        }
    }

    fn rejected(draft: &Draft, custom: &Custom) -> (Part, String) {
        let error = draft.check(custom, None).unwrap_err();
        (error.part, error.reason)
    }

    #[test]
    fn a_name_fills_in_the_usual_locations() {
        let draft = Draft::named(" Rating source ");
        assert_eq!(
            draft.locations,
            [
                "TXXX:Rating source",
                "RATING SOURCE",
                "Rating source",
                "----:com.apple.iTunes:Rating source",
                "",
            ]
        );
        let (name, locations) = draft.check(&Custom::default(), None).unwrap();
        assert_eq!(name, "Rating source");
        assert_eq!(
            locations[Location::Vorbis as usize].as_deref(),
            Some("RATING SOURCE")
        );
        assert_eq!(locations[Location::Riff as usize], None);
        assert_eq!(Draft::named("  ").locations, [""; 5]);
    }

    #[test]
    fn locations_are_normalized_and_can_be_cleared() {
        let mut draft = Draft::named("Shelf");
        draft.locations = [
            "txxx:Shelf mark".into(),
            "shelf".into(),
            String::new(),
            " ".into(),
            "ishf".into(),
        ];
        let (_, locations) = draft.check(&Custom::default(), None).unwrap();
        assert_eq!(
            locations,
            [
                Some("TXXX:Shelf mark".into()),
                Some("SHELF".into()),
                None,
                None,
                Some("ISHF".into()),
            ]
        );
    }

    #[test]
    fn each_format_rejects_keys_it_cannot_store() {
        let custom = Custom::default();
        for (location, text) in [
            (Location::Id3, "TKEY"),
            (Location::Id3, "TXXX:"),
            (Location::Id3, "TXXX:a\u{1}"),
            (Location::Vorbis, "A=B"),
            (Location::Vorbis, "A~B"),
            (Location::Vorbis, "Catégorie"),
            (Location::Vorbis, "metadata_block_picture"),
            (Location::Ape, "A"),
            (Location::Ape, "Tag"),
            (Location::Ape, "Catégorie"),
            (Location::Mp4, "MOOD"),
            (Location::Mp4, "----:com.apple.iTunes"),
            (Location::Mp4, "----::NAME"),
            (Location::Mp4, "----:com.apple.iTunes:"),
            (Location::Riff, "ISUBJ"),
            (Location::Riff, "I-BJ"),
        ] {
            let mut draft = Draft {
                name: "Example".into(),
                ..Draft::default()
            };
            draft.locations[location as usize] = text.into();
            assert_eq!(
                rejected(&draft, &custom).0,
                Part::Location(location),
                "{text}"
            );
        }
    }

    #[test]
    fn names_and_locations_cannot_be_taken_twice() {
        let custom: Custom = [tag(1, "Shelf")].into_iter().collect();
        assert_eq!(rejected(&Draft::named("shelf"), &custom).0, Part::Name);
        assert_eq!(
            rejected(&Draft::named("Album Artist"), &custom).0,
            Part::Name
        );
        assert_eq!(rejected(&Draft::named(" "), &custom).0, Part::Name);

        // A different name still cannot claim another tag's or a standard field's storage.
        let mut draft = Draft::named("Rack");
        draft.locations[Location::Ape as usize] = "SHELF".into();
        assert_eq!(
            rejected(&draft, &custom),
            (
                Part::Location(Location::Ape),
                "SHELF already stores the custom tag Shelf.".into()
            )
        );
        for (location, text, owner) in [
            (Location::Id3, "TXXX:barcode", "Barcode"),
            (Location::Vorbis, "totaltracks", "Total tracks"),
            (Location::Vorbis, "Mood", "Mood"),
            (Location::Vorbis, "publisher", "Label"),
            (Location::Id3, "TXXX:ReleaseDate", "Release date"),
            (Location::Ape, "album artist", "Album artist"),
            (Location::Mp4, "----:com.apple.iTunes:INITIALKEY", "Key"),
            (Location::Riff, "icop", "Copyright"),
        ] {
            let mut draft = Draft::named("Rack");
            draft.locations[location as usize] = text.into();
            let (part, reason) = rejected(&draft, &custom);
            assert_eq!(part, Part::Location(location));
            assert!(
                reason.ends_with(&format!("already stores {owner}.")),
                "{reason}"
            );
        }

        let mut draft = Draft::named("Rack");
        draft.locations = Default::default();
        assert_eq!(rejected(&draft, &custom).0, Part::Locations);
    }

    #[test]
    fn an_edited_tag_keeps_its_own_name_and_locations() {
        let custom: Custom = [tag(1, "Shelf"), tag(2, "Rack")].into_iter().collect();
        let draft = custom.get(CustomId(1)).unwrap().draft();
        assert!(draft.check(&custom, Some(CustomId(1))).is_ok());
        assert_eq!(
            draft.check(&custom, Some(CustomId(2))).unwrap_err().part,
            Part::Name
        );
        assert_eq!(custom.position(CustomId(2)), Some(1));
        assert_eq!(custom.at(0).unwrap().name, "Shelf");
    }

    #[test]
    fn only_a_changed_or_cleared_key_rekeys_a_tag() {
        let before: Custom = [
            tag(1, "Shelf"),
            tag(2, "Rack"),
            tag(3, "Box"),
            tag(4, "Bin"),
        ]
        .into_iter()
        .collect();
        let mut renamed = tag(1, "Shelf");
        renamed.name = "Ledge".into();
        let mut changed = tag(2, "Rack");
        changed.locations[Location::Vorbis as usize] = Some("OTHER".into());
        let mut cleared = tag(3, "Box");
        cleared.locations[Location::Mp4 as usize] = None;
        // The fourth tag is removed and a fifth added.
        let after: Custom = [renamed, changed, cleared, tag(5, "Bin")]
            .into_iter()
            .collect();
        assert_eq!(
            before.rekeyed(&after).collect::<Vec<_>>(),
            [CustomId(2), CustomId(3)]
        );
        assert_eq!(before.rekeyed(&before).count(), 0);
    }
}

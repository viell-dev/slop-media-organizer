//! A file that shows what the definition of a tag does: what it has in the tag's fields, and which
//! value is shown.

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

use media_organizer::tags::{
    self, Custom, Field, Format, InFile, Location, NativeKey, Stored, Tags,
};

/// A file and its metadata.
#[derive(Clone, Debug)]
pub(in crate::ui) struct Sample {
    pub(in crate::ui) path: PathBuf,
    pub(in crate::ui) format: Format,
    pub(in crate::ui) tags: Tags,
}

/// What a sample has in a field that does not belong to the tag.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Other {
    pub(super) key: NativeKey,
    pub(super) values: Vec<String>,
    /// The tag that has the field.
    pub(super) owner: Option<Field>,
}

impl Sample {
    pub(super) fn read(path: &Path) -> Result<Self, tags::Error> {
        let (format, tags) = tags::sample(path)?;
        Ok(Self {
            path: path.to_owned(),
            format,
            tags,
        })
    }

    pub(super) fn has_pictures(&self) -> bool {
        self.in_file(&Custom::default()).has_item(Field::Pictures)
    }

    pub(super) fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.display().to_string()
    }

    fn in_file<'a>(&'a self, custom: &'a Custom) -> InFile<'a> {
        InFile {
            format: self.format,
            tags: &self.tags,
            custom,
        }
    }

    /// Whether the file has this kind of metadata, or could have it.
    pub(super) fn knows(&self, location: Location) -> bool {
        self.format.has(location) || self.tags.get(location).is_some()
    }

    /// What the file has in each field of a tag, in their order.
    pub(super) fn found(&self, field: Field, custom: &Custom) -> Vec<Stored> {
        self.in_file(custom).by_key(field)
    }

    /// Whether a save gives any field of a tag another value, although the tag is not edited.
    pub(super) fn replaces(&self, field: Field, custom: &Custom) -> bool {
        tags::replaces(self.in_file(custom), field)
    }

    /// The fields that do not belong to a tag, first those that belong to no other one.
    pub(super) fn others(&self, field: Field, custom: &Custom) -> Vec<Other> {
        let items = self.in_file(custom).unrelated(field);
        let mut others: Vec<_> = items
            .map(|(kind, name, values)| Other {
                key: NativeKey::new(kind.location(), name),
                values: values.into_iter().map(Cow::into_owned).collect(),
                owner: custom.other_owner(field, kind.location(), name),
            })
            .collect();
        others.retain(|other| {
            other
                .owner
                .is_none_or(|owner| owner.companion_of() != Some(field))
        });
        others.sort_by_key(|other| other.owner.is_some());
        others
    }
}

#[cfg(test)]
mod tests {
    use media_organizer::tags::{TagKind, Use};

    use super::*;

    #[test]
    fn sample_falls_back_when_a_flac_picture_is_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.flac");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
        let mut bytes = std::fs::read(fixture).unwrap();
        // Insert an incomplete PICTURE block after STREAMINFO.
        bytes.splice(42..42, [6, 0, 0, 2, 0, 0]);
        std::fs::write(&path, bytes).unwrap();
        let sample = Sample::read(&path).unwrap();
        assert_eq!(
            sample
                .tags
                .get(Location::Vorbis)
                .unwrap()
                .1
                .get("METADATA_BLOCK_PICTURE"),
            ["Image"]
        );
    }

    fn sample(items: &[(&str, &str)]) -> Sample {
        Sample {
            path: "a.flac".into(),
            format: Format::Flac,
            tags: [(TagKind::Vorbis, items.iter().copied().collect())]
                .into_iter()
                .collect(),
        }
    }

    /// The fields in Vorbis comments with what the sample has there, and whether it is shown.
    fn found(sample: &Sample, field: Field, custom: &Custom) -> Vec<(String, String, bool)> {
        let found = sample.found(field, custom).into_iter();
        let found = found.filter(|found| found.key.location == Location::Vorbis);
        let found = found.map(|found| (found.key.name, found.values.join("; "), found.shown));
        found.collect()
    }

    #[test]
    fn a_list_of_subtracks_is_shown_as_its_subtracks() {
        let sheet = "FILE \"a.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"Tide\"\nINDEX 01 00:00:00\n\
            TRACK 02 AUDIO\nTITLE \"Pier\"\nPERFORMER \"Ada Fern\"\nINDEX 01 01:30:00\n";
        let sample = sample(&[("CUESHEET", sheet), ("H2_SUBTRACKS", "nothing")]);
        let custom = Custom::default();
        let row = |key: &str, value: &str| (key.to_owned(), value.to_owned(), false);
        assert_eq!(
            found(&sample, Field::Subtracks, &custom),
            [
                row("CUESHEET", "0:00 Tide; 1:30 Ada Fern – Pier"),
                row("H2_SUBTRACKS", "nothing"),
            ]
        );
        assert!(!sample.replaces(Field::Subtracks, &custom));
        assert_eq!(sample.others(Field::Subtracks, &custom), []);
    }

    #[test]
    fn the_first_field_with_a_value_is_shown() {
        let sample = sample(&[("ISRCNO", "CN-041"), ("ISRC CODE", "41")]);
        let mut custom = Custom::default();
        let field = Field::Isrc;
        let row = |key: &str, value: &str, shown| (key.to_owned(), value.to_owned(), shown);
        assert_eq!(found(&sample, field, &custom), [row("ISRC", "", false)]);
        assert!(!sample.replaces(field, &custom));
        for key in ["ISRCNO", "ISRC CODE"] {
            let key = NativeKey::new(Location::Vorbis, key);
            custom.add_key(field, &key).unwrap();
        }
        assert_eq!(
            found(&sample, field, &custom),
            [
                row("ISRC", "", false),
                row("ISRCNO", "CN-041", true),
                row("ISRC CODE", "41", false),
            ]
        );
        assert!(sample.replaces(field, &custom));
        assert_eq!(sample.others(field, &custom), []);

        let mut keys: Vec<_> = custom.keys(field).cloned().collect();
        for key in &mut keys {
            key.usage = Use::Read;
        }
        custom.choose(field, Some(keys));
        assert!(!sample.replaces(field, &custom));
    }

    #[test]
    fn fields_without_a_tag_come_before_those_of_others() {
        let sample = sample(&[("ARTIST", "Björk"), ("LABEL", "One"), ("SHELF", "3")]);
        let others = sample.others(Field::Label, &Custom::default());
        let others = others.iter().map(|other| (&*other.key.name, other.owner));
        assert_eq!(
            others.collect::<Vec<_>>(),
            [("SHELF", None), ("ARTIST", Some(Field::Artist))]
        );
    }
}

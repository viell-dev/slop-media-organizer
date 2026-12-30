//! Which tabs the wizard has, and which tags are in them.

mod editor;
mod file;

pub(super) use self::{
    editor::{Asked, Done, open as edit},
    file::Templates,
};

use std::collections::{BTreeSet, HashSet};

use media_organizer::{
    folder::{Column, Records},
    grid::{CellId, FieldId, Grid},
    tags::{
        Field::{
            self, Album, AlbumArtist, AlbumArtistSort, AlbumSort, AlbumSubtitle, AlbumVersion,
            Arranger, Artist, ArtistSort, Barcode, Bpm, CatalogNumber, Comment, Compilation,
            Composer, ComposerSort, Conductor, Contact, Copyright, Description, DiscNumber,
            DiscSubtitle, DiscTotal, DjMixer, EncodedBy, Encoder, Engineer, Ensemble, Favorite,
            FileOwner, Genre, Grouping, Isrc, Key, Keywords, Label, LabelCode, LabelWebsite,
            Language, License, Lyricist, Lyrics, Medium, Mixer, Mood, MovementName, MovementNumber,
            MovementTotal, OriginalAlbum, OriginalArtist, OriginalDate, OriginalFileName,
            OriginalLyricist, PaymentWebsite, Performer, Pictures, PlayCount, Producer,
            PurchaseInfo, RadioStation, RadioWebsite, Rating, RecordingCopyright, RecordingDate,
            RecordingLocation, RecordingWebsite, RelativeVolume, ReleaseCountry, ReleaseDate,
            ReleaseSeries, ReleaseStatus, ReleaseType, Remixer, SourceWebsite, Subtitle, Title,
            TitleSort, TrackNumber, TrackTotal, Version, Website, Work, Writer,
        },
        TagGroup,
    },
    tr, tr_mark_in, translation,
};

use crate::ui::presets::BuiltIn;

/// A set of tabs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Template {
    pub(super) tabs: Vec<Tab>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Tab {
    pub(super) title: TabTitle,
    pub(super) entries: Vec<Entry>,
}

/// What a tab is called.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum TabTitle {
    /// The name of a tab that comes with the app, in English.
    BuiltIn(&'static str),
    /// What the user typed.
    Own(String),
}

/// What is in a tab.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Entry {
    Tag(Field),
    /// The custom tags that are nowhere else, also those to come.
    OtherCustom,
}

/// A tab as the files need it.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Page {
    /// The last one has none. It is for the tags of the files that are in no tab of the template.
    pub(super) tab: Option<TabTitle>,
    pub(super) fields: Vec<(Field, FieldId)>,
}

impl Page {
    pub(super) fn title(&self) -> &str {
        match &self.tab {
            Some(title) => title.shown(),
            // Translators: The name of the tab with tags that the files have and the template does
            // not.
            None => tr!("Not in This Template"),
        }
    }
}

impl TabTitle {
    /// The title that a file has. If the user typed the name of a tab that comes with the app, the
    /// file says so with `typed`.
    fn read(title: &str, typed: bool) -> Self {
        let title = title.trim();
        match Self::built_in(title) {
            Some(title) if !typed => Self::BuiltIn(title),
            _ => Self::Own(title.to_owned()),
        }
    }

    /// The same name of a tab that comes with the app, if there is one.
    fn built_in(title: &str) -> Option<&'static str> {
        let tabs = BUILT_IN.iter().flat_map(|(_, template)| template().tabs);
        let mut names = tabs.filter_map(|tab| match tab.title {
            Self::BuiltIn(name) => Some(name),
            Self::Own(_) => None,
        });
        names.find(|name| *name == title)
    }

    /// What a file has, and whether it also has to say that the user typed it.
    fn stored(&self) -> (&str, bool) {
        match self {
            Self::BuiltIn(name) => (name, false),
            Self::Own(title) => (title, Self::built_in(title).is_some()),
        }
    }

    /// What the user reads.
    pub(super) fn shown(&self) -> &str {
        match self {
            Self::BuiltIn(name) => translation::find_in("tab", name),
            Self::Own(title) => title,
        }
    }
}

impl Tab {
    fn new(title: &'static str, tags: &[Field]) -> Self {
        Self {
            title: TabTitle::BuiltIn(title),
            entries: tags.iter().copied().map(Entry::Tag).collect(),
        }
    }

    fn custom() -> Self {
        Self {
            // Translators: The name of the tab with the user's own tags.
            title: TabTitle::BuiltIn(tr_mark_in!("tab", "Custom")),
            entries: vec![Entry::OtherCustom],
        }
    }
}

/// The name in English of a template that comes with the app, and how to make it.
type Named = (&'static str, fn() -> Template);

/// The first one is the default.
const BUILT_IN: [Named; 2] = [
    (tr_mark_in!("template", "Default"), default),
    (tr_mark_in!("template", "Advanced"), advanced),
];

fn built_in() -> Vec<BuiltIn<Template>> {
    let templates = BUILT_IN.into_iter();
    let templates = templates.map(|(name, template)| {
        let shown = translation::find_in("template", name);
        BuiltIn::new(name, shown, template())
    });
    templates.collect()
}

/// What most people edit by hand, with room to see all of a tab at once.
fn default() -> Template {
    let tabs = vec![
        Tab::new(
            tr_mark_in!("tab", "Song"),
            &[
                Title,
                Subtitle,
                Version,
                Artist,
                Genre,
                Mood,
                Key,
                TrackNumber,
                TrackTotal,
                Bpm,
                RecordingDate,
                Rating,
                Favorite,
                Comment,
            ],
        ),
        Tab::new(
            tr_mark_in!("tab", "Album"),
            &[
                Album,
                AlbumSubtitle,
                AlbumVersion,
                AlbumArtist,
                DiscNumber,
                DiscTotal,
                DiscSubtitle,
                ReleaseDate,
                ReleaseType,
                Compilation,
                Pictures,
                Label,
                CatalogNumber,
                Barcode,
                Copyright,
            ],
        ),
        Tab::new(
            tr_mark_in!("tab", "People"),
            &[
                Composer, Lyricist, Writer, Arranger, Performer, Conductor, Ensemble, Producer,
                Engineer, Mixer, DjMixer, Remixer,
            ],
        ),
        Tab::new(tr_mark_in!("tab", "Lyrics"), &[Lyrics]),
        Tab::new(tr_mark_in!("tab", "Sort & Original"), &sort_and_original()),
        Tab::new(
            tr_mark_in!("tab", "Other"),
            &[
                Grouping,
                Keywords,
                Description,
                Language,
                Isrc,
                RecordingLocation,
                Website,
                Contact,
                License,
                EncodedBy,
                Encoder,
            ],
        ),
        Tab::custom(),
    ];
    Template { tabs }
}

fn sort_and_original() -> Vec<Field> {
    vec![
        TitleSort,
        ArtistSort,
        AlbumSort,
        AlbumArtistSort,
        ComposerSort,
        OriginalArtist,
        OriginalLyricist,
        OriginalAlbum,
        OriginalDate,
    ]
}

/// Every tag that can be edited, in smaller groups.
#[expect(clippy::too_many_lines, reason = "it is a list")]
fn advanced() -> Template {
    let grouped = |groups: &[TagGroup]| {
        let of_group = |tag: &Field| tag.group().is_some_and(|group| groups.contains(&group));
        let tags = Field::ALL.into_iter().filter(|tag| tag.has_column());
        tags.filter(of_group).collect::<Vec<_>>()
    };
    let mut loudness = grouped(&[TagGroup::ReplayGain, TagGroup::Mp3Gain, TagGroup::Playback]);
    loudness.push(RelativeVolume);
    let identifiers = grouped(&[
        TagGroup::MusicBrainz,
        TagGroup::AcoustId,
        TagGroup::Cd,
        TagGroup::Store,
    ]);
    let tabs = vec![
        Tab::new(
            tr_mark_in!("tab", "Song"),
            &[
                Title,
                Subtitle,
                Version,
                Artist,
                TrackNumber,
                TrackTotal,
                Genre,
                Grouping,
                Mood,
                Key,
                Bpm,
                Language,
                Rating,
                Favorite,
                PlayCount,
            ],
        ),
        Tab::new(
            tr_mark_in!("tab", "Recording"),
            &[
                RecordingDate,
                RecordingLocation,
                Isrc,
                RecordingCopyright,
                RadioStation,
                Keywords,
                Description,
                Comment,
            ],
        ),
        Tab::new(
            tr_mark_in!("tab", "Album"),
            &[
                Album,
                AlbumSubtitle,
                AlbumVersion,
                AlbumArtist,
                DiscNumber,
                DiscTotal,
                DiscSubtitle,
                Compilation,
                Pictures,
            ],
        ),
        Tab::new(
            tr_mark_in!("tab", "Release"),
            &[
                ReleaseDate,
                ReleaseType,
                ReleaseStatus,
                ReleaseCountry,
                ReleaseSeries,
                Medium,
                Label,
                LabelCode,
                CatalogNumber,
                Barcode,
                Copyright,
            ],
        ),
        Tab::new(
            tr_mark_in!("tab", "People"),
            &[
                Performer, Conductor, Ensemble, Composer, Lyricist, Writer, Arranger, Remixer,
                Producer, Engineer, Mixer, DjMixer,
            ],
        ),
        Tab::new(
            // Translators: A piece of music that can have several movements.
            tr_mark_in!("tab", "Work"),
            &[Work, MovementName, MovementNumber, MovementTotal],
        ),
        Tab::new(tr_mark_in!("tab", "Lyrics"), &[Lyrics]),
        Tab::new(
            // Translators: The names to sort by, and the original artist, album and date.
            tr_mark_in!("tab", "Sort & Original"),
            &sort_and_original(),
        ),
        Tab::new(
            tr_mark_in!("tab", "Links & File"),
            &[
                Website,
                RecordingWebsite,
                SourceWebsite,
                LabelWebsite,
                RadioWebsite,
                PurchaseInfo,
                PaymentWebsite,
                Contact,
                License,
                FileOwner,
                EncodedBy,
                Encoder,
                OriginalFileName,
            ],
        ),
        Tab::new(tr_mark_in!("tab", "Loudness"), &loudness),
        Tab::new(tr_mark_in!("tab", "Identifiers"), &identifiers),
        Tab::custom(),
    ];
    Template { tabs }
}

impl Template {
    /// The tabs for the files of a grid. Tags that the user has hidden are in none, and a tab
    /// without a tag is left out. The last one has what is in the files but not in the template.
    ///
    /// `others` are the fields of that.
    pub(super) fn pages(&self, grid: &Grid, others: &BTreeSet<FieldId>) -> Vec<Page> {
        let Some(columns) = grid.source::<Records>().map(Records::columns) else {
            return Vec::new();
        };
        let placed = self.placed();
        let known = |tag: Field| {
            let field = columns.field(Column::Tag(tag))?;
            grid.available(field).then_some((tag, field))
        };
        let custom = || columns.custom().iter().map(|tag| Field::Custom(tag.id));
        let mut pages: Vec<_> = self
            .tabs
            .iter()
            .map(|tab| {
                let tags = tab.entries.iter().flat_map(|entry| match entry {
                    Entry::Tag(tag) => vec![*tag],
                    Entry::OtherCustom => custom().filter(|tag| !placed.contains(tag)).collect(),
                });
                Page {
                    tab: Some(tab.title.clone()),
                    fields: tags.filter_map(known).collect(),
                }
            })
            .collect();
        let shown: HashSet<_> = pages
            .iter()
            .flat_map(|page| &page.fields)
            .copied()
            .collect();
        let rest = Field::ALL.into_iter().chain(custom());
        let rest = rest.filter_map(known);
        let rest =
            rest.filter(|(tag, field)| !shown.contains(&(*tag, *field)) && others.contains(field));
        pages.push(Page {
            tab: None,
            fields: rest.collect(),
        });
        pages.retain(|page| !page.fields.is_empty());
        pages
    }

    fn entries(&self) -> impl Iterator<Item = Entry> + '_ {
        self.tabs.iter().flat_map(|tab| &tab.entries).copied()
    }

    /// The tags with a place in one of the tabs, without the custom tags that come by themselves.
    fn placed(&self) -> HashSet<Field> {
        let tags = self.entries().filter_map(|entry| match entry {
            Entry::Tag(tag) => Some(tag),
            Entry::OtherCustom => None,
        });
        tags.collect()
    }

    /// The fields of tags that are in no tab although one of the files has a value for them.
    pub(super) fn others(&self, grid: &Grid) -> BTreeSet<FieldId> {
        let Some(columns) = grid.source::<Records>().map(Records::columns) else {
            return BTreeSet::new();
        };
        let placed = self.placed();
        let has_custom = self.entries().any(|entry| entry == Entry::OtherCustom);
        let custom = columns.custom().iter().map(|tag| Field::Custom(tag.id));
        let tags = Field::ALL.into_iter().filter(|tag| tag.has_column());
        let tags = tags.chain(custom.filter(|_| !has_custom));
        let fields = tags
            .filter(|tag| !placed.contains(tag))
            .filter_map(|tag| columns.field(Column::Tag(tag)));
        let fields = fields.filter(|field| grid.available(*field));
        let has_value = |field: &FieldId| {
            let mut rows = (0..grid.rows()).filter_map(|row| grid.record_at(row));
            rows.any(|record| {
                !grid.is_blank(CellId {
                    record,
                    field: *field,
                })
            })
        };
        fields.filter(has_value).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tag_has_one_place_at_most() {
        for (name, template) in BUILT_IN {
            let template = template();
            let entries: Vec<_> = template.entries().collect();
            for entry in &entries {
                assert!(!matches!(entry, Entry::Tag(tag) if !tag.has_column()));
                let places = entries.iter().filter(|other| *other == entry).count();
                assert_eq!(places, 1, "{name}: {entry:?}");
            }
            assert!(entries.contains(&Entry::OtherCustom));
        }
    }

    #[test]
    fn the_advanced_template_has_every_tag() {
        let placed = advanced().placed();
        let missing = Field::ALL.into_iter().filter(|tag| tag.has_column());
        let missing: Vec<_> = missing.filter(|tag| !placed.contains(tag)).collect();
        assert_eq!(missing, []);
    }

    #[test]
    fn default_only_shows_links_and_series_that_have_values() {
        use media_organizer::{grid::RecordId, tags};
        use std::path::Path;

        fn tab(pages: &[Page], tag: Field) -> Option<&str> {
            let page = pages
                .iter()
                .find(|page| page.fields.iter().any(|&(field, _)| field == tag))?;
            Some(page.title())
        }

        let mut custom = tags::Custom::default();
        let group = Field::ALL
            .into_iter()
            .filter(|tag| tag.group() == Some(TagGroup::LinksAndSeries));
        for tag in group.clone() {
            custom.set_hidden(tag, false);
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
        let mut data = tags::read(&path, &custom).unwrap();
        data.fields
            .insert(RecordingWebsite, vec!["https://example.org/song".into()]);
        data.fields.insert(ReleaseSeries, vec!["Blue hills".into()]);
        let mut records = Records::new("music".into(), vec!["song.flac".into()], custom);
        records.set(RecordId(0), Ok(data));
        let grid = Grid::new(Box::new(records));
        let pages = |template: Template| template.pages(&grid, &template.others(&grid));
        let default = pages(default());
        let advanced = pages(advanced());
        for tag in group {
            let filled = matches!(tag, RecordingWebsite | ReleaseSeries);
            assert_eq!(
                tab(&default, tag),
                filled.then_some("Not in This Template"),
                "{tag:?}"
            );
            let title = if tag == ReleaseSeries {
                "Release"
            } else {
                "Links & File"
            };
            assert_eq!(tab(&advanced, tag), Some(title), "{tag:?}");
        }
    }
}

//! The selection and the edits for Look Up Tags. Both editors use the same file order, tag
//! mapping and undo history. Looking up a subtrack must never edit its parent as well.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{
    Column, Records,
    pictures::{Front, Pictures},
    values,
};
use crate::{
    grid::{CellId, Grid, RecordId},
    musicbrainz::{Release, Song},
    tags::{Field, Split, pictures},
};

/// A row as it was when the window opened.
pub struct File {
    /// File name, with the title for a subtrack.
    pub name: String,
    /// Row in the editor.
    pub record: RecordId,
    /// Evidence for track matching.
    pub song: Song,
}

/// The search form and the files it is for.
#[derive(Default)]
pub struct Selection {
    /// The files in display order.
    pub files: Vec<File>,
    /// Common album.
    pub album: String,
    /// Common album artist or artist.
    pub artist: String,
    /// Common release ID.
    pub id: String,
}

fn cell(records: &Records, record: RecordId, tag: Field) -> Option<CellId> {
    Some(CellId {
        record,
        field: records.columns().field(Column::Tag(tag))?,
    })
}

impl Selection {
    /// Start with the current edits. IDs are read even when they have no visible column.
    #[must_use]
    pub fn new(grid: &Grid) -> Self {
        let Some(records) = grid.source::<Records>() else {
            return Self::default();
        };
        let rows = grid.touched_records();
        let parents: HashSet<_> = rows
            .iter()
            .filter(|&&r| records.is_song(r))
            .map(|&r| records.place(r))
            .collect();
        let value = |r, tag| {
            cell(records, r, tag).map_or_else(String::new, |id| grid.value(id).into_owned())
        };
        let files: Vec<_> = rows
            .into_iter()
            .filter_map(|record| {
                let part = records.is_song(record);
                if !part && parents.contains(&records.place(record)) {
                    return None;
                }
                let whole = records
                    .metadata(record)
                    .map(|data| data.properties.duration());
                let duration = if part {
                    records.song_part(record)?.length(whole)
                } else {
                    whole
                };
                let length = duration
                    .and_then(|d| u64::try_from(d.as_millis()).ok())
                    .filter(|&n| n > 0);
                let number = |tag| value(record, tag).split('/').next()?.trim().parse().ok();
                let title = value(record, Field::Title);
                let path = records.path(record);
                let mut name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if part {
                    name = format!("{name} · {title}");
                }
                let song = Song {
                    title,
                    length,
                    track: value(record, Field::MbReleaseTrackId),
                    recording: value(record, Field::MbRecordingId),
                    disc: number(Field::DiscNumber),
                    position: number(Field::TrackNumber),
                };
                Some(File { name, record, song })
            })
            .collect();
        let common = |tag| {
            let mut terms = files
                .iter()
                .map(|file| value(file.record, tag))
                .filter(|s| !s.is_empty());
            let first = terms.next().unwrap_or_default();
            if terms.all(|s| s == first) {
                first
            } else {
                String::new()
            }
        };
        let mut artist = common(Field::AlbumArtist);
        if artist.is_empty() {
            artist = common(Field::Artist);
        }
        Self {
            album: common(Field::Album),
            artist,
            id: common(Field::MbReleaseId),
            files,
        }
    }
}

/// The options common to all matched files.
#[derive(Clone, Debug)]
pub struct Choices {
    /// The checked tags, also those unavailable on the current release.
    pub take: BTreeSet<Field>,
    /// Replace existing values and edits.
    pub overwrite: bool,
}

impl Default for Choices {
    fn default() -> Self {
        use Field::{
            Album, AlbumArtist, Artist, Barcode, CatalogNumber, Compilation, Composer, DiscNumber,
            DiscSubtitle, DiscTotal, Isrc, Label, Lyricist, Medium, OriginalDate, ReleaseCountry,
            ReleaseDate, ReleaseStatus, ReleaseType, Title, TrackNumber, TrackTotal, Writer,
        };
        Self {
            overwrite: false,
            take: BTreeSet::from([
                Title,
                Artist,
                TrackNumber,
                TrackTotal,
                DiscNumber,
                DiscTotal,
                DiscSubtitle,
                Isrc,
                Album,
                AlbumArtist,
                ReleaseDate,
                OriginalDate,
                Label,
                CatalogNumber,
                Barcode,
                Medium,
                ReleaseType,
                ReleaseStatus,
                ReleaseCountry,
                Compilation,
                Composer,
                Lyricist,
                Writer,
                Field::MbReleaseId,
                Field::MbReleaseGroupId,
                Field::MbReleaseArtistId,
                Field::MbReleaseTrackId,
                Field::MbRecordingId,
                Field::MbArtistId,
                Field::MbWorkId,
                Field::MbComposerId,
            ]),
        }
    }
}

/// A tag available on at least one matched track.
#[derive(Default)]
pub struct Row {
    /// Current value of the highlighted file.
    pub old: String,
    /// Proposed value of that file, even if kept.
    pub new: String,
    /// How many files would get this tag with it checked.
    pub changes: usize,
    /// How many of these values have no place in the file.
    pub library: usize,
}

/// The displayed comparison and exactly the edits behind its totals.
#[derive(Default)]
pub struct Preview {
    /// The available tags.
    pub rows: BTreeMap<Field, Row>,
    /// Number of files with edits.
    pub files: usize,
    edits: Vec<(CellId, Edit)>,
    covers: Vec<(RecordId, Option<pictures::Edit>)>,
}

enum Edit {
    Text(String),
    List(Vec<String>),
}

fn names(stored: &str) -> String {
    Split::new(stored).map_or_default(|s| s.names().collect::<Vec<_>>().join("; "))
}

impl Preview {
    /// Compare the chosen tracks and current cells, including tags absent on the highlighted track.
    #[must_use]
    pub fn new(
        grid: &Grid,
        selection: &Selection,
        album: &Release,
        matches: &[Option<usize>],
        focus: usize,
        choices: &Choices,
        cover: Option<&Front>,
    ) -> Self {
        let mut preview = Self::default();
        let Some(records) = grid.source::<Records>() else {
            return preview;
        };
        for (i, (file, index)) in selection.files.iter().zip(matches).enumerate() {
            let Some(track) = index.and_then(|n| album.tracks.get(n)) else {
                continue;
            };
            let before = preview.cells();
            if let Some(front) = cover
                && let Some(edit) = front.edits.get(&file.record)
                && let Some(id) = cell(records, file.record, Field::Pictures)
                && (choices.overwrite
                    || !front.old.contains_key(&file.record) && !grid.is_pending(id))
            {
                preview.rows.entry(Field::Pictures).or_default().changes += 1;
                if choices.take.contains(&Field::Pictures) {
                    preview.covers.push((file.record, edit.clone()));
                }
            }
            let tags = album.edition.tags.iter().chain(&track.tags);
            for (&tag, values) in tags.filter(|(tag, _)| !tag.is_split()) {
                if records.columns().custom().hidden(tag) {
                    continue;
                }
                let Some(id) = cell(records, file.record, tag).filter(|&id| grid.editable(id))
                else {
                    continue;
                };
                let split = tag.split().and_then(|field| {
                    let parts = track
                        .tags
                        .get(&field)
                        .or_else(|| album.edition.tags.get(&field))?;
                    Some((field, parts.first()?.as_str()))
                });
                let proposed = Proposal {
                    grid,
                    id,
                    choices,
                    library: !records.has_place(file.record, tag),
                    focused: i == focus,
                };
                if let Some(edit) = proposed.compare(&mut preview.rows, tag, values, split) {
                    preview.edits.push((id, edit));
                }
            }
            preview.files += usize::from(preview.cells() != before);
        }
        // A tag offered on another track still has an old value on this one.
        if let Some(file) = selection.files.get(focus) {
            for (&field, row) in &mut preview.rows {
                let Some(id) = cell(records, file.record, field.companion_of().unwrap_or(field))
                else {
                    continue;
                };
                row.old = if field.is_split() {
                    grid.split(id).map_or_default(|s| names(&s))
                } else {
                    grid.value(id).into_owned()
                };
            }
        }
        if let Some(front) = cover {
            let row = preview.rows.entry(Field::Pictures).or_default();
            row.old = selection
                .files
                .get(focus)
                .and_then(|file| front.old.get(&file.record))
                .cloned()
                .unwrap_or_default();
        }
        preview
    }

    /// The number of cells that Apply will change.
    #[must_use]
    pub fn cells(&self) -> usize {
        self.edits.len() + self.covers.len()
    }

    /// Apply the comparison as a single undo step.
    pub fn apply(self, grid: &mut Grid) -> usize {
        grid.in_one_step(|grid| {
            let mut texts = Vec::new();
            let mut changed = 0;
            for (id, edit) in self.edits {
                match edit {
                    Edit::Text(text) => texts.push((id, text)),
                    Edit::List(list) => changed += values::apply(grid, &[id], &list),
                }
            }
            changed + grid.resplit(texts) + Pictures::apply_edits(grid, self.covers)
        })
    }
}

struct Proposal<'a> {
    grid: &'a Grid,
    id: CellId,
    choices: &'a Choices,
    library: bool,
    focused: bool,
}

impl Proposal<'_> {
    fn compare(
        &self,
        rows: &mut BTreeMap<Field, Row>,
        tag: Field,
        new: &[String],
        split: Option<(Field, &str)>,
    ) -> Option<Edit> {
        let grid = self.grid;
        let id = self.id;
        let text = new.join(super::SEPARATOR);
        let old = grid.value(id);
        let current = grid.split(id);
        let free = grid.is_blank(id) && !grid.is_pending(id);
        let writable = free || self.choices.overwrite;
        let take = self.choices.take.contains(&tag);
        let list = values::current(grid, id);
        let differs = list.as_ref().map_or_else(|| old != text, |l| l != new);
        let mut replace = false;
        if let Some((field, stored)) = split {
            let fits = old == text || take && writable;
            let can = fits
                && current.as_deref() != Some(stored)
                && (current.is_none() || self.choices.overwrite);
            let row = rows.entry(field).or_default();
            if self.focused {
                row.new = names(stored);
            }
            row.changes += usize::from(can);
            row.library += usize::from(can && self.library);
            replace = can && self.choices.take.contains(&field);
        }
        let can = writable && differs && (current.is_none() || replace);
        let row = rows.entry(tag).or_default();
        if self.focused {
            row.new.clone_from(&text);
        }
        row.changes += usize::from(can);
        row.library += usize::from(can && self.library);
        if replace && let Some((_, stored)) = split {
            return Some(Edit::Text(stored.into()));
        }
        if !take || !can {
            return None;
        }
        if list.is_some() {
            Some(Edit::List(new.to_vec()))
        } else {
            Some(Edit::Text(text))
        }
    }
}

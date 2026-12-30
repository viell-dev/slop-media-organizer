//! The pictures of one or more files, for the dialog that edits them.
//!
//! [`Chosen`] has the files that the app can write pictures to. Once those are read, [`Pictures`] has each
//! different picture once, and turns what the user does with it into an edit for each file.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{Column, Records};
use crate::{
    grid::{CellId, Grid, RecordId},
    tags::{
        self, Custom, Field, Format, InFile, Location, Use, Version,
        pictures::{
            Digest, Edit, Kind, List, Picture, REMOVED, edit_use, fit, holds, lock, moves,
            takes_new, webm, writable,
        },
    },
    tr, tr_count, tr_mark, translation,
};

/// Why a file is left out whose pictures could not be read.
pub const UNREADABLE: &str = tr_mark!(
    // Translators: In “1 file is left out: the pictures cannot be read.”
    "the pictures cannot be read"
);
const NO_PLACE: &str =
    tr_mark!("The settings let no save write pictures of this type to such files");

/// The pictures of a file, with the kind of metadata that has each.
pub type Found = Vec<(Location, Picture)>;

/// Read the pictures that a file has now, and look at each one with its bytes. A save refuses the edit
/// if the file has others by then.
///
/// # Errors
/// Returns why that is not possible.
pub fn read(path: &Path, mut look: impl FnMut(&Picture, &[u8])) -> Result<Found, &'static str> {
    let mut found = Vec::new();
    let read = tags::each_picture(path, |location, picture, bytes| {
        look(&picture, bytes);
        found.push((location, picture));
    });
    read.map_err(|_| UNREADABLE)?;
    Ok(found)
}

/// Where the bytes of a picture are.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Source {
    /// The first picture of a file, which the **Pictures** column names.
    First(PathBuf),
    /// One of the pictures of a file.
    Stored {
        /// The file.
        path: PathBuf,
        /// What tells the picture from others.
        digest: Digest,
        /// Whether it stays as Windows has damaged it.
        is_damaged: bool,
    },
    /// A picture that is not saved yet.
    New(Arc<[u8]>),
}

impl Source {
    /// The one that the link in the cell of a file opens.
    #[must_use]
    pub fn of_cell(grid: &Grid, record: RecordId) -> Option<Self> {
        let records = grid.source::<Records>()?;
        let path = records.path(record);
        let field = records.columns().field(Column::Tag(Field::Pictures))?;
        match pending(grid, CellId { record, field }) {
            Some(edit) => {
                let first = edit.first(records.metadata(record)?, records.kept(record));
                Self::of(&first?, path)
            }
            None => Some(Self::First(path)),
        }
    }

    /// `None` for a link.
    fn of(picture: &Picture, path: PathBuf) -> Option<Self> {
        if picture.is_link() {
            return None;
        }
        Some(match picture.bytes() {
            Some(bytes) => Self::New(Arc::clone(bytes)),
            None => Self::Stored {
                path,
                digest: picture.digest(),
                is_damaged: picture.is_damaged(),
            },
        })
    }

    /// The file that has it.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::First(path) | Self::Stored { path, .. } => Some(path),
            Self::New(_) => None,
        }
    }

    /// The bytes of the picture.
    ///
    /// # Errors
    /// Returns why they cannot be read, as a sentence.
    pub fn read(&self) -> Result<Arc<[u8]>, String> {
        self.look().map(|(bytes, _)| bytes)
    }

    /// The same, and whether Windows has damaged the picture.
    ///
    /// # Errors
    /// Returns why it cannot be read, as a sentence.
    pub fn look(&self) -> Result<(Arc<[u8]>, bool), String> {
        let read = match self {
            Self::New(bytes) => return Ok((Arc::clone(bytes), false)),
            Self::First(path) => {
                let first = tags::first_picture(path);
                first.map(|first| first.map(|(picture, bytes)| (bytes, picture.is_damaged())))
            }
            Self::Stored {
                path,
                digest,
                is_damaged,
            } => {
                let mut found = None;
                let read = tags::each_picture(path, |_, picture, bytes| {
                    if picture.digest() == *digest {
                        found.get_or_insert_with(|| (bytes.to_vec(), *is_damaged));
                    }
                });
                read.map(|()| found)
            }
        };
        let found = read.map_err(|error| error.describe(&Custom::default()))?;
        let (bytes, is_damaged) = found.ok_or(tr!("The picture is missing or damaged."))?;
        Ok((bytes.into(), is_damaged))
    }
}

/// The first picture of a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct First {
    /// Where it can be read.
    pub source: Source,
    /// The file as it was read last, as another version of it can have another picture there.
    version: Version,
}

/// What a form says about the pictures of a file, or of its recording for a subtrack.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Summary {
    /// What the **Pictures** column shows for the file.
    pub text: String,
    /// The one that the text names, unless there is none or only a link.
    pub first: Option<First>,
    /// Why they cannot be edited here, as a sentence without a full stop.
    pub refusal: Option<String>,
}

impl Summary {
    /// The one for a valid record.
    #[must_use]
    pub fn new(grid: &Grid, record: RecordId) -> Self {
        let refusal = Chosen::new(grid, &[record]).err();
        let Some(records) = grid.source::<Records>() else {
            return Self::default();
        };
        let file = records.files()[records.place(record)];
        let Some(data) = records.metadata(file) else {
            return Self {
                refusal,
                ..Self::default()
            };
        };
        let field = records.columns().field(Column::Tag(Field::Pictures));
        let text = match field {
            Some(field) if !records.is_song(file) => grid.value(CellId {
                record: file,
                field,
            }),
            _ => data.tags.picture_text(),
        };
        let source = (!text.is_empty()).then(|| Source::of_cell(grid, file));
        Self {
            first: source.flatten().map(|source| First {
                source,
                version: data.version,
            }),
            text: text.into_owned(),
            refusal,
        }
    }
}

/// The edit of the pictures in a file that is not saved yet.
fn pending(grid: &Grid, cell: CellId) -> Option<&Edit> {
    let number = grid.numbered_edit(cell)?;
    let edit = grid
        .source::<Records>()?
        .kept_pictures(cell.record, number)?;
    Some(edit)
}

/// The files whose pictures are to be edited.
#[derive(Clone, Debug, Default)]
pub struct Chosen {
    /// Their records, each once.
    pub files: Vec<RecordId>,
    left_out: BTreeMap<Skip, usize>,
}

/// Keep the reason for skipping a file or subtrack separate from the way it is shown.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Skip {
    Webm,
    Unsupported(Format),
    Subtrack,
    Read(&'static str),
    Unknown,
}

impl Skip {
    /// The reason when no file can be edited.
    fn sentence(self) -> String {
        match self {
            Self::Webm => tr!(
                "The WebM guidelines do not support attachments. You can only remove pictures from WebM files"
            ).to_owned(),
            Self::Unsupported(format) => tr!(
                "The app cannot write pictures to {format} files", format = format.title()
            ),
            Self::Subtrack => tr!("The app edits the pictures of the whole recording").to_owned(),
            Self::Read(_) => tr!("The pictures cannot be read").to_owned(),
            Self::Unknown => tr!("The tags are not read yet, or cannot be read").to_owned(),
        }
    }

    /// The same reason with a count when other files can still be edited.
    fn note(self, count: usize) -> String {
        let reason = match self {
            Self::Webm => tr!(
                // Translators: After “1 file is left out:” in Edit Pictures.
                "the WebM guidelines do not support attachments. You can only remove pictures from WebM files"
            ).to_owned(),
            Self::Unsupported(format) => tr!(
                // Translators: After “1 file is left out:” in Edit Pictures.
                "the app cannot write pictures to {format} files", format = format.title()
            ),
            Self::Subtrack => return tr_count!(
                "{count} subtrack is left out: the app edits the pictures of the whole recording.",
                "{count} subtracks are left out: the app edits the pictures of the whole recording.",
                count
            ),
            Self::Read(reason) => translation::find(reason).to_owned(),
            Self::Unknown => tr!(
                // Translators: After “1 file is left out:” in Edit Pictures.
                "the tags are not read yet, or cannot be read"
            ).to_owned(),
        };
        tr_count!(
            "{count} file is left out: {reason}.",
            "{count} files are left out: {reason}.",
            count,
            reason,
        )
    }
}

impl Chosen {
    /// The files among these records.
    ///
    /// # Errors
    /// Returns the reason if there is none, as a sentence without a full stop.
    pub fn new(grid: &Grid, chosen: &[RecordId]) -> Result<Self, String> {
        let mut list = Self::default();
        let Some(records) = grid.source::<Records>() else {
            return Err(Skip::Unknown.sentence());
        };
        if records.columns().custom().hidden(Field::Pictures) {
            return Err(tr!("The tag Pictures is hidden in the settings").to_owned());
        }
        let empty_webm =
            |data: &tags::Metadata| webm(data.in_file()) && data.tags.picture_text().is_empty();
        let all: BTreeSet<_> = chosen.iter().copied().collect();
        let files = records.files();
        for &record in &all {
            let reason = if records.is_song(record) {
                // Without a row of its own, a file has that of its first subtrack.
                let file = files[records.place(record)];
                if !records.is_song(file) && all.contains(&file) {
                    continue;
                }
                Skip::Subtrack
            } else {
                match records.metadata(record) {
                    None => Skip::Unknown,
                    Some(data) if empty_webm(data) => Skip::Webm,
                    Some(data) if locations(data.format).next().is_none() => {
                        Skip::Unsupported(data.format)
                    }
                    Some(_) => continue,
                }
            };
            *list.left_out.entry(reason).or_default() += 1;
        }
        // The first one that the user sees gives the folder and the names.
        let is_file = |record: &&RecordId| {
            let data = records.metadata(**record);
            !records.is_song(**record)
                && data.is_some_and(|data| {
                    !empty_webm(data) && locations(data.format).next().is_some()
                })
        };
        list.files = chosen.iter().filter(is_file).copied().collect();
        if list.files.is_empty() {
            let reason = list.left_out.keys().next().unwrap_or(&Skip::Unknown);
            return Err(reason.sentence());
        }
        Ok(list)
    }
}

/// The kinds of metadata with pictures that a save can write to files of a format.
fn locations(format: Format) -> impl Iterator<Item = Location> {
    let all = Location::ALL.into_iter();
    all.filter(move |location| holds(*location) && format.writes(*location))
}

/// The different pictures of some files, and what is to become of them.
#[derive(Clone, Debug)]
pub struct Pictures {
    files: Vec<File>,
    /// Those of the files, and then the new ones.
    rows: Vec<Row>,
    /// Whether a new front cover takes the place of those that the files have.
    replaces: bool,
    left_out: BTreeMap<Skip, usize>,
}

/// The pictures of a file.
#[derive(Clone, Debug)]
struct File {
    record: RecordId,
    stores: Vec<Store>,
    /// Whether another program has changed them since they were edited.
    is_outdated: bool,
    webm: bool,
}

/// The pictures in one kind of metadata of a file.
#[derive(Clone, Debug)]
struct Store {
    location: Location,
    /// Those in the file.
    before: Vec<Picture>,
    /// Those that it has with the edit that is not saved yet, if any.
    now: Vec<Entry>,
    /// What a save does with this kind of metadata. Only one that it adds to files gets new pictures.
    /// Otherwise they take the place of others.
    usage: Use,
}

#[derive(Clone, Debug)]
struct Entry {
    picture: Picture,
    row: usize,
    /// Why it stays as it is, if so.
    locked: Option<&'static str>,
}

/// A picture that at least one of the files has, or a new one.
#[derive(Clone, Debug)]
struct Row {
    /// How the files have it. A new one has nothing here.
    was: Option<Picture>,
    /// How it is to be.
    picture: Picture,
    is_removed: bool,
    /// Whether only MP4 files have it, which know neither its type nor a description.
    is_plain: bool,
    remove_only: bool,
}

/// What becomes of a picture in a file, in the order in which one of them is shown if it is in several
/// kinds of metadata.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Fate {
    /// It goes.
    Removed,
    /// A new front cover takes its place.
    Replaced,
    /// The settings do not let an edit change it, for this reason.
    Locked(&'static str),
    /// The file has it afterwards.
    Stays,
}

/// A picture in the list of the user.
#[derive(Clone, Debug)]
pub struct Shown<'a> {
    /// Its number, which stays the same.
    pub row: usize,
    /// How it is to be.
    pub picture: &'a Picture,
    /// What becomes of it.
    pub fate: Fate,
    /// The files that this is about.
    pub files: &'a [RecordId],
    /// How many files keep it as Windows has damaged it.
    pub damaged: usize,
    /// Whether it can have a type and a description.
    pub has_type: bool,
    /// The `WebM` guidelines do not support attachments.
    pub remove_only: bool,
}

/// What an edit does to all files.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// The files of each row, by what becomes of it there.
    rows: Vec<BTreeMap<Fate, Vec<RecordId>>>,
    damage: Damage,
    /// The edits that change, or `None` for a file that is as it was.
    edits: Vec<(RecordId, Option<Edit>)>,
    /// Why files cannot have what they are to get, with the number of those.
    refused: BTreeMap<&'static str, usize>,
    /// How many files get none of the new pictures, as the settings do not let a save write it.
    without_new: usize,
    /// How many files keep a picture that changes in others, for the same reason.
    kept: usize,
    /// How many MP4 files get a picture without the type or the description that it has here.
    plain: usize,
}

/// The pictures that stay as Windows has damaged them.
#[derive(Clone, Debug, Default)]
struct Damage {
    /// In how many files, for each row.
    rows: Vec<usize>,
    /// How many files have any.
    files: usize,
    /// Whether an edit can repair any of them.
    can_repair: bool,
}

impl Damage {
    /// Add the pictures of a file.
    fn add(&mut self, file: &File, rows: &[Row], fates: &BTreeMap<usize, Fate>) {
        let mut damaged = BTreeSet::new();
        for store in &file.stores {
            for entry in store.now.iter().filter(|entry| entry.picture.is_damaged()) {
                let stays = if let Some(reason) = entry.locked {
                    reason != REMOVED
                } else {
                    let after = rows[entry.row].changed(&entry.picture, store.location);
                    fates.get(&entry.row) == Some(&Fate::Stays) && after.is_damaged()
                };
                if stays {
                    damaged.insert(entry.row);
                    self.can_repair |= entry.locked.is_none();
                }
            }
        }
        self.files += usize::from(!damaged.is_empty());
        for row in damaged {
            self.rows[row] += 1;
        }
    }
}

impl Row {
    fn is_new(&self) -> bool {
        self.was.is_none()
    }

    /// Whether files are to have it with another type or description than they have, or a new one with
    /// anything but the usual.
    fn is_described(&self) -> bool {
        let known = self.was.as_ref();
        let known = known.map_or((Kind::FRONT, ""), |was| (was.kind, &was.description));
        known != (self.picture.kind, &self.picture.description)
    }

    /// Whether the files that have it are to have it as it is.
    fn is_unchanged(&self) -> bool {
        let was = self.was.as_ref();
        was.is_some_and(|was| was.digest() == self.picture.digest()) && !self.is_described()
    }

    /// Whether a new front cover takes the place of this picture of a file. Players show the first
    /// picture of an MP4 file as the cover.
    fn is_front(&self, location: Location, place: usize) -> bool {
        let is_front = self.picture.kind == Kind::FRONT;
        if location != Location::Mp4 {
            return is_front;
        }
        let was = self.was.as_ref();
        place == 0 && (is_front || was.is_some_and(|was| was.kind == self.picture.kind))
    }

    /// What becomes of the picture of a file that this row stands for.
    fn changed(&self, picture: &Picture, location: Location) -> Picture {
        let Some(was) = &self.was else {
            return self.picture.clone();
        };
        let same_bytes = was.digest() == self.picture.digest();
        if same_bytes && (!self.is_described() || location == Location::Mp4) {
            if self.picture.is_new() {
                picture.repaired()
            } else {
                picture.clone()
            }
        } else if same_bytes {
            picture.described(self.picture.kind, &self.picture.description)
        } else {
            self.picture.replacing(picture)
        }
    }
}

/// Whether a file has a picture already, as far as this kind of metadata can tell.
fn same(location: Location, one: &Picture, other: &Picture) -> bool {
    let about = |picture: &Picture| (picture.kind, picture.own_description().to_owned());
    one.digest() == other.digest() && (location == Location::Mp4 || about(one) == about(other))
}

impl Store {
    fn front(&self, after: &[Picture], place: Option<usize>, replaces: bool) -> usize {
        if self.location.is_matroska() && replaces {
            return 0;
        }
        if let Some(place) = place {
            return place;
        }
        if self.location == Location::Mp4 {
            return after.len().min(usize::from(!replaces));
        }
        let is_front = |picture: &Picture| picture.kind == Kind::FRONT;
        after.iter().rposition(is_front).map_or(0, |last| last + 1)
    }

    /// The pictures after the edit, or why the file cannot have those. `note` hears what becomes of each
    /// row.
    fn after(
        &self,
        file: InFile<'_>,
        rows: &[Row],
        replaces: bool,
        mut note: impl FnMut(usize, Fate),
    ) -> Result<Vec<Picture>, &'static str> {
        let location = self.location;
        // The pictures here move, so that the new ones go to their new place at once.
        let goes = self.usage == Use::Take;
        let has_place = |row: &Row| {
            let gets_new =
                |other: &Location| takes_new(file, *other) && writable(file, *other, &row.picture);
            if goes {
                locations(file.format).any(|other| gets_new(&other))
            } else {
                writable(file, location, &row.picture)
            }
        };
        let new = rows.iter().enumerate();
        let new = new.filter(|(_, row)| !webm(file) && row.is_new() && !row.is_removed);
        let new: Vec<_> = new.filter(|(_, row)| has_place(row)).collect();
        let is_front = |row: &Row| row.picture.kind == Kind::FRONT;
        let replaces_now = replaces && new.iter().any(|(_, row)| is_front(row));
        let mut after = Vec::new();
        let mut gone = Vec::new();
        let mut place = None;
        for (index, entry) in self.now.iter().enumerate() {
            let row = &rows[entry.row];
            if let Some(reason) = entry.locked {
                note(entry.row, Fate::Locked(reason));
                after.push(entry.picture.clone());
            } else if row.is_removed {
                note(entry.row, Fate::Removed);
            } else if row.remove_only {
                note(entry.row, Fate::Stays);
                after.push(entry.picture.clone());
            } else if replaces_now && row.is_front(location, index) {
                note(entry.row, Fate::Replaced);
                place.get_or_insert(after.len());
                gone.push(&entry.picture);
            } else {
                note(entry.row, Fate::Stays);
                let picture = row.changed(&entry.picture, location);
                let has_place =
                    writable(file, location, &picture) || moves(file, location, &picture);
                if picture != entry.picture && !has_place {
                    return Err(NO_PLACE);
                }
                // A file does not get a picture that it has already.
                let twin = after.iter().position(|other: &Picture| {
                    !location.is_matroska()
                        && (other.is_new() || picture.is_new())
                        && same(location, other, &picture)
                });
                match twin {
                    None => after.push(picture),
                    Some(twin) if !picture.is_new() => after[twin] = picture,
                    Some(_) => {}
                }
            }
        }
        if goes {
            return Ok(after);
        }
        let mut first = gone.first().copied().filter(|_| location.is_matroska());
        let mut front = self.front(&after, place, replaces);
        // Metadata that a save only updates gets one picture for those that go.
        let takes_new = self.usage == Use::Write;
        let limit = if takes_new {
            usize::MAX
        } else {
            usize::from(place.is_some())
        };
        let new = new.into_iter();
        let new = new.filter(|(_, row)| takes_new || is_front(row));
        for (number, row) in new.take(limit) {
            note(number, Fate::Stays);
            let is_same = |other: &Picture| same(location, &row.picture, other);
            if let Some(known) = after.iter().position(is_same) {
                // Only the place in an MP4 file makes a picture the cover.
                if location == Location::Mp4 && replaces_now && is_front(row) && known >= front {
                    after[front..=known].rotate_right(1);
                    front += 1;
                }
                continue;
            }
            let known = gone.iter().find(|picture| is_same(picture));
            let picture = if location.is_matroska() {
                let old = is_front(row).then(|| first.take()).flatten();
                old.map_or_else(|| row.picture.clone(), |old| row.picture.replacing(old))
            } else {
                known.map_or_else(|| row.picture.clone(), |known| known.repaired())
            };
            if is_front(row) {
                after.insert(front, picture);
                front += 1;
            } else {
                after.push(picture);
            }
        }
        fit(file.format, location, &self.before, after)
    }
}

impl Pictures {
    /// The pictures of these files, with what was [read] of each.
    #[must_use]
    pub fn new(grid: &Grid, chosen: Chosen, found: Vec<Result<Found, &'static str>>) -> Self {
        let mut pictures = Self {
            files: Vec::new(),
            rows: Vec::new(),
            replaces: true,
            left_out: chosen.left_out,
        };
        let Some(records) = grid.source::<Records>() else {
            return pictures;
        };
        let field = records.columns().field(Column::Tag(Field::Pictures));
        let mut ids = HashMap::new();
        for (record, found) in chosen.files.into_iter().zip(found) {
            let found = found
                .map_err(Skip::Read)
                .and_then(|found| Ok((found, records.metadata(record).ok_or(Skip::Unknown)?)));
            let (found, data) = match found {
                Ok(found) => found,
                Err(reason) => {
                    *pictures.left_out.entry(reason).or_default() += 1;
                    continue;
                }
            };
            let edit = field.and_then(|field| pending(grid, CellId { record, field }));
            let file = File::new(record, data.in_file(), found, edit);
            pictures.files.push(file);
        }
        // The pictures in MP4 files have no type, so they go to those of other files that are the same.
        for is_mp4 in [false, true] {
            for file in &mut pictures.files {
                for store in &mut file.stores {
                    if is_mp4 != (store.location == Location::Mp4) {
                        continue;
                    }
                    for (place, entry) in store.now.iter_mut().enumerate() {
                        entry.row = pictures.rows.len();
                        let mut picture = entry.picture.clone();
                        if is_mp4 {
                            let kinds = [Kind::FRONT, Kind::OTHER];
                            picture.kind = kinds[place.min(1)];
                            let same = pictures.rows.iter().enumerate().filter(|(_, row)| {
                                !row.remove_only
                                    && row.picture.digest() == picture.digest()
                                    && (!row.is_plain || row.picture.kind == picture.kind)
                            });
                            let same = same.max_by_key(|(_, row)| row.picture.kind == picture.kind);
                            if let Some((row, _)) = same {
                                entry.row = row;
                                continue;
                            }
                        } else {
                            picture = picture.described(picture.kind, picture.own_description());
                            let about = (
                                picture.digest(),
                                picture.kind,
                                picture.description.clone(),
                                picture.attachment_name().map(str::to_owned),
                                file.webm,
                            );
                            entry.row = *ids.entry(about).or_insert(entry.row);
                            if entry.row < pictures.rows.len() {
                                continue;
                            }
                        }
                        pictures.rows.push(Row {
                            was: Some(picture.clone()),
                            picture,
                            is_removed: false,
                            is_plain: is_mp4,
                            remove_only: file.webm,
                        });
                    }
                }
            }
        }
        pictures.sort();
        pictures
    }

    /// Have the pictures in the order of their types, and those that most files have first.
    fn sort(&mut self) {
        let mut counts = vec![0_usize; self.rows.len()];
        let entries = self.files.iter().flat_map(|file| &file.stores);
        for entry in entries.flat_map(|store| &store.now) {
            counts[entry.row] += 1;
        }
        let kinds: Vec<_> = Kind::all().collect();
        let mut order: Vec<_> = (0..self.rows.len()).collect();
        order.sort_by_key(|row| {
            let kind = self.rows[*row].picture.kind;
            let kind = kinds.iter().position(|other| *other == kind);
            (kind.unwrap_or(usize::MAX), usize::MAX - counts[*row])
        });
        let mut places = vec![0; order.len()];
        for (place, row) in order.iter().enumerate() {
            places[*row] = place;
        }
        self.rows = order.iter().map(|row| self.rows[*row].clone()).collect();
        let stores = self.files.iter_mut().flat_map(|file| &mut file.stores);
        for entry in stores.flat_map(|store| &mut store.now) {
            entry.row = places[entry.row];
        }
    }

    /// `WebM` files can only lose pictures.
    #[must_use]
    pub fn can_add(&self) -> bool {
        self.files.iter().any(|file| !file.webm)
    }

    /// The files that take part.
    pub fn files(&self) -> impl ExactSizeIterator<Item = RecordId> {
        self.files.iter().map(|file| file.record)
    }

    /// The pictures as they are to be, the new ones first. Those that go everywhere are not among them.
    pub fn rows<'a>(&'a self, outcome: &'a Outcome) -> impl Iterator<Item = Shown<'a>> {
        let new = self.rows.iter().position(Row::is_new);
        let new = new.unwrap_or(self.rows.len());
        (new..self.rows.len()).chain(0..new).filter_map(|number| {
            let row = &self.rows[number];
            let fates = &outcome.rows[number];
            let last = fates.last_key_value();
            let (fate, files) = match last {
                Some((fate, files)) => (*fate, files.as_slice()),
                None => (Fate::Stays, &[][..]),
            };
            let is_shown = !row.is_removed || matches!(fate, Fate::Locked(_));
            (is_shown && fate != Fate::Removed).then_some(Shown {
                row: number,
                picture: &row.picture,
                fate: match fate {
                    Fate::Locked(reason) => Fate::Locked(translation::find(reason)),
                    other => other,
                },
                files,
                damaged: outcome.damage.rows[number],
                has_type: !row.is_plain,
                remove_only: row.remove_only,
            })
        })
    }

    /// Whether a new front cover is there that could take the place of others, and if so, whether it does.
    #[must_use]
    pub fn replaces(&self) -> Option<bool> {
        let mut new = self
            .rows
            .iter()
            .filter(|row| row.is_new() && !row.is_removed);
        new.any(|row| row.picture.kind == Kind::FRONT)
            .then_some(self.replaces)
    }

    /// Choose whether a new front cover takes the place of those that the files have.
    pub fn set_replaces(&mut self, replaces: bool) {
        self.replaces = replaces;
    }

    /// Give all files a new picture, and return its row. It is a front cover, or nothing in particular
    /// if there is a new front cover already.
    pub fn add(&mut self, picture: &Picture) -> usize {
        let kind = match self.replaces() {
            None => Kind::FRONT,
            Some(_) => Kind::OTHER,
        };
        self.rows.push(Row {
            was: None,
            picture: picture.described(kind, ""),
            is_removed: false,
            is_plain: false,
            remove_only: false,
        });
        self.rows.len() - 1
    }

    /// Have another picture in place of that in a row, with the same type and description.
    pub fn replace(&mut self, row: usize, picture: &Picture) {
        let old = &mut self.rows[row].picture;
        *old = picture.described(old.kind, &old.description).replacing(old);
    }

    /// Take a picture out of the files that have it.
    pub fn remove(&mut self, row: usize) {
        self.rows[row].is_removed = true;
    }

    /// Repair the pictures that Windows has damaged in any of the files.
    pub fn repair(&mut self) {
        let stores = self.files.iter_mut().flat_map(|file| &mut file.stores);
        for entry in stores.flat_map(|store| &mut store.now) {
            if entry.locked.is_none() {
                entry.picture = entry.picture.repaired();
            }
        }
    }

    /// Give a picture a type and a description.
    pub fn describe(&mut self, row: usize, kind: Kind, description: &str) {
        let picture = &mut self.rows[row].picture;
        *picture = picture.described(kind, description.trim());
    }

    /// Where the picture of a row can be read, unless it is only a link.
    #[must_use]
    pub fn source(&self, grid: &Grid, row: usize) -> Option<Source> {
        let picture = &self.rows[row].picture;
        let has = |file: &&File| {
            let mut entries = file.stores.iter().flat_map(|store| &store.now);
            entries.any(|entry| entry.picture.digest() == picture.digest())
        };
        // A new picture has its bytes, wherever it is to go.
        let file = self.files.iter().find(has).or(self.files.first())?;
        Source::of(picture, grid.source::<Records>()?.path(file.record))
    }

    /// The folder of a file that has the picture of a row, or of the first file for a new one.
    #[must_use]
    pub fn folder(&self, grid: &Grid, row: Option<usize>) -> Option<PathBuf> {
        let has = |file: &&File| {
            let mut entries = file.stores.iter().flat_map(|store| &store.now);
            entries.any(|entry| Some(entry.row) == row)
        };
        let file = self.files.iter().find(has).or(self.files.first())?;
        let path = grid.source::<Records>()?.path(file.record);
        Some(path.parent()?.to_owned())
    }

    /// What the edit does to the files.
    #[must_use]
    pub fn outcome(&self, grid: &Grid) -> Outcome {
        let mut outcome = Outcome {
            rows: vec![BTreeMap::new(); self.rows.len()],
            damage: Damage {
                rows: vec![0; self.rows.len()],
                ..Damage::default()
            },
            ..Outcome::default()
        };
        let Some(records) = grid.source::<Records>() else {
            return outcome;
        };
        let Some(field) = records.columns().field(Column::Tag(Field::Pictures)) else {
            return outcome;
        };
        let new = self.rows.iter().enumerate();
        let new = new.filter(|(_, row)| row.is_new() && !row.is_removed);
        let new: Vec<_> = new.map(|(number, _)| number).collect();
        for file in &self.files {
            let Some(data) = records.metadata(file.record) else {
                continue;
            };
            let mut fates = BTreeMap::new();
            let mut is_plain = false;
            let mut keeps = false;
            let mut refused = None;
            let mut lists = Vec::new();
            for store in &file.stores {
                let note = |row: usize, fate: Fate| {
                    let fates = fates.entry(row).or_insert(fate);
                    *fates = fate.max(*fates);
                    let row = &self.rows[row];
                    let is_mp4 = store.location == Location::Mp4;
                    is_plain |=
                        is_mp4 && fate == Fate::Stays && !row.is_plain && row.is_described();
                    let is_locked = matches!(fate, Fate::Locked(_));
                    keeps |= is_locked && !row.is_removed && !row.is_unchanged();
                };
                match store.after(data.in_file(), &self.rows, self.replaces, note) {
                    Ok(after) => lists.push(List {
                        location: store.location,
                        before: store.before.clone(),
                        after,
                    }),
                    Err(reason) => refused = Some(reason),
                }
            }
            outcome.plain += usize::from(is_plain);
            outcome.kept += usize::from(keeps);
            let has_all = new.iter().all(|row| fates.contains_key(row));
            outcome.without_new += usize::from(!file.webm && !has_all && refused.is_none());
            outcome.damage.add(file, &self.rows, &fates);
            for (row, fate) in fates {
                outcome.rows[row].entry(fate).or_default().push(file.record);
            }
            if let Some(reason) = refused {
                *outcome.refused.entry(reason).or_default() += 1;
                continue;
            }
            let edit = Edit { lists };
            let edit = (!edit.is_empty()).then_some(edit);
            let record = file.record;
            let is_same = pending(grid, CellId { record, field }) == edit.as_ref();
            if !is_same {
                outcome.edits.push((record, edit));
            }
        }
        let unchanged = self.rows.iter().map(Row::is_unchanged);
        for (fates, _) in outcome.rows.iter_mut().zip(unchanged).filter(|row| row.1) {
            let locked = |fate: &Fate| matches!(fate, Fate::Locked(_));
            let has_any = fates.contains_key(&Fate::Stays);
            // A file has a locked one afterwards as well.
            let locked: Vec<_> = fates.keys().copied().filter(locked).collect();
            for fate in locked.into_iter().filter(|_| has_any) {
                let files = fates.remove(&fate).unwrap_or_default();
                let all = fates.entry(Fate::Stays).or_default();
                all.extend(files);
                all.sort_unstable();
            }
        }
        outcome
    }

    /// What the user should know about the pictures that Windows has damaged, if the files have any.
    #[must_use]
    pub fn damage(&self, outcome: &Outcome) -> Option<String> {
        let (files, more) = match &outcome.damage {
            Damage { files: 0, .. } => {
                let is_damaged = |store: &Store| store.before.iter().any(Picture::is_damaged);
                let files = self.files.iter();
                let files = files.filter(|file| file.stores.iter().any(is_damaged));
                (
                    files.count(),
                    tr!("After you save, no damaged picture is left."),
                )
            }
            Damage {
                files,
                can_repair: true,
                ..
            } => (
                *files,
                tr!(
                    // Translators: “them” means the pictures that Windows has damaged.
                    "Most programs do not show them."
                ),
            ),
            damage => (
                damage.files,
                tr!(
                    // Translators: “them” means the pictures that Windows has damaged.
                    "The settings let no save change them."
                ),
            ),
        };
        if files == 0 {
            return None;
        }
        let damage = if self.files.len() == 1 {
            tr!("Windows has damaged pictures in this file.").to_owned()
        } else {
            tr_count!(
                "Windows has damaged pictures in {files} file.",
                "Windows has damaged pictures in {files} files.",
                files
            )
        };
        Some(format!("{damage} {more}"))
    }

    /// What the user should know about the files, one sentence each.
    #[must_use]
    pub fn notes(&self, outcome: &Outcome) -> Vec<String> {
        let left_out = self
            .left_out
            .iter()
            .map(|(reason, count)| reason.note(*count));
        let mut notes: Vec<_> = left_out.collect();
        if self.files.iter().any(|file| file.webm) && !self.left_out.contains_key(&Skip::Webm) {
            notes.push(format!("{}.", Skip::Webm.sentence()));
        }
        let outdated = self.files.iter().filter(|file| file.is_outdated).count();
        if outdated > 0 {
            notes.push(tr_count!(
                "Another program has changed the pictures of {files} file, so your earlier edit is gone there.",
                "Another program has changed the pictures of {files} files, so your earlier edit is gone there.",
                files = outdated
            ));
        }
        if outcome.without_new > 0 {
            notes.push(tr_count!(
                "{files} file does not get the new picture, as the settings let no save write it there.",
                "{files} files do not get the new picture, as the settings let no save write it there.",
                files = outcome.without_new
            ));
        }
        if outcome.kept > 0 {
            notes.push(tr_count!(
                "{files} file keeps the picture as it was, as the settings let no save change it there.",
                "{files} files keep the picture as it was, as the settings let no save change it there.",
                files = outcome.kept
            ));
        }
        if outcome.plain > 0 {
            notes.push(tr_count!(
                "{files} MP4 file does not get the type and the description, as pictures have none there.",
                "{files} MP4 files do not get the type and the description, as pictures have none there.",
                files = outcome.plain
            ));
        }
        notes
    }

    /// Give the files their edits, as one step to undo. Returned is the number of cells that changed.
    pub fn apply(&self, grid: &mut Grid) -> usize {
        Self::apply_edits(grid, self.outcome(grid).edits)
    }

    pub(super) fn apply_edits(grid: &mut Grid, edits: Vec<(RecordId, Option<Edit>)>) -> usize {
        if edits.is_empty() {
            return 0;
        }
        let Some(records) = grid.source::<Records>() else {
            return 0;
        };
        let Some(field) = records.columns().field(Column::Tag(Field::Pictures)) else {
            return 0;
        };
        let edits = edits.into_iter().map(|(record, edit)| {
            let label = edit.and_then(|edit| {
                let label = edit.label(records.metadata(record)?, records.kept(record));
                Some((edit, label))
            });
            (record, label)
        });
        let edits: Vec<_> = edits.collect();
        let edits = grid.update_source(|records: &mut Records| {
            let edits = edits.into_iter().map(|(record, edit)| {
                let edit = edit.map(|(edit, label)| (records.keep_pictures(record, edit), label));
                (CellId { record, field }, edit)
            });
            edits.collect::<Vec<_>>()
        });
        grid.set_numbered(edits.unwrap_or_default())
    }
}

/// Adding a front cover through Look Up Tags. Plan it once for all files using the same
/// rules as Edit Pictures. Matching and the overwrite choice can then change independently.
pub struct Front {
    pub(super) old: BTreeMap<RecordId, String>,
    pub(super) edits: BTreeMap<RecordId, Option<Edit>>,
}

impl Front {
    /// Compare the downloaded picture with those in the files and any pending edits.
    #[must_use]
    pub fn new(
        grid: &Grid,
        chosen: Chosen,
        found: Vec<Result<Found, &'static str>>,
        picture: &Picture,
    ) -> Self {
        let mut pictures = Pictures::new(grid, chosen, found);
        let mut old = BTreeMap::new();
        let mut repaired = Vec::new();
        let rows = &pictures.rows;
        pictures.files.retain_mut(|file| {
            if file.is_outdated || file.webm {
                return false;
            }
            let mut add = true;
            for store in &mut file.stores {
                for (i, entry) in store.now.iter_mut().enumerate() {
                    if rows[entry.row].is_front(store.location, i) {
                        old.entry(file.record)
                            .or_insert_with(|| entry.picture.format());
                        // Keep the description and any additional covers when it is already there.
                        if entry.picture.digest() == picture.digest() {
                            add = false;
                            if entry.locked.is_none() {
                                entry.picture = entry.picture.repaired();
                            }
                        }
                    }
                }
            }
            if !add {
                repaired.push(file.clone());
            }
            add
        });
        let repaired = Pictures {
            files: repaired,
            ..pictures.clone()
        };
        pictures.add(picture);
        let edits = [repaired, pictures].map(|pictures| pictures.outcome(grid).edits);
        let edits = edits.into_iter().flatten().collect();
        Self { old, edits }
    }
}

impl File {
    fn new(record: RecordId, file: InFile<'_>, found: Found, edit: Option<&Edit>) -> Self {
        let empty = |location| Store {
            location,
            before: Vec::new(),
            now: Vec::new(),
            usage: edit_use(file, location),
        };
        let mut stores: Vec<_> = locations(file.format).map(empty).collect();
        for (location, picture) in found {
            let mut known = stores.iter_mut();
            if let Some(store) = known.find(|store| store.location == location) {
                store.before.push(picture);
                continue;
            }
            // Metadata that such a file should not have, which a save can only remove.
            stores.push(Store {
                before: vec![picture],
                ..empty(location)
            });
        }
        let was = |store: &Store| {
            let mut lists = edit.into_iter().flat_map(|edit| &edit.lists);
            lists.find(|list| list.location == store.location)
        };
        let is_same = |store: &Store| {
            let before = was(store).map_or(&[][..], |list| &list.before);
            before == store.before
        };
        let is_outdated = edit.is_some() && !stores.iter().all(is_same);
        for store in &mut stores {
            let now = was(store).filter(|_| !is_outdated);
            let now = now.map_or(&store.before, |list| &list.after);
            let entries = now.iter().map(|picture| Entry {
                picture: picture.clone(),
                row: 0,
                locked: lock(file, store.location, picture),
            });
            store.now = entries.collect();
        }
        stores.retain(|store| {
            store.usage == Use::Write || !store.before.is_empty() || !store.now.is_empty()
        });
        Self {
            record,
            stores,
            is_outdated,
            webm: webm(file),
        }
    }
}

impl Outcome {
    /// Why the files cannot have what they are to get, if so, as a sentence.
    #[must_use]
    pub fn refusal(&self) -> Option<String> {
        let (reason, number) = self.refused.iter().next()?;
        let reason = translation::find(reason);
        Some(match number {
            1 => format!("{reason}."),
            _ => tr!(
                "{reason}. This is about {number} of the files.",
                reason,
                number
            ),
        })
    }

    /// Whether it changes any edit.
    #[must_use]
    pub fn changes(&self) -> bool {
        !self.edits.is_empty()
    }

    /// Whether [`Pictures::repair`] does anything.
    #[must_use]
    pub fn can_repair(&self) -> bool {
        self.damage.can_repair
    }
}

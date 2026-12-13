//! One grid record per audio file, filled in as its tags are read.

use std::{
    borrow::Cow,
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

use lofty::file::FileType;

use crate::{
    grid::{CellId, FieldId, RecordId, Source},
    tags::{Field, Metadata},
};

/// What a column of [`Records`] shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Column {
    /// The file name with its extension.
    FileName,
    /// An editable tag field.
    Tag(Field),
    /// The container format.
    Format,
    /// The duration in minutes and seconds.
    Duration,
    /// The audio bitrate in kilobits per second.
    Bitrate,
    /// The sample rate in hertz.
    SampleRate,
    /// The number of channels.
    Channels,
    /// The file size in megabytes.
    Size,
    /// The containing folder, relative to the opened folder.
    Folder,
    /// Loading progress, read errors or the latest save or undo result.
    Status,
}

impl Column {
    /// Stable settings key, independent of the display title and source order.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::FileName => "file-name",
            Self::Format => "format",
            Self::Duration => "duration",
            Self::Bitrate => "bitrate",
            Self::SampleRate => "sample-rate",
            Self::Channels => "channels",
            Self::Size => "size",
            Self::Folder => "folder",
            Self::Status => "status",
            Self::Tag(Field::Title) => "title",
            Self::Tag(Field::Artist) => "artist",
            Self::Tag(Field::Album) => "album",
            Self::Tag(Field::AlbumArtist) => "album-artist",
            Self::Tag(Field::TrackNumber) => "track-number",
            Self::Tag(Field::TrackTotal) => "track-total",
            Self::Tag(Field::DiscNumber) => "disc-number",
            Self::Tag(Field::DiscTotal) => "disc-total",
            Self::Tag(Field::Date) => "date",
            Self::Tag(Field::Genre) => "genre",
            Self::Tag(Field::Composer) => "composer",
            Self::Tag(Field::Comment) => "comment",
            Self::Tag(Field::TitleSort) => "title-sort",
            Self::Tag(Field::ArtistSort) => "artist-sort",
            Self::Tag(Field::AlbumSort) => "album-sort",
            Self::Tag(Field::AlbumArtistSort) => "album-artist-sort",
            Self::Tag(Field::ComposerSort) => "composer-sort",
        }
    }
}

/// The columns of [`Records`], indexed by field ID.
pub const COLUMNS: [Column; 26] = [
    Column::FileName,
    Column::Tag(Field::Title),
    Column::Tag(Field::Artist),
    Column::Tag(Field::Album),
    Column::Tag(Field::AlbumArtist),
    Column::Tag(Field::TrackNumber),
    Column::Tag(Field::TrackTotal),
    Column::Tag(Field::DiscNumber),
    Column::Tag(Field::DiscTotal),
    Column::Tag(Field::Date),
    Column::Tag(Field::Genre),
    Column::Tag(Field::Composer),
    Column::Tag(Field::Comment),
    Column::Tag(Field::TitleSort),
    Column::Tag(Field::ArtistSort),
    Column::Tag(Field::AlbumSort),
    Column::Tag(Field::AlbumArtistSort),
    Column::Tag(Field::ComposerSort),
    Column::Format,
    Column::Duration,
    Column::Bitrate,
    Column::SampleRate,
    Column::Channels,
    Column::Size,
    Column::Folder,
    Column::Status,
];

pub(super) fn field_id(column: Column) -> FieldId {
    FieldId(
        COLUMNS
            .iter()
            .position(|c| *c == column)
            .expect("known column"),
    )
}

/// Separates the values of a multi-valued field in its cell text.
pub const SEPARATOR: &str = "; ";

/// Interpret an edited cell according to the selected native tag's cardinality.
#[must_use]
pub fn cell_values(tag: crate::tags::TagKind, field: Field, text: &str) -> Vec<String> {
    if text.is_empty() {
        Vec::new()
    } else if tag.multiple(field) {
        text.split(SEPARATOR).map(str::to_owned).collect()
    } else {
        vec![text.to_owned()]
    }
}

/// The audio files of a folder as grid records, in the order they were given.
#[derive(Debug)]
pub struct Records {
    root: PathBuf,
    entries: Vec<Entry>,
    progress: Progress,
    results: HashMap<RecordId, String>,
    skipped: HashMap<RecordId, &'static str>,
}

#[derive(Debug)]
struct Entry {
    path: PathBuf,
    state: State,
}

#[derive(Debug)]
enum State {
    Loading,
    Loaded(Box<Metadata>),
    Failed(Box<str>),
}

/// How many files have been read.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    /// Files whose tags were read.
    pub loaded: u32,
    /// Files that could not be read.
    pub failed: u32,
    /// All files.
    pub total: u32,
}

impl Progress {
    /// Return whether every file has been read or has failed.
    #[must_use]
    pub const fn done(self) -> bool {
        self.loaded + self.failed == self.total
    }
}

impl Records {
    /// Show files, given relative to `root`, as records that are still loading.
    ///
    /// # Panics
    ///
    /// Panics if there are more files than fit in a `u32`.
    #[must_use]
    pub fn new(root: PathBuf, files: Vec<PathBuf>) -> Self {
        let total = u32::try_from(files.len()).expect("file count fits u32");
        Self {
            root,
            entries: files
                .into_iter()
                .map(|path| Entry {
                    path,
                    state: State::Loading,
                })
                .collect(),
            results: HashMap::new(),
            skipped: HashMap::new(),
            progress: Progress {
                total,
                ..Progress::default()
            },
        }
    }

    /// The last metadata read for a loaded record.
    #[must_use]
    pub fn metadata(&self, record: RecordId) -> Option<&Metadata> {
        match &self.entries[record.0 as usize].state {
            State::Loaded(data) => Some(data),
            _ => None,
        }
    }

    pub(super) fn same_notes(&self, notes: &HashMap<RecordId, &'static str>) -> bool {
        self.skipped == *notes
    }

    pub(super) fn report_conversion(&mut self, skipped: HashMap<RecordId, &'static str>) {
        self.skipped = skipped;
    }

    /// Refresh the relative path after a successful same-folder rename.
    pub fn renamed(&mut self, record: RecordId, path: &Path) {
        if let Some(name) = path.file_name() {
            self.entries[record.0 as usize].path.set_file_name(name);
        }
    }

    /// Report a save or undo, refreshing the row only on success.
    pub fn saved(&mut self, record: RecordId, status: String, data: Option<Metadata>) {
        self.skipped.remove(&record);
        self.results.insert(record, status);
        if let Some(data) = data {
            self.entries[record.0 as usize].state = State::Loaded(Box::new(data));
        }
    }

    /// Return the folder the files are relative to.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Return the full path of a valid record's file.
    #[must_use]
    pub fn path(&self, record: RecordId) -> PathBuf {
        self.root.join(&self.entries[record.0 as usize].path)
    }

    /// Return the full paths of all files in record order.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .map(|entry| self.root.join(&entry.path))
            .collect()
    }

    /// Return how many files have been read.
    #[must_use]
    pub const fn progress(&self) -> Progress {
        self.progress
    }

    /// Record the outcome of reading a valid record's file. A file is read once; later outcomes
    /// for the same record are ignored.
    pub fn set(&mut self, record: RecordId, result: Result<Metadata, String>) {
        let entry = &mut self.entries[record.0 as usize];
        if !matches!(entry.state, State::Loading) {
            return;
        }
        entry.state = match result {
            Ok(metadata) => {
                self.progress.loaded += 1;
                State::Loaded(Box::new(metadata))
            }
            Err(error) => {
                self.progress.failed += 1;
                State::Failed(error.into())
            }
        };
    }
}

impl Source for Records {
    fn records(&self) -> u32 {
        self.progress.total
    }

    fn tag_field(&self, field: FieldId) -> bool {
        matches!(COLUMNS[field.0], Column::Tag(_))
    }

    fn fields(&self) -> usize {
        COLUMNS.len()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        let title = match COLUMNS[field.0] {
            Column::FileName => "File name",
            Column::Tag(field) => tag_title(field),
            Column::Format => "Format",
            Column::Duration => "Duration",
            Column::Bitrate => "Bitrate",
            Column::SampleRate => "Sample rate",
            Column::Channels => "Channels",
            Column::Size => "Size",
            Column::Folder => "Folder",
            Column::Status => "Status",
        };
        title.into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let entry = &self.entries[record.0 as usize];
        let column = COLUMNS[field.0];
        let text: Cow<'_, str> = match (column, &entry.state) {
            (Column::FileName, _) => entry
                .path
                .file_name()
                .map_or(Cow::Borrowed(""), |name| name.to_string_lossy()),
            (Column::Folder, _) => entry
                .path
                .parent()
                .map_or(Cow::Borrowed(""), |folder| folder.to_string_lossy()),
            (Column::Status, State::Loading) => "Loading…".into(),
            (Column::Status, State::Failed(error)) => Cow::Borrowed(error),
            (Column::Status, State::Loaded(_)) => Cow::Borrowed(
                self.skipped
                    .get(&record)
                    .copied()
                    .or_else(|| self.results.get(&record).map(String::as_str))
                    .unwrap_or_default(),
            ),
            (_, State::Loaded(metadata)) => metadata_text(column, metadata),
            _ => "".into(),
        };
        if text.contains('\0') {
            // GTK text cannot hold NUL characters; show them as a visible symbol instead.
            text.replace('\0', "\u{2400}").into()
        } else {
            text
        }
    }

    fn edited(&mut self, record: RecordId) -> Option<FieldId> {
        self.skipped
            .remove(&record)
            .map(|_| field_id(Column::Status))
    }

    fn transform_len(&self, field: FieldId, value: &str) -> usize {
        if COLUMNS[field.0] == Column::FileName {
            value.rsplit_once('.').map_or(0, |(stem, _)| stem.len())
        } else {
            value.len()
        }
    }

    fn invalid_value(&self, cell: CellId, value: &str) -> Option<&'static str> {
        if COLUMNS[cell.field.0] != Column::FileName {
            return None;
        }
        let path = &self.entries[cell.record.0 as usize].path;
        let Some(ext) = path.extension() else {
            return Some("File has no extension");
        };
        if path.file_name() == Some(value.as_ref()) {
            return None;
        }
        validate_name(value, ext).err()
    }

    fn editable(&self, cell: CellId) -> bool {
        if COLUMNS[cell.field.0] == Column::FileName {
            let entry = &self.entries[cell.record.0 as usize];
            return matches!(entry.state, State::Loaded(_))
                && entry.path.file_name().and_then(|n| n.to_str()).is_some();
        }
        let Column::Tag(field) = COLUMNS[cell.field.0] else {
            return false;
        };
        // A value with NUL characters cannot be shown in a text field, so editing it would
        // replace a value the user never saw.
        matches!(
            &self.entries[cell.record.0 as usize].state,
            State::Loaded(metadata) if metadata.supports(field)
                && !metadata.fields.get(&field).is_some_and(|values| {
                    values.iter().any(|value| value.contains('\0'))
                })
        )
    }
}

pub(crate) fn forbidden(c: char) -> bool {
    c.is_control() || r#"/\:*?"<>|"#.contains(c)
}

fn validate_name(name: &str, ext: &std::ffi::OsStr) -> Result<(), &'static str> {
    if name.is_empty() || name.starts_with('.') {
        return Err("Enter a nonempty file name that does not start with a dot");
    }
    if name.len() > 255 {
        return Err("File name exceeds 255 bytes");
    }
    if name.chars().any(forbidden) {
        return Err(r#"File names cannot contain controls or / \ : * ? " < > |"#);
    }
    if Path::new(name).extension() != Some(ext) {
        return Err("Keep the original file extension, including its case");
    }
    if Path::new(name)
        .file_stem()
        .is_some_and(|s| s.to_str().is_some_and(|stem| stem.ends_with(['.', ' '])))
    {
        return Err("Remove trailing dots or spaces before the extension");
    }
    Ok(())
}

fn tag_title(field: Field) -> &'static str {
    match field {
        Field::Title => "Title",
        Field::Artist => "Artist",
        Field::Album => "Album",
        Field::AlbumArtist => "Album artist",
        Field::TrackNumber => "Track",
        Field::TrackTotal => "Total tracks",
        Field::DiscNumber => "Disc",
        Field::DiscTotal => "Total discs",
        Field::Date => "Date",
        Field::Genre => "Genre",
        Field::Composer => "Composer",
        Field::Comment => "Comment",
        Field::TitleSort => "Title sort",
        Field::ArtistSort => "Artist sort",
        Field::AlbumSort => "Album sort",
        Field::AlbumArtistSort => "Album artist sort",
        Field::ComposerSort => "Composer sort",
    }
}

fn metadata_text(column: Column, metadata: &Metadata) -> Cow<'_, str> {
    let properties = &metadata.properties;
    match column {
        Column::Tag(field) => match metadata.fields.get(&field).map(Vec::as_slice) {
            None | Some([]) => "".into(),
            Some([value]) => Cow::Borrowed(value),
            Some(values) => values.join(SEPARATOR).into(),
        },
        Column::Format => format_name(metadata.format),
        Column::Duration => duration(properties.duration()).into(),
        Column::Bitrate => properties
            .audio_bitrate()
            .or_else(|| properties.overall_bitrate())
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} kbps").into()),
        Column::SampleRate => properties
            .sample_rate()
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} Hz").into()),
        Column::Channels => properties
            .channels()
            .map_or(Cow::Borrowed(""), |channels| channels.to_string().into()),
        Column::Size => megabytes(metadata.size).into(),
        Column::FileName | Column::Folder | Column::Status => "".into(),
    }
}

fn format_name(format: FileType) -> Cow<'static, str> {
    match format {
        FileType::Aiff => "AIFF".into(),
        FileType::Ape => "Monkey's Audio".into(),
        FileType::Flac => "FLAC".into(),
        FileType::Mpeg => "MPEG audio".into(),
        FileType::Mp4 => "MP4".into(),
        FileType::Opus => "Opus".into(),
        FileType::Vorbis => "Ogg Vorbis".into(),
        FileType::Wav => "WAV".into(),
        FileType::WavPack => "WavPack".into(),
        other => format!("{other:?}").into(),
    }
}

/// Format a duration as whole minutes and seconds, so that natural sorting orders it by length.
pub(super) fn duration(duration: Duration) -> String {
    if duration.is_zero() {
        return String::new();
    }
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Format a size in decimal megabytes with one decimal place, so that natural sorting orders it
/// by size.
pub(super) fn megabytes(bytes: u64) -> String {
    let tenths = bytes.saturating_add(50_000) / 100_000;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

#[test]
fn cell_values_follow_the_selected_tag() {
    use crate::tags::{
        Field::{Artist, Comment, Title, TrackNumber},
        TagKind::*,
    };
    let mut data = crate::tags::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tone.flac")
            .as_path(),
    )
    .unwrap();
    for (tag, field, multiple) in [
        (Id3v23, Artist, false),
        (Id3v24, Artist, true),
        (Id3v22, Comment, false),
        (Id3v24, Comment, false),
        (Riff, Title, false),
        (Aiff, Artist, false),
        (Aiff, Title, false),
        (Aiff, Comment, true),
        (Vorbis, Artist, true),
        (Ape, TrackNumber, false),
        (Mp4, TrackNumber, false),
    ] {
        data.tag = tag;
        let values = cell_values(tag, field, "A; B");
        if multiple {
            assert_eq!(values, ["A", "B"]);
        } else {
            assert_eq!(values, ["A; B"]);
        }
        data.fields.insert(field, values);
        assert_eq!(metadata_text(Column::Tag(field), &data), "A; B");
        assert_eq!(cell_values(tag, field, ""), Vec::<String>::new());
    }
    assert_eq!(cell_values(Vorbis, Artist, "A; "), ["A", ""]);
}

#[test]
fn portable_names() {
    let check = |s: &str| validate_name(s, "flac".as_ref());
    for name in [
        "", ".", "..", ".flac", "a.mp3", "a.FLAC", "a .flac", "a..flac", "a.flac ", "a.flac.",
    ] {
        assert!(check(name).is_err(), "{name}");
    }
    for c in "/\\:*?\"<>|\0\n\u{7f}".chars() {
        assert!(check(&format!("a{c}b.flac")).is_err());
    }
    assert!(check(&format!("{}.flac", "é".repeat(125))).is_ok());
    assert!(check(&format!("{}a.flac", "é".repeat(125))).is_err());
}

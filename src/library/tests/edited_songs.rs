//! Edits of the songs within recordings, from the cells to the files.

use std::path::{Path, PathBuf};

use super::*;
use crate::{
    folder::{Column, Opened, Records},
    grid::{CellId, Grid, RecordId},
    library::{Job, Outcome, Saver},
    subtracks::{self, Beside},
    tags::{
        CustomId, CustomTag,
        Field::{Album, Artist, Composer, Genre, Mood, Title},
        SaveChange, read,
    },
};

const SHEET: &str = "PERFORMER \"Nora Vale\"\r\nFILE \"Harbor Sessions.wav\" WAVE\r\n  \
    TRACK 01 AUDIO\r\n    TITLE \"Tidewater\"\r\n    INDEX 01 00:00:00\r\n  \
    TRACK 02 AUDIO\r\n    TITLE \"Slow Signal\"\r\n    REM GENRE Ambient\r\n    \
    INDEX 00 00:58:00\r\n    INDEX 01 01:00:00\r\n";

/// A FLAC file that says it is two minutes long, with these tags.
fn recording(path: &Path, tags: &[(Field, &str)]) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let mut bytes = fs::read(fixture).unwrap();
    let info = bytes[18..26].first_chunk_mut::<8>().unwrap();
    let values = u64::from_be_bytes(*info);
    let samples = (values >> 44) * 120;
    *info = (values >> 36 << 36 | samples).to_be_bytes();
    fs::write(path, bytes).unwrap();
    let tags = tags.iter();
    let tags = tags.map(|(field, value)| (*field, vec![(*value).to_owned()]));
    crate::tags::write(path, &tags.collect(), &Custom::default()).unwrap();
}

/// Files in a folder, open in a grid.
struct Open {
    dir: tempfile::TempDir,
    files: Vec<PathBuf>,
    grid: Grid,
}

impl Open {
    /// Open the only song of each file and what is in it, as far as `rows` says so.
    fn new(dir: tempfile::TempDir, files: &[&str], rows: impl Fn(Opened) -> Opened) -> Self {
        let custom = Custom::default();
        let files: Vec<_> = files.iter().map(|name| dir.path().join(name)).collect();
        let known: Vec<_> = files
            .iter()
            .map(|path| {
                let (data, sheet) = (read(path, &custom).unwrap(), Beside::read(path));
                let length = data.properties.duration();
                let songs = subtracks::list(&data.tags, sheet.as_ref(), length);
                (
                    data,
                    sheet,
                    rows(Opened {
                        file: true,
                        songs,
                        expanded: true,
                    }),
                )
            })
            .collect();
        let opened = known.iter().map(|(.., opened)| opened.clone()).collect();
        let records = Records::new(PathBuf::new(), files.clone(), custom);
        let mut records = records.with_songs(opened);
        for (row, (data, sheet, _)) in records.files().into_iter().zip(known) {
            records.set_sheet(row, sheet);
            records.set(row, Ok(data));
        }
        Self {
            dir,
            files,
            grid: Grid::new(Box::new(records)),
        }
    }

    fn records(&self) -> &Records {
        self.grid.source().unwrap()
    }

    fn cell(&self, record: u32, field: Field) -> CellId {
        let field = self.records().columns().field(Column::Tag(field)).unwrap();
        let record = RecordId(record);
        CellId { record, field }
    }

    fn edit(&mut self, record: u32, field: Field, text: &str) {
        let cell = self.cell(record, field);
        assert!(self.grid.edit(cell, text), "{field:?}");
    }

    fn value(&self, record: u32, field: Field) -> String {
        self.grid.value(self.cell(record, field)).into_owned()
    }

    /// Save everything, and return whether that worked for each file with edits.
    fn save(&mut self) -> Vec<bool> {
        self.records().review(self.grid.changes());
        let jobs = Job::pending(&self.grid, &vec![None; self.files.len()]);
        let mut outcomes = Vec::new();
        let saver = Saver::new(PathBuf::new());
        saver.write(
            &jobs,
            &Custom::default(),
            &AtomicBool::new(false),
            |outcome| {
                outcomes.push(outcome);
                true
            },
        );
        outcomes.sort_by_key(|outcome| outcome.record);
        let outcomes = outcomes.into_iter();
        let saved = outcomes.map(|outcome: Outcome| outcome.settle(&mut self.grid));
        let saved = saved.collect();
        self.grid.finish_save();
        self.records().review(self.grid.changes());
        saved
    }

    fn issues(&self) -> Vec<String> {
        let issues = self.records().issues().into_iter();
        let issues = issues.map(|(issue, record)| format!("{}: {}", record.0, issue.reason()));
        issues.collect()
    }

    fn sheet(&self) -> String {
        fs::read_to_string(self.files[0].with_extension("cue")).unwrap()
    }
}

/// A folder with a recording and the sheet beside it.
fn with_sheet(tags: &[(Field, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    recording(&dir.path().join("a.flac"), tags);
    fs::write(dir.path().join("a.cue"), SHEET).unwrap();
    dir
}

#[test]
fn a_sheet_gets_the_edits_of_its_songs() {
    let dir = with_sheet(&[(Album, "Harbor Sessions"), (Genre, "Folk")]);
    let audio = fs::read(dir.path().join("a.flac")).unwrap();
    let mut open = Open::new(dir, &["a.flac"], |rows| rows);
    let titles = [0, 1, 2].map(|row| open.value(row, Title));
    assert_eq!(titles, ["", "Tidewater", "Slow Signal"]);
    let genres = [0, 1, 2].map(|row| open.value(row, Genre));
    assert_eq!(genres, ["Folk", "Folk", "Ambient"]);

    open.edit(1, Title, "Tidewater (Live)");
    open.edit(2, Artist, "Tom Reed");
    open.edit(2, Genre, "");
    assert_eq!(open.value(2, Genre), "Folk", "that of the recording");
    assert_eq!(open.save(), [true]);
    let expected = SHEET.replace("Tidewater", "Tidewater (Live)").replace(
        "    REM GENRE Ambient\r\n",
        "    PERFORMER \"Tom Reed\"\r\n",
    );
    assert_eq!(open.sheet(), expected);
    assert_eq!(
        fs::read(&open.files[0]).unwrap(),
        audio,
        "the file is left alone"
    );
    assert_eq!(open.grid.changes().count(), 0);
    assert_eq!(open.issues(), [""; 0]);
    let titles = [1, 2].map(|row| open.value(row, Title));
    assert_eq!(titles, ["Tidewater (Live)", "Slow Signal"]);

    // An edit of the recording shows in the songs without a value of their own.
    open.edit(0, Album, "Harbor");
    let albums = [0, 1, 2].map(|row| open.value(row, Album));
    assert_eq!(albums, ["Harbor"; 3]);
    open.edit(1, Title, "Tidewater");
    assert_eq!(open.save(), [true]);
    assert_eq!(open.sheet(), expected.replace(" (Live)", ""));
    let saved = read(&open.files[0], &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Album], ["Harbor"]);
}

#[test]
fn songs_open_without_their_recording() {
    let dir = with_sheet(&[(Album, "Harbor Sessions")]);
    recording(&dir.path().join("b.flac"), &[(Title, "Encore")]);
    let mut open = Open::new(dir, &["a.flac", "b.flac"], |mut rows| {
        if !rows.songs.is_empty() {
            rows.file = false;
            rows.songs.remove(0);
        }
        rows
    });
    assert_eq!(open.grid.source::<Records>().unwrap().paths().len(), 2);
    let titles = [0, 1].map(|row| open.value(row, Title));
    assert_eq!(titles, ["Slow Signal", "Encore"]);
    open.edit(0, Title, "Slow");
    open.edit(1, Title, "Encore 2");
    assert_eq!(open.save(), [true, true]);
    assert_eq!(open.sheet(), SHEET.replace("Slow Signal", "Slow"));
    assert_eq!(open.grid.changes().count(), 0);
    let titles = [0, 1].map(|row| open.value(row, Title));
    assert_eq!(titles, ["Slow", "Encore 2"]);
}

#[test]
fn a_sheet_that_another_program_changed_is_left_alone() {
    let dir = with_sheet(&[(Album, "Harbor Sessions")]);
    let mut open = Open::new(dir, &["a.flac"], |rows| rows);
    let changed = SHEET.replace("Slow Signal", "Slower Signal");
    let sheet = open.dir.path().join("a.cue");
    fs::write(&sheet, &changed).unwrap();
    open.edit(0, Album, "Harbor");
    open.edit(1, Title, "Tide");
    assert_eq!(open.save(), [false]);
    assert_eq!(open.sheet(), changed);
    // The file has its own edits, and the songs show what is there now.
    let saved = read(&open.files[0], &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Album], ["Harbor"]);
    let [issue] = &open.issues()[..] else {
        panic!("{:?}", open.issues());
    };
    assert!(issue.starts_with("1: Another program has changed the CUE sheet"));
    let titles = [1, 2].map(|row| open.value(row, Title));
    assert_eq!(titles, ["Tide", "Slower Signal"]);
    // Trying again saves them on top of that.
    assert_eq!(open.save(), [true]);
    assert_eq!(open.sheet(), changed.replace("Tidewater", "Tide"));
    assert_eq!(open.issues(), [""; 0]);

    fs::remove_file(sheet).unwrap();
    open.edit(1, Title, "Tidewater");
    assert_eq!(open.save(), [false]);
    assert_eq!(open.save(), [false], "there is no sheet to save it in");
    assert_eq!(open.issues().len(), 1);
}

#[test]
fn a_sheet_in_the_tags_is_saved_with_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.flac");
    recording(&path, &[(Album, "Harbor Sessions")]);
    let mut custom = Custom::default();
    custom.insert(CustomTag::named(CustomId(1), "CUESHEET"));
    let sheet = Fields::from([(Field::Custom(CustomId(1)), vec![SHEET.to_owned()])]);
    crate::tags::write(&path, &sheet, &custom).unwrap();
    let mut open = Open::new(dir, &["a.flac"], |rows| rows);
    open.edit(0, Album, "Harbor");
    open.edit(2, Title, "Slow");
    open.records().review(open.grid.changes());
    let edited = (open.records().edited_files(), open.records().edited_songs());
    assert_eq!(edited, (1, 1));
    let unseen = open.grid.changes().filter(|(cell, _)| cell.record.0 > 0);
    let previews = open.records().previews(unseen);
    let song = previews.iter().find(|changed| changed.song.is_some());
    let song = song.unwrap();
    assert_eq!((song.record.0, song.song), (2, Some(2)));
    assert_eq!(song.preview.hidden[0].before, ["Slow Signal"]);
    let other = previews.iter().flat_map(|changed| &changed.preview.other);
    let is_sheet = |change: &&SaveChange| format!("{change:?}").contains("CUESHEET");
    assert_eq!(other.filter(is_sheet).count(), 0, "it is no other change");
    assert_eq!(open.save(), [true]);
    assert_eq!(open.issues(), [""; 0]);
    let saved = read(&open.files[0], &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Album], ["Harbor"]);
    let text = saved.tags.iter().flat_map(|(_, items)| items.iter());
    let text = text.filter(|(name, _)| *name == "CUESHEET");
    let text: Vec<_> = text.map(|(_, values)| values.concat()).collect();
    assert_eq!(text, [SHEET.replace("Slow Signal", "Slow")]);

    // Nothing is saved of the file or its songs if another program has changed either.
    crate::tags::write(
        &open.files[0],
        &Fields::from([(Album, vec!["Pier".to_owned()])]),
        &Custom::default(),
    )
    .unwrap();
    open.edit(1, Title, "Tide");
    open.edit(0, Genre, "Folk");
    assert_eq!(open.save(), [false]);
    assert_eq!(open.issues().len(), 1, "one reason for both");
    assert_eq!(open.value(1, Album), "Pier");
    assert_eq!(open.save(), [true]);
    let titles = [1, 2].map(|row| open.value(row, Title));
    assert_eq!(titles, ["Tide", "Slow"]);
}

/// Outside the library there is nowhere else to keep them.
#[test]
fn values_without_a_place_in_the_sheet_are_refused() {
    let dir = with_sheet(&[(Composer, "Ada Fern")]);
    let open = Open::new(dir, &["a.flac"], |rows| rows);
    assert!(!open.grid.editable(open.cell(1, Mood)));
    assert!(open.grid.editable(open.cell(0, Mood)));
    assert!(open.grid.editable(open.cell(1, Title)));
}

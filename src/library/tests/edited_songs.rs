//! Edits of the songs within recordings, from the cells to the files.

use std::path::{Path, PathBuf};

use super::*;
use crate::{
    folder::{
        Column, Opened, Records,
        credits::{Credits, Row},
        pictures::{self, Chosen, Pictures},
        release::Choice,
        values,
    },
    grid::{CellId, Grid, RecordId, Select},
    library::{Job, Outcome, Saver, Songs, save_in_file},
    subtracks::{self, Beside, Late, Places, Rewritten, SongEdits},
    tags::{
        CustomId, CustomTag,
        Field::{Album, Artist, Composer, Genre, Mood, Producer, Rating, Title},
        Format, Location, SaveChange, Use,
        pictures::Picture,
        read,
    },
    testing::lose_copies,
};

mod choices;

pub(super) const SHEET: &str = "PERFORMER \"Nora Vale\"\r\nFILE \"Harbor Sessions.wav\" WAVE\r\n  \
    TRACK 01 AUDIO\r\n    TITLE \"Tidewater\"\r\n    INDEX 01 00:00:00\r\n  \
    TRACK 02 AUDIO\r\n    TITLE \"Slow Signal\"\r\n    REM GENRE Ambient\r\n    \
    INDEX 00 00:58:00\r\n    INDEX 01 01:00:00\r\n";

/// A FLAC file that says it is two minutes long, with these tags.
pub(super) fn recording(path: &Path, tags: &[(Field, &str)]) {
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
    /// What they are in the library, if they are in one.
    indexed: Vec<Option<FileId>>,
    custom: Custom,
    /// Whether a new list goes into a sheet beside its file.
    beside: bool,
    /// What happens once the copy of a file is ready.
    once_ready: Option<fn(&Path)>,
    grid: Grid,
}

impl Open {
    /// Open files from a library with that folder.
    fn from_library(dir: tempfile::TempDir, files: &[&str]) -> Self {
        let mut store = Store::open(&dir.path().join("index")).unwrap();
        if store.roots().unwrap().is_empty() {
            store.add_root(MY_LIBRARY, dir.path()).unwrap();
        }
        run_refresh(&mut store);
        let entries = store.entries().unwrap();
        let entry = |name: &&str| {
            let mut entries = entries.iter();
            entries.find(|entry| entry.path == Path::new(name)).unwrap()
        };
        let known: Vec<_> = files.iter().map(entry).collect();
        let mut open = Self::new(dir, files, |rows| rows);
        open.indexed = known.iter().map(|entry| Some(entry.id)).collect();
        let kept = known.iter().map(|entry| Some(entry.kept.clone()));
        open.fill(kept.collect(), |rows| rows);
        open
    }

    /// Open each file and what is in it, as far as `rows` says so.
    fn new(dir: tempfile::TempDir, files: &[&str], rows: impl Fn(Opened) -> Opened) -> Self {
        let files: Vec<_> = files.iter().map(|name| dir.path().join(name)).collect();
        let none = Records::new(PathBuf::new(), Vec::new(), Custom::default());
        let mut open = Self {
            dir,
            indexed: vec![None; files.len()],
            files,
            custom: Custom::default(),
            beside: false,
            once_ready: None,
            grid: Grid::new(Box::new(none)),
        };
        open.fill(vec![None; open.files.len()], rows);
        open
    }

    /// Open the files again with these choices.
    fn set_custom(&mut self, custom: Custom) {
        self.custom = custom;
        let store = Store::open(&self.dir.path().join("index")).unwrap();
        let kept = self.indexed.iter().map(|file| {
            let known = store.kept(&[(*file)?]).unwrap();
            Some(known[0].1.clone())
        });
        self.fill(kept.collect(), |rows| rows);
    }

    fn fill(&mut self, kept: Vec<Option<Kept>>, rows: impl Fn(Opened) -> Opened) {
        let custom = self.custom.clone();
        let known: Vec<_> = self
            .files
            .iter()
            .map(|path| {
                let (data, sheet) = (read(path, &custom).unwrap(), Beside::read(path).unwrap());
                let length = data.properties.duration();
                let songs = subtracks::list(data.in_file(), sheet.as_ref(), length);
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
        let records = Records::new(PathBuf::new(), self.files.clone(), custom);
        let records = records.with_subtracks_beside(self.beside);
        let mut records = records.with_library(kept).with_songs(opened);
        for (row, (data, sheet, _)) in records.files().into_iter().zip(known) {
            records.set_sheet(row, sheet);
            records.set(row, Ok(data));
        }
        self.grid = Grid::new(Box::new(records));
        self.grid.set_all_expanded(true);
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
        let custom = self.custom.clone();
        self.save_with(|writer, jobs| {
            let mut outcomes = Vec::new();
            let stop = AtomicBool::new(false);
            writer.write(jobs, &custom, &stop, |outcome| {
                outcomes.push(outcome);
                true
            });
            outcomes
        })
    }

    /// Save and choose **Stop** at once.
    fn save_stopped(&mut self) -> Vec<bool> {
        let custom = self.custom.clone();
        self.save_with(|writer, jobs| {
            let outcome = writer.write_job(&jobs[0], &custom, &AtomicBool::new(true));
            outcome.into_iter().collect()
        })
    }

    /// Save, and have the last step fail in which a copy takes the place of its file.
    fn save_halfway(&mut self) -> Vec<bool> {
        self.once_ready = Some(lose_copies);
        let saved = self.save();
        self.once_ready = None;
        saved
    }

    fn save_with(&mut self, write: impl Fn(&Saver, &[Job]) -> Vec<Outcome>) -> Vec<bool> {
        self.records().review(self.grid.changes());
        let jobs = Job::pending(&self.grid, &self.indexed);
        let mut writer = Saver::new(self.dir.path().join("index"));
        writer.once_ready = self.once_ready;
        let mut outcomes = write(&writer, &jobs);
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

/// The connection to a network drive can break when a file was moved and its copy has yet to get
/// the name. What only the library has goes with the new tags.
#[cfg(unix)]
#[test]
fn a_file_that_a_save_has_lost_comes_back_with_its_new_values() {
    use std::os::unix::fs::PermissionsExt;

    fn allow(folder: &Path, mode: u32) {
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("Album");
    fs::create_dir(&album).unwrap();
    if !Locked::new(&album).holds() {
        // Root can do everything anyway.
        return;
    }
    recording(&album.join("a.flac"), &[(Title, "Bay")]);
    fs::write(album.join("a.cue"), SHEET).unwrap();
    let mut open = Open::from_library(dir, &["Album/a.flac"]);
    open.edit(0, Title, "Pier");
    open.edit(1, Rating, "4");
    // From then on, nothing gets another name in the folder, and nothing says what is in it.
    open.once_ready = Some(|path| allow(path.parent().unwrap(), 0o100));
    assert_eq!(open.save(), [false]);
    assert!(open.issues().concat().contains("Cannot access the file"));
    allow(&album, 0o300);
    fs::remove_file(&open.files[0]).unwrap();
    allow(&album, 0o700);

    let mut store = Store::open(&open.dir.path().join("index")).unwrap();
    // The app also puts the file back without a refresh, which can be in the middle of the first
    // one.
    run_refresh(&mut store);
    run_refresh(&mut store);
    let entry = store.entries().unwrap().remove(0);
    let custom = Custom::default();
    assert_eq!(Some(entry.id), open.indexed[0]);
    assert_eq!(entry.values(Title, &custom), ["Pier"]);
    let songs = entry.songs(&custom).into_iter();
    let songs = songs.map(|song| song.values(Rating, &custom).concat());
    assert_eq!(songs.collect::<Vec<_>>(), ["4", ""]);
    assert_eq!(fs::read_dir(&album).unwrap().count(), 2);
}

/// Keep everything in the folder of a file from getting another name, until the copy was to take
/// the place of the file. Then that is over, and the file can be gone.
#[cfg(unix)]
fn break_off(path: &Path, loses: bool) {
    use std::os::unix::fs::PermissionsExt;

    let folder = path.parent().unwrap().to_owned();
    let files = fs::read_dir(&folder).unwrap();
    let mut files = files.map(|file| file.unwrap().path());
    let lock = files.find(|file| file.extension().is_some_and(|ext| ext == "lock"));
    let (lock, path) = (lock.unwrap(), path.to_owned());
    let allow = |folder: &Path, mode| {
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(&folder, 0o100);
    std::thread::spawn(move || {
        while !fs::read(&lock).unwrap().ends_with(b"\n") {
            std::thread::sleep(Duration::from_millis(5));
        }
        // That was the last step before.
        std::thread::sleep(Duration::from_millis(300));
        allow(&folder, 0o300);
        if loses {
            fs::remove_file(path).unwrap();
        }
        allow(&folder, 0o700);
    });
}

/// The file only has the number without the zero, so the library has to know which one is there.
#[cfg(unix)]
#[test]
fn a_save_waits_for_a_drive_that_is_away_for_a_moment() {
    use Field::TrackNumber;

    for (asked, loses) in [("08", false), ("7", true), ("08", true)] {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        fs::create_dir(&album).unwrap();
        if !Locked::new(&album).holds() {
            return;
        }
        fixture("tone.m4a", &album.join("a.m4a"));
        let mut open = Open::from_library(dir, &["Album/a.m4a"]);
        open.edit(0, TrackNumber, "07");
        assert_eq!(open.save(), [true]);

        open.edit(0, TrackNumber, asked);
        open.edit(0, Title, "New");
        open.once_ready = Some(if loses {
            |path| break_off(path, true)
        } else {
            |path| break_off(path, false)
        });
        assert_eq!(open.save(), [loses], "{asked}");
        let mut store = Store::open(&open.dir.path().join("index")).unwrap();
        run_refresh(&mut store);
        let entry = store.entries().unwrap().remove(0);
        let shown = |field| entry.values(field, &open.custom).concat();
        let expected = if loses { (asked, "New") } else { ("07", "") };
        assert_eq!((&*shown(TrackNumber), &*shown(Title)), expected);
        assert_eq!(fs::read_dir(&album).unwrap().count(), 1);
    }
}

/// The library goes by what it knows of a sheet until that can be read again.
#[test]
fn the_songs_of_a_sheet_that_cannot_be_read_stay() {
    let mut open = Open::from_library(with_sheet(&[]), &["a.flac"]);
    open.edit(1, Rating, "4");
    open.edit(2, Mood, "Calm");
    assert_eq!(open.save(), [true]);
    let mut store = Store::open(&open.dir.path().join("index")).unwrap();
    let mut refresh = || {
        run_refresh(&mut store);
        let entry = store.entries().unwrap().remove(0);
        let songs = entry.songs(&Custom::default()).into_iter();
        let songs = songs.map(|song| {
            let values = [Title, Rating, Mood]
                .map(|field| song.values(field, &Custom::default()).join("; "));
            values.join("|")
        });
        let mut listed = Songs::default();
        listed.learn(&entry);
        let issue = listed.mismatch(entry.id).map(|issue| issue.reason.clone());
        (songs.collect::<Vec<_>>(), issue)
    };
    let known = ["Tidewater|4|", "Slow Signal||Calm"].map(str::to_owned);
    assert_eq!(refresh(), (known.to_vec(), None));

    let sheet = open.dir.path().join("a.cue");
    fs::write(&sheet, SHEET.replace("Slow Signal", "Signal")).unwrap();
    let lock = Locked::new(&sheet);
    // Root can read it anyway.
    if lock.holds() {
        let reason = "The CUE sheet beside it could not be read: permission denied";
        for _ in 0..2 {
            assert_eq!(refresh(), (known.to_vec(), Some(reason.to_owned())));
        }
        // Saving does not go on as if there were none, not even what only the library has.
        open.edit(1, Rating, "2");
        assert_eq!(open.save(), [false]);
        assert_eq!(open.issues(), [format!("1: {reason}")]);
        let index = open.dir.path().join("index");
        let file = Store::open(&index).unwrap().entries().unwrap().remove(0);
        let rate = |entry: &Entry| {
            let edited = Edited {
                file: entry.id.file(),
                path: open.files[0].clone(),
                versions: vec![Version::at(&open.files[0]).unwrap()],
            };
            let edits = Fields::from([(Rating, vec!["2".to_owned()])]);
            save_in_file(index.clone(), entry, edited, &edits, &Custom::default())
        };
        assert_eq!(
            rate(&file.songs(&Custom::default())[0]).unwrap_err(),
            reason
        );
        // The rest of the file is not about it.
        let (rated, _) = rate(&file).unwrap();
        assert_eq!(rated.values(Rating, &Custom::default()), ["2"]);
        assert_eq!(rated.songs(&Custom::default()).len(), 2);
    }
    drop(lock);
    let now = ["Tidewater|4|", "Signal||Calm"].map(str::to_owned);
    assert_eq!(refresh(), (now.to_vec(), None));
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
fn a_save_can_be_stopped_after_the_sheet() {
    let mut open = Open::new(with_sheet(&[]), &["a.flac"], |rows| rows);
    let audio = fs::read(&open.files[0]).unwrap();
    open.edit(0, Album, "Harbor");
    open.edit(1, Title, "Pier");
    let saved = open.save_with(|writer, jobs| {
        let stop = AtomicBool::new(true);
        let outcome = writer.write_job(&jobs[0], &Custom::default(), &stop);
        outcome.into_iter().collect()
    });
    assert_eq!(saved, [false]);
    let expected = SHEET.replace("Tidewater", "Pier");
    assert_eq!(open.sheet(), expected);
    assert_eq!(fs::read(&open.files[0]).unwrap(), audio);
    // Only the edit of the file is left.
    assert_eq!(open.grid.changes().count(), 1);
    assert_eq!(open.save(), [true]);
    assert_eq!(open.sheet(), expected);
    let saved = read(&open.files[0], &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Album], ["Harbor"]);
}

/// Typing would give the file two composers with this text.
#[test]
fn what_a_song_has_is_one_value_in_another_file_too() {
    let sheet = SHEET.replace("REM GENRE Ambient", "REM COMPOSER \"Nora; Tom\"");
    let dir = with_sheet(&[]);
    fs::write(dir.path().join("a.cue"), sheet).unwrap();
    recording(&dir.path().join("b.flac"), &[]);
    let mut open = Open::new(dir, &["a.flac", "b.flac"], |rows| rows);
    let (song, file) = (open.cell(2, Composer), open.cell(3, Composer));
    open.grid.set_column_visible(song.field, true);
    let select = |grid: &mut Grid, cell| {
        let at = grid.position(cell).unwrap();
        grid.select(at, Select::Replace);
    };
    select(&mut open.grid, song);
    let copied = open.grid.copy_splits().unwrap().unwrap();
    select(&mut open.grid, file);
    assert_eq!(open.grid.paste_cells(&copied).unwrap(), 1);
    let edits = open.records().edits(open.grid.changes());
    assert_eq!(edits[&file.record][&Composer], ["Nora; Tom"]);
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

/// Add a front cover to the files of these rows, in the place of those that they have. The picture is
/// made up.
fn add_cover(open: &mut Open, rows: &[u32], number: u8) {
    let rows: Vec<_> = rows.iter().copied().map(RecordId).collect();
    let chosen = Chosen::new(&open.grid, &rows).unwrap();
    let paths = chosen.files.iter().map(|&file| open.records().path(file));
    let found = paths.map(|path| pictures::read(&path, |_, _| {})).collect();
    let mut pictures = Pictures::new(&open.grid, chosen, found);
    pictures.add(&Picture::with(&[b"\xff\xd8\xff\xe0", [number; 40].as_slice()].concat()).unwrap());
    pictures.apply(&mut open.grid);
}

/// The last byte of each picture in a file.
fn covers(path: &Path) -> Vec<u8> {
    let mut covers = Vec::new();
    crate::tags::each_picture(path, |_, _, bytes| covers.extend(bytes.last())).unwrap();
    covers
}

#[test]
fn songs_share_the_pictures_of_their_recording() {
    let mut open = Open::from_library(with_sheet(&[(Album, "Harbor Sessions")]), &["a.flac"]);
    let alone = Chosen::new(&open.grid, &[RecordId(1), RecordId(2)]);
    let reason = "The app edits the pictures of the whole recording";
    assert_eq!(alone.unwrap_err(), reason);
    add_cover(&mut open, &[2, 0, 1], 1);
    open.edit(0, Album, "Harbor");
    open.edit(1, Title, "Pier");
    let shown = |open: &Open| [0, 1, 2].map(|row| open.value(row, Field::Pictures));
    assert_eq!(shown(&open), ["Cover (front)", "", ""]);
    assert_eq!(open.save(), [true]);
    assert_eq!(open.issues(), [""; 0]);
    assert_eq!(open.grid.changes().count(), 0);
    assert_eq!(shown(&open), ["Cover (front)", "", ""]);
    assert_eq!(covers(&open.files[0]), [1]);
    assert_eq!(open.sheet(), SHEET.replace("Tidewater", "Pier"));
    let saved = read(&open.files[0], &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Album], ["Harbor"]);
}

#[test]
fn a_song_without_the_row_of_its_recording_is_left_out() {
    let dir = with_sheet(&[(Album, "Harbor Sessions")]);
    recording(&dir.path().join("b.flac"), &[(Title, "Encore")]);
    let open = Open::new(dir, &["a.flac", "b.flac"], |mut rows| {
        if !rows.songs.is_empty() {
            rows.file = false;
            rows.songs.remove(0);
        }
        rows
    });
    let chosen = Chosen::new(&open.grid, &[RecordId(0), RecordId(1)]).unwrap();
    assert_eq!(chosen.files, [RecordId(1)]);
    let found = vec![pictures::read(&open.files[1], |_, _| {})];
    let pictures = Pictures::new(&open.grid, chosen, found);
    let note = "1 subtrack is left out: the app edits the pictures of the whole recording.";
    assert_eq!(pictures.notes(&pictures.outcome(&open.grid)), [note]);
}

#[test]
fn a_file_that_fails_keeps_its_edit_of_the_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let files = ["a.flac", "b.flac", "c.flac"];
    for name in files {
        recording(&dir.path().join(name), &[(Album, "Harbor")]);
    }
    let mut open = Open::from_library(dir, &files);
    add_cover(&mut open, &[0, 1, 2], 1);
    assert_eq!(open.save(), [true; 3]);
    add_cover(&mut open, &[0, 1, 2], 2);
    // Another program changes nothing but the picture of one of them.
    let path = open.files[1].clone();
    let mut bytes = fs::read(&path).unwrap();
    let cover = bytes.windows(40).position(|bytes| bytes == [1; 40]);
    bytes[cover.unwrap()..][..40].fill(9);
    fs::write(&path, bytes).unwrap();
    let title = Fields::from([(Title, vec!["Pier".to_owned()])]);
    crate::tags::write(&path, &title, &Custom::default()).unwrap();
    assert_eq!(open.save(), [true, false, true]);
    let expected = "Another program has changed the pictures in this file. Save again, or edit \
                    them again if you had done that";
    assert_eq!(open.issues(), [format!("1: {expected}")]);
    assert_eq!(covers(&path), [9]);
    assert_eq!(open.value(1, Title), "Pier");
    // Saving again would lose the picture of the other program.
    assert_eq!(open.save(), [false]);
    assert_eq!(open.issues(), [format!("1: {expected}")]);
    // The dialog starts from what the file has now.
    add_cover(&mut open, &[1], 2);
    assert_eq!(open.save(), [true]);
    assert!(open.files.iter().all(|path| covers(path) == [2]));
    assert_eq!(open.grid.changes().count(), 0);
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

/// A folder with a recording that has these sheets in its tags.
fn with_sheets_in_tags(sheets: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.flac");
    recording(&path, &[(Album, "Harbor Sessions")]);
    put_sheets(&path, sheets);
    dir
}

fn put_sheets(path: &Path, sheets: &[&str]) {
    let mut custom = Custom::default();
    let field = Field::Custom(CustomId(1));
    custom.insert(CustomTag::named(CustomId(1), "CUESHEET"));
    let sheets = sheets.iter().map(|sheet| (*sheet).to_owned());
    let sheets = Fields::from([(field, sheets.collect())]);
    crate::tags::write(path, &sheets, &custom).unwrap();
}

/// The sheets in the tags of a file.
fn sheets_in_tags(path: &Path) -> Vec<String> {
    let saved = read(path, &Custom::default()).unwrap();
    let items = saved.tags.iter().flat_map(|(_, items)| items.iter());
    let sheets = items.filter(|(name, _)| *name == "CUESHEET");
    let sheets = sheets.flat_map(|(_, values)| values);
    sheets.map(str::to_owned).collect()
}

#[test]
fn other_sheets_under_the_same_key_stay() {
    let other = SHEET.replace("Tidewater", "Tide (live)");
    let mut open = Open::new(with_sheets_in_tags(&[SHEET, &other]), &["a.flac"], |rows| {
        rows
    });
    assert_eq!(sheets_in_tags(&open.files[0]), [SHEET, &other]);
    open.edit(1, Title, "Tide");
    assert_eq!(open.save(), [true]);
    let edited = SHEET.replace("Tidewater", "Tide");
    assert_eq!(sheets_in_tags(&open.files[0]), [edited, other]);
}

/// The sheet and the library would take the edits without a look at the file.
#[test]
fn edits_of_songs_do_not_go_into_another_recording() {
    let mut open = Open::from_library(with_sheet(&[(Album, "Harbor Sessions")]), &["a.flac"]);
    open.edit(0, Album, "Harbor");
    open.edit(1, Title, "Tide");
    open.edit(1, Mood, "calm");
    let another = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(another, &open.files[0]).unwrap();
    assert_eq!(open.save(), [false]);
    assert_eq!(open.sheet(), SHEET);
    let issues = open.issues();
    assert!(
        issues.iter().all(|issue| issue.contains("Another file")),
        "{issues:?}"
    );
    assert_eq!(open.value(1, Title), "Tide", "the edit is still there");
    let store = Store::open(&open.dir.path().join("index")).unwrap();
    assert_eq!(store.entries().unwrap()[0].kept.songs(), []);
}

#[test]
fn songs_that_are_listed_elsewhere_by_now_show_before_a_save() {
    let mut open = Open::from_library(with_sheets_in_tags(&[SHEET]), &["a.flac"]);
    // Only the library gets this.
    open.edit(1, Mood, "calm");
    let changed = SHEET.replace("Tidewater", "Tide");
    put_sheets(&open.files[0], &[&changed]);
    assert_eq!(open.save(), [false]);
    assert_eq!(open.value(1, Title), "Tide");
    assert_eq!(open.value(1, Mood), "calm");
    assert_eq!(open.save(), [true]);

    // A sheet beside the file comes first from now on.
    open.edit(1, Title, "Low Tide");
    let beside = SHEET.replace("Tidewater", "Spring Tide");
    fs::write(open.files[0].with_extension("cue"), &beside).unwrap();
    assert_eq!(open.save(), [false]);
    assert_eq!(sheets_in_tags(&open.files[0]), [changed]);
    let titles = [1, 2].map(|row| open.value(row, Title));
    assert_eq!(titles, ["Low Tide", "Slow Signal"]);
    assert_eq!(open.save(), [true]);
    assert_eq!(open.sheet(), beside.replace("Spring Tide", "Low Tide"));
}

#[test]
fn a_sheet_in_the_tags_is_saved_with_the_file() {
    let dir = with_sheets_in_tags(&[SHEET]);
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
    let edited = SHEET.replace("Slow Signal", "Slow");
    assert_eq!(sheets_in_tags(&open.files[0]), [edited]);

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

/// Put these items into the tags of a file.
fn put_items(path: &Path, items: &[(&str, &str)]) {
    let mut custom = Custom::default();
    let mut values = Fields::new();
    for (id, (key, value)) in (1..).map(CustomId).zip(items) {
        custom.insert(CustomTag::named(id, key));
        values.insert(Field::Custom(id), vec![(*value).to_owned()]);
    }
    crate::tags::write(path, &values, &custom).unwrap();
}

/// What the tags of a file have under a key.
fn item(path: &Path, wanted: &str) -> String {
    let saved = read(path, &Custom::default()).unwrap();
    let mut items = saved.tags.iter().flat_map(|(_, items)| items.iter());
    let item = items.find(|(key, _)| key.eq_ignore_ascii_case(wanted));
    item.unwrap().1.concat()
}

/// The other lists that **Info** says to change.
fn other_lists(open: &Open) -> Vec<String> {
    let previews = open.records().previews(std::iter::empty());
    let changes = previews.into_iter().flat_map(|file| file.preview.other);
    let lists = changes.filter_map(|change| match change {
        SaveChange::Subtracks(lists) => Some(lists),
        _ => None,
    });
    lists.flatten().collect()
}

/// Every program is to find the same songs, wherever it looks for them.
#[test]
fn all_lists_of_the_same_songs_get_an_edit() {
    // The files are 0.07 seconds long.
    let short = |sheet: &str| {
        sheet
            .replace("00:58:00", "00:00:02")
            .replace("01:00:00", "00:00:03")
    };
    let edited = |sheet: &str| {
        let sheet = sheet
            .replace("Tidewater", "Tide")
            .replace("Slow Signal", "Signal");
        sheet.replace("GENRE Ambient", "GENRE Drone")
    };
    let beside = short(SHEET);
    let own = beside.replace("    INDEX 00", "    ISRC SEAAA2600001\r\n    INDEX 00");
    let chapters = [
        ("CHAPTER001", "00:00:00.000"),
        ("CHAPTER001NAME", "Tidewater"),
        ("CHAPTER002", "00:00:00.040"),
        ("CHAPTER002NAME", "Slow Signal"),
    ];
    for (name, key, has_chapters) in [("a.flac", "CUESHEET", true), ("a.wv", "Cuesheet", false)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone");
        fs::copy(fixture.with_extension(path.extension().unwrap()), &path).unwrap();
        fs::write(path.with_extension("cue"), &beside).unwrap();
        let mut items = vec![(key, &*own)];
        items.extend(chapters.into_iter().filter(|_| has_chapters));
        put_items(&path, &items);

        let mut open = Open::from_library(dir, &[name]);
        open.edit(1, Title, "Tide");
        open.edit(2, Title, "Signal");
        open.edit(2, Genre, "Drone");
        open.edit(2, Artist, "Nobody");
        assert_eq!(open.grid.undo(), 1);
        open.records().review(open.grid.changes());
        let lists = [
            format!("list in {key}"),
            "list of chapters in its tags".to_owned(),
        ];
        assert_eq!(other_lists(&open), lists[..=usize::from(has_chapters)]);
        assert_eq!(open.save(), [true], "{name}");
        assert_eq!(open.sheet(), edited(&beside));
        // What only this one has stays.
        assert_eq!(item(&path, key), edited(&own));
        if has_chapters {
            let names = ["CHAPTER001NAME", "CHAPTER002NAME"].map(|key| item(&path, key));
            assert_eq!(names, ["Tide", "Signal"]);
        }
        assert_eq!(open.grid.changes().count(), 0);
        assert_eq!(open.issues(), [""; 0]);
        assert_eq!(other_lists(&open), [""; 0]);

        let mut store = Store::open(&open.dir.path().join("index")).unwrap();
        run_refresh(&mut store);
        let entry = store.entries().unwrap().remove(0);
        let mut listed = Songs::default();
        listed.learn(&entry);
        assert_eq!(listed.mismatch(entry.id), None, "{name}");
    }
}

/// The user has to say which one is right, or keeps a save from it.
#[test]
fn a_list_that_is_not_to_change_stays_behind_the_sheet() {
    let other = SHEET.replace("Slow Signal", "Encore");
    let mut open = Open::new(with_sheet(&[]), &["a.flac"], |rows| rows);
    put_sheets(&open.files[0], &[&other]);
    open.fill(vec![None], |rows| rows);
    let audio = fs::read(&open.files[0]).unwrap();
    open.edit(1, Title, "Tide");
    open.records().review(open.grid.changes());
    assert_eq!(other_lists(&open), [""; 0]);
    assert_eq!(open.save(), [true]);
    assert_eq!(open.sheet(), SHEET.replace("Tidewater", "Tide"));
    assert_eq!(fs::read(&open.files[0]).unwrap(), audio);

    put_sheets(&open.files[0], &[&open.sheet()]);
    let edits = SongEdits::from([(1, Fields::from([(Title, vec!["Pier".to_owned()])]))]);
    let mut custom = Custom::default();
    for (usage, changes) in [(Use::Write, 1), (Use::Read, 0)] {
        let mut rules = custom.rules().clone();
        rules.choose(Format::Flac, Location::Vorbis, usage);
        custom.set_rules(rules);
        let data = read(&open.files[0], &custom).unwrap();
        let sheet = Beside::read(&open.files[0]).unwrap();
        let (others, _) = Rewritten::others(
            data.in_file(),
            sheet.as_ref(),
            data.properties.duration(),
            &edits,
            &Late::default(),
        );
        assert_eq!(others.len(), changes, "{usage:?}");
    }
}

/// The lists are the same after a save that fails, or the user learns which one is not up to date.
#[test]
fn both_lists_change_or_the_reason_names_the_other_one() {
    let dir = with_sheet(&[]);
    put_sheets(&dir.path().join("a.flac"), &[SHEET]);
    let mut open = Open::from_library(dir, &["a.flac"]);
    let edited = SHEET.replace("Tidewater", "Tide");

    // Another program has changed the file, which shows before the sheet is written.
    open.edit(1, Title, "Tide");
    let album = Fields::from([(Album, vec!["Pier".to_owned()])]);
    crate::tags::write(&open.files[0], &album, &Custom::default()).unwrap();
    assert_eq!(open.save(), [false]);
    assert_eq!((open.sheet(), open.issues().len()), (SHEET.to_owned(), 1));
    assert_eq!(open.save(), [true]);
    assert_eq!(open.sheet(), edited);
    assert_eq!(sheets_in_tags(&open.files[0]), [&*edited]);

    // The library cannot be opened, and has to keep one of the values.
    let index = open.dir.path().join("index");
    let library = open.dir.path().join("library");
    fs::rename(&index, &library).unwrap();
    fs::create_dir(&index).unwrap();
    open.edit(1, Title, "Low Tide");
    open.edit(1, Mood, "Calm");
    assert_eq!(open.save(), [false]);
    assert_eq!(open.issues().len(), 1, "one reason for both");
    assert_eq!(open.sheet(), edited);
    assert_eq!(sheets_in_tags(&open.files[0]), [&*edited]);
    fs::remove_dir(&index).unwrap();
    fs::rename(&library, &index).unwrap();

    assert_eq!(open.save_stopped(), [true; 0]);
    assert_eq!(open.issues().len(), 1, "that of the save before");
    assert_eq!(open.grid.changes().count(), 2);
    assert_eq!(open.sheet(), edited);
    assert_eq!(sheets_in_tags(&open.files[0]), [edited]);
}

/// The sheet is written by then, and only the file is left to replace.
#[test]
fn a_list_in_the_tags_gets_an_edit_that_only_the_sheet_has() {
    let dir = with_sheet(&[]);
    put_sheets(&dir.path().join("a.flac"), &[SHEET]);
    let mut open = Open::from_library(dir, &["a.flac"]);
    let path = open.files[0].clone();
    let with = |titles: [&str; 2]| {
        let sheet = SHEET.replace("Tidewater", titles[0]);
        sheet.replace("Slow Signal", titles[1])
    };
    let in_tags = || sheets_in_tags(&path);
    let reason = "0: The subtracks are saved, but the tags of the file could not be changed: ";
    open.edit(1, Title, "Tide");
    open.edit(1, Mood, "Calm");
    for _ in 0..2 {
        assert_eq!(open.save_halfway(), [false]);
        assert!(open.issues().concat().starts_with(reason));
        assert_eq!(open.grid.changes().count(), 0);
        assert_eq!(open.records().other_count(), 1);
        assert_eq!(open.sheet(), with(["Tide", "Slow Signal"]));
        assert_eq!(in_tags(), [SHEET]);
    }
    assert_eq!(other_lists(&open), ["list in CUESHEET"]);
    assert_eq!(open.save_stopped(), [true; 0]);
    assert_eq!(open.save(), [true]);
    assert_eq!(in_tags(), [open.sheet()]);
    assert_eq!(open.value(1, Mood), "Calm");
    assert_eq!(open.issues(), [""; 0]);
    assert_eq!(open.save(), [true; 0]);

    // The user edits another song before the next save.
    open.edit(1, Title, "Low Tide");
    assert_eq!(open.save_halfway(), [false]);
    open.edit(2, Title, "Slow");
    assert_eq!(open.save_halfway(), [false]);
    assert_eq!(in_tags(), [with(["Tide", "Slow Signal"])]);
    assert_eq!(open.save(), [true]);
    assert_eq!(open.sheet(), with(["Low Tide", "Slow"]));
    assert_eq!(in_tags(), [open.sheet()]);

    // Another program changes the same title in the sheet.
    open.edit(1, Title, "Neap Tide");
    assert_eq!(open.save_halfway(), [false]);
    let changed = with(["Ebb Tide", "Slow"]);
    fs::write(path.with_extension("cue"), &changed).unwrap();
    assert_eq!(open.save(), [false]);
    assert_eq!(in_tags(), [with(["Low Tide", "Slow"])]);
    assert_eq!(open.save(), [true]);
    assert_eq!((open.sheet(), in_tags()), (changed.clone(), vec![changed]));
    assert_eq!(open.value(1, Title), "Ebb Tide");
    assert_eq!(open.save(), [true; 0]);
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

/// The first song stands for all of them, as after a save. What is for the file itself is saved.
#[test]
fn refused_songs_are_an_issue_before_a_save() {
    let mut open = Open::new(with_sheet(&[]), &["a.flac"], |rows| rows);
    open.edit(0, Album, "Harbor");
    open.edit(2, Title, "Slow \"Signal\"");
    let reason = open.grid.invalid_reason(open.cell(2, Title)).unwrap();
    let reason = format!("1: Title: {reason}");
    open.records().review(open.grid.changes());
    let edited = |open: &Open| (open.records().edited_files(), open.records().edited_songs());
    assert_eq!(edited(&open), (1, 0));
    assert_eq!(open.issues(), [&*reason]);
    assert_eq!(open.save(), [false]);
    assert_eq!(edited(&open), (0, 0));
    assert_eq!(open.issues(), [&*reason]);
    let saved = read(&open.files[0], &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Album], ["Harbor"]);
    open.edit(2, Title, "Slow");
    open.records().review(open.grid.changes());
    assert_eq!(edited(&open), (0, 1));
    assert_eq!(open.issues(), [""; 0]);
}

/// A library has a place for everything, and finds it again for the song that it is for.
#[test]
fn a_library_keeps_what_the_sheet_has_no_place_for() {
    let dir = with_sheet(&[(Album, "Harbor Sessions")]);
    let mut open = Open::from_library(dir, &["a.flac"]);
    open.edit(2, Mood, "Calm");
    open.edit(2, Title, "Slow \"Signal\"");
    open.edit(1, Album, "Harbor");
    let cell = open.cell(2, Mood);
    let remark = open.grid.remark(cell).unwrap();
    assert!(remark.starts_with("Only in the library"), "{remark}");
    assert_eq!(open.save(), [true]);
    let sheet = open.sheet();
    assert_eq!(sheet, SHEET.replace("Slow Signal", "Slow 'Signal'"));
    let shown = |open: &Open| {
        let cells = [(1, Album), (2, Album), (2, Title), (2, Mood), (0, Mood)];
        cells.map(|(row, field)| open.value(row, field))
    };
    let expected = ["Harbor", "Harbor Sessions", "Slow \"Signal\"", "Calm", ""];
    assert_eq!(shown(&open), expected);

    // Edits of only the file and of only another song leave them alone.
    let mut open = Open::from_library(open.dir, &["a.flac"]);
    assert_eq!(shown(&open), expected);
    open.edit(0, Mood, "Folksy");
    open.edit(0, Rating, "4.3");
    assert_eq!(open.save(), [true]);
    open.edit(1, Rating, "3.5");
    assert_eq!(open.save(), [true]);
    let mut open = Open::from_library(open.dir, &["a.flac"]);
    assert_eq!(open.value(1, Rating), "3.5");
    assert_eq!(shown(&open)[..4], expected[..4]);

    // Nothing changes in the library either if the sheet is another one by now.
    let kept = |open: &Open| {
        let store = Store::open(&open.dir.path().join("index")).unwrap();
        store.kept_at(&open.files[0]).unwrap().unwrap()
    };
    let before = kept(&open);
    let changed = sheet.replace("Tidewater", "Tide");
    fs::write(open.dir.path().join("a.cue"), &changed).unwrap();
    for (field, text) in [(Mood, "Loud"), (Title, "Signal")] {
        open.edit(2, field, text);
        fs::write(open.dir.path().join("a.cue"), changed.clone() + "REM\r\n").unwrap();
        if field == Title {
            // Seen since, but it changes again.
            fs::write(open.dir.path().join("a.cue"), &changed).unwrap();
        }
        assert_eq!(open.save(), [false]);
        assert_eq!(kept(&open), before);
        assert_eq!(open.sheet().trim_end_matches("REM\r\n"), changed);
    }
    assert_eq!(open.save(), [true]);
    let kept = kept(&open);
    let [first, second] = kept.songs() else {
        panic!("{kept:?}");
    };
    assert_eq!((&*first.title, &*second.title), ("Tide", "Signal"));
    let values: Vec<_> = second.kept.iter().map(|(field, _)| field).collect();
    assert_eq!(values, [Mood], "the sheet has the title");
}

/// An empty cell of a song shows what its recording has, unless the library is to know better.
/// The grid shows a value of the file for a song without one, but only where the song follows it.
#[test]
fn values_like_those_of_the_file_are_saved() {
    let mut open = Open::from_library(with_sheet(&[(Genre, "Folk")]), &["a.flac"]);
    let peak = Field::ReplayGainTrackPeak;
    for row in [0, 1] {
        open.edit(row, peak, "0.500000");
        open.edit(row, Rating, "4");
    }
    assert_eq!([1, 2].map(|row| open.value(row, Rating)), ["4", ""]);
    // The first song keeps what it had from the file.
    open.edit(0, Genre, "Rock");
    assert_eq!(open.value(1, Genre), "Rock");
    open.edit(1, Genre, "Folk");
    assert_eq!(open.save(), [true]);
    let sheet = open.sheet();
    assert!(
        sheet.contains("REM REPLAYGAIN_TRACK_PEAK 0.500000"),
        "{sheet}"
    );
    assert!(sheet.contains("REM GENRE Folk"), "{sheet}");
    let values = [1, 2].map(|row| [Genre, Rating, peak].map(|field| open.value(row, field)));
    assert_eq!(values, [["Folk", "4", "0.500000"], ["Ambient", "", ""]]);

    // What it has from the file is no value of its own.
    open.edit(1, Album, "Harbor");
    open.edit(1, Album, "");
    assert_eq!(open.grid.changes().count(), 0);
}

#[test]
fn a_song_can_stay_empty() {
    let dir = with_sheet(&[(Album, "Harbor Sessions"), (Genre, "Folk")]);
    let mut open = Open::from_library(dir, &["a.flac"]);
    let keep_empty = |open: &mut Open, row, field| {
        let cell = open.cell(row, field);
        let position = open.grid.position(cell).unwrap();
        open.grid.select(position, Select::Replace);
        assert!(open.grid.can_keep_empty(cell));
        assert_eq!(open.grid.keep_empty_selected(), 1);
        assert!(!open.grid.can_keep_empty(cell));
    };
    for (row, field) in [(0, Genre), (1, Title), (1, Mood)] {
        let cell = open.cell(row, field);
        assert!(!open.grid.can_keep_empty(cell), "{row} {field:?}");
    }
    keep_empty(&mut open, 1, Album);
    keep_empty(&mut open, 2, Genre);
    let cells = [(1, Album), (2, Album), (1, Genre), (2, Genre)];
    let shown = |open: &Open| cells.map(|(row, field)| open.value(row, field));
    let expected = ["", "Harbor Sessions", "Folk", ""];
    assert_eq!(shown(&open), expected);
    let remark = |open: &Open| open.grid.remark(open.cell(1, Album)).unwrap().into_owned();
    assert!(remark(&open).starts_with("Only in the library: A list"));
    open.records().review(open.grid.changes());
    let previews = open.records().previews(open.grid.changes());
    let [first, second] = &previews[..] else {
        panic!("{previews:?}");
    };
    let files = open.records().preview_count(open.grid.changes());
    assert_eq!(files, 1, "both are in one file");
    assert_eq!(first.preview.hidden[0].before, ["Harbor Sessions"]);
    assert_eq!(first.preview.hidden[0].after, [""; 0]);
    assert_eq!(second.preview.library[0].values, [""; 0]);

    assert_eq!(open.save(), [true]);
    assert_eq!(open.issues(), [""; 0]);
    assert_eq!(open.sheet(), SHEET.replace("    REM GENRE Ambient\r\n", ""));
    let mut open = Open::from_library(open.dir, &["a.flac"]);
    assert_eq!(shown(&open), expected);
    assert!(remark(&open).starts_with("Only in the library: A list"));
    let store = Store::open(&open.dir.path().join("index")).unwrap();
    let songs = store.entries().unwrap().remove(0).songs(&Custom::default());
    let genres = songs
        .iter()
        .map(|song| song.values(Genre, &Custom::default()).join(""));
    assert_eq!(genres.collect::<Vec<_>>(), ["Folk", ""]);

    // Other edits leave that alone, and clearing the cell shows the value of the recording again.
    open.edit(1, Title, "Tide");
    assert_eq!(open.save(), [true]);
    assert_eq!(shown(&open), expected);
    open.edit(1, Album, "");
    assert_eq!(open.value(1, Album), "", "the text was not edited");
    let position = open.grid.position(open.cell(1, Album)).unwrap();
    open.grid.select(position, Select::Replace);
    assert_eq!(open.grid.clear_selected(), 1);
    open.edit(2, Genre, "Jazz");
    let expected = ["Harbor Sessions", "Harbor Sessions", "Folk", "Jazz"];
    assert_eq!(shown(&open), expected);
    assert_eq!(open.grid.undo(), 1);
    assert_eq!(open.grid.redo(), 1);
    assert_eq!(open.save(), [true]);
    let open = Open::from_library(open.dir, &["a.flac"]);
    assert_eq!(shown(&open), expected);
    let store = Store::open(&open.dir.path().join("index")).unwrap();
    assert!(store.kept_at(&open.files[0]).unwrap().unwrap().is_empty());
}

/// The wizard gives all chosen files the value of one of them, which can be none.
/// Several cells get the same, none at all, unless one would show the value of its recording.
#[test]
fn no_value_for_several_songs_is_that_of_no_recording() {
    let files = || {
        let dir = with_sheet(&[(Genre, "Folk")]);
        recording(&dir.path().join("b.flac"), &[(Genre, "Jazz")]);
        dir
    };
    let genres = |open: &Open| [0, 1, 2, 3].map(|row| open.value(row, Genre));
    // Outside of the library, nothing can remember it. The song keeps what it has then.
    let mut open = Open::new(files(), &["a.flac", "b.flac"], |rows| rows);
    let songs = [1, 2, 3].map(|row| open.cell(row, Genre));
    assert_eq!(genres(&open), ["Folk", "Folk", "Ambient", "Jazz"]);
    for _ in 0..2 {
        assert_eq!(open.grid.empty(&songs), 1);
        assert_eq!(genres(&open), ["Folk", "Folk", "Ambient", ""]);
        open.grid.undo();
        // Without the value of the recording, there is nothing to show in its place.
        let all = [0, 1, 2, 3].map(|row| open.cell(row, Genre));
        assert_eq!(open.grid.empty(&all), 3);
        assert_eq!(genres(&open), [""; 4]);
        open.grid.undo();
    }

    let mut open = Open::from_library(files(), &["a.flac", "b.flac"]);
    let songs = [1, 2, 3].map(|row| open.cell(row, Genre));
    // A list that the user has made empty says the same.
    assert_eq!(values::apply(&mut open.grid, &songs, &[]), 3);
    assert_eq!(genres(&open), ["Folk", "", "", ""]);
    assert_eq!(open.grid.undo(), 3);
    // So does the choice of none.
    assert_eq!(Choice::Single.apply(&mut open.grid, &songs, "", true), 3);
    assert_eq!(genres(&open), ["Folk", "", "", ""]);
    assert_eq!(Choice::Single.apply(&mut open.grid, &songs, "", true), 0);
    assert_eq!(open.save(), [true, true]);
    assert_eq!(genres(&open), ["Folk", "", "", ""]);
}

#[test]
fn songs_and_recordings_take_no_value_together() {
    let dir = with_sheet(&[(Genre, "Folk"), (Mood, "Calm"), (Album, "Harbor")]);
    let mut open = Open::from_library(dir, &["a.flac"]);
    let of = |open: &Open, rows: &[u32], field| -> Vec<_> {
        rows.iter().map(|&row| open.cell(row, field)).collect()
    };
    let songs = of(&open, &[1, 2], Mood);
    assert_eq!(open.grid.empty(&songs), 2);
    assert_eq!(open.grid.empty(&songs), 0);
    // A song that follows its recording has no value either once that has none.
    let all = of(&open, &[2, 1, 0], Genre);
    assert_eq!(open.grid.empty(&all), 2);
    assert!(!open.grid.is_kept_empty(all[0]) && !open.grid.is_kept_empty(all[1]));
    assert_eq!(open.grid.undo(), 2);
    assert_eq!(open.grid.empty(&all), 2);
    // An empty value is for the songs of a recording that is not among them too.
    open.edit(1, Album, "");
    let songs = of(&open, &[1, 2], Album);
    assert_eq!(open.grid.empty(&songs), 2);
    let shown =
        |open: &Open| [Mood, Genre, Album].map(|field| [0, 1, 2].map(|row| open.value(row, field)));
    let expected = [["Calm", "", ""], ["", "", ""], ["Harbor", "", ""]];
    assert_eq!(shown(&open), expected);
    assert_eq!(open.save(), [true]);
    assert_eq!(shown(&Open::from_library(open.dir, &["a.flac"])), expected);
}

/// Subtracks show the people of their recording. Without them, a subtrack has nobody, and does not
/// show these again.
#[test]
fn subtracks_can_have_other_credits_than_their_recording() {
    let dir = with_sheet(&[(Composer, "Nora Vale"), (Producer, "Ida Holm")]);
    let mut open = Open::from_library(dir, &["a.flac"]);
    let shown =
        |open: &Open| [Composer, Producer].map(|field| [0, 1, 2].map(|row| open.value(row, field)));
    let edit = |open: &mut Open, songs: &[u32], composer: &str| {
        let songs: Vec<_> = songs.iter().copied().map(RecordId).collect();
        let credits = Credits::new(&open.grid, &songs).unwrap();
        let people = credits.people().iter().cloned().enumerate();
        let mut rows: Vec<_> = people
            .map(|(was, person)| Row {
                was: Some(was),
                person,
            })
            .collect();
        assert_eq!(rows.len(), 2);
        rows[0].person.name = composer.into();
        rows.truncate(1);
        credits.apply(&mut open.grid, &rows, &[])
    };
    assert_eq!(edit(&mut open, &[1], "Tom Reed"), 2);
    let one = [
        ["Nora Vale", "Tom Reed", "Nora Vale"],
        ["Ida Holm", "", "Ida Holm"],
    ];
    assert_eq!(shown(&open), one);
    assert_eq!(open.save(), [true]);
    let mut open = Open::from_library(open.dir, &["a.flac"]);
    assert_eq!(shown(&open), one);

    // A subtrack that follows its recording needs no edit of its own.
    assert_eq!(edit(&mut open, &[0, 2], "Kim"), 2);
    let all = [["Kim", "Tom Reed", "Kim"], ["", "", ""]];
    assert_eq!(shown(&open), all);
    assert_eq!(open.grid.undo(), 2);
    assert_eq!(shown(&open), one);
}

#[test]
fn a_rating_stays_with_a_renamed_song_that_shared_its_title() {
    let dir = with_sheet(&[]);
    let sheet = SHEET
        .replace("Tidewater", "Intro")
        .replace("Slow Signal", "Intro");
    let path = dir.path().join("a.cue");
    fs::write(&path, &sheet).unwrap();
    let mut open = Open::from_library(dir, &["a.flac"]);
    open.edit(1, Rating, "4");
    assert_eq!(open.save(), [true]);

    // The border between them can be corrected at the same time.
    for second in ["01:00:00", "01:00:01"] {
        let renamed = sheet.replacen("Intro", "Opening", 1);
        fs::write(&path, renamed.replace("01:00:00", second)).unwrap();
        open = Open::from_library(open.dir, &["a.flac"]);
        assert_eq!(
            [1, 2].map(|row| open.value(row, Title)),
            ["Opening", "Intro"]
        );
        assert_eq!([1, 2].map(|row| open.value(row, Rating)), ["4", ""]);
    }
}

#[test]
fn a_rating_follows_a_song_when_a_border_moves_or_a_song_is_inserted() {
    let dir = with_sheet(&[]);
    let mut open = Open::from_library(dir, &["a.flac"]);
    open.edit(1, Rating, "4");
    assert_eq!(open.save(), [true]);

    let path = open.dir.path().join("a.cue");
    let later = SHEET.replace("01:00:00", "01:05:00");
    fs::write(&path, &later).unwrap();
    let open = Open::from_library(open.dir, &["a.flac"]);
    assert_eq!([1, 2].map(|row| open.value(row, Rating)), ["4", ""]);

    let intro = later.replace("00:00:00", "00:20:00").replace(
        "TRACK 01 AUDIO",
        "TRACK 00 AUDIO\r\nTITLE \"Intro\"\r\nINDEX 01 00:00:00\r\nTRACK 01 AUDIO",
    );
    fs::write(path, intro).unwrap();
    let open = Open::from_library(open.dir, &["a.flac"]);
    assert_eq!(open.value(2, Title), "Tidewater");
    assert_eq!([1, 2, 3].map(|row| open.value(row, Rating)), ["", "4", ""]);
}

#[test]
fn a_song_is_rated_without_an_editor() {
    let dir = with_sheet(&[(Album, "Harbor Sessions")]);
    let index = dir.path().join("index");
    let mut store = Store::open(&index).unwrap();
    store.add_root(MY_LIBRARY, dir.path()).unwrap();
    run_refresh(&mut store);
    let custom = Custom::default();
    let mut file = store.entries().unwrap().remove(0);
    let songs = file.songs(&Custom::default());
    let path = dir.path().join("a.flac");
    let audio = fs::read(&path).unwrap();
    // Each was known before the others got theirs.
    for (song, rating) in songs.iter().zip(["4", "2.5"]) {
        let edited = Edited {
            file: file.id,
            path: path.clone(),
            versions: vec![Version::at(&path).unwrap()],
        };
        let edits = Fields::from([(Rating, vec![rating.to_owned()])]);
        (file, _) = save_in_file(index.clone(), song, edited, &edits, &custom).unwrap();
    }
    let ratings = file.songs(&Custom::default());
    let ratings = ratings
        .iter()
        .map(|song| song.values(Rating, &custom).join(""));
    assert_eq!(ratings.collect::<Vec<_>>(), ["4", "2.5"]);
    assert_eq!(fs::read(&path).unwrap(), audio);
    assert_eq!(store.kept(&[file.id]).unwrap()[0].1, file.kept);

    // A list of a folder outside the library has no place for it.
    let mut outside = songs[0].clone();
    outside.root = RootId(-1);
    assert!(!outside.has_place(Rating, &custom) && outside.has_place(Title, &custom));
    let edited = Edited {
        file: file.id,
        path: path.clone(),
        versions: vec![Version::at(&path).unwrap()],
    };
    let edits = Fields::from([(Rating, vec!["1".to_owned()])]);
    let refused = save_in_file(index, &outside, edited, &edits, &custom);
    assert!(refused.unwrap_err().contains("no place"));
}

#[test]
fn the_index_keeps_chapter_titles_and_the_artists_they_have_no_place_for() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.m4b");
    fs::write(&path, include_bytes!("../../tags/tests/chapters.m4b")).unwrap();
    let mut open = Open::from_library(dir, &["book.m4b"]);
    assert_eq!(open.value(1, Title), "One");
    assert_eq!(open.value(2, Title), "Two");
    open.edit(2, Artist, "Kim");
    open.edit(1, Title, "Beginning");
    let info = open.grid.remark(open.cell(2, Artist)).unwrap();
    assert!(info.contains("only for titles"), "{info}");
    assert_eq!(open.save(), [true]);
    assert_eq!(open.issues(), [""; 0]);
    let open = Open::from_library(open.dir, &["book.m4b"]);
    let store = Store::open(&open.dir.path().join("index")).unwrap();
    let songs = store.entries().unwrap().remove(0).songs(&Custom::default());
    let custom = Custom::default();
    assert_eq!(songs[0].values(Title, &custom).join(""), "Beginning");
    assert_eq!(songs[1].values(Artist, &custom).join(""), "Kim");
    let file = read(&path, &custom).unwrap();
    let listed = subtracks::list(file.in_file(), None, file.properties.duration());
    assert_eq!(listed[0].own(Title), ["Beginning"]);
    assert_eq!(listed[1].own(Artist), [""; 0]);
}

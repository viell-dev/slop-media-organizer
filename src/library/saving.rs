//! Saving the edits of files, together with what only the library can keep of them.
//!
//! Only owned jobs cross to the thread that writes them.

use std::{
    collections::HashMap,
    mem,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use super::{Content, Edited, Entry, FileId, Presence, Staged, Stamp, Store};
use crate::{
    folder::Records,
    grid::RecordId,
    tags::{
        self, Custom, Fields, KeptChanges, Metadata,
        save::{Change, Ready},
    },
};

/// What became of a [`Job`].
#[derive(Debug)]
pub struct Outcome {
    /// The record of the file.
    pub record: RecordId,
    /// The new tags, if the file was written.
    pub tags: Option<Metadata>,
    /// What the library keeps now, or why the edits were not saved.
    pub result: Result<KeptChanges, String>,
}

/// The edits of one file.
#[derive(Debug)]
pub struct Job {
    record: RecordId,
    path: PathBuf,
    /// Whether the user has edited the file. The settings can change others as well.
    edited: bool,
    /// What changes in the file, if anything does, or why the edits cannot be saved.
    change: Result<Option<Change>, String>,
    /// What changes in the library, if it has the file.
    library: Option<(Edited, KeptChanges)>,
}

impl Job {
    /// Save the edits of a file that was read, which is `file` in the library, if that has it.
    ///
    /// # Panics
    ///
    /// Panics if the record is not loaded.
    #[must_use]
    pub fn new(records: &Records, record: RecordId, edits: &Fields, file: Option<FileId>) -> Self {
        let data = records.metadata(record).expect("editable record");
        let path = records.path(record);
        let edited = |file| Edited {
            file,
            path: path.clone(),
            inodes: records.inodes(record).to_vec(),
        };
        let (change, library) = match records.plan(record, edits) {
            Ok(mut plan) => {
                let library = file.map(|file| (edited(file), mem::take(&mut plan.library)));
                let change = plan.writes().then(|| Change::new(data, plan));
                (Ok(change), library)
            }
            Err(error) => (Err(error.describe(records.columns().custom())), None),
        };
        Self {
            record,
            path,
            edited: !edits.is_empty(),
            change,
            library,
        }
    }
}

/// The rows that point to one file.
#[derive(Default)]
struct Rows {
    all: usize,
    edited: usize,
    /// The new tags of the file, if there are several rows and one of them has written it.
    tags: Option<Metadata>,
}

/// Writes files, and opens the library database once the first file needs it.
pub struct Saver {
    database: PathBuf,
    store: Option<Store>,
}

impl Saver {
    /// Keep what does not fit into the files in the library `database`.
    #[must_use]
    pub const fn new(database: PathBuf) -> Self {
        Self {
            database,
            store: None,
        }
    }

    /// Write the files until `stop` is set or `deliver` returns false. Those with edits come first.
    pub fn write(
        &mut self,
        jobs: &[Job],
        custom: &Custom,
        stop: &AtomicBool,
        mut deliver: impl FnMut(Outcome) -> bool,
    ) {
        let file = |job: &Job| job.change.as_ref().ok()?.as_ref().map(Change::file_id);
        let mut files = HashMap::<_, Rows>::new();
        for (job, file) in jobs.iter().filter_map(|job| Some((job, file(job)?))) {
            let rows = files.entry(file).or_default();
            rows.all += 1;
            rows.edited += usize::from(job.edited);
        }
        for job in jobs {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let rows = file(job).and_then(|file| files.get_mut(&file));
            let rows = rows.filter(|rows| rows.all > 1);
            let outcome = match &rows {
                Some(rows) if job.edited && rows.edited > 1 => Outcome {
                    record: job.record,
                    tags: None,
                    result: Err("Multiple edited rows point to this file. Edit only one".into()),
                },
                // The file is up to the row with the edit, or another one has written it.
                Some(rows) if !job.edited && (rows.edited > 0 || rows.tags.is_some()) => Outcome {
                    record: job.record,
                    tags: rows.tags.clone(),
                    result: Ok(KeptChanges::new()),
                },
                _ => self.write_job(job, custom),
            };
            if let Some(rows) = rows {
                rows.tags = rows.tags.take().or_else(|| outcome.tags.clone());
            }
            if !deliver(outcome) {
                break;
            }
        }
    }

    /// Write the file together with what only the library can keep. Neither changes unless both can, so
    /// that the edits can be tried again as they were.
    fn write_job(&mut self, job: &Job, custom: &Custom) -> Outcome {
        let mut tags = None;
        let result = self.save(job, custom, &mut tags);
        Outcome {
            record: job.record,
            tags,
            result,
        }
    }

    /// `tags` gets the new tags of the file once it is written.
    fn save(
        &mut self,
        job: &Job,
        custom: &Custom,
        tags: &mut Option<Metadata>,
    ) -> Result<KeptChanges, String> {
        // A custom tag is called by its name, which only its definition knows.
        let describe = |error: tags::Error| error.describe(custom);
        let prepare = |change: &Change| {
            std::panic::catch_unwind(|| change.prepare(&job.path))
                .map_err(|_| "Metadata writer panicked".to_owned())
                .and_then(|ready| ready.map_err(describe))
        };
        let change = job.change.as_ref().map_err(Clone::clone)?.as_ref();
        let ready = change.map(prepare).transpose()?;
        let kept = job.library.as_ref().filter(|(_, kept)| !kept.is_empty());
        let staged = kept.map(|(file, kept)| self.stage(file, kept));
        let staged = staged.transpose()?;
        let saved = ready.map(Ready::save).transpose();
        *tags = saved.map_err(describe)?;
        let committed = staged.map(Staged::commit).transpose();
        committed.map_err(|error| not_kept(&error))?;
        Ok(kept.map_or_else(KeptChanges::new, |(_, kept)| kept.clone()))
    }

    fn stage(&mut self, file: &Edited, kept: &KeptChanges) -> Result<Staged<'_>, String> {
        let store = match &mut self.store {
            Some(store) => store,
            slot => {
                let store = Store::open(&self.database).map_err(|error| not_kept(&error))?;
                slot.insert(store)
            }
        };
        let staged = store.stage_kept(file, kept);
        staged.map_err(|error| not_kept(&error))
    }
}

/// Save values in a file without an editor, by the same rules. `entry` is what is known of the
/// file, and `edited` where it is and which inode numbers it has had so far. Returns both as they
/// are afterwards.
///
/// # Errors
///
/// Returns a sentence that says why nothing was saved.
///
/// # Panics
///
/// Panics if the file is read and there is no record of it, which cannot be.
pub fn save_in_file(
    database: PathBuf,
    entry: &Entry,
    edited: Edited,
    edits: &Fields,
    custom: &Custom,
) -> Result<(Entry, Edited), String> {
    let record = RecordId(0);
    let Edited { file, path, inodes } = edited;
    let read = tags::read(&path, custom).map_err(|error| error.describe(custom))?;
    if !is_still(entry, &read) {
        return Err("Another file is in its place now. Refresh, and try again".into());
    }
    let indexed = entry.is_indexed();
    let mut records = Records::new(PathBuf::new(), vec![path.clone()], custom.clone())
        .with_library(vec![indexed.then(|| entry.kept.clone())])
        .with_inodes(vec![inodes]);
    records.set(record, Ok(read));
    let job = Job::new(&records, record, edits, indexed.then_some(file));
    let mut outcome = None;
    Saver::new(database).write(&[job], custom, &AtomicBool::new(false), |saved| {
        outcome = Some(saved);
        true
    });
    let Outcome { tags, result, .. } = outcome.expect("nothing stops the only job");
    let changes = result.clone()?;
    records.saved(record, tags, result);
    let data = records.metadata(record).expect("the file was read");
    let mut entry = Entry {
        content: Content::Readable(Box::new(data.into())),
        stamp: entry.stamp.and_then(|_| Stamp::of(&path).ok()),
        presence: Presence::Found,
        ..entry.clone()
    };
    entry.kept.apply(changes);
    let inodes = records.inodes(record).to_vec();
    Ok((entry, Edited { file, path, inodes }))
}

/// Whether the file that was read is the known one, rather than another one in its place. Many
/// programs replace a file to change its tags, and others write to it, so one with the same sound is.
fn is_still(entry: &Entry, read: &Metadata) -> bool {
    let now = Stamp::of_version(&read.version);
    match (&entry.content, entry.stamp) {
        (_, Some(known)) if now.as_ref().is_ok_and(|now| now.continues(&known)) => true,
        (Content::Readable(info), _) => info.sounds_like(&read.into()),
        // There is no sound to compare.
        (_, Some(known)) => now.is_ok_and(|now| now.inode == known.inode),
        (content, None) => *content == Content::Unread,
    }
}

fn not_kept(error: &super::Error) -> String {
    format!("The library cannot keep what does not fit into the file: {error}")
}

#[cfg(test)]
mod tests {
    use std::{fs, num::NonZeroUsize, path::Path};

    use crate::{
        library::{Refresh, RootId, refresh},
        tags::{
            Field::{Favorite, Rating, Title, TrackNumber, TrackTotal},
            Kept, Use,
        },
    };

    use super::*;

    /// The song at a path, as a list of files outside the library has it, and its file.
    fn listed(path: &Path, custom: &Custom) -> (Entry, Edited) {
        let entry = Entry {
            id: FileId(0),
            root: RootId(-1),
            path: path.into(),
            stamp: None,
            content: Content::Readable(Box::new((&tags::read(path, custom).unwrap()).into())),
            kept: Kept::default(),
            presence: Presence::Found,
        };
        let file = Edited {
            file: entry.id,
            path: path.into(),
            inodes: Vec::new(),
        };
        (entry, file)
    }

    fn in_file(entry: &Entry, field: tags::Field, custom: &Custom) -> String {
        let info = entry.content.info().unwrap();
        info.in_file(custom).values(field).concat()
    }

    /// Without an editor, a file gets its edits in the same way.
    #[test]
    fn a_file_is_saved_without_an_editor() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let path = dir.path().join("a.flac");
        fs::copy(fixtures.join("tone.flac"), &path).unwrap();
        let custom = Custom::default();
        let save = |(entry, file): &(Entry, Edited), edits: &[(tags::Field, &str)]| {
            let edits = edits.iter().map(|(field, value)| {
                let values = Some(*value).filter(|value| !value.is_empty());
                (*field, values.map(str::to_owned).into_iter().collect())
            });
            save_in_file(
                PathBuf::new(),
                entry,
                file.clone(),
                &edits.collect(),
                &custom,
            )
        };
        let song = listed(&path, &custom);
        let song = save(&song, &[(Rating, "3.5"), (Favorite, "1")]).unwrap();
        assert_eq!(in_file(&song.0, Rating, &custom), "3.5");
        assert_eq!(in_file(&song.0, Favorite, &custom), "1");
        let song = save(&song, &[(Favorite, "")]).unwrap();
        assert_eq!(in_file(&song.0, Rating, &custom), "3.5");
        assert_eq!(in_file(&song.0, Favorite, &custom), "");
        assert!(save(&song, &[(Rating, "6")]).is_err());
        fs::write(&path, b"not audio").unwrap();
        assert!(save(&song, &[(Rating, "2")]).is_err());
    }

    /// A song that is still played can have left its place to another one, which is not to get its
    /// rating. The same song from another program is no other one.
    #[test]
    fn another_song_in_the_place_of_a_file_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let [path, other] = ["a.wav", "b.wav"].map(|name| dir.path().join(name));
        fs::copy(fixtures.join("tone.wav"), &path).unwrap();
        let custom = Custom::default();
        let edits = Fields::from([(Rating, vec!["4".to_owned()])]);
        let save = |(entry, file): &(Entry, Edited)| {
            save_in_file(PathBuf::new(), entry, file.clone(), &edits, &custom)
        };
        let unlisted = listed(&path, &custom);
        let mut indexed = unlisted.clone();
        indexed.0.stamp = Stamp::of(&path).ok();

        // Another program writes a new file with other tags in place of this one.
        fs::copy(&path, &other).unwrap();
        let title = Fields::from([(Title, vec!["New".to_owned()])]);
        tags::write(&other, &title, &custom).unwrap();
        fs::rename(&other, &path).unwrap();
        for song in [&unlisted, &indexed] {
            let (saved, _) = save(song).unwrap();
            assert_eq!(in_file(&saved, Title, &custom), "New");
            assert_eq!(in_file(&saved, Rating, &custom), "4");
        }

        // The same sound twice makes another song.
        let mut bytes = fs::read(fixtures.join("tone.wav")).unwrap();
        let data = bytes.windows(4).position(|part| part == b"data").unwrap();
        let size = u32::from_le_bytes(bytes[data + 4..data + 8].try_into().unwrap());
        let sound = bytes[data + 8..][..size as usize].to_vec();
        bytes.truncate(data + 8);
        bytes.extend(sound.repeat(2));
        bytes[data + 4..data + 8].copy_from_slice(&(size * 2).to_le_bytes());
        let riff = u32::try_from(bytes.len() - 8).unwrap();
        bytes[4..8].copy_from_slice(&riff.to_le_bytes());
        // It can take the place of the file, or be written into it as `cp` does.
        let before = fs::read(&path).unwrap();
        for replace in [
            |from, to| fs::rename(from, to),
            |from, to| fs::write(to, fs::read(from)?),
        ] as [fn(&Path, &Path) -> std::io::Result<()>; 2]
        {
            fs::write(&path, &before).unwrap();
            fs::write(&other, &bytes).unwrap();
            indexed.0.stamp = Stamp::of(&path).ok();
            replace(&other, &path).unwrap();
            for song in [&unlisted, &indexed] {
                assert!(save(song).unwrap_err().contains("Another file"));
            }
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    /// The library keeps what no field takes, also in several saves before it has read the file
    /// again.
    #[test]
    fn the_library_keeps_a_value_after_another_save() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        let path = music.join("a.flac");
        fs::copy(fixtures.join("tone.flac"), &path).unwrap();
        let database = dir.path().join("library.db");
        let mut store = Store::open(&database).unwrap();
        store
            .add_root(crate::library::LibraryId(1), &music)
            .unwrap();
        let (threads, stop) = (NonZeroUsize::MIN, AtomicBool::new(false));
        refresh(&mut store, &Refresh::default(), threads, &stop, |_| true).unwrap();
        let entry = store.entries().unwrap().remove(0);
        // Without this, the number of a file that was replaced could go to a later one.
        let _first = fs::File::open(&path).unwrap();
        let file = Edited {
            file: entry.id,
            path,
            inodes: vec![entry.stamp.unwrap().inode],
        };
        let mut custom = Custom::default();
        let keys = custom.keys(Rating).cloned();
        let keys = keys.map(|key| key.with(Use::Read)).collect();
        custom.choose(Rating, Some(keys));

        let mut song = (entry, file);
        let mut save = |field, value: &[&str]| {
            let values = value.iter().map(|&value| value.to_owned()).collect();
            let edits = Fields::from([(field, values)]);
            let saved = save_in_file(database.clone(), &song.0, song.1.clone(), &edits, &custom);
            song = saved.unwrap();
            assert_eq!(
                store.kept(&[song.0.id]).unwrap(),
                [(song.0.id, song.0.kept.clone())]
            );
            song.0.values(field, &custom).concat()
        };
        assert_eq!(save(Favorite, &["1"]), "1");
        assert_eq!(save(Rating, &["4"]), "4");
        assert_eq!(save(Favorite, &[]), "");
        assert_eq!(save(Rating, &["2.5"]), "2.5");
        assert_eq!(save(Rating, &[]), "");
        assert_ne!(song.0.stamp.unwrap().inode, song.1.inodes[0]);
    }

    /// The other row of a file that is written has its new tags. Nothing is written once the user
    /// has stopped the save.
    #[test]
    fn the_rows_of_one_file_are_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
        let [path, alias] = ["a.mp3", "alias.mp3"].map(|name| dir.path().join(name));
        let mut bytes = fs::read(fixture).unwrap();
        bytes[3] = 3;
        let restore = || fs::write(&path, &bytes).unwrap();
        restore();
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        let custom = Custom::default();
        let jobs = |titles: [Option<&str>; 2]| {
            let rows = [&path, &alias].into_iter().zip(titles).zip(0..);
            let jobs = rows.map(|((path, title), record)| {
                let data = tags::read(path, &custom).unwrap();
                let edits = title.map(|title| (Title, vec![title.to_owned()]));
                let edits = edits.into_iter().collect();
                let plan = tags::plan(&data, &edits, None).unwrap();
                Job {
                    record: RecordId(record),
                    path: path.clone(),
                    edited: !edits.is_empty(),
                    change: Ok(Some(Change::new(&data, plan))),
                    library: None,
                }
            });
            jobs.collect::<Vec<_>>()
        };
        let run = |jobs: &[Job], stop: bool| {
            let mut outcomes = Vec::new();
            Saver::new(PathBuf::new()).write(jobs, &custom, &AtomicBool::new(stop), |outcome| {
                outcomes.push(outcome);
                true
            });
            outcomes
        };
        let title = |outcome: &Outcome| {
            assert!(outcome.result.is_ok());
            let fields = &outcome.tags.as_ref().unwrap().fields;
            fields.get(&Title).map(|title| title.join("; "))
        };

        let both = jobs([None; 2]);
        assert!(run(&both, true).is_empty());
        let outcomes = run(&both, false);
        assert_eq!(outcomes.iter().map(title).collect::<Vec<_>>(), [None, None]);
        let written = tags::read(&path, &custom).unwrap();
        assert!(outcomes.iter().all(|outcome| {
            let tags = outcome.tags.as_ref().unwrap();
            tags.version.file_id == written.version.file_id
        }));
        restore();
        let outcomes = run(&jobs([Some("New"), None]), false);
        let new = || Some("New".to_owned());
        assert_eq!(
            outcomes.iter().map(title).collect::<Vec<_>>(),
            [new(), new()]
        );
        restore();
        let outcomes = run(&jobs([Some("New"), Some("Other")]), false);
        assert!(outcomes.iter().all(|outcome| outcome.result.is_err()));
    }

    /// An MP3 file cannot hold a total without its number, so the library takes it when the number
    /// is cleared. Should the save fail, the total has to be where it was, as a second try would
    /// not find it anywhere else.
    #[test]
    fn a_save_changes_the_file_and_the_library_or_neither() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        let path = music.join("a.mp3");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        fs::copy(fixtures.join("tone.mp3"), &path).unwrap();
        let custom = Custom::default();
        let text = |text: &str| vec![text.to_owned()];
        let numbers = Fields::from([(TrackNumber, text("3")), (TrackTotal, text("12"))]);
        tags::write(&path, &numbers, &custom).unwrap();

        let database = dir.path().join("library.sqlite3");
        let mut store = Store::open(&database).unwrap();
        let library = store.libraries().unwrap()[0].id;
        let index = |store: &mut Store| {
            let root = store.add_root(library, &music).unwrap().id;
            let stop = AtomicBool::new(false);
            let threads = NonZeroUsize::MIN;
            refresh(store, &Refresh::default(), threads, &stop, |_| true).unwrap();
            (root, store.entries().unwrap()[0].id)
        };
        let (root, file) = index(&mut store);
        let job = |file| {
            let data = tags::read(&path, &custom).unwrap();
            let file = Edited {
                file,
                path: path.clone(),
                inodes: vec![data.version.file_id.1],
            };
            let edits = Fields::from([(TrackNumber, Vec::new()), (Title, text("New"))]);
            let plan = tags::plan(&data, &edits, Some(&Kept::default())).unwrap();
            Job {
                record: RecordId(0),
                path: path.clone(),
                edited: true,
                library: Some((file, plan.library.clone())),
                change: Ok(Some(Change::new(&data, plan))),
            }
        };
        let save = |job: &Job| Saver::new(database.clone()).write_job(job, &custom);
        let original = fs::read(&path).unwrap();
        let refused = |job: &Job, reason: &str| {
            let outcome = save(job);
            assert!(outcome.tags.is_none());
            let error = outcome.result.unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(fs::read(&path).unwrap(), original);
        };

        // The library cannot write.
        let database = rusqlite::Connection::open(&database).unwrap();
        let full = "CREATE TRIGGER full BEFORE INSERT ON kept
                    BEGIN SELECT RAISE(ABORT, 'disk full'); END";
        database.execute_batch(full).unwrap();
        refused(&job(file), "disk full");
        database.execute_batch("DROP TRIGGER full").unwrap();
        // Something else writes the file, before the editor reads it or after that.
        let late = job(file);
        let held = music.join("held");
        fs::rename(&path, &held).unwrap();
        fs::copy(&held, &path).unwrap();
        refused(&late, "");
        refused(&job(file), "does not know the file");
        assert_eq!(store.kept(&[file]).unwrap(), [(file, Kept::default())]);
        // The file has been removed from the library.
        store.remove_root(root, &[]).unwrap();
        refused(&job(file), "does not know the file");

        let (_, file) = index(&mut store);
        let outcome = save(&job(file));
        assert_eq!(outcome.result.unwrap().len(), 1);
        let written = tags::read(&path, &custom).unwrap().fields;
        assert_eq!(outcome.tags.unwrap().fields, written);
        assert_eq!(written[&Title], ["New"]);
        assert!(!written.contains_key(&TrackNumber) && !written.contains_key(&TrackTotal));
        let (_, kept) = &store.kept(&[file]).unwrap()[0];
        assert_eq!(kept.values(TrackTotal, &[""; 0]), Some(&text("12")[..]));
    }
}

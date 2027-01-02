//! Verified, per-file replacement for background saves.

#[cfg_attr(windows, path = "save/windows.rs")]
#[cfg_attr(not(windows), path = "save/unix.rs")]
mod system;

use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use super::{
    Custom, Error, Format, Location, Metadata, Opened, Plan, Tags, Version, open,
    pictures::{Edit, List, Picture},
    plan::Step,
};
use crate::{
    pending::{self, Pending},
    stat::Stat,
};
#[cfg(not(windows))]
pub(crate) use system::user_attributes;
pub(crate) use system::{Drive, place, rename};
#[cfg(windows)]
pub(crate) use system::{create_new, is_encrypted, keep_access};

/// What follows the name of a file that made room for its copy while it was open, before six more
/// characters.
const OLD: &str = "~old-";

/// What Linux calls a file on a network drive that was replaced or deleted while a program has it open,
/// before a number: on Windows shares with newer and older kernels, NFS and what FUSE mounts.
const HIDDEN: [&str; 4] = [".__smb", ".__smbfile_silly", ".nfs", ".fuse_hidden"];

/// How long a save waits for a drive that does not say whether the file was replaced. Others that
/// want to change the library wait for this.
const WAIT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 10 });

/// Whether a file with this name was replaced or deleted, and is only there until the program that has
/// it open closes it. That can be the player of this app.
pub(crate) fn is_replaced(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let old = name
        .rsplit_once(OLD)
        .is_some_and(|(_, own)| own.len() == 6 && own.bytes().all(|c| c.is_ascii_alphanumeric()));
    let mut numbers = HIDDEN.iter().filter_map(|before| name.strip_prefix(before));
    old || numbers.any(|number| !number.is_empty() && number.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// Is told how much of a file has been copied so far, in bytes, and once more when the copy is on the
/// drive. Returns whether to go on.
pub type Copying<'a> = dyn Fn(u64) -> bool + 'a;

fn cannot_create(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            Error::FolderNotWritable
        }
        _ => error.into(),
    }
}

/// What a save changes in one file, and what it expects there.
#[derive(Debug)]
pub struct Change {
    format: Format,
    /// What the file has. A save does not overwrite anything else.
    before: Tags,
    steps: Vec<Step>,
    /// What the file has to have afterwards.
    after: Tags,
    /// Its pictures before and after an edit or a move of them. Otherwise those are only counted.
    pictures: Edit,
    /// The definitions to find the values with afterwards.
    custom: Custom,
    version: Version,
}

/// A copy of a file, to take its place once it has something else in it.
#[derive(Debug)]
pub(crate) struct Substitute {
    /// The path the file was given by, which can be a link.
    path: PathBuf,
    target: PathBuf,
    /// The file, which on Windows no other program can write to while this is open.
    source: File,
    stat: Stat,
    copy: Pending,
}

impl Substitute {
    /// Copy the file that a path leads to. `check` can refuse to before that.
    fn new(
        path: &Path,
        copying: &Copying<'_>,
        check: impl FnOnce(&Stat) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let target = path.canonicalize()?;
        // Replacement only requires directory access. Require write access to the original too.
        let source = system::open(&target).map_err(|error| match error.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                Error::NotWritable
            }
            io::ErrorKind::IsADirectory => Error::FileKind,
            _ => error.into(),
        })?;
        let stat = Stat::of(&source)?;
        check(&stat)?;
        system::check_kind(&source.metadata()?)?;
        if stat.links != 1 {
            return Err(Error::FileKind);
        }
        let copy = system::copy(&source, &target, copying)?;
        Ok(Self {
            path: path.to_owned(),
            target,
            source,
            stat,
            copy,
        })
    }

    /// Prepare a small file that is to have the bytes that `content` makes of those it has.
    ///
    /// # Errors
    /// Fails if the file cannot be replaced, on I/O errors, and if `content` does.
    pub(crate) fn with(
        path: &Path,
        content: impl FnOnce(&[u8]) -> Result<Vec<u8>, Error>,
    ) -> Result<Self, Error> {
        let new = Self::new(path, &|_| true, |_| Ok(()))?;
        fs::write(&new.copy.path, content(&fs::read(&new.copy.path)?)?)?;
        new.finish()?;
        Ok(new)
    }

    /// Give the copy everything that the file has besides its content.
    fn finish(&self) -> io::Result<()> {
        system::finish(&self.source, &self.copy.path)
    }

    /// Replace the file and return where it is. This is quick even if the file is large.
    ///
    /// # Errors
    /// Fails before replacement if the file has changed since it was copied, or on I/O errors. Only
    /// after [`Error::Unsettled`], the file can have changed.
    pub(crate) fn replace(self) -> Result<PathBuf, Error> {
        let Self {
            path,
            target,
            source,
            stat,
            mut copy,
        } = self;
        // These can take long on a slow drive, so they come before the last look at the file.
        let new = copy.complete(&target)?;
        let drive = Drive::of(&source);
        if path.canonicalize()? != target || Stat::at(&target)? != stat {
            return Err(Error::ChangedDuringSave);
        }
        // SMB servers may refuse replacement while a handle to the target is open.
        let old = drive.keep(source);
        let replaced = system::replace(&copy.path, &target);
        conclude(copy, new, &target, replaced, |file| drive.sync(file))?;
        drop(old);
        Ok(target)
    }
}

/// Keep what there is of a file after its copy, which was this `new` one, was to take its place.
///
/// Not every drive replaces a file in one step. If it is open on a network share, Linux and this
/// app on Windows first give it another name, and the connection can break before the copy has its
/// own. It can also break before the answer is there. If another computer has the file open too,
/// Linux can fail to rename it but still have it deleted, so that it goes once all have closed it.
/// So an error does not say that nothing has changed.
///
/// The library has the values of before and of after until this returns, and only one of them is
/// right once the file is there. So this waits for the drive, as a short break is over by then.
///
/// Whoever hears that the file is saved can pull out the drive, so this has it `sync` before.
fn conclude(
    copy: Pending,
    new: Stat,
    target: &Path,
    replaced: io::Result<()>,
    sync: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), Error> {
    if let Err(error) = replaced {
        let start = Instant::now();
        loop {
            // Linux can need as long for its first answer, which can still be about the connection
            // that broke.
            let is_last = start.elapsed() >= WAIT;
            match pending::look(target) {
                Ok(Some(now)) if now.id == new.id => break,
                Ok(Some(_)) => return Err(error.into()),
                Ok(None) if pending::put_back(&copy.path, target).is_ok() => break,
                Ok(None) | Err(_) => {}
            }
            if is_last {
                copy.leave();
                return Err(Error::Unsettled(error));
            }
            thread::sleep(WAIT / 40);
        }
    }
    // This takes the lock away too, so that the drive does not keep that.
    copy.placed();
    sync(target).map_err(Error::Unsettled)
}

/// A verified copy of a file with its new tags, ready to take the file's place.
#[derive(Debug)]
pub struct Ready {
    file: Substitute,
    tags: Metadata,
}

impl Ready {
    /// Replace the file and return its new metadata. This is quick even if the file is large.
    ///
    /// # Errors
    /// Fails before replacement if the file has changed since it was copied, or on I/O errors.
    pub fn save(self) -> Result<Metadata, Error> {
        let Self { file, mut tags } = self;
        let target = file.replace()?;
        // On some drives the number of a file goes with its place.
        if let Ok(now) = Stat::at(&target)
            && (now.size, now.modified) == (tags.version.size, tags.version.modified)
        {
            tags.version.file_id = now.id;
        }
        Ok(tags)
    }
}

impl Change {
    /// Take what a plan changes in the file that it was made for.
    #[must_use]
    pub fn new(data: &Metadata, plan: Plan) -> Self {
        Self {
            format: data.format,
            before: data.tags.clone(),
            steps: plan.steps,
            after: plan.after,
            pictures: plan.pictures,
            custom: data.custom.clone(),
            version: data.version,
        }
    }

    /// How many bytes the file had when it was read.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.version.size
    }

    /// Identify edits through different names for the same file.
    #[must_use]
    pub fn file_id(&self) -> (u64, u64) {
        self.version.file_id
    }

    /// Replace the resolved target and return its verified metadata.
    ///
    /// # Errors
    /// Fails before replacement on I/O errors, if the file has other tags by now, or if the copy does
    /// not read back exactly as planned.
    pub fn save(&self, path: &Path) -> Result<Metadata, Error> {
        self.prepare(path, &|_| true)?.save()
    }

    /// Do everything but replace the file. For a large file, most of that is the copy, which
    /// `copying` can follow and stop.
    ///
    /// # Errors
    /// Fails as [`save`](Self::save) does, or if `copying` stops it.
    pub fn prepare(&self, path: &Path, copying: &Copying<'_>) -> Result<Ready, Error> {
        self.prepare_with(path, copying, |path, opened| opened.save(path, &self.steps))
    }

    fn prepare_with(
        &self,
        path: &Path,
        copying: &Copying<'_>,
        writer: impl FnOnce(&Path, Opened) -> super::Result<()>,
    ) -> Result<Ready, Error> {
        let file = Substitute::new(path, copying, |stat| {
            let is_same = Version::of(stat).is_same_file(&self.version);
            is_same.then_some(()).ok_or(Error::Replaced)
        })?;
        let after = self.write_with(&file.copy.path, writer)?;
        file.finish()?;
        // The drive can take longer to write a large copy than it took to make it.
        if !copying(file.stat.size) {
            return Err(Error::Stopped);
        }
        Ok(Ready { file, tags: after })
    }

    /// Write into the file itself and return its new metadata. Only a new file that nothing else
    /// knows of can be written like that, as it is of no use after a failure.
    ///
    /// # Errors
    /// Fails on I/O errors, or if the file does not read back exactly as planned.
    pub(crate) fn fill(&self, path: &Path) -> Result<Metadata, Error> {
        self.write_with(path, |path, opened| opened.save(path, &self.steps))
    }

    /// Write into a file that has what this expects, and compare what it reads as then.
    fn write_with(
        &self,
        path: &Path,
        writer: impl FnOnce(&Path, Opened) -> super::Result<()>,
    ) -> Result<Metadata, Error> {
        let opened = open(path, true)?;
        // Saving again does not help with these, so that reason goes first.
        if !self.has_pictures(&opened, |list| &list.before) {
            return Err(Error::PicturesChanged);
        }
        let current = opened.tags();
        if self
            .pictures
            .lists
            .iter()
            .any(|list| list.location.is_matroska() && list.changes())
            && current.attached != self.before.attached
        {
            return Err(Error::PicturesChanged);
        }
        if !current.same(&self.before) {
            return Err(Error::TagsChanged);
        }
        writer(path, opened)?;
        let opened = open(path, true)?;
        let after = opened.with_pictures(&self.custom);
        if after.format != self.format
            || !after.tags.same(&self.after)
            || !self.has_pictures(&opened, |list| &list.after)
        {
            return Err(Error::Verification);
        }
        Ok(after)
    }
}

impl Change {
    /// Whether a file has the pictures on one side of the edit, with every byte.
    fn has_pictures(&self, opened: &Opened, side: impl Fn(&List) -> &Vec<Picture>) -> bool {
        let mut lists = self.pictures.lists.iter();
        lists.all(|list| {
            let mut found = opened.pictures_in(list.location);
            let mut expected = side(list).clone();
            // The items of an APE tag have no order, and only one of each type.
            if list.location == Location::Ape {
                found.sort_by_key(|picture| picture.kind);
                expected.sort_by_key(|picture| picture.kind);
            }
            found == expected
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, fs, time::SystemTime};

    use super::*;
    use crate::{
        tags::{
            Field::{Artist, Title},
            Fields, Location, NativeKey, Use, Version, plan,
            tests::{assert_extra, fixture, payload, seed},
        },
        testing::{set_read_only, symlink},
    };

    pub(super) type Failure = Box<dyn std::error::Error>;

    pub(super) fn read(path: &Path) -> Result<Metadata, Error> {
        crate::tags::read(path, &Custom::default())
    }

    fn write(path: &Path, changes: &Fields) -> Result<(), Error> {
        crate::tags::write(path, changes, &Custom::default())
    }

    fn change(data: &Metadata, edits: &Fields) -> Change {
        Change::new(data, plan(data, edits, None).unwrap())
    }

    impl Change {
        pub(super) fn replace(
            &self,
            path: &Path,
            writer: impl FnOnce(&Path, Opened) -> crate::tags::Result<()>,
        ) -> Result<Metadata, Error> {
            self.prepare_with(path, &|_| true, writer)?.save()
        }
    }

    pub(super) fn title(data: &Metadata) -> Change {
        change(data, &Fields::from([(Title, vec!["Changed".into()])]))
    }

    #[test]
    fn verified_save_through_link() -> Result<(), Failure> {
        for ext in [
            "mp3", "mp2", "flac", "ogg", "opus", "wv", "wav", "aiff", "dsf", "dff", "m4a", "mka",
            "webm",
        ] {
            let (dir, path) = fixture(ext).unwrap();
            seed(&path).unwrap();
            let link = dir.path().join("link");
            symlink(path.file_name().unwrap(), &link)?;
            let original = fs::read(&path)?;
            let permissions = fs::metadata(&path)?.permissions();
            let initial = read(&path)?;
            let change = title(&initial);
            let saved = change.save(&link)?;
            assert_eq!(saved.fields, read(&path)?.fields);
            assert_eq!(saved.version, Version::at(&path)?);
            assert_eq!(saved.fields[&Title], ["Changed"]);
            assert_eq!(saved.fields[&Artist], ["Original"]);
            assert_extra(&path)?;
            assert_eq!(payload(ext, &original), payload(ext, &fs::read(&path)?));
            assert_eq!(fs::metadata(&path)?.permissions(), permissions);
            assert!(link.is_symlink());
        }
        Ok(())
    }

    #[test]
    fn an_error_says_nothing_about_which_file_is_there() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        let count = || fs::read_dir(dir.path()).unwrap().count();
        // How often the drive had to write the new file before the save said that it is there.
        let written = Cell::new(0);
        // End a save with a broken connection, after this has become of the file and its copy.
        let end = |change: &dyn Fn(&Path) -> io::Result<()>| -> Result<_, Failure> {
            fs::write(&path, &original)?;
            let ready = title(&read(&path)?).prepare(&path, &|_| true)?;
            let Ready { file, tags } = ready;
            let Substitute {
                mut copy, source, ..
            } = file;
            let new = copy.complete(&path)?;
            drop(source);
            change(&copy.path)?;
            let cut = Err(io::ErrorKind::HostUnreachable.into());
            written.set(0);
            let sync = |file: &Path| {
                assert_eq!((file, count()), (path.as_path(), 1), "without the lock");
                written.set(written.get() + 1);
                Ok(())
            };
            Ok((conclude(copy, new, &path, cut, sync), tags.fields))
        };
        let (old, _) = end(&|_| Ok(()))?;
        assert!(matches!(old, Err(Error::Io(_))));
        assert_eq!(
            (count(), &fs::read(&path)?, written.get()),
            (1, &original, 0)
        );

        // Only the answer was lost, or the copy has yet to get the name.
        let (there, fields) = end(&|copy| fs::rename(copy, &path))?;
        there?;
        assert_eq!(
            (count(), read(&path)?.fields, written.get()),
            (1, fields, 1)
        );
        let (gone, fields) = end(&|_| fs::remove_file(&path))?;
        gone?;
        assert_eq!(
            (count(), read(&path)?.fields, written.get()),
            (1, fields, 1)
        );
        // Nobody knows at first, and then the file goes.
        let (later, fields) = end(&|_| {
            fs::write(&path, "")?;
            let path = path.clone();
            thread::spawn(move || {
                thread::sleep(WAIT / 4);
                fs::remove_file(path)
            });
            Ok(())
        })?;
        later?;
        assert_eq!(
            (count(), read(&path)?.fields, written.get()),
            (1, fields, 1)
        );

        // Another program could be about to restore the file.
        let (unknown, fields) = end(&|_| fs::write(&path, ""))?;
        let error = unknown.unwrap_err();
        assert!(matches!(&error, Error::Unsettled(_)) && !error.is_outdated());
        assert!(error.to_string().starts_with("Cannot access the file: "));
        assert_eq!(count(), 3, "the copy and its lock are there too");
        fs::remove_file(&path)?;
        let files = fs::read_dir(dir.path())?.map(|file| file.unwrap().path());
        for file in files.collect::<Vec<_>>() {
            let _ = pending::clean(&file);
        }
        assert_eq!((count(), read(&path)?.fields), (1, fields));
        Ok(())
    }

    /// FAT can have neither the old nor the new file otherwise, if the drive is pulled out then.
    #[test]
    fn a_file_is_saved_once_the_drive_has_written_it() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        for result in [Ok(()), Err(io::ErrorKind::NotConnected)] {
            fs::write(&path, &original)?;
            let ready = title(&read(&path)?).prepare(&path, &|_| true)?;
            let mut copy = ready.file.copy;
            let new = copy.complete(&path)?;
            drop(ready.file.source);
            let replaced = system::replace(&copy.path, &path);
            let saved = conclude(copy, new, &path, replaced, |file| {
                let files = fs::read_dir(dir.path())?.count();
                assert_eq!((file, files), (path.as_path(), 1), "without the lock");
                result.map_err(io::Error::from)
            });
            match result {
                Ok(()) => saved?,
                // The library keeps the values for both files.
                Err(_) => assert!(matches!(saved, Err(Error::Unsettled(_)))),
            }
            assert_eq!(read(&path)?.fields[&Title], ["Changed"]);
        }
        Ok(())
    }

    #[test]
    fn partial_write_and_wrong_values_never_reach_original() -> Result<(), Failure> {
        for ext in [
            "mp3", "mp2", "flac", "ogg", "opus", "wv", "wav", "aiff", "dsf", "dff", "m4a", "mka",
            "webm",
        ] {
            let (dir, path) = fixture(ext).unwrap();
            seed(&path).unwrap();
            let original = fs::read(&path)?;
            let change = title(&read(&path)?);
            let error = change
                .replace(&path, |copy, _| {
                    fs::write(copy, b"partial")?;
                    Err(io::Error::other("write failed").into())
                })
                .unwrap_err();
            assert!(matches!(error, Error::Io(_)));
            assert_eq!(fs::read(&path)?, original);
            for wrong in [Title, Artist] {
                let error = change
                    .replace(&path, |copy, _| {
                        let mut modified = Fields::from([(Title, vec!["Changed".into()])]);
                        modified.insert(wrong, vec!["Unexpected".into()]);
                        write(copy, &modified)
                    })
                    .unwrap_err();
                assert!(matches!(error, Error::Verification));
                assert_eq!(fs::read(&path)?, original);
            }
            assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        }
        Ok(())
    }

    #[test]
    fn retargeted_link_cannot_overwrite_a_different_file_with_matching_tags() -> Result<(), Failure>
    {
        let (dir, path) = fixture("flac").unwrap();
        let other = dir.path().join("other.flac");
        fs::copy(&path, &other)?;
        // A copy has the time of the file on Windows.
        File::options()
            .write(true)
            .open(&other)?
            .set_modified(SystemTime::UNIX_EPOCH)?;
        let link = dir.path().join("link");
        symlink(&path, &link)?;
        let change = title(&read(&link)?);
        fs::remove_file(&link)?;
        symlink(&other, &link)?;
        assert!(matches!(change.save(&link), Err(Error::Replaced)));
        assert_eq!(fs::read(path)?, fs::read(other)?);
        Ok(())
    }

    /// Linux makes up the inode numbers of some network shares, and can give a file another one at
    /// any time.
    #[test]
    fn a_file_that_got_another_number_is_saved() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac").unwrap();
        for text in ["One", "Two"] {
            let mut data = read(&path)?;
            data.version.file_id.1 ^= 1;
            let edits = Fields::from([(Title, vec![text.into()])]);
            let saved = change(&data, &edits).save(&path)?;
            assert_eq!(saved.fields[&Title], [text]);
            assert_eq!(saved.version, read(&path)?.version);
        }
        let mut data = read(&path)?;
        data.version.file_id.1 ^= 1;
        data.version.size += 1;
        assert!(matches!(title(&data).save(&path), Err(Error::Replaced)));
        Ok(())
    }

    #[test]
    fn stale_save_keeps_external_changes() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac").unwrap();
        let change = title(&read(&path)?);
        write(&path, &Fields::from([(Artist, vec!["External".into()])]))?;
        let original = fs::read(&path)?;
        assert!(matches!(change.save(&path), Err(Error::TagsChanged)));
        assert_eq!(fs::read(&path)?, original);
        Ok(())
    }

    /// The label of a picture says nothing about its bytes, so a save compares those itself, also of
    /// one that is to go.
    #[test]
    fn a_save_checks_the_bytes_of_pictures() -> Result<(), Failure> {
        use crate::tags::{Others, pictures::Kind, plan_with};

        let picture = |last| Picture::with(&[0xff, 0xd8, 0xff, last]).unwrap();
        for ext in ["mp3", "flac", "ogg", "wv", "m4a", "wma", "mka"] {
            let (_dir, path) = fixture(ext).unwrap();
            let edit = |after: &[Picture]| {
                let data = read(&path).unwrap();
                let mut before = Vec::new();
                let look = |_, picture, _: &[u8]| before.push(picture);
                crate::tags::each_picture(&path, look).unwrap();
                let list = List {
                    location: match ext {
                        "mp3" => Location::Id3,
                        "wv" => Location::Ape,
                        "m4a" => Location::Mp4,
                        "wma" => Location::Asf,
                        "mka" => Location::MatroskaAudio,
                        _ => Location::Vorbis,
                    },
                    before,
                    after: after.to_vec(),
                };
                let edit = Edit { lists: vec![list] };
                let others = Others {
                    pictures: Some(&edit),
                    ..Others::default()
                };
                let plan = plan_with(&data, &Fields::new(), None, &others).unwrap();
                Change::new(&data, plan)
            };
            let kind = if ext == "m4a" {
                Kind::OTHER
            } else {
                Kind::FRONT
            };
            let picture = |last| picture(last).described(kind, "");
            edit(&[picture(1)]).save(&path)?;
            // Another program puts a picture there that looks the same in the list, and the file
            // keeps its size.
            let before = fs::read(&path)?;
            edit(&[picture(3)]).save(&path)?;
            let original = fs::read(&path)?;
            fs::write(&path, &before)?;
            let changes = [edit(&[picture(2)]), edit(&[])];
            fs::write(&path, &original)?;
            for change in changes {
                let error = change.save(&path).unwrap_err();
                assert!(matches!(error, Error::PicturesChanged), "{ext}: {error:?}");
            }
            let (right, wrong) = (edit(&[picture(4)]), edit(&[picture(5)]));
            let writer = |copy: &Path, opened: Opened| opened.save(copy, &wrong.steps);
            let result = right.replace(&path, writer);
            assert!(matches!(result, Err(Error::Verification)), "{ext}");
            assert_eq!(fs::read(&path)?, original);
        }
        Ok(())
    }

    /// The fields show only the first key with a value, so a save looks at the others itself.
    #[test]
    fn a_save_checks_every_key_it_writes() -> Result<(), Failure> {
        use crate::tags::Field::CatalogNumber;

        let chosen = |keys: &[&str]| {
            let mut custom = Custom::default();
            let keys = keys
                .iter()
                .map(|&key| NativeKey::new(Location::Vorbis, key))
                .collect();
            custom.choose(CatalogNumber, Some(keys));
            custom
        };
        let edit = |text: &str| Fields::from([(CatalogNumber, vec![text.to_owned()])]);
        let custom = chosen(&["CATALOGNUMBER", "CATNO"]);
        let (_dir, path) = fixture("flac").unwrap();
        crate::tags::write(&path, &edit("One"), &custom)?;
        let change = change(&crate::tags::read(&path, &custom)?, &edit("New"));

        let original = fs::read(&path)?;
        let missed = change.replace(&path, |copy, _| {
            crate::tags::write(copy, &edit("New"), &chosen(&["CATALOGNUMBER"]))
        });
        assert!(matches!(missed, Err(Error::Verification)));
        assert_eq!(fs::read(&path)?, original);

        // Another program changes the key that is not shown.
        crate::tags::write(&path, &edit("Two"), &chosen(&["CATNO"]))?;
        let external = fs::read(&path)?;
        let data = crate::tags::read(&path, &custom)?;
        assert_eq!(data.fields[&CatalogNumber], ["One"]);
        assert!(matches!(change.save(&path), Err(Error::TagsChanged)));
        assert_eq!(fs::read(&path)?, external);

        let saved = super::tests::change(&data, &edit("New")).save(&path)?;
        assert_eq!(
            saved.tags.get(Location::Vorbis).unwrap().1.get("CATNO"),
            ["New"]
        );
        Ok(())
    }

    #[test]
    fn a_save_checks_the_other_tags_too() -> Result<(), Failure> {
        let (_dir, path) = fixture("mp3")?;
        seed(&path)?;
        let with_legacy = |usage| {
            let mut custom = Custom::default();
            let mut rules = custom.rules().clone();
            rules.choose(Format::Mp3, Location::Id3v1, usage);
            custom.set_rules(rules);
            crate::tags::read(&path, &custom)
        };
        let added = title(&with_legacy(Use::Write)?).save(&path)?;
        assert_eq!(
            added.tags.get(Location::Id3v1).unwrap().1.get("Title"),
            ["Changed"]
        );

        let original = fs::read(&path)?;
        let edits = Fields::from([(Title, vec!["Again".into()])]);
        let both = change(&read(&path)?, &edits);
        let one = change(&with_legacy(Use::Read)?, &edits);
        let missed = both.replace(&path, |copy, opened| opened.save(copy, &one.steps));
        assert!(matches!(missed, Err(Error::Verification)));
        let touched = one.replace(&path, |copy, opened| opened.save(copy, &both.steps));
        assert!(matches!(touched, Err(Error::Verification)));
        assert_eq!(fs::read(&path)?, original);
        Ok(())
    }

    /// The settings list one MPEG audio, and what is chosen there has to reach both layers.
    #[test]
    fn layer_2_files_follow_the_settings_of_mpeg_audio() -> Result<(), Failure> {
        let (dir, path) = fixture("mp2")?;
        let mut custom = Custom::default();
        let mut rules = custom.rules().clone();
        rules.choose(Format::Mp3, Location::Id3v1, Use::Write);
        custom.set_rules(rules);
        // The name says layer III, as that of many such files does.
        let song = dir.path().join("song.mp3");
        fs::rename(path, &song)?;
        let data = crate::tags::read(&song, &custom)?;
        assert_eq!(data.format, Format::Mp2);
        let saved = title(&data).save(&song)?;
        assert_eq!(
            saved.tags.get(Location::Id3v1).unwrap().1.get("Title"),
            ["Changed"]
        );
        assert_eq!(saved.format, Format::Mp2);
        assert_eq!(saved.format.extension(), "MP2");
        assert_eq!(Format::from_code(saved.format.code()), Some(Format::Mp2));
        Ok(())
    }

    #[test]
    fn refuse_hard_link() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        fs::hard_link(&path, dir.path().join("other"))?;
        assert!(matches!(
            title(&read(&path)?).save(&path),
            Err(Error::FileKind)
        ));
        Ok(())
    }

    #[test]
    fn reject_mid_save_change() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        let change = title(&read(&path)?);
        let result = change.replace(&path, |copy, opened| {
            opened.save(copy, &change.steps)?;
            // Change the same inode, leaving the path and file length intact.
            set_read_only(&path)?;
            Ok(())
        });
        assert!(matches!(result, Err(Error::ChangedDuringSave)));
        assert!(fs::metadata(path)?.permissions().readonly());
        Ok(())
    }

    #[test]
    fn a_copy_says_how_far_it_is_and_can_be_stopped() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        let change = title(&read(&path)?);
        let copied = Cell::new(0);
        let stopped = change.prepare(&path, &|bytes| {
            copied.set(bytes);
            false
        });
        assert!(matches!(stopped, Err(Error::Stopped)));
        assert_eq!(fs::read(&path)?, original);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);

        let ready = change.prepare(&path, &|bytes| {
            assert!(bytes >= copied.replace(bytes));
            true
        });
        assert_eq!(copied.get(), original.len() as u64);
        assert_eq!(ready?.save()?.fields[&Title], ["Changed"]);
        Ok(())
    }

    #[test]
    fn a_save_can_be_stopped_until_the_copy_is_done() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        let has_new_tags = || {
            let mut files = fs::read_dir(dir.path()).unwrap().map(|file| file.unwrap());
            files.any(|file| {
                let data = read(&file.path()).ok();
                data.is_some_and(|data| data.fields.get(&Title) == Some(&vec!["Changed".into()]))
            })
        };
        let stopped = title(&read(&path)?).prepare(&path, &|_| !has_new_tags());
        assert!(matches!(stopped, Err(Error::Stopped)));
        assert_eq!(fs::read(&path)?, original);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn refresh_removes_only_the_interrupted_save() -> Result<(), Failure> {
        use std::{
            env,
            io::{BufRead, BufReader},
            process::{Command, Stdio},
            sync::atomic::AtomicBool,
        };

        use crate::library::{LibraryId, Refresh, Store, refresh};

        const CHILD: &str = "MEDIA_ORGANIZER_TEST_SAVE";
        if let Some(path) = env::var_os(CHILD) {
            let path = Path::new(&path);
            let change = title(&read(path)?);
            change.prepare(path, &|bytes| {
                if bytes == 0 {
                    return true;
                }
                println!("copy made");
                let _ = io::stdin().read_line(&mut String::new());
                false
            })?;
            unreachable!();
        }

        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        let old = dir.path().join(".tmp2eRluR");
        fs::write(&old, b"keep")?;
        let index = tempfile::tempdir()?;
        let mut store = Store::open(&index.path().join("library.db"))?;
        store.add_root(LibraryId(1), dir.path())?;
        let mut scan = || {
            refresh(
                &mut store,
                &Refresh::default(),
                1.try_into().unwrap(),
                &AtomicBool::new(false),
                |_| true,
            )
        };

        let mut child = Command::new(env::current_exe()?)
            .args([
                "--exact",
                "tags::save::tests::refresh_removes_only_the_interrupted_save",
                "--nocapture",
            ])
            .env(CHILD, &path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().unwrap());
        assert!(
            output
                .lines()
                .any(|line| line.unwrap().ends_with("copy made"))
        );
        let count = || fs::read_dir(dir.path()).unwrap().count();
        let live = count();
        assert!(live > 2);
        scan()?;
        assert_eq!(count(), live);
        child.kill()?;
        assert!(!child.wait()?.success());
        scan()?;
        assert_eq!(fs::read(&path)?, original);
        assert_eq!(fs::read(&old)?, b"keep");
        assert_eq!(count(), 2);
        Ok(())
    }

    #[test]
    fn a_save_explains_when_the_folder_is_not_writable() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let _locked = crate::testing::Locked::unchanged(dir.path());
        if File::create_new(dir.path().join("probe")).is_err() {
            let error = title(&read(&path)?).save(&path).unwrap_err();
            let message = error.describe(&Custom::default());
            assert_eq!(
                message,
                "Cannot save the file because its folder cannot be changed"
            );
        }
        Ok(())
    }

    #[test]
    fn refuse_read_only() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        set_read_only(&path)?;
        if File::options().write(true).open(&path).is_err() {
            assert!(matches!(
                title(&read(&path)?).save(&path),
                Err(Error::NotWritable)
            ));
        }
        Ok(())
    }

    #[test]
    #[ignore = "local storage measurement"]
    fn measure_batch() -> Result<(), Failure> {
        let (dir, path) = fixture("flac").unwrap();
        let mut jobs = Vec::new();
        for i in 0..1000 {
            let file = dir.path().join(format!("{i}.flac"));
            fs::copy(&path, &file)?;
            let change = title(&read(&file)?);
            jobs.push((file, change));
        }
        let start = std::time::Instant::now();
        for (file, change) in &jobs {
            change.save(file)?;
        }
        eprintln!("{} files in {:?}", jobs.len(), start.elapsed());
        for (file, _) in jobs {
            assert_eq!(read(&file)?.fields[&Title], ["Changed"]);
        }
        Ok(())
    }
}

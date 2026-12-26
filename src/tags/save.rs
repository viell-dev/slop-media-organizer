//! Verified, per-file replacement for background saves.

use std::{
    fs::{self, File},
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::{
    fs::{
        XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fremovexattr,
        fsetxattr,
    },
    io::Errno,
};
use tempfile::NamedTempFile;

use super::{Custom, Error, Format, Metadata, Opened, Plan, Tags, open, plan::Step};

/// What a save changes in one file, and what it expects there.
#[derive(Debug)]
pub struct Change {
    format: Format,
    /// What the file has. A save does not overwrite anything else.
    before: Tags,
    steps: Vec<Step>,
    /// What the file has to have afterwards.
    after: Tags,
    /// The definitions to find the values with afterwards.
    custom: Custom,
    file_id: (u64, u64),
}

// Mode bits alone can grant the wrong access when the source has named ACL entries
// or the new file inherited a default ACL from its parent.
const ACL: &str = "system.posix_acl_access";

fn acl(file: &File) -> io::Result<Option<Vec<u8>>> {
    match fgetxattr_query(file, ACL) {
        Ok(len) => {
            let mut bytes = vec![0; len];
            let read = fgetxattr(file, ACL, bytes.as_mut_slice())?;
            bytes.truncate(read);
            Ok(Some(bytes))
        }
        Err(Errno::NODATA | Errno::NOTSUP) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Give a copy the attributes that programs have set on a file.
pub(crate) fn user_attributes(source: &File, copy: &File) -> io::Result<()> {
    let len = match flistxattr_query(source) {
        Ok(0) | Err(Errno::NOTSUP) => return Ok(()),
        result => result?,
    };
    let mut names = vec![0; len];
    let count = flistxattr(source, names.as_mut_slice())?;
    for name in names[..count]
        .split(|&b| b == 0)
        .filter(|n| n.starts_with(b"user."))
    {
        let mut bytes = vec![0; fgetxattr_query(source, name)?];
        let read = fgetxattr(source, name, bytes.as_mut_slice())?;
        fsetxattr(copy, name, &bytes[..read], XattrFlags::empty())?;
    }
    Ok(())
}

fn check_file_kind(stat: &fs::Metadata) -> Result<(), Error> {
    if !stat.is_file() || stat.nlink() != 1 || stat.mode() & 0o7000 != 0 {
        return Err(Error::FileKind);
    }
    Ok(())
}

fn copy_contents(mut source: impl io::Read, copy: &mut File, size: u64) -> Result<(), Error> {
    if io::copy(&mut source, copy)? != size {
        return Err(Error::SizeChanged);
    }
    Ok(())
}

fn permissions(source: &File, copy: &File, stat: &fs::Metadata) -> io::Result<()> {
    if let Some(bytes) = acl(source)? {
        fsetxattr(copy, ACL, &bytes, XattrFlags::empty())?;
    } else if acl(copy)?.is_some() {
        fremovexattr(copy, ACL)?;
    }
    user_attributes(source, copy)?;
    copy.set_permissions(stat.permissions())
}

/// A verified copy of a file with its new tags, ready to take the file's place.
#[derive(Debug)]
pub struct Ready {
    /// The path the file was given by, which can be a link.
    path: PathBuf,
    target: PathBuf,
    stat: fs::Metadata,
    copy: NamedTempFile,
    tags: Metadata,
}

impl Ready {
    /// Replace the file and return its new metadata. This is quick even if the file is large.
    ///
    /// # Errors
    /// Fails before replacement if the file has changed since it was copied, or on I/O errors.
    pub fn save(self) -> Result<Metadata, Error> {
        let Self {
            path,
            target,
            stat,
            copy,
            tags,
        } = self;
        // ctime catches in-place changes to content, permissions and attributes.
        let current = fs::symlink_metadata(&target)?;
        if path.canonicalize()? != target
            || current.dev() != stat.dev()
            || current.ino() != stat.ino()
            || current.ctime() != stat.ctime()
            || current.ctime_nsec() != stat.ctime_nsec()
        {
            return Err(Error::ChangedDuringSave);
        }
        copy.persist(target).map_err(|error| error.error)?;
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
            custom: data.custom.clone(),
            file_id: data.version.file_id,
        }
    }

    /// Identify edits through different names for the same file.
    #[must_use]
    pub fn file_id(&self) -> (u64, u64) {
        self.file_id
    }

    /// Replace the resolved target and return its verified metadata.
    ///
    /// # Errors
    /// Fails before replacement on I/O errors, if the file has other tags by now, or if the copy does
    /// not read back exactly as planned.
    pub fn save(&self, path: &Path) -> Result<Metadata, Error> {
        self.prepare(path)?.save()
    }

    /// Do everything but replace the file.
    ///
    /// # Errors
    /// Fails as [`save`](Self::save) does.
    pub fn prepare(&self, path: &Path) -> Result<Ready, Error> {
        self.prepare_with(path, |path, opened| opened.save(path, &self.steps))
    }

    fn prepare_with(
        &self,
        path: &Path,
        writer: impl FnOnce(&Path, Opened) -> super::Result<()>,
    ) -> Result<Ready, Error> {
        let target = path.canonicalize()?;
        // Replacement only requires directory access. Require write access to the original too.
        let source = File::options()
            .read(true)
            .write(true)
            .open(&target)
            .map_err(|error| match error.kind() {
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                    Error::NotWritable
                }
                io::ErrorKind::IsADirectory => Error::FileKind,
                _ => error.into(),
            })?;
        let stat = source.metadata()?;
        if (stat.dev(), stat.ino()) != self.file_id {
            return Err(Error::Replaced);
        }
        check_file_kind(&stat)?;
        let mut copy = NamedTempFile::new_in(target.parent().ok_or(Error::FileKind)?)?;
        let temp = copy.as_file().metadata()?;
        if stat.uid() != temp.uid() || stat.gid() != temp.gid() {
            return Err(Error::Ownership);
        }
        copy_contents(&source, copy.as_file_mut(), stat.len())?;
        let opened = open(copy.path(), true)?;
        if !opened.tags().same(&self.before) {
            return Err(Error::TagsChanged);
        }
        writer(copy.path(), opened)?;
        let after = open(copy.path(), true)?.metadata(&self.custom);
        if after.format != self.format || !after.tags.same(&self.after) {
            return Err(Error::Verification);
        }

        permissions(&source, copy.as_file(), &stat)?;
        // SMB servers may refuse replacement while a handle to the target is open.
        drop(source);
        copy.as_file().sync_all()?;
        Ok(Ready {
            path: path.to_owned(),
            target,
            stat,
            copy,
            tags: after,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type Failure = Box<dyn std::error::Error>;
    use crate::tags::{
        Field::{Artist, Title},
        Fields, Location, NativeKey, Use, Version, plan,
        tests::{assert_extra, fixture, payload, seed},
    };
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn read(path: &Path) -> Result<Metadata, Error> {
        crate::tags::read(path, &Custom::default())
    }

    fn write(path: &Path, changes: &Fields) -> Result<(), Error> {
        crate::tags::write(path, changes, &Custom::default())
    }

    fn change(data: &Metadata, edits: &Fields) -> Change {
        Change::new(data, plan(data, edits, None).unwrap())
    }

    impl Change {
        fn replace(
            &self,
            path: &Path,
            writer: impl FnOnce(&Path, Opened) -> super::super::Result<()>,
        ) -> Result<Metadata, Error> {
            self.prepare_with(path, writer)?.save()
        }
    }

    fn title(data: &Metadata) -> Change {
        change(data, &Fields::from([(Title, vec!["Changed".into()])]))
    }

    #[test]
    fn verified_save_through_link() -> Result<(), Failure> {
        for ext in [
            "mp3", "mp2", "flac", "ogg", "opus", "wv", "wav", "aiff", "m4a",
        ] {
            let (dir, path) = fixture(ext).unwrap();
            seed(&path).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
            let link = dir.path().join("link");
            symlink(path.file_name().unwrap(), &link)?;
            let original = fs::read(&path)?;
            let initial = read(&path)?;
            let change = title(&initial);
            let saved = change.save(&link)?;
            assert_eq!(saved.fields, read(&path)?.fields);
            assert_eq!(saved.version, Version::at(&path)?);
            assert_eq!(saved.fields[&Title], ["Changed"]);
            assert_eq!(saved.fields[&Artist], ["Original"]);
            assert_extra(&path)?;
            assert_eq!(payload(ext, &original), payload(ext, &fs::read(&path)?));
            assert_eq!(fs::metadata(&path)?.mode() & 0o777, 0o640);
            assert!(link.is_symlink());
        }
        Ok(())
    }

    #[test]
    fn partial_write_and_wrong_values_never_reach_original() -> Result<(), Failure> {
        for ext in [
            "mp3", "mp2", "flac", "ogg", "opus", "wv", "wav", "aiff", "m4a",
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
        let link = dir.path().join("link");
        symlink(&path, &link)?;
        let change = title(&read(&link)?);
        fs::remove_file(&link)?;
        symlink(&other, &link)?;
        assert!(matches!(change.save(&link), Err(Error::Replaced)));
        assert_eq!(fs::read(path)?, fs::read(other)?);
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
    fn refuse_setuid() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o4644))?;
        assert!(matches!(
            title(&read(&path)?).save(&path),
            Err(Error::FileKind)
        ));
        Ok(())
    }

    #[test]
    fn refuse_non_regular() -> Result<(), Failure> {
        let dir = tempfile::tempdir()?;
        let fifo = dir.path().join("pipe");
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
        )?;
        assert!(matches!(
            check_file_kind(&fs::metadata(fifo)?),
            Err(Error::FileKind)
        ));
        Ok(())
    }

    #[test]
    fn refuse_group_change() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let group = fs::metadata(&path)?.gid();
        let groups = std::process::Command::new("id").arg("-G").output()?;
        assert!(groups.status.success());
        let Some(other) = std::str::from_utf8(&groups.stdout)?
            .split_whitespace()
            .map(|s| s.parse::<u32>().unwrap())
            .find(|&gid| gid != group)
        else {
            eprintln!("Skipping group-change check because no second group is available");
            return Ok(());
        };
        std::os::unix::fs::chown(dir.path(), None, Some(other))?;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o2700))?;
        assert!(matches!(
            title(&read(&path)?).save(&path),
            Err(Error::Ownership)
        ));
        Ok(())
    }

    #[test]
    fn reject_short_copy() {
        let mut file = tempfile::tempfile().unwrap();
        assert!(matches!(
            copy_contents(&b"abc"[..], &mut file, 4),
            Err(Error::SizeChanged)
        ));
    }

    #[test]
    fn reject_mid_save_change() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        let change = title(&read(&path)?);
        let result = change.replace(&path, |copy, opened| {
            opened.save(copy, &change.steps)?;
            // Change the same inode, leaving the path and file length intact.
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
            Ok(())
        });
        assert!(matches!(result, Err(Error::ChangedDuringSave)));
        assert_eq!(fs::metadata(path)?.mode() & 0o777, 0o600);
        Ok(())
    }

    #[test]
    fn refuse_read_only() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444))?;
        if File::options().write(true).open(&path).is_err() {
            assert!(matches!(
                title(&read(&path)?).save(&path),
                Err(Error::NotWritable)
            ));
        }
        Ok(())
    }

    #[test]
    fn preserve_user_attributes() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        let name = "user.baloo.rating";
        let value = b"8\0\xff";
        fsetxattr(File::open(&path)?, name, value, XattrFlags::empty())?;
        let check = || -> Result<(), Failure> {
            let mut bytes = [0; 3];
            assert_eq!(fgetxattr(File::open(&path)?, name, &mut bytes[..])?, 3);
            assert_eq!(&bytes, value);
            Ok(())
        };
        title(&read(&path)?).save(&path)?;
        check()
    }

    #[test]
    fn preserve_acl() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac").unwrap();
        assert!(
            std::process::Command::new("setfacl")
                .args(["-m", "u:65534:r--"])
                .arg(&path)
                .status()?
                .success()
        );
        let initial = acl(&File::open(&path)?)?;
        assert!(initial.is_some());
        title(&read(&path)?).save(&path)?;
        assert_eq!(acl(&File::open(&path)?)?, initial);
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

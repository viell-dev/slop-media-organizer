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

use super::{
    Custom, Error, Field, Fields, Metadata, Opened, Replaced, Stored, TagKind, Writing,
    native::{hides, pair, writes},
    open, replaced,
    writing::{Action, Other, others},
};

/// One file's edits and the selected tag as seen by the editor.
#[derive(Debug)]
pub struct Change {
    tag: TagKind,
    original: Fields,
    /// What the keys of the edited fields held, of which the original fields show only one.
    replaced: Vec<Vec<Stored>>,
    edits: Fields,
    /// The custom tags the original values were read with and the edits are written with.
    custom: Custom,
    /// What the edits replace in the tag although the original fields do not show it.
    differs: Vec<(Field, Replaced)>,
    /// What happens to the other tags of the file.
    others: Vec<Other>,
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

fn user_attributes(source: &File, copy: &File) -> io::Result<()> {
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

/// What a file holds under each key that the edits can write: those of the fields, and of the
/// total that belongs to a number or the other way round.
fn stored(data: &Metadata, edits: &Fields) -> Vec<Vec<Stored>> {
    let fields = edits.keys().flat_map(|&field| {
        let (one, other) = pair(field).map_or((field, None), |(one, other)| (one, Some(other)));
        [Some(one), other].into_iter().flatten()
    });
    fields
        .map(|field| super::stored(data.tag, &data.items, field, &data.custom))
        .collect()
}

/// The keys of fields with other values than the one shown that the edits replace.
fn hidden(data: &Metadata, edits: &Fields) -> Vec<(Field, Replaced)> {
    let differs = edits
        .iter()
        .filter(|(field, values)| hides(data.tag, &data.items, **field, values, &data.custom));
    let keys = differs.flat_map(|(&field, _)| {
        let keys = replaced(data.tag, &data.items, edits, field, &data.custom);
        // A save refuses edits that the tag has no place for.
        let keys = keys.unwrap_or_default().into_iter();
        keys.map(move |key| (field, key))
    });
    keys.collect()
}

fn losses(tag: Option<TagKind>, keys: &[(Field, Replaced)]) -> impl Iterator<Item = Loss<'_>> {
    keys.iter().map(move |(field, key)| Loss {
        tag,
        field: *field,
        key,
    })
}

/// A value that a save replaces or shortens although the editor does not show it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Loss<'a> {
    /// The tag it is in, or `None` for the one that the editor shows.
    pub tag: Option<TagKind>,
    /// The edited field.
    pub field: Field,
    /// The key with what it has and gets.
    pub key: &'a Replaced,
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
    /// Capture the baseline so an intervening tag change cannot be silently overwritten.
    #[must_use]
    pub fn new(data: &Metadata, edits: Fields, writing: Writing) -> Self {
        Self {
            tag: data.tag,
            original: data.fields.clone(),
            replaced: stored(data, &edits),
            differs: hidden(data, &edits),
            others: others(data, &edits, writing),
            edits,
            custom: data.custom.clone(),
            file_id: data.file_id,
        }
    }

    /// Identify edits through different names for the same file.
    #[must_use]
    pub fn file_id(&self) -> (u64, u64) {
        self.file_id
    }

    /// The new values of the edited fields, none to clear one.
    #[must_use]
    pub fn edits(&self) -> &Fields {
        &self.edits
    }

    /// The values that another tag of the file cannot hold in full, and what it gets of them.
    pub fn short(&self) -> impl Iterator<Item = Loss<'_>> {
        let others = self.others.iter();
        others.flat_map(|other| losses(Some(other.kind), &other.short))
    }

    /// What the save replaces although it differs from what the editor shows: in further keys of
    /// an edited field, and in other tags of the file.
    pub fn differs(&self) -> impl Iterator<Item = Loss<'_>> {
        let others = self.others.iter();
        let others = others.flat_map(|other| losses(Some(other.kind), &other.differs));
        losses(None, &self.differs).chain(others)
    }

    /// The other tags that the save removes and that have something the shown tag lacks: that, with
    /// what the shown tag has instead.
    pub fn removes(&self) -> impl Iterator<Item = (TagKind, &[Replaced])> {
        self.others.iter().filter_map(|other| match &other.action {
            Action::Remove(lost) if !lost.is_empty() => Some((other.kind, &lost[..])),
            _ => None,
        })
    }

    /// Whether the save encodes a whole ID3 tag again, which can lose frames the editor
    /// cannot read. Other ID3 saves replace only the edited frames.
    #[must_use]
    pub fn rewrites_id3(&self) -> bool {
        self.tag == TagKind::Id3v22
    }

    /// Replace the resolved target and return its verified metadata.
    ///
    /// # Errors
    /// Fails before replacement on I/O errors, conflicting or unsupported edits,
    /// or if the copy does not read back exactly as expected.
    pub fn save(&self, path: &Path) -> Result<Metadata, Error> {
        self.prepare(path)?.save()
    }

    /// Do everything but replace the file.
    ///
    /// # Errors
    /// Fails as [`save`](Self::save) does.
    pub fn prepare(&self, path: &Path) -> Result<Ready, Error> {
        self.prepare_with(path, |path, mut opened, edits| {
            opened.save(path, edits, &self.custom)?;
            opened.save_others(path, &self.others)
        })
    }

    /// Whether every key that an edit writes holds the new value. The fields show the first key
    /// with a value, so they cannot tell that another one was missed.
    fn reached(&self, before: &Metadata, after: &Metadata) -> bool {
        let Ok(writes) = writes(before.tag, &before.items, &self.edits, &self.custom) else {
            return false;
        };
        writes.iter().all(|write| {
            // One MP4 atom holds a number and its total, which the fields show.
            if before.tag == TagKind::Mp4 && pair(write.field).is_some() {
                return true;
            }
            let stored = super::stored(after.tag, &after.items, write.field, &self.custom);
            let mut reached = stored.iter().filter(|stored| stored.key == write.key);
            reached.all(|stored| stored.values == write.values)
        })
    }

    /// Whether the other tags have what they were to get, and are the same apart from that.
    fn others_reached(&self, before: &Metadata, after: &Metadata) -> bool {
        Writing::OTHERS.into_iter().all(|kind| {
            let [before, after] = [before, after].map(|data| data.others.get(&kind));
            let mut written = self.others.iter().filter(|other| other.kind == kind);
            let written = written.next();
            written.map_or(before == after, |other| other.reached(after))
        })
    }

    fn prepare_with(
        &self,
        path: &Path,
        writer: impl FnOnce(&Path, Opened, &Fields) -> super::Result<()>,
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
        let mut opened = open(copy.path(), true)?;
        opened.add_as(self.tag);
        let before = opened.metadata(&self.custom);
        let mut others = self.others.iter();
        if before.fields != self.original
            || before.tag != self.tag
            || stored(&before, &self.edits) != self.replaced
            || others.any(|other| before.others.get(&other.kind) != other.items.as_ref())
        {
            return Err(Error::TagsChanged);
        }

        let mut expected = before.fields.clone();
        for (&field, values) in &self.edits {
            if values.is_empty() {
                expected.remove(&field);
            } else {
                expected.insert(field, values.clone());
            }
        }
        writer(copy.path(), opened, &self.edits)?;
        let after = open(copy.path(), true)?.metadata(&self.custom);
        if after.format != before.format
            || after.fields != expected
            || !self.reached(&before, &after)
            || !self.others_reached(&before, &after)
        {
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
        tests::{assert_extra, fixture, payload, seed},
    };
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn read(path: &Path) -> Result<Metadata, Error> {
        crate::tags::read(path, &Custom::default())
    }

    fn write(path: &Path, changes: &Fields) -> Result<(), Error> {
        crate::tags::write(path, changes, &Custom::default())
    }

    fn change(data: &Metadata, edits: Fields) -> Change {
        Change::new(data, edits, Writing::default())
    }

    impl Change {
        fn replace(
            &self,
            path: &Path,
            writer: impl FnOnce(&Path, Opened, &Fields) -> super::super::Result<()>,
        ) -> Result<Metadata, Error> {
            self.prepare_with(path, writer)?.save()
        }
    }

    fn title(data: &Metadata) -> Change {
        change(data, Fields::from([(Title, vec!["Changed".into()])]))
    }

    #[test]
    fn verified_save_through_link() -> Result<(), Failure> {
        for ext in ["mp3", "flac", "ogg", "opus", "wv", "wav", "aiff", "m4a"] {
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
            assert_eq!(saved.fields[&Title], ["Changed"]);
            assert_eq!(saved.fields[&Artist], ["Original"]);
            assert_extra(&open(&path, true)?.tag);
            assert_eq!(payload(ext, &original), payload(ext, &fs::read(&path)?));
            assert_eq!(fs::metadata(&path)?.mode() & 0o777, 0o640);
            assert!(link.is_symlink());
        }
        Ok(())
    }

    #[test]
    fn partial_write_and_wrong_values_never_reach_original() -> Result<(), Failure> {
        for ext in ["mp3", "flac", "ogg", "opus", "wv", "wav", "aiff", "m4a"] {
            let (dir, path) = fixture(ext).unwrap();
            seed(&path).unwrap();
            let original = fs::read(&path)?;
            let change = title(&read(&path)?);
            let error = change
                .replace(&path, |copy, _, _| {
                    fs::write(copy, b"partial")?;
                    Err(io::Error::other("write failed").into())
                })
                .unwrap_err();
            assert!(matches!(error, Error::Io(_)));
            assert_eq!(fs::read(&path)?, original);
            for wrong in [Title, Artist] {
                let error = change
                    .replace(&path, |copy, _, edits| {
                        let mut modified = edits.clone();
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
        use crate::tags::{Field::CatalogNumber, Location};

        let chosen = |keys: &[&str]| {
            let mut custom = Custom::default();
            let keys = keys.iter().map(|&key| key.to_owned()).collect();
            custom.choose(CatalogNumber, Location::Vorbis, Some(keys));
            custom
        };
        let edit = |text: &str| Fields::from([(CatalogNumber, vec![text.to_owned()])]);
        let custom = chosen(&["CATALOGNUMBER", "LABELNO"]);
        let (_dir, path) = fixture("flac").unwrap();
        crate::tags::write(&path, &edit("One"), &custom)?;
        let change = change(&crate::tags::read(&path, &custom)?, edit("New"));

        let original = fs::read(&path)?;
        let missed = change.replace(&path, |copy, _, edits| {
            crate::tags::write(copy, edits, &chosen(&["CATALOGNUMBER"]))
        });
        assert!(matches!(missed, Err(Error::Verification)));
        assert_eq!(fs::read(&path)?, original);

        // Another program changes the key that is not shown.
        crate::tags::write(&path, &edit("Two"), &chosen(&["LABELNO"]))?;
        let external = fs::read(&path)?;
        let data = crate::tags::read(&path, &custom)?;
        assert_eq!(data.fields[&CatalogNumber], ["One"]);
        assert!(matches!(change.save(&path), Err(Error::TagsChanged)));
        assert_eq!(fs::read(&path)?, external);

        let saved = super::tests::change(&data, edit("New")).save(&path)?;
        assert_eq!(saved.items.get("LABELNO"), ["New"]);
        Ok(())
    }

    #[test]
    fn a_save_checks_the_other_tags_too() -> Result<(), Failure> {
        use crate::tags::Mode;

        let (_dir, path) = fixture("mp3").unwrap();
        seed(&path).unwrap();
        let edits = || Fields::from([(Title, vec!["Changed".into()])]);
        let mut always = Writing::default();
        always.set_mode(TagKind::Id3v1, Mode::Always);
        let added = Change::new(&read(&path)?, edits(), always).save(&path)?;
        assert_eq!(added.others[&TagKind::Id3v1].get("Title"), ["Changed"]);

        let original = fs::read(&path)?;
        let data = read(&path)?;
        let edits = || Fields::from([(Title, vec!["Again".into()])]);
        // One was to be written and is not, and one was to be left alone and is not.
        let change = Change::new(&data, edits(), always);
        let missed = change.replace(&path, |copy, _, edits| write(copy, edits));
        assert!(matches!(missed, Err(Error::Verification)));
        let untouched = Change::new(&data, edits(), Writing::default());
        let touched = untouched.replace(&path, |copy, mut opened, edits| {
            opened.save(copy, edits, &Custom::default())?;
            opened.save_others(copy, &change.others)
        });
        assert!(matches!(touched, Err(Error::Verification)));
        assert_eq!(fs::read(&path)?, original);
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
        let result = change.replace(&path, |copy, _, edits| {
            write(copy, edits)?;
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

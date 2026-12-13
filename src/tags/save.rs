//! Verified, per-file replacement for background saves and their inverses.

use std::{
    error::Error,
    fs::{self, File},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
};

use rustix::{
    fs::{XattrFlags, fgetxattr, fgetxattr_query, fremovexattr, fsetxattr},
    io::Errno,
};
use tempfile::NamedTempFile;

use super::{Fields, Metadata, TagKind, open, read, write};

/// One file's edits and the selected tag as seen by the editor.
#[derive(Debug)]
pub struct Change {
    tag: TagKind,
    original: Fields,
    edits: Fields,
    file_id: (u64, u64),
}

type Failure = Box<dyn Error + Send + Sync>;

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

fn permissions(source: &File, copy: &File, stat: &fs::Metadata) -> io::Result<()> {
    if let Some(bytes) = acl(source)? {
        fsetxattr(copy, ACL, &bytes, XattrFlags::empty())?;
    } else if acl(copy)?.is_some() {
        fremovexattr(copy, ACL)?;
    }
    copy.set_permissions(stat.permissions())
}

impl Change {
    /// Capture the baseline so an intervening tag change cannot be silently overwritten.
    #[must_use]
    pub fn new(data: &Metadata, edits: Fields) -> Self {
        Self {
            tag: data.tag,
            original: data.fields.clone(),
            edits,
            file_id: data.file_id,
        }
    }

    /// Identify edits through different names for the same file.
    #[must_use]
    pub fn file_id(&self) -> (u64, u64) {
        self.file_id
    }

    /// Whether to warn about ID3 frame conversion before starting the batch.
    #[must_use]
    pub fn is_id3(&self) -> bool {
        matches!(
            self.tag,
            TagKind::Id3v22 | TagKind::Id3v23 | TagKind::Id3v24
        )
    }

    /// Replace the resolved target and return its verified metadata and inverse edit.
    ///
    /// # Errors
    /// Fails before replacement on I/O errors, conflicting or unsupported edits,
    /// or if the copy does not read back exactly as expected.
    pub fn save(&self, path: &Path) -> Result<(Metadata, Self), Failure> {
        self.replace(path, write)
    }

    fn replace(
        &self,
        path: &Path,
        writer: impl FnOnce(&Path, &Fields) -> super::Result<()>,
    ) -> Result<(Metadata, Self), Failure> {
        let target = path.canonicalize()?;
        let mut source = File::options().read(true).write(true).open(&target)?;
        let stat = source.metadata()?;
        if (stat.dev(), stat.ino()) != self.file_id {
            return Err("File replaced or link retargeted. Reopen the folder".into());
        }
        if !stat.is_file() || stat.nlink() != 1 || stat.mode() & 0o7000 != 0 {
            return Err("Expected a regular file without hard links or special mode bits".into());
        }
        let mut copy = NamedTempFile::new_in(target.parent().ok_or("Missing parent")?)?;
        let temp = copy.as_file().metadata()?;
        if stat.uid() != temp.uid() || stat.gid() != temp.gid() {
            return Err("Replacement would change file owner or group".into());
        }
        if io::copy(&mut source, &mut copy)? != stat.len() {
            return Err("File size changed during copy".into());
        }
        let before = read(copy.path())?;
        if before.fields != self.original || before.tag != self.tag {
            return Err("Tags changed on disk. Reopen the folder before editing".into());
        }

        let mut expected = before.fields;
        let mut previous = Fields::new();
        for (&field, values) in &self.edits {
            previous.insert(field, expected.remove(&field).unwrap_or_default());
            if !values.is_empty() {
                expected.insert(field, values.clone());
            }
        }
        writer(copy.path(), &self.edits)?;
        let after = read(copy.path())?;
        if after.format != before.format || after.fields != expected {
            return Err(
                "Verification failed. The saved fields differ from the requested values".into(),
            );
        }
        // Some values can be read but cannot be written (for example a malformed date).
        open(copy.path(), true)?
            .3
            .apply(&previous)
            .map_err(|error| format!("Cannot restore original values: {error}"))?;
        let inverse = Self::new(&after, previous);

        permissions(&source, copy.as_file(), &stat)?;
        copy.as_file().sync_all()?;
        let current = fs::symlink_metadata(&target)?;
        if path.canonicalize()? != target
            || current.dev() != stat.dev()
            || current.ino() != stat.ino()
            || current.ctime() != stat.ctime()
            || current.ctime_nsec() != stat.ctime_nsec()
        {
            return Err("File changed during save".into());
        }
        copy.persist(target).map_err(|error| error.error)?;
        Ok((after, inverse))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::{
        Field::{Artist, Title},
        tests::{assert_extra, fixture, payload, seed},
    };
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn title(data: &Metadata) -> Change {
        Change::new(data, Fields::from([(Title, vec!["Changed".into()])]))
    }

    #[test]
    fn verified_save_and_undo_through_link() -> Result<(), Failure> {
        for ext in ["mp3", "flac", "ogg", "opus", "wv", "wav", "aiff", "m4a"] {
            let (dir, path) = fixture(ext).unwrap();
            seed(&path).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
            let link = dir.path().join("link");
            symlink(path.file_name().unwrap(), &link)?;
            let original = fs::read(&path)?;
            let initial = read(&path)?;
            let change = title(&initial);
            let (_, undo) = change.save(&link)?;
            let saved = read(&path)?;
            assert_eq!(saved.fields[&Title], ["Changed"]);
            assert_eq!(saved.fields[&Artist], ["Original"]);
            assert_extra(&open(&path, true)?.3);
            assert_eq!(payload(ext, &original), payload(ext, &fs::read(&path)?));
            assert_eq!(fs::metadata(&path)?.mode() & 0o777, 0o640);
            assert!(link.is_symlink());
            undo.save(&link)?;
            assert_eq!(read(&path)?.fields, initial.fields);
            assert_extra(&open(&path, true)?.3);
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
                .replace(&path, |copy, _| {
                    fs::write(copy, b"partial")?;
                    Err(io::Error::other("write failed").into())
                })
                .unwrap_err();
            assert!(error.to_string().contains("write failed"));
            assert_eq!(fs::read(&path)?, original);
            for wrong in [Title, Artist] {
                let error = change
                    .replace(&path, |copy, edits| {
                        let mut modified = edits.clone();
                        modified.insert(wrong, vec!["Unexpected".into()]);
                        write(copy, &modified)
                    })
                    .unwrap_err();
                assert!(error.to_string().contains("Verification failed"), "{error}");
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
        assert!(change.save(&link).is_err());
        assert_eq!(fs::read(path)?, fs::read(other)?);
        Ok(())
    }

    #[test]
    fn stale_undo_keeps_external_changes() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac").unwrap();
        let (_, undo) = title(&read(&path)?).save(&path)?;
        write(&path, &Fields::from([(Artist, vec!["External".into()])]))?;
        let original = fs::read(&path)?;
        assert!(undo.save(&path).is_err());
        assert_eq!(fs::read(&path)?, original);
        Ok(())
    }

    #[test]
    #[ignore = "requires setfacl and storage with POSIX ACL support"]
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
        let (_, undo) = title(&read(&path)?).save(&path)?;
        assert_eq!(acl(&File::open(&path)?)?, initial);
        undo.save(&path)?;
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

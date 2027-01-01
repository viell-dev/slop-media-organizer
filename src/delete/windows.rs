//! What deleting needs of Windows.

use std::{
    fs, io,
    os::windows::fs::FileTypeExt,
    path::{Component, Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_INVALID_NAME, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
            WIN32_ERROR,
        },
        Storage::FileSystem::{
            GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
        },
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        System::WindowsProgramming::DRIVE_FIXED,
        UI::Shell::{
            BHID_Transfer, COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_PATH_NOT_FOUND_SRC,
            COPYENGINE_E_RECYCLE_BIN_NOT_FOUND, COPYENGINE_E_RECYCLE_FORCE_NUKE,
            COPYENGINE_E_RECYCLE_PATH_TOO_LONG, COPYENGINE_E_RECYCLE_SIZE_TOO_BIG,
            COPYENGINE_E_SHARING_VIOLATION_DEST, COPYENGINE_E_SHARING_VIOLATION_SRC,
            FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
            REST_BITBUCKNUKEONDELETE, SHCreateItemFromParsingName, SHGetKnownFolderItem,
            SHQUERYRBINFO, SHQueryRecycleBinW, SHRestricted, TSF_NORMAL,
        },
    },
    core::{Error, HSTRING, PCWSTR, Result as Outcome, w},
};

use crate::{apartment::Apartment, tr, tr_mark, translation};

const NO_BIN: &str = tr_mark!(
    // Translators: “Its” refers to the file or folder to be deleted.
    "Its drive has no Recycle Bin"
);

/// Whether something can be moved to the Recycle Bin, unless it is too large for that. Not every drive
/// has one.
#[expect(unsafe_code, reason = "the crate has no safe way")]
pub(super) fn has_trash(path: &Path) -> bool {
    let path = near(path);
    // SAFETY: This has no conditions.
    if unsafe { SHRestricted(REST_BITBUCKNUKEONDELETE) } != 0 {
        return false;
    }
    match drive(&path) {
        Some((_, id)) if is_off(&id) => false,
        Some((DRIVE_FIXED, _)) => true,
        _ => has_bin(&path),
    }
}

/// Return a folder that something is in, or itself, to ask about its drive. Windows only does this for
/// paths that are not too long.
fn near(path: &Path) -> HSTRING {
    let mut folders = path.ancestors();
    let short = folders.find(|folder| folder.as_os_str().len() < 248);
    text(short.unwrap_or(path))
}

/// Whether a drive has a Recycle Bin, also if that is turned off. Windows counts all that is in it for
/// this, which takes a while if that is much.
#[expect(unsafe_code, reason = "the crate has no safe way")]
fn has_bin(path: &HSTRING) -> bool {
    let mut bin = SHQUERYRBINFO {
        cbSize: u32::try_from(size_of::<SHQUERYRBINFO>()).expect("the size fits"),
        ..SHQUERYRBINFO::default()
    };
    // SAFETY: The path outlives the call, and the size is that of the structure.
    unsafe { SHQueryRecycleBinW(path, &raw mut bin) }.is_ok()
}

/// Return the type of the drive that something is on, and the ID of the drive in braces. A network
/// drive has none, and neither has a letter that stands for a folder.
#[expect(unsafe_code, reason = "the crate has no safe way")]
fn drive(path: &HSTRING) -> Option<(u32, String)> {
    let mut root = vec![0; path.len() + 2];
    let mut volume = [0; 64];
    // SAFETY: The path and the root end with a zero and outlive the calls, which get the sizes of what
    // they write to.
    let kind = unsafe {
        GetVolumePathNameW(path, &mut root).ok()?;
        let root = PCWSTR(root.as_ptr());
        GetVolumeNameForVolumeMountPointW(root, &mut volume).ok()?;
        GetDriveTypeW(root)
    };
    // This is `\\?\Volume{…}\`.
    let volume = String::from_utf16_lossy(&volume);
    Some((
        kind,
        volume[volume.find('{')?..=volume.find('}')?].to_owned(),
    ))
}

/// Whether the user has set a drive to delete files at once.
#[expect(unsafe_code, reason = "the crate has no safe way")]
fn is_off(drive: &str) -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    let key = HSTRING::from(format!(r"{key}\{drive}"));
    let (mut off, mut size) = (0_u32, 4);
    // SAFETY: The names end with a zero and outlive the call, which gets the size of the number.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            w!("NukeOnDelete"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut off).cast()),
            Some(&raw mut size),
        )
    };
    read.is_ok() && off != 0
}

/// Move a file, a folder or a link to the Recycle Bin, or leave it where it is.
pub(super) fn trash(path: &Path) -> io::Result<()> {
    // Windows takes a name that ends like this, which another system can give to a file, for the one
    // without the end.
    let is_other = |part| match part {
        Component::Normal(name) => matches!(name.as_encoded_bytes().last(), Some(b'.' | b' ')),
        _ => false,
    };
    if !path.is_absolute() || path.components().any(is_other) {
        return Err(reason(ERROR_INVALID_NAME));
    }
    let _apartment = Apartment::new();
    let moved = recycle(&text(path));
    moved.map(drop).map_err(|error| explain(&error, path))
}

/// Return what the item is in the Recycle Bin.
///
/// `SHFileOperationW`, which `GLib` uses, and `IFileOperation` delete an item permanently if it cannot
/// go there. This is the part of Windows that only moves it.
#[expect(unsafe_code, reason = "the crate has no safe way")]
fn recycle(path: &HSTRING) -> Outcome<IShellItem> {
    // SAFETY: The path outlives the call that takes it.
    unsafe {
        let bin: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let item: IShellItem = SHCreateItemFromParsingName(path, None)?;
        let source: ITransferSource = item.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
        source.RecycleItem(&item, &bin, TSF_NORMAL.0.cast_unsigned())
    }
}

/// The path as the Explorer's part of Windows takes it, which only knows backslashes.
fn text(path: &Path) -> HSTRING {
    HSTRING::from(path.components().collect::<PathBuf>().as_path())
}

/// Windows has no texts for the errors of the Explorer's part.
fn explain(error: &Error, path: &Path) -> io::Error {
    match error.code() {
        COPYENGINE_E_RECYCLE_SIZE_TOO_BIG => {
            io::Error::other(tr!(
                // Translators: The drive and path are those of the file or folder to be deleted.
                "It is too large for the Recycle Bin of its drive"
            ))
        }
        COPYENGINE_E_RECYCLE_PATH_TOO_LONG => {
            io::Error::other(tr!(
                // Translators: The drive and path are those of the file or folder to be deleted.
                "Its path is too long for the Recycle Bin"
            ))
        }
        COPYENGINE_E_RECYCLE_FORCE_NUKE => {
            io::Error::other(tr!(
                // Translators: The drive and path are those of the file or folder to be deleted.
                "The Recycle Bin of its drive is turned off"
            ))
        }
        COPYENGINE_E_RECYCLE_BIN_NOT_FOUND => io::Error::other(translation::find(NO_BIN)),
        COPYENGINE_E_SHARING_VIOLATION_SRC | COPYENGINE_E_SHARING_VIOLATION_DEST => {
            reason(ERROR_SHARING_VIOLATION)
        }
        COPYENGINE_E_ACCESS_DENIED_SRC => reason(ERROR_ACCESS_DENIED),
        COPYENGINE_E_PATH_NOT_FOUND_SRC => reason(ERROR_PATH_NOT_FOUND),
        _ => match WIN32_ERROR::from_error(error) {
            Some(error) => reason(error),
            // A removable drive fails without saying why.
            None if !has_bin(&near(path)) => io::Error::other(translation::find(NO_BIN)),
            None => io::Error::other(error.to_string()),
        },
    }
}

fn reason(error: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(error.0.cast_signed())
}

/// Delete a file, or a link to one.
pub(super) fn remove_file(path: &Path) -> io::Result<()> {
    remove(path, |path| fs::remove_file(path))
}

/// Delete an empty folder, but not a link that has taken its place.
pub(crate) fn remove_folder(path: &Path) -> io::Result<()> {
    // Windows would delete the link.
    if fs::symlink_metadata(path)?.is_symlink() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    remove(path, |path| fs::remove_dir(path))
}

/// Delete a symbolic link or a junction, but not what it leads to.
pub(super) fn remove_link(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.file_type().is_symlink_dir() {
        remove(path, |path| fs::remove_dir(path))
    } else {
        remove_file(path)
    }
}

/// Delete something with `delete`, also if it is read-only.
///
/// Windows refuses that for a folder, and a network drive for a file as well. For a folder, it protects
/// nothing: Explorer makes each one with an icon of its own read-only, and deletes it like any other.
/// What stays gets that back.
fn remove(path: &Path, delete: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    let refused = match delete(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => error,
        result => return result,
    };
    let known = fs::symlink_metadata(path)?.permissions();
    if !known.readonly() {
        return Err(refused);
    }
    let mut changed = known.clone();
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "it is only so on Linux"
    )]
    changed.set_readonly(false);
    fs::set_permissions(path, changed).map_err(|_| refused)?;
    delete(path).inspect_err(|_| {
        let _ = fs::set_permissions(path, known);
    })
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::SIGDN_FILESYSPATH};

    use super::*;
    use crate::testing::{set_read_only, shared};

    /// Move something to the Recycle Bin and return where it is in there. The Recycle Bin belongs to
    /// the user, so the test takes it out again.
    #[expect(unsafe_code, reason = "the crate has no safe way")]
    fn recycled(path: &Path) -> PathBuf {
        let _apartment = Apartment::new();
        let item = recycle(&text(path)).unwrap();
        // SAFETY: The name is copied before it is freed, and is not used after that.
        unsafe {
            let name = item.GetDisplayName(SIGDN_FILESYSPATH).unwrap();
            let place = PathBuf::from(name.to_string().unwrap());
            CoTaskMemFree(Some(name.0.cast()));
            place
        }
    }

    /// Delete something in the Recycle Bin, with the file that says where it was before.
    fn take_out(place: &Path) {
        let name = place.file_name().unwrap().to_str().unwrap();
        fs::remove_file(place.with_file_name(name.replacen("$R", "$I", 1))).unwrap();
        if place.is_dir() {
            fs::remove_dir_all(place).unwrap();
        } else {
            fs::remove_file(place).unwrap();
        }
    }

    #[test]
    fn the_recycle_bin_has_what_was_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("1, 日本 & %41.flac");
        fs::write(&file, "one").unwrap();
        let kept = dir.path().join("Kept");
        fs::create_dir(&kept).unwrap();
        fs::write(kept.join("2.flac"), "two").unwrap();
        let album = dir.path().join("Album");
        fs::create_dir(&album).unwrap();
        fs::write(album.join("3.flac"), "three").unwrap();
        let junction = Command::new("cmd")
            .args(["/c", "mklink", "/j"])
            .args([album.join("Junction"), kept.clone()])
            .output();
        assert!(junction.unwrap().status.success());
        // As one with an icon of its own is.
        set_read_only(&album).unwrap();

        assert!(has_trash(&file) && has_trash(&album));
        let place = recycled(&file);
        assert!(!file.exists());
        assert_eq!(fs::read_to_string(&place).unwrap(), "one");
        take_out(&place);
        let place = recycled(&album);
        assert!(!album.exists());
        assert_eq!(fs::read_to_string(place.join("3.flac")).unwrap(), "three");
        remove_link(&place.join("Junction")).unwrap();
        take_out(&place);
        assert!(kept.join("2.flac").exists(), "only the junction went");
        let folder = dir.path().join("d".repeat(200));
        fs::create_dir(&folder).unwrap();
        let long = folder.join("4".repeat(100));
        fs::write(&long, "four").unwrap();
        assert!(has_trash(&long));
        let place = recycled(&long);
        assert!(!long.exists());
        assert_eq!(fs::read_to_string(&place).unwrap(), "four");
        take_out(&place);
        let gone = trash(&file).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn what_cannot_be_recycled_stays() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("1.flac");
        fs::write(&file, "one").unwrap();
        // A network drive has no Recycle Bin.
        if let Some(shared) = shared(&file) {
            assert!(!has_trash(&shared));
            let error = trash(&shared).unwrap_err();
            assert_eq!(error.to_string(), NO_BIN);
        }
        // Windows takes this for the file without the dot.
        let dot = fs::canonicalize(dir.path()).unwrap().join("1.flac.");
        fs::write(&dot, "dot").unwrap();
        trash(&dir.path().join("1.flac.")).unwrap_err();
        assert!(file.exists() && dot.exists());
        fs::remove_file(dot).unwrap();
        let open = fs::OpenOptions::new();
        let open = std::os::windows::fs::OpenOptionsExt::share_mode(&mut open.clone(), 0)
            .read(true)
            .open(&file);
        let error = trash(&file).unwrap_err();
        assert!(crate::issues::is_in_use(&error), "{error}");
        drop(open);
        assert_eq!(fs::read_to_string(&file).unwrap(), "one");
    }
}

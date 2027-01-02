//! Finding songs and videos under a folder.

use std::{
    cmp::Reverse,
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{
    disc,
    natural::Natural,
    paths,
    stat::listing::{self, Drive, Entry, list},
    subtracks::{Beside, SheetStamp, is_sheet},
    tags::{Container, Version, is_cd, is_unclear, is_video, unlisted_on_cd},
};

/// File name extensions, in lower case, of songs. Those of videos are in [`Container`]. An `.mp4`
/// file can be either.
pub const EXTENSIONS: &[&str] = &[
    "aac", "aif", "aifc", "aiff", "ape", "bw64", "dff", "dsf", "flac", "m4a", "m4b", "mka", "mp+",
    "mp2", "mp3", "mp4", "mpc", "mpp", "oga", "ogg", "opus", "rf64", "spx", "tak", "tta", "wav",
    "wma", "wv",
];

/// The songs and videos found under a folder.
#[derive(Debug, Default)]
pub struct Scan {
    /// The files relative to the scanned folder.
    pub files: Vec<PathBuf>,
    /// Folders and entries that could not be read, relative to the scanned folder.
    pub errors: Vec<(PathBuf, io::Error)>,
}

impl Scan {
    /// Put the files in natural order of their folders and then of their names, and the errors in
    /// that of their paths.
    pub fn sort(&mut self) {
        self.files.sort_by_cached_key(|path| file_key(path));
        self.errors.sort_by_cached_key(|(path, _)| path_key(path));
    }
}

/// List the songs and videos in a folder, and in its subfolders when `subfolders` is true, by their
/// folder and then by their name.
///
/// Files are recognized by their extension, in any case. `.ts` is also one for source code, and `.iso`
/// for anything that a disc can have, so what such a file has decides. `AppleDouble` files and the
/// folders that a system or a network drive keeps for itself, such as for deleted files, are skipped.
/// Symbolic links to files are listed, but links to folders are not followed, which keeps the scan
/// finite. A music CD is only listed by itself, as its songs are other ones with the next CD.
/// Unreadable subfolders and entries are reported in [`Scan::errors`] while the scan continues.
///
/// Of a disc, only the [index](disc::folder) is listed. That belongs to the folder that the disc goes
/// by, so it is also found there without subfolders.
///
/// # Errors
///
/// Returns an error if the folder itself cannot be read.
pub fn scan(root: &Path, subfolders: bool) -> io::Result<Scan> {
    // Nothing cancels this scan, so it always has a result.
    let scan = collect(root, subfolders, &[], || false)?;
    let mut scan = scan.unwrap_or_default();
    scan.sort();
    Ok(scan)
}

/// List files as [`scan`] does but in no particular order, until `stop` is set. A cancelled
/// scan returns `None`, after the folder it was reading.
///
/// The subfolders in `skip`, given relative to `root`, are not entered. A scan of a whole file
/// system uses it to pass by places that hold no user files.
///
/// # Errors
///
/// Returns an error if the folder itself cannot be read.
pub fn scan_until(
    root: &Path,
    subfolders: bool,
    skip: &[&Path],
    stop: &AtomicBool,
) -> io::Result<Option<Scan>> {
    collect(root, subfolders, skip, || stop.load(Ordering::Relaxed))
}

fn collect(
    root: &Path,
    subfolders: bool,
    skip: &[&Path],
    stopped: impl FnMut() -> bool,
) -> io::Result<Option<Scan>> {
    let mut files = unlisted_on_cd(root);
    let is_cd = !files.is_empty();
    let found = walk(
        root,
        subfolders,
        skip,
        |_| None,
        |_| false,
        stopped,
        |file| files.push(file.path),
    );
    let errors = match found {
        // It can have songs beside files of a kind that Windows does not know.
        Err(error) if is_cd => Some(vec![(PathBuf::new(), error)]),
        found => found?,
    };
    Ok(errors.map(|errors| Scan { files, errors }))
}

/// Folders and entries that could not be read, relative to the scanned folder.
pub(crate) type Errors = Vec<(PathBuf, io::Error)>;

/// A song or video that [`walk`] finds.
pub(crate) struct Media {
    /// Its path within the folder.
    pub path: PathBuf,
    /// Its version, if the listing tells it.
    pub version: Option<Version>,
    /// The CUE sheet beside it, if there is one.
    pub sheet: Option<SheetStamp>,
}

impl Media {
    /// A disc. The listing does not tell the version of its index.
    fn disc(index: PathBuf) -> Self {
        Self {
            path: index,
            version: None,
            sheet: None,
        }
    }
}

/// Find what [`scan`] finds until `stopped`, which is asked before each folder is read and each file
/// is looked into, says so.
///
/// Each file goes to `take` as soon as its folder was listed. To find out its version right away is
/// much faster on a network share than to do so once all folders were listed. Unfinished copies
/// and their lock files go to `on_copy` instead, which can return the name of a file that it has put
/// back in its place. Folders and the files in them come in natural order, except for discs. Of a file
/// with a name that tells too little, `known` is asked whether it was looked at before and has not
/// changed since. That saves opening it.
pub(crate) fn walk(
    root: &Path,
    subfolders: bool,
    skip: &[&Path],
    on_copy: impl Fn(&Path) -> Option<OsString>,
    known: impl Fn(&Path) -> bool,
    mut stopped: impl FnMut() -> bool,
    mut take: impl FnMut(Media),
) -> io::Result<Option<Errors>> {
    let mut errors = Vec::new();
    if let Some(index) = disc::index_in(root) {
        take(Media::disc(index.into()));
        return Ok(Some(errors));
    }
    let mut pending = vec![(PathBuf::new(), Drive::default())];
    while let Some((folder, drive)) = pending.pop() {
        if stopped() {
            return Ok(None);
        }
        let entries = match list(&root.join(&folder), drive) {
            Ok(entries) => entries,
            Err(error) if folder.as_os_str().is_empty() => return Err(error),
            Err(error) if is_for_recovered(&folder, &error) => continue,
            Err(error) => {
                errors.push((folder, error));
                continue;
            }
        };
        let mut files = Vec::new();
        let mut folders = Vec::new();
        let mut sheets = false;
        for entry in entries {
            let Entry {
                mut name,
                kind,
                mut version,
            } = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    errors.push((folder.clone(), error));
                    continue;
                }
            };
            if matches!(kind, Ok(listing::Kind::File)) && crate::pending::is_ours(&name) {
                let Some(back) = on_copy(&root.join(&folder).join(&name)) else {
                    continue;
                };
                (name, version) = (back, None);
            }
            sheets |= is_sheet(&name);
            let path = folder.join(&name);
            let kind = kind.and_then(|kind| Kind::of(kind, &root.join(&path)));
            let wanted = match &kind {
                Ok(Kind::Disc(_)) | Err(_) => true,
                Ok(Kind::Folder(_)) => {
                    let passed = skip.contains(&path.as_path()) || is_cd(&root.join(&path));
                    subfolders && !is_passed(&name) && !passed
                }
                Ok(Kind::File) => is_media_name(&name),
                Ok(Kind::Other) => false,
            };
            if !wanted {
                continue;
            }
            match kind.and_then(|kind| paths::check(&path).map(|()| kind)) {
                Ok(Kind::Folder(drive)) => folders.push((path, drive)),
                Ok(Kind::Disc(index)) => take(Media::disc(path.join(index))),
                Ok(_) if !is_unclear(&path) || known(&path) => files.push((path, version)),
                Ok(_) if stopped() => return Ok(None),
                Ok(_) => match is_video(&root.join(&path)) {
                    Ok(true) => files.push((path, version)),
                    Ok(false) => {}
                    Err(error) => errors.push((path, error)),
                },
                Err(error) => errors.push((path, error)),
            }
        }
        if files.iter().any(|(path, _)| disc::index(path).is_some()) {
            files.retain(|(path, _)| !disc::is_part(path));
        }
        files.sort_by_cached_key(|(path, _)| path.file_name().map(name_key));
        for (path, version) in files {
            // Few folders have any, so the others need no look at each file.
            let sheet = sheets.then(|| Beside::stamp(&root.join(&path))).flatten();
            take(Media {
                path,
                version,
                sheet,
            });
        }
        // The last one is the next.
        folders.sort_by_cached_key(|(path, _)| Reverse(path.file_name().map(name_key)));
        pending.append(&mut folders);
    }
    Ok(Some(errors))
}

enum Kind {
    File,
    Folder(Drive),
    /// A folder with a disc that has this index.
    Disc(OsString),
    Other,
}

impl Kind {
    /// What the scan takes an entry for that was listed as `kind`.
    fn of(kind: listing::Kind, path: &Path) -> io::Result<Self> {
        Ok(match kind {
            // Links to folders are never followed, so only links named like songs or videos need
            // resolving. Such a link counts as what it points to, if that is a file.
            listing::Kind::Link
                if path.file_name().is_some_and(is_media_name) && fs::metadata(path)?.is_file() =>
            {
                Self::File
            }
            listing::Kind::File => Self::File,
            listing::Kind::Folder(drive) => {
                disc::index_in(path).map_or(Self::Folder(drive), Self::Disc)
            }
            listing::Kind::Link | listing::Kind::Other => Self::Other,
        })
    }
}

/// Whether a file is named like a song or a video.
fn is_media_name(name: &OsStr) -> bool {
    let song = |known: &&str| has_extension(name, known);
    !name.as_encoded_bytes().starts_with(b"._")
        && (EXTENSIONS.iter().any(song) || Container::named(Path::new(name)).is_some())
}

/// Whether a scan lists a file, without regard to what is beside it. One that cannot be looked at
/// counts, as it can be one of the library.
#[must_use]
pub fn is_media(path: &Path) -> bool {
    path.file_name().is_some_and(is_media_name)
        && (!is_unclear(path) || is_video(path).unwrap_or(true))
}

/// Whether a folder has this name because a system or a network drive keeps deleted files, older
/// versions of files or its own data there.
pub(crate) fn is_trash(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    let windows = ["$RECYCLE.BIN", "System Volume Information"];
    let shares = [
        // Synology
        "#recycle",
        "#snapshot",
        // QNAP
        "@Recycle",
        "@Recently-Snapshot",
        // Samba, unless its settings have another name
        ".recycle",
    ];
    bytes == b".Trash"
        || bytes.starts_with(b".Trash-")
        || windows.iter().any(|known| name.eq_ignore_ascii_case(known))
        || shares.iter().any(|known| name == *known)
}

/// Whether a scan passes a folder with this name by.
///
/// In `@eaDir`, a Synology drive keeps thumbnails of the files beside it, and smaller copies of videos.
/// That is no trash: it goes along when the files are moved.
fn is_passed(name: &OsStr) -> bool {
    is_trash(name) || name == "@eaDir"
}

/// Whether this is the folder at the top of a Linux drive for what a repair of the drive finds, which
/// only the administrator can read. An album can have the same name.
fn is_for_recovered(folder: &Path, error: &io::Error) -> bool {
    folder.ends_with("lost+found") && error.kind() == io::ErrorKind::PermissionDenied
}

fn has_extension(name: &OsStr, extension: &str) -> bool {
    let found = Path::new(name).extension();
    found.is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

/// Return a key that sorts paths folder by folder in natural order.
pub(crate) fn path_key(path: &Path) -> Vec<Natural<String>> {
    path.iter().map(name_key).collect()
}

/// Return a key that sorts files by their folder and then by their name, in natural order. The files
/// of a folder stay together, before those of its subfolders.
pub(crate) fn file_key(path: &Path) -> (Vec<Natural<String>>, Option<Natural<String>>) {
    let folder = path.parent().map_or_else(Vec::new, path_key);
    (folder, path.file_name().map(name_key))
}

fn name_key(name: &OsStr) -> Natural<String> {
    Natural(name.to_string_lossy().into_owned())
}

//! What is in the folders that files leave and in those that they go to.

use std::{
    collections::HashMap,
    ffi::OsString,
    fs, io,
    io::Read as _,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use super::lists::is_playlist;
use crate::{
    disc,
    folder::{is_media, is_trash},
    issues::access_reason,
    paths, pending,
    stat::Stat,
    subtracks::{LARGEST, is_sheet},
    tags::save::is_replaced,
    tr, tr_mark,
};

/// The most files that a folder without songs can have to go along with the songs beside it. More
/// than that belong to something else.
const MANY: usize = 5000;

/// The most files and folders that a disc can have to be renamed. A Blu-ray disc has some thousand.
const MOST_OF_DISC: usize = 20_000;

/// What a folder has.
#[derive(Debug)]
pub(super) enum Listing {
    Found(Vec<Item>),
    /// There is nothing with this name.
    Absent,
    /// It cannot be listed, for this reason.
    Failed(String),
}

#[derive(Debug)]
pub(super) struct Item {
    pub name: OsString,
    pub kind: Kind,
    /// Whether it is a link that starts from its own folder, and is lost in another one.
    pub tied: bool,
}

#[derive(Debug)]
pub(super) enum Kind {
    /// An audio file.
    Song,
    /// A CUE sheet or playlist. Only read it if it can take part in the rename.
    List(OnceLock<Option<Vec<u8>>>),
    /// Any other file.
    Other,
    Folder,
    /// A file or folder that a disc consists of, and that stays with it.
    Disc,
    /// Something that belongs to the drive or the system.
    Foreign,
}

impl Item {
    /// Playlists take part beside the songs and around the discs of one album.
    /// CUE sheets can also go along with other files in a subfolder.
    pub(super) fn list(&self, folder: &Path, playlists: bool) -> Option<Vec<u8>> {
        let Kind::List(content) = &self.kind else {
            return None;
        };
        if !playlists && !is_sheet(&self.name) {
            return None;
        }
        content
            .get_or_init(|| {
                let file = fs::File::open(folder.join(&self.name)).ok()?;
                let mut bytes = Vec::new();
                let size = file.take(LARGEST + 1).read_to_end(&mut bytes).ok()?;
                (size as u64 <= LARGEST).then_some(bytes)
            })
            .clone()
    }
}

/// What a folder beside songs has.
#[derive(Debug)]
pub(super) enum Within {
    /// No songs, but these files, given by their paths in it, in these folders of its own.
    Files(Vec<PathBuf>, Vec<PathBuf>),
    /// Songs of its own, or a disc.
    Songs,
    /// Nobody knows, for this reason.
    Unknown(&'static str),
}

/// Folders that were looked at, each only once.
#[derive(Debug, Default)]
pub(super) struct Folders(HashMap<PathBuf, Listing>);

impl Folders {
    pub(super) fn get(&mut self, folder: &Path) -> &Listing {
        let known = self.0.entry(folder.to_owned());
        known.or_insert_with(|| match list(folder) {
            Ok(items) => Listing::Found(items),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Listing::Absent,
            Err(error) => Listing::Failed(access_reason(&error)),
        })
    }

    /// The items of a folder, none if it cannot be listed.
    pub(super) fn items(&mut self, folder: &Path) -> &[Item] {
        match self.get(folder) {
            Listing::Found(items) => items,
            Listing::Absent | Listing::Failed(_) => &[],
        }
    }

    /// Where a file that a sheet names is, without regard to capitals. If it is not to be the `same`
    /// one, that is the only song with this name and another extension.
    pub(super) fn find(&mut self, path: &Path, same: bool) -> Option<PathBuf> {
        let wanted = Path::new(path.file_name()?);
        let folder = path.parent()?;
        let low = |name: &Path| name.to_string_lossy().to_lowercase();
        let items = self.items(folder).iter();
        let found = if same {
            let files = items.filter(|item| !matches!(item.kind, Kind::Folder | Kind::Foreign));
            let names = files.map(|item| Path::new(&item.name));
            let alike = names.filter(|name| low(name) == low(wanted));
            alike.min_by_key(|name| *name != wanted)
        } else {
            let stem = low(&wanted.with_extension(""));
            let songs = items.filter(|item| matches!(item.kind, Kind::Song));
            let names = songs.map(|item| Path::new(&item.name));
            let mut alike = names.filter(|name| low(&name.with_extension("")) == stem);
            // With several, nobody knows which one it is.
            alike.next().filter(|_| alike.next().is_none())
        };
        // The sheet can also have other capitals for the folder.
        Some(paths::spelled(&folder.join(found?)))
    }

    /// Look through a folder beside songs until there is one in it as well.
    pub(super) fn within(&mut self, folder: &Path) -> Within {
        let mut files = Vec::new();
        let mut folders = Vec::new();
        let mut pending = vec![PathBuf::new()];
        while let Some(inner) = pending.pop() {
            let Listing::Found(items) = self.get(&folder.join(&inner)) else {
                return Within::Unknown(tr_mark!(
                    // Translators: In “{names} stay in {place}, as …”. “it” is a folder.
                    "it has a folder that cannot be read"
                ));
            };
            for item in items {
                let path = inner.join(&item.name);
                match item.kind {
                    Kind::Song | Kind::Disc => return Within::Songs,
                    Kind::Folder => {
                        folders.push(path.clone());
                        pending.push(path);
                    }
                    Kind::Foreign => {
                        return Within::Unknown(tr_mark!(
                            // Translators: In “{names} stay in {place}, as …”. “it” is a folder.
                            "a part of it is another drive"
                        ));
                    }
                    Kind::List(_) | Kind::Other if item.tied => {
                        return Within::Unknown(tr_mark!(
                            // Translators: In “{names} stay in {place}, as …”. “it” is a folder.
                            "it has a link to another file"
                        ));
                    }
                    Kind::List(_) | Kind::Other => files.push(path),
                }
            }
            if files.len() + pending.len() > MANY {
                return Within::Unknown(tr_mark!(
                    // Translators: In “{names} stay in {place}, as …”. “it” is a folder.
                    "it has very many files"
                ));
            }
        }
        files.sort_unstable();
        Within::Files(files, folders)
    }
}

fn list(folder: &Path) -> io::Result<Vec<Item>> {
    let mut device = None;
    let disc = disc::around(folder).is_some();
    let mut items = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let (name, path) = (entry.file_name(), entry.path());
        // It goes by itself, and Windows does not rename it until then.
        if is_replaced(&name) || pending::is_ours(&name) {
            continue;
        }
        let kind = entry.file_type()?;
        let mut tied = false;
        let mut file = kind.is_file();
        if kind.is_symlink() {
            tied = fs::read_link(&path)?.is_relative();
            file = fs::metadata(&path).is_ok_and(|target| target.is_file());
        }
        let kind = if disc || disc::directly_around(&path).is_some() {
            Kind::Disc
        } else if kind.is_dir() {
            let own = match device {
                Some(device) => device,
                None => *device.insert(Stat::at(folder)?.id.0),
            };
            let here = Stat::at(&path).is_ok_and(|inner| inner.id.0 == own);
            if here && !is_trash(&name) {
                Kind::Folder
            } else {
                Kind::Foreign
            }
        } else if file && is_media(&path) {
            Kind::Song
        } else if file && is_sheet(&name) || kind.is_file() && is_playlist(&path) {
            Kind::List(OnceLock::new())
        } else {
            Kind::Other
        };
        items.push(Item { name, kind, tied });
    }
    items.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

/// What the folder of a disc has, by paths within it. All of it is the disc for a rename.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Inside {
    /// The numbers of the folder on its drive. Another folder that gets its path has other ones.
    pub id: (u64, u64),
    /// The path of the folder without links. The folder is not the same place any more if a link
    /// leads to it where it was.
    pub real: PathBuf,
    /// The index, which the library lists the disc by.
    pub index: PathBuf,
    /// The other files.
    pub files: Vec<PathBuf>,
    /// The folders, each before those in it.
    pub folders: Vec<PathBuf>,
}

impl Inside {
    /// How much the longest path in the disc adds to that of its folder, in bytes.
    pub(super) fn longest(&self) -> usize {
        let paths = self.files.iter().chain(&self.folders).chain([&self.index]);
        let longest = paths.map(|path| path.as_os_str().len()).max();
        // A separator comes before it.
        longest.unwrap_or_default() + 1
    }
}

/// Look through the folder of a disc, given its index.
///
/// A scan of the library lists the disc by its index and leaves out its videos: the folder that has
/// the index, or the parts of a DVD beside an index without such a folder. Any other audio or video
/// file is a row of the library by itself, also in a folder such as `AUDIO_TS`.
///
/// # Errors
/// Returns why the folder cannot be renamed as the disc: it has more than the disc, or something
/// that cannot go along.
pub(super) fn inside(folder: &Path, index: &Path) -> Result<Inside, String> {
    let unread = tr!(
        // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
        "a folder in it cannot be read"
    );
    let own = index.strip_prefix(folder).map_err(|_| unread)?;
    // The folder with the videos, if the disc has one.
    let videos = own.parent().filter(|inner| !inner.as_os_str().is_empty());
    let id = Stat::at(folder).map_err(|_| unread)?.id;
    let device = id.0;
    let mut inside = Inside {
        id,
        real: fs::canonicalize(folder).map_err(|_| unread)?,
        index: own.to_owned(),
        ..Inside::default()
    };
    // Each folder with whether it has the videos of the disc, which are no files of the library.
    let mut pending = vec![(PathBuf::new(), false)];
    while let Some((within, part)) = pending.pop() {
        // The parts of a DVD without a folder for them are beside its index.
        let loose = videos.is_none() && within.as_os_str().is_empty();
        for entry in fs::read_dir(folder.join(&within)).map_err(|_| unread)? {
            let entry = entry.map_err(|_| unread)?;
            let kind = entry.file_type().map_err(|_| unread)?;
            let (name, full) = (entry.file_name(), entry.path());
            let path = within.join(&name);
            if kind.is_dir() {
                let part = part || videos == Some(&path);
                let here = Stat::at(&full).is_ok_and(|inner| inner.id.0 == device);
                if !here || is_trash(&name) {
                    return Err(tr!(
                        // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
                        "a part of it is another drive"
                    )
                    .to_owned());
                }
                if !part && disc::index_in(&full).is_some() {
                    return Err(tr!(
                        // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
                        "its folder has another disc in it"
                    )
                    .to_owned());
                }
                inside.folders.push(path.clone());
                pending.push((path, part));
            } else if kind.is_symlink() {
                return Err(tr!(
                    // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
                    "it has a link in it"
                )
                .to_owned());
            } else if !kind.is_file() {
                return Err(tr!(
                    // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
                    "it has something in it that is neither a file nor a folder"
                )
                .to_owned());
            } else if pending::is_ours(&name) {
                return Err(tr!(
                    // Translators: In “The disc {name} stays as it is, as …”. “its” refers to the disc.
                    "its folder contains {path} from an unfinished copy",
                    path = path.display()
                ));
            } else if path == own {
                // That is the disc.
            } else if !part && disc::index(&full).is_some() {
                return Err(tr!(
                    // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
                    "its folder has another disc in it"
                )
                .to_owned());
            } else if !part && is_media(&full) && !(loose && disc::is_part(&full)) {
                return Err(tr!(
                    // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
                    "its folder also has other audio or video files"
                )
                .to_owned());
            } else {
                inside.files.push(path);
            }
        }
        if inside.files.len() + inside.folders.len() > MOST_OF_DISC {
            return Err(tr!(
                // Translators: In “The disc {name} stays as it is, as …”. “it” is the disc.
                "it has very many files"
            )
            .to_owned());
        }
    }
    inside.files.sort_unstable();
    inside.folders.sort_unstable();
    Ok(inside)
}

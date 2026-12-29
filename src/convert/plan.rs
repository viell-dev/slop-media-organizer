//! What is going to become of the files: their new names, and what there is to know before.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

use super::{
    FOLDER, Sound, Target,
    sound::MP3_CHANNELS,
    work::{ToDo, Work},
};
use crate::{
    issues::access_reason,
    paths,
    rename::{LONGEST_PATH, Song, can_change, existing, key, left, longest_name},
    stat::Stat,
    tags::Custom,
};

/// How many files are read at once.
const READERS: usize = 8;

/// Where the new files go.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Place {
    /// Each beside the one that it is made from.
    #[default]
    Beside,
    /// Into the folder [`FOLDER`] at the top of the library folder, in the same folders as there.
    Converted,
    /// Into this folder, in the folders that they are in now as far as these differ.
    Folder(PathBuf),
}

/// A file with what it sounds like, or why that is not known.
#[derive(Debug)]
struct Heard {
    song: Song,
    sound: Result<Sound, String>,
}

/// The files to convert, once they are read.
#[derive(Debug)]
pub struct Selection {
    files: Vec<Heard>,
    custom: Custom,
    /// The library folders.
    libraries: Vec<PathBuf>,
}

/// What becomes of a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fate {
    /// The new file gets this path.
    Convert(PathBuf),
    /// It is left out for this reason, a sentence without a full stop.
    LeftOut(String),
}

/// A file with what becomes of it.
#[derive(Clone, Debug)]
pub struct Row {
    /// The file.
    pub song: Song,
    /// What it sounds like, if it could be read.
    pub sound: Option<Sound>,
    /// What becomes of it.
    pub fate: Fate,
    /// About how many bytes the new file gets.
    pub size: u64,
}

/// What a conversion is going to do.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The format of the new files.
    pub target: Target,
    /// All files, in the order of the list.
    pub rows: Vec<Row>,
    /// What there is to know about the sound of the new files, as sentences.
    pub warnings: Vec<String>,
    /// Why none of it can be done, although there are files for it.
    pub trouble: Option<String>,
    custom: Custom,
    libraries: Vec<PathBuf>,
}

impl Selection {
    /// Read files, several at once. `custom` has the tags that they are read with, and `libraries` are
    /// the library folders. Returns nothing if `stop` is set before that is done.
    #[must_use]
    pub fn new(
        songs: Vec<Song>,
        custom: Custom,
        libraries: Vec<PathBuf>,
        stop: &AtomicBool,
    ) -> Option<Self> {
        let next = AtomicUsize::new(0);
        let sounds = Mutex::new(Vec::new());
        let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        thread::scope(|scope| {
            for _ in 0..threads.min(READERS).min(songs.len()) {
                scope.spawn(|| {
                    while !stop.load(Ordering::Relaxed)
                        && let index = next.fetch_add(1, Ordering::Relaxed)
                        && let Some(song) = songs.get(index)
                    {
                        let sound = Sound::read(&song.path);
                        if let Ok(mut sounds) = sounds.lock() {
                            sounds.push((index, sound));
                        }
                    }
                });
            }
        });
        let mut sounds = sounds.into_inner().unwrap_or_default();
        if sounds.len() < songs.len() {
            return None;
        }
        sounds.sort_by_key(|(index, _)| *index);
        let files = songs.into_iter().zip(sounds);
        let files = files.map(|(song, (_, sound))| Heard { song, sound });
        Some(Self {
            files: files.collect(),
            custom,
            libraries,
        })
    }

    fn sounds(&self) -> impl Iterator<Item = &Sound> {
        self.files
            .iter()
            .filter_map(|file| file.sound.as_ref().ok())
    }

    /// Whether a format makes sense for these files. A lossless one does not if some of them are
    /// lossy: the new files would be many times larger and sound the same. Neither does one that all
    /// of them have.
    #[must_use]
    pub fn suits(&self, target: Target) -> bool {
        let lossy = self.sounds().any(|sound| !sound.is_lossless);
        !(target.is_lossless() && lossy || self.have(target))
    }

    /// Whether all files that can be converted have this format already.
    #[must_use]
    pub fn have(&self, target: Target) -> bool {
        self.sounds().all(|sound| sound.format == target.format())
    }

    /// Why no file can be converted to anything, if that is so. A sentence without a full stop.
    #[must_use]
    pub fn trouble(&self) -> Option<&str> {
        let mut reasons = self.files.iter().map(|file| file.sound.as_ref().err());
        let first = reasons.next()??;
        reasons.all(|reason| reason.is_some()).then_some(first)
    }

    /// Whether all files are in library folders, as [`Place::Converted`] needs.
    #[must_use]
    pub fn is_in_libraries(&self) -> bool {
        self.files.iter().all(|file| file.song.in_library)
    }

    /// Work out what becomes of the files. Those that have the format already are only converted if
    /// `again` is set.
    #[must_use]
    pub fn plan(&self, target: Target, place: &Place, again: bool) -> Plan {
        let folders = Folders::new(&self.files, place);
        let mut names = Names::default();
        let mut rows: Vec<_> = self
            .files
            .iter()
            .map(|file| {
                let sound = file.sound.as_ref();
                let size = sound.map_or(0, |sound| sound.estimate(target));
                let fate = match sound {
                    Err(reason) => Fate::LeftOut(reason.clone()),
                    Ok(sound) if sound.format == target.format() && !again => {
                        Fate::LeftOut(format!("It is {} already", target.title()))
                    }
                    Ok(_) => names.fate(folders.of(&file.song), &file.song.path, target),
                };
                Row {
                    song: file.song.clone(),
                    sound: sound.ok().cloned(),
                    fate,
                    size,
                }
            })
            .collect();
        leave_out_twins(&mut rows);
        let trouble = trouble(&rows, place);
        let warnings = warnings(&rows, target);
        Plan {
            target,
            rows,
            warnings,
            trouble,
            custom: self.custom.clone(),
            libraries: self.libraries.clone(),
        }
    }
}

/// Which folder each new file goes to.
struct Folders<'a> {
    place: &'a Place,
    /// The folder that all files are in, if they go to a chosen one.
    common: PathBuf,
}

impl<'a> Folders<'a> {
    fn new(files: &[Heard], place: &'a Place) -> Self {
        let mut parents = files.iter().filter_map(|file| file.song.path.parent());
        let first = parents.next().unwrap_or(Path::new(""));
        let common = parents.fold(first, |common, parent| {
            let mut around = common.ancestors();
            around
                .find(|around| parent.starts_with(around))
                .unwrap_or(Path::new(""))
        });
        Self {
            place,
            common: common.to_owned(),
        }
    }

    /// The folder for the copy of a file, or why there is none.
    fn of(&self, song: &Song) -> Result<PathBuf, String> {
        let own = song.path.parent().unwrap_or(&song.path);
        match self.place {
            Place::Beside => Ok(own.to_owned()),
            Place::Converted if !song.in_library => Err("It is in no library folder".to_owned()),
            Place::Converted => {
                let folder = song.base.join(FOLDER);
                // Those in there stay where they are.
                let base = if paths::is_in(own, &folder) {
                    &folder
                } else {
                    &song.base
                };
                Ok(folder.join(own.strip_prefix(base).unwrap_or(Path::new(""))))
            }
            Place::Folder(folder) => {
                // On Windows, there is no folder around those on several drives.
                let rest = own.strip_prefix(&self.common).ok();
                let rest = rest.filter(|rest| rest.is_relative());
                Ok(folder.join(rest.unwrap_or(Path::new(""))))
            }
        }
    }
}

/// What the folders for the new files have, each only read once.
#[derive(Default)]
struct Names(HashMap<PathBuf, Folder>);

struct Folder {
    /// The names in it, without regard to capitals.
    names: HashSet<String>,
    longest: usize,
    /// Why nothing can be added.
    closed: Option<String>,
}

impl Folder {
    fn new(folder: &Path) -> Self {
        let near = existing(folder);
        let is_there = near == folder;
        let mut closed = None;
        let mut names = HashSet::new();
        if is_there {
            match fs::read_dir(folder) {
                Ok(items) => {
                    let items = items.filter_map(Result::ok);
                    names.extend(
                        items.map(|item| item.file_name().to_string_lossy().to_lowercase()),
                    );
                }
                Err(error) => closed = Some(access_reason(&error)),
            }
        }
        if let Err(error) = can_change(near)
            && matches!(
                error.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
            )
        {
            closed = Some("You are not allowed to add files to its folder".to_owned());
        }
        Self {
            names,
            longest: longest_name(near),
            closed,
        }
    }
}

impl Names {
    /// What becomes of a file whose copy goes to this folder.
    fn fate(&mut self, folder: Result<PathBuf, String>, from: &Path, target: Target) -> Fate {
        let path = folder.and_then(|folder| {
            let known = self.0.entry(folder.clone());
            let known = known.or_insert_with(|| Folder::new(&folder));
            if let Some(reason) = &known.closed {
                return Err(reason.clone());
            }
            let mut name = from.file_stem().unwrap_or_default().to_owned();
            name.push(".");
            name.push(target.extension());
            let path = folder.join(&name);
            if name.len() > known.longest || path.as_os_str().len() > LONGEST_PATH {
                return Err("The name of the new file would be too long".to_owned());
            }
            if known.names.contains(&name.to_string_lossy().to_lowercase()) {
                return Err(format!("There is a file “{}” already", name.display()));
            }
            Ok(path)
        });
        path.map_or_else(Fate::LeftOut, Fate::Convert)
    }
}

/// Files with the same name and different endings would become the same new one. Only the first of them
/// is converted, or the first lossless one if there is any.
fn leave_out_twins(rows: &mut [Row]) {
    let mut best = HashMap::<String, usize>::new();
    for (index, row) in rows.iter().enumerate() {
        if let Some(to) = row.to() {
            let chosen = best.entry(key(to)).or_insert(index);
            if row.is_lossless() && !rows[*chosen].is_lossless() {
                *chosen = index;
            }
        }
    }
    for index in 0..rows.len() {
        let Some(chosen) = rows[index].to().map(|to| best[&key(to)]) else {
            continue;
        };
        if chosen != index {
            let name = rows[chosen].song.path.file_name().unwrap_or_default();
            let reason = format!("“{}” gets the same name", name.display());
            rows[index].fate = Fate::LeftOut(reason);
        }
    }
}

/// Why nothing can be converted to this place, if that is about the place.
fn trouble(rows: &[Row], place: &Place) -> Option<String> {
    if let Place::Folder(folder) = place
        && !folder.is_dir()
    {
        return Some(format!("The folder {} is not there.", folder.display()));
    }
    // Those on one drive, by the nearest folder that is there. The new folders can be on several.
    let mut needed = HashMap::<_, u64>::new();
    for row in rows {
        if let Some(to) = row.to() {
            let folder = existing(to.parent().unwrap_or(to));
            let drive = Stat::at(folder).ok()?.id.0;
            *needed.entry((drive, folder)).or_default() += row.size;
        }
    }
    let mut drives = HashMap::<_, (&Path, u64)>::new();
    for ((drive, folder), size) in needed {
        let (_, all) = drives.entry(drive).or_insert((folder, 0));
        *all += size;
    }
    let full = drives
        .into_values()
        .find(|(folder, size)| left(folder).is_some_and(|left| left < *size));
    let (folder, _) = full?;
    Some(format!(
        "There is not enough space for the new files in {}.",
        folder.display()
    ))
}

/// What there is to know about the sound of the new files.
fn warnings(rows: &[Row], target: Target) -> Vec<String> {
    let converted = rows.iter().filter(|row| row.to().is_some());
    let sounds: Vec<_> = converted.filter_map(|row| row.sound.as_ref()).collect();
    let mut warnings = Vec::new();
    let mut warn = |is_so: &dyn Fn(&Sound) -> bool, what: &str| {
        let count = sounds.iter().filter(|sound| is_so(sound)).count();
        if count > 0 {
            let which = match (count, sounds.len()) {
                (1, 1) => "The file".to_owned(),
                (count, all) if count == all => format!("All {count} files"),
                (1, _) => "1 file".to_owned(),
                _ => format!("{count} files"),
            };
            let verb = if count == 1 { "is" } else { "are" };
            warnings.push(format!("{which} {verb} {what}"));
        }
    };
    let is_lossy = |sound: &Sound| !sound.is_lossless;
    match target {
        Target::Flac => {
            warn(
                &is_lossy,
                "lossy. FLAC does not make the sound any better, and takes much more space.",
            );
            warn(
                &|sound| !sound.fits_flac(),
                "more precise than FLAC files from this app. The sound gets 24 bits, and DSD also \
                 gets another sample rate.",
            );
        }
        Target::Mp3 => {
            warn(
                &is_lossy,
                "lossy already. The sound gets worse each time that it is made into a lossy format.",
            );
            warn(
                &|sound| sound.channels.is_some_and(|count| count > MP3_CHANNELS),
                "in surround sound. MP3 only has two channels, so all of them are mixed into those.",
            );
        }
    }
    warnings
}

impl Row {
    /// The path of the new file, if there is going to be one.
    #[must_use]
    pub fn to(&self) -> Option<&Path> {
        match &self.fate {
            Fate::Convert(to) => Some(to),
            Fate::LeftOut(_) => None,
        }
    }

    fn is_lossless(&self) -> bool {
        self.sound.as_ref().is_some_and(|sound| sound.is_lossless)
    }
}

impl Plan {
    /// How many files are converted.
    #[must_use]
    pub fn count(&self) -> usize {
        self.rows.iter().filter(|row| row.to().is_some()).count()
    }

    /// Whether there is anything to do that can be done.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.trouble.is_none() && self.count() > 0
    }

    /// The work that this is.
    #[must_use]
    pub fn work(&self) -> Work {
        let rows = self.rows.iter().enumerate();
        let files = rows.filter_map(|(row, file)| {
            Some(ToDo {
                row,
                from: file.song.path.clone(),
                to: file.to()?.to_owned(),
                sound: file.sound.clone()?,
                kept: file.song.entry.kept.clone(),
            })
        });
        Work {
            target: self.target,
            files: files.collect(),
            custom: self.custom.clone(),
            libraries: self.libraries.clone(),
        }
    }
}

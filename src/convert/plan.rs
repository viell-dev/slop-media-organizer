//! What is going to become of the files: their new names, and what there is to know before.

use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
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
    Bitrate, Depth, Encoding, Recipe, Ripping, Settings, Sound, Taken, Target,
    sound::MP3_CHANNELS,
    work::{Chosen, ToDo, Work},
};
use crate::{
    incoming,
    issues::access_reason,
    paths,
    rename::{
        LONGEST_PATH, Song, can_change, existing, is_there, key, left, linked, longest_name,
        shorten,
    },
    stat::Stat,
    tags::{Field, SEPARATOR},
    tr, tr_count, tr_in,
};

/// How many files are read at once.
const READERS: usize = 8;

/// Where the new files go.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Place {
    /// Each beside the one that it is made from.
    #[default]
    Beside,
    /// Into the folder for [new files](incoming) at the top of the library folder, in the same
    /// folders as there.
    Incoming,
    /// Into this folder, in the folders that they are in now as far as these differ. Without a path,
    /// the user still has to choose it, and a plan can only show the names.
    Folder(PathBuf),
}

/// A file or a song within one, with what it sounds like, or why that is not known.
#[derive(Debug)]
pub(super) struct Heard {
    pub(super) song: Song,
    pub(super) name: Name,
    pub(super) sound: Result<Sound, String>,
    /// The number of a song on a disc, for which the file only stands.
    pub(super) track: Option<u8>,
}

/// The files to convert, once they are read.
#[derive(Debug)]
pub struct Selection {
    pub(super) files: Vec<Heard>,
    pub(super) settings: Settings,
}

/// What a file or a song within one is called.
#[derive(Clone, Debug, Default)]
pub(super) struct Name {
    pub(super) shown: String,
    /// The folders for the new file, below the place that was chosen for all.
    pub(super) folder: PathBuf,
    /// The name of the new file, without its extension.
    pub(super) new: OsString,
    /// What comes after that, such as a number, and stays where a long name is cut off.
    pub(super) end: String,
}

/// What becomes of a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fate {
    /// The new file gets this path.
    Convert(PathBuf),
    /// It is left out for this reason, a sentence without a full stop.
    LeftOut(String),
}

/// A file or a song within one, with what becomes of it.
#[derive(Clone, Debug)]
pub struct Row {
    /// The file. Its entry is that of the song if it is one within it.
    pub song: Song,
    /// What it is called.
    pub name: String,
    /// What it sounds like, if it could be read.
    pub sound: Option<Sound>,
    /// What becomes of it.
    pub fate: Fate,
    /// About how many bytes the new file gets.
    pub size: u64,
    /// The number of a song on a disc.
    pub track: Option<u8>,
}

/// What a conversion is going to do.
#[derive(Clone, Debug)]
pub struct Plan {
    /// How the new files are made.
    pub recipe: Recipe,
    /// All files, in the order of the list.
    pub rows: Vec<Row>,
    /// What there is to know about the sound of the new files, as sentences.
    pub warnings: Vec<String>,
    /// Why none of it can be done, although there are files for it.
    pub trouble: Option<String>,
    /// The folder that was chosen for all of them.
    folder: Option<PathBuf>,
    settings: Settings,
}

impl Selection {
    /// Read files, several at once. Returns nothing if `stop` is set before that is done.
    #[must_use]
    pub fn new(songs: Vec<Song>, settings: Settings, stop: &AtomicBool) -> Option<Self> {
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
                        let sound = sound.map(|sound| match &song.entry.within {
                            Some(within) => sound.within(within.song.part),
                            None => sound,
                        });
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
        let names = names(&songs, &settings);
        let files = songs.into_iter().zip(names).zip(sounds);
        let files = files.map(|((song, name), (_, sound))| Heard {
            song,
            name,
            sound,
            track: None,
        });
        Some(Self {
            files: files.collect(),
            settings,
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
        self.sounds().all(|sound| sound.is(target))
    }

    /// Whether some files have this format already and others do not.
    #[must_use]
    pub fn is_mixed(&self, target: Target) -> bool {
        self.sounds().any(|sound| sound.is(target)) && !self.have(target)
    }

    /// Why no file can be converted to anything, if that is so. A sentence without a full stop.
    #[must_use]
    pub fn trouble(&self) -> Option<&str> {
        let mut reasons = self.files.iter().map(|file| file.sound.as_ref().err());
        let first = reasons.next()??;
        reasons.all(|reason| reason.is_some()).then_some(first)
    }

    /// Whether all files are in library folders, as [`Place::Incoming`] needs.
    #[must_use]
    pub fn is_in_libraries(&self) -> bool {
        self.files.iter().all(|file| file.song.in_library)
    }

    /// Work out what becomes of the files.
    #[must_use]
    pub fn plan(&self, recipe: Recipe, place: &Place) -> Plan {
        let target = recipe.target();
        // Otherwise none of them would be converted.
        let again = recipe.again || self.have(target);
        let folders = Folders::new(&self.files, place);
        let mut names = Names {
            libraries: &self.settings.libraries,
            folders: HashMap::new(),
        };
        let mut rows: Vec<_> = self
            .files
            .iter()
            .map(|file| {
                let sound = file.sound.as_ref();
                let size = sound.map_or(0, |sound| sound.estimate(recipe.encoding));
                let fate = match sound {
                    Err(reason) => Fate::LeftOut(reason.clone()),
                    Ok(sound) if sound.is(target) && !again => {
                        Fate::LeftOut(tr!(
                            // Translators: “It” is the file to be converted. {format} is FLAC or MP3.
                            "It is {format} already",
                            format = target.title()
                        ))
                    }
                    Ok(_) => {
                        let folder = folders.of(&file.song);
                        let folder = folder.map(|folder| within(folder, &file.name.folder));
                        names.fate(folder, file, target, recipe.taken)
                    }
                };
                Row {
                    song: file.song.clone(),
                    name: file.name.shown.clone(),
                    sound: sound.ok().cloned(),
                    fate,
                    size,
                    track: file.track,
                }
            })
            .collect();
        leave_out_twins(&mut rows);
        let trouble = trouble(&rows, place);
        let warnings = warnings(&rows, &recipe);
        let folder = match place {
            Place::Folder(folder) => Some(folder.clone()),
            Place::Beside | Place::Incoming => None,
        };
        Plan {
            recipe,
            rows,
            warnings,
            trouble,
            folder,
            settings: self.settings.clone(),
        }
    }
}

/// What files and songs within them are called. The new file of a song is called after its number and
/// title, or after its recording if it has no title.
fn names(songs: &[Song], settings: &Settings) -> Vec<Name> {
    let Settings {
        custom,
        replacements,
        ..
    } = settings;
    let text = |song: &Song, field| song.entry.values(field, custom).join(SEPARATOR);
    let number = |song: &Song| {
        let within = song.entry.within.as_ref()?;
        let number = text(song, Field::TrackNumber).trim().parse();
        Some(number.unwrap_or(within.song.number))
    };
    // As many digits as the highest number needs, so that a list by name has them in order.
    let mut digits = HashMap::<_, usize>::new();
    for song in songs {
        let needed = number(song).map_or(0, |number: u32| number.to_string().len());
        let digits = digits.entry(&song.path).or_insert(2);
        *digits = needed.max(*digits);
    }
    let names = songs.iter().map(|song| {
        let file = song.path.file_name().unwrap_or_default().to_string_lossy();
        let stem = song.path.file_stem().unwrap_or_default();
        let Some(number) = number(song) else {
            return Name {
                shown: file.into_owned(),
                new: stem.to_owned(),
                ..Name::default()
            };
        };
        let digits = digits[&song.path];
        let title = text(song, Field::Title);
        let clean = replacements.clean(&title, false);
        if clean.is_empty() {
            return Name {
                shown: tr!("Subtrack {number} ({file})", number, file),
                new: stem.to_owned(),
                end: format!(" {number:0digits$}"),
                ..Name::default()
            };
        }
        Name {
            shown: tr!(
                // Translators: A subtrack in a file, as in “3. Part One (Concert.flac)”.
                "{number}. {title} ({file})",
                number,
                title,
                file
            ),
            new: format!("{number:0digits$} {clean}").into(),
            ..Name::default()
        }
    });
    names.collect()
}

/// A folder in another one, which can be that itself.
fn within(around: PathBuf, folder: &Path) -> PathBuf {
    if folder.as_os_str().is_empty() {
        around
    } else {
        around.join(folder)
    }
}

/// Which folder each new file goes to.
struct Folders<'a> {
    place: &'a Place,
    /// The folder that all files are in, if they go to a chosen one.
    common: PathBuf,
    /// Those for new files, by their library folders.
    incoming: HashMap<&'a Path, PathBuf>,
}

impl<'a> Folders<'a> {
    fn new(files: &'a [Heard], place: &'a Place) -> Self {
        let mut parents = files.iter().filter_map(|file| file.song.path.parent());
        let first = parents.next().unwrap_or(Path::new(""));
        let common = parents.fold(first, |common, parent| {
            let mut around = common.ancestors();
            around
                .find(|around| parent.starts_with(around))
                .unwrap_or(Path::new(""))
        });
        let mut incoming = HashMap::new();
        if *place == Place::Incoming {
            for base in files.iter().map(|file| &*file.song.base) {
                let known = incoming.entry(base);
                known.or_insert_with(|| base.join(incoming::name_in(base)));
            }
        }
        Self {
            place,
            common: common.to_owned(),
            incoming,
        }
    }

    /// The folder for the copy of a file, or why there is none.
    fn of(&self, song: &Song) -> Result<PathBuf, String> {
        let own = song.path.parent().unwrap_or(&song.path);
        match self.place {
            Place::Beside => Ok(own.to_owned()),
            Place::Incoming if !song.in_library => Err(tr!(
                // Translators: “It” is the file to be converted.
                "It is in no library folder"
            )
            .to_owned()),
            Place::Incoming => {
                let own = paths::within(own, &song.base).unwrap_or(Path::new(""));
                Ok(self.incoming[&*song.base].join(incoming::without(own)))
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
struct Names<'a> {
    libraries: &'a [PathBuf],
    folders: HashMap<PathBuf, Folder>,
}

struct Folder {
    /// The names in it, without regard to capitals.
    names: HashSet<String>,
    longest: usize,
    /// Why nothing can be added.
    closed: Option<String>,
    /// Why the library would not find what is added.
    linked: Option<String>,
}

impl Folder {
    fn new(folder: &Path, libraries: &[PathBuf]) -> Self {
        let near = existing(folder);
        let mut closed = None;
        let mut names = HashSet::new();
        if folder.exists() {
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
            closed = Some(
                tr!(
                    // Translators: “its” refers to the file to be converted.
                    "You are not allowed to add files to its folder"
                )
                .to_owned(),
            );
        }
        Self {
            names,
            longest: longest_name(near),
            closed,
            linked: linked(folder, libraries),
        }
    }
}

impl Names<'_> {
    /// What becomes of a file whose copy goes to this folder.
    fn fate(
        &mut self,
        folder: Result<PathBuf, String>,
        file: &Heard,
        target: Target,
        taken: Taken,
    ) -> Fate {
        let path = folder.and_then(|folder| {
            let known = self.folders.entry(folder.clone());
            let known = known.or_insert_with(|| Folder::new(&folder, self.libraries));
            // The user has chosen a file of its own folder there, so that one is right in any case.
            let linked = known.linked.as_ref();
            let linked = linked.filter(|_| file.song.path.parent() != Some(&*folder));
            if let Some(reason) = known.closed.as_ref().or(linked) {
                return Err(reason.clone());
            }
            let is_song = file.song.entry.within.is_some() || file.track.is_some();
            let name = |number: Option<usize>| {
                let number = number.map_or_default(|number| format!(" ({number})"));
                let end = format!("{}{number}.{}", file.name.end, target.extension());
                let mut name = file.name.new.clone();
                if is_song {
                    // A title can be longer than a name.
                    name = shorten(&name.to_string_lossy(), &end, known.longest).into();
                }
                name.push(end);
                name
            };
            let key = |name: &OsStr| name.to_string_lossy().to_lowercase();
            let has = |name: &OsStr| known.names.contains(&key(name));
            // A CUE sheet with the name counts for the new file as well. That is right for the first
            // name of a whole file, as the one that it is made from has the same sheet or a copy.
            let sheet = |name: &OsStr| Path::new(name).with_extension("cue").into_os_string();
            let mut new = name(None);
            let is_there = has(&new);
            if is_there || is_song && has(&sheet(&new)) {
                if taken == Taken::LeaveOut {
                    return Err(if is_there {
                        tr!("There is a file “{file}” already", file = new.display())
                    } else {
                        let sheet = sheet(&new);
                        tr!(
                            // Translators: “it” means the new file.
                            "The CUE sheet “{file}” would count for it",
                            file = sheet.display()
                        )
                    });
                }
                let mut numbered = (2..).map(|number| name(Some(number)));
                let free = numbered.find(|name| !has(name) && !has(&sheet(name)));
                new = free.expect("a folder does not have every number");
            }
            let path = folder.join(&new);
            if new.len() > known.longest || path.as_os_str().len() > LONGEST_PATH {
                return Err(tr!("The name of the new file would be too long").to_owned());
            }
            if taken == Taken::Number {
                // The next file with the same name gets another number.
                known.names.insert(key(&new));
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
            let reason = tr!("“{file}” gets the same name", file = rows[chosen].name);
            rows[index].fate = Fate::LeftOut(reason);
        }
    }
}

/// Why nothing can be converted to this place, if that is about the place.
fn trouble(rows: &[Row], place: &Place) -> Option<String> {
    if let Place::Folder(folder) = place {
        if folder.as_os_str().is_empty() {
            return Some(tr!("Choose the folder for the new files.").to_owned());
        }
        if !is_there(folder) {
            return Some(tr!(
                "The folder {folder} is not there.",
                folder = folder.display()
            ));
        }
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
    Some(tr!(
        "There is not enough space for the new files in {folder}.",
        folder = folder.display()
    ))
}

/// What rows are called.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Things {
    /// All of them are songs of a disc.
    Songs,
    /// All of them are within a file.
    Subtracks,
    /// Any others.
    Files,
}

impl Things {
    /// What these rows are called.
    #[must_use]
    pub fn of(rows: &[Row]) -> Self {
        if rows.iter().all(|row| row.track.is_some()) {
            Self::Songs
        } else if rows.iter().all(|row| row.song.entry.within.is_some()) {
            Self::Subtracks
        } else {
            Self::Files
        }
    }

    /// The subject of a warning, for all the files being converted or only some of them.
    fn subject(self, count: usize, total: usize) -> String {
        match (self, count, total) {
            (Self::Songs, 1, 1) => tr_in!("conversion warning", "The song").to_owned(),
            (Self::Subtracks, 1, 1) => tr_in!("conversion warning", "The subtrack").to_owned(),
            (Self::Files, 1, 1) => tr_in!("conversion warning", "The file").to_owned(),
            (Self::Songs, 2, 2) => tr_in!("conversion warning", "Both songs").to_owned(),
            (Self::Subtracks, 2, 2) => tr_in!("conversion warning", "Both subtracks").to_owned(),
            (Self::Files, 2, 2) => tr_in!("conversion warning", "Both files").to_owned(),
            (Self::Songs, _, _) if count == total => {
                tr_count!("All {count} song", "All {count} songs", count)
            }
            (Self::Subtracks, _, _) if count == total => {
                tr_count!("All {count} subtrack", "All {count} subtracks", count)
            }
            (Self::Files, _, _) if count == total => {
                tr_count!("All {count} file", "All {count} files", count)
            }
            (Self::Songs, _, _) => tr_count!("{count} song", "{count} songs", count),
            (Self::Subtracks, _, _) => tr_count!("{count} subtrack", "{count} subtracks", count),
            (Self::Files, _, _) => tr_count!("{count} file", "{count} files", count),
        }
    }
}

/// What rows are called, one and several of them: files, unless all of them are songs of a disc or
/// within a file.
#[must_use]
pub fn noun(rows: &[Row]) -> [&'static str; 2] {
    match Things::of(rows) {
        Things::Songs => ["song", "songs"],
        Things::Subtracks => ["subtrack", "subtracks"],
        Things::Files => ["file", "files"],
    }
}

enum Warning {
    LossyToFlac,
    BeyondFlac,
    LessPrecise,
    LossyToMp3,
    Surround,
    Limit(u16),
}

impl Warning {
    fn message(self, things: Things, count: usize, total: usize) -> String {
        let which = things.subject(count, total);
        match (self, count) {
            (Self::LossyToFlac, 1) => tr!(
                // Translators: {which} is a subject such as “The file”, “1 song” or “The subtrack”.
                "{which} is lossy. FLAC does not make the sound any better, and takes much more \
                 space.",
                which
            ),
            (Self::LossyToFlac, _) => tr!(
                // Translators: {which} is a subject such as “Both files”, “All 3 songs” or “2 subtracks”.
                "{which} are lossy. FLAC does not make the sound any better, and takes much more \
                 space.",
                which
            ),
            (Self::BeyondFlac, 1) => tr!(
                // Translators: {which} is a subject such as “The file”, “1 song” or “The subtrack”.
                "{which} is more precise than FLAC files from this app. The sound gets 24 bits, \
                 and DSD also gets another sample rate.",
                which
            ),
            (Self::BeyondFlac, _) => tr!(
                // Translators: {which} is a subject such as “Both files”, “All 3 songs” or “2 subtracks”.
                "{which} are more precise than FLAC files from this app. The sound gets 24 bits, \
                 and DSD also gets another sample rate.",
                which
            ),
            (Self::LessPrecise, 1) => tr!(
                // Translators: {which} is a subject such as “The file”, “1 song” or “The subtrack”.
                "{which} is more precise than these settings, so a part of the sound gets \
                 lost.",
                which
            ),
            (Self::LessPrecise, _) => tr!(
                // Translators: {which} is a subject such as “Both files”, “All 3 songs” or “2 subtracks”.
                "{which} are more precise than these settings, so a part of the sound gets \
                 lost.",
                which
            ),
            (Self::LossyToMp3, 1) => tr!(
                // Translators: {which} is a subject such as “The file”, “1 song” or “The subtrack”.
                "{which} is lossy already. The sound gets worse each time that it is made into a \
                 lossy format.",
                which
            ),
            (Self::LossyToMp3, _) => tr!(
                // Translators: {which} is a subject such as “Both files”, “All 3 songs” or “2 subtracks”.
                "{which} are lossy already. The sound gets worse each time that it is made into \
                 a lossy format.",
                which
            ),
            (Self::Surround, 1) => tr!(
                // Translators: {which} is a subject such as “The file”, “1 song” or “The subtrack”.
                "{which} is in surround sound. MP3 has at most two channels, so all of them are \
                 mixed.",
                which
            ),
            (Self::Surround, _) => tr!(
                // Translators: {which} is a subject such as “Both files”, “All 3 songs” or “2 subtracks”.
                "{which} are in surround sound. MP3 has at most two channels, so all of them are \
                 mixed.",
                which
            ),
            (Self::Limit(limit), 1) => tr!(
                // Translators: {which} is a subject such as “The file”, “1 song” or “The subtrack”.
                "{which} is at a sample rate for which MP3 has at most {limit} kbit/s.",
                which,
                limit
            ),
            (Self::Limit(limit), _) => tr!(
                // Translators: {which} is a subject such as “Both files”, “All 3 songs” or “2 subtracks”.
                "{which} are at a sample rate for which MP3 has at most {limit} kbit/s.",
                which,
                limit
            ),
        }
    }
}

/// What there is to know about the sound of the new files.
fn warnings(rows: &[Row], recipe: &Recipe) -> Vec<String> {
    let encoding = recipe.encoding;
    let converted = rows.iter().filter(|row| row.to().is_some());
    let sounds: Vec<_> = converted.filter_map(|row| row.sound.as_ref()).collect();
    let things = Things::of(rows);
    let mut warnings = Vec::new();
    let mut warn = |is_so: &dyn Fn(&Sound) -> bool, warning: Warning| {
        let count = sounds.iter().filter(|sound| is_so(sound)).count();
        if count > 0 {
            warnings.push(warning.message(things, count, sounds.len()));
        }
    };
    let is_lossy = |sound: &Sound| !sound.is_lossless;
    match encoding {
        Encoding::Flac(flac) => {
            warn(&is_lossy, Warning::LossyToFlac);
            let is_cut = |sound: &Sound| sound.is_more_than(sound.shape(encoding));
            let is_chosen = flac.rate.is_some() || flac.depth != Depth::Same;
            warn(
                &|sound| !sound.fits_flac() && !is_chosen,
                Warning::BeyondFlac,
            );
            warn(&|sound| is_chosen && is_cut(sound), Warning::LessPrecise);
            if !flac.is_streamable() {
                warnings.push(tr!(
                    "Not every player can play FLAC files of level {level}.",
                    level = flac.level
                ));
            }
        }
        Encoding::Mp3(mp3) => {
            warn(&is_lossy, Warning::LossyToMp3);
            warn(
                &|sound| sound.channels.is_some_and(|count| count > MP3_CHANNELS),
                Warning::Surround,
            );
            if let Bitrate::Constant(chosen) | Bitrate::Average(chosen) = mp3.bitrate {
                for limit in [160, 64] {
                    warn(
                        &|sound| sound.mp3_limit(encoding) == limit && limit < chosen,
                        Warning::Limit(limit),
                    );
                }
            }
        }
    }
    if recipe.options.has_filter() {
        warnings.push(
            tr!(
                "The app does not know what the filter does to the sound. Values for its loudness, \
                 such as ReplayGain, do not come along."
            )
            .to_owned(),
        );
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

    /// The work that this is for the songs of a disc.
    #[must_use]
    pub fn rip(&self, ripping: Ripping) -> Work {
        Work {
            ripping: Some(ripping),
            ..self.work()
        }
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
                kept: match &file.song.entry.within {
                    Some(within) => within.kept_for_file().clone(),
                    None => file.song.entry.kept.clone(),
                },
                song: Chosen::of(&file.song.entry),
                track: file.track,
            })
        });
        Work {
            recipe: self.recipe.clone(),
            files: files.collect(),
            settings: self.settings.clone(),
            folder: self.folder.clone(),
            ripping: None,
        }
    }
}

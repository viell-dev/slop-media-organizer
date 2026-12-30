//! What a template does with files, before anything happens to them: their new names, what is in the
//! way, and which other files go along.

mod others;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{
    existing,
    folders::{Folders, Kind, Listing},
    key,
    lists::Rewrite,
    name, parent,
    replace::{Replacements, shorten},
    system::{self, LONGEST_PATH},
    template::{Action, Content, Part, Place, Template},
    value::{Value, is_lossless},
    work::{self, Work},
};
use crate::{
    disc, incoming,
    library::{Content as Known, Entry, Info, Presence, Stamp},
    mounts,
    tags::{self, Custom, Format, Kept},
};

/// What to do with a file that can only be copied, if others in the selection can be moved.
const SEPARATELY: &str =
    "This template would copy it, but not together with files that it can move.";

/// How many files a message names before it only counts them.
const NAMED: usize = 3;

/// A file to be renamed.
#[derive(Clone, Debug)]
pub struct Song {
    /// Its full path.
    pub path: PathBuf,
    /// The library folder it is in, or the folder that it is listed in if it is in none.
    pub base: PathBuf,
    /// Whether that is a library folder.
    pub in_library: bool,
    /// What is known of the file.
    pub entry: Entry,
}

/// The files to be renamed, with what is learned about them and their folders.
#[derive(Debug)]
pub struct Selection {
    songs: Vec<Song>,
    /// Whether the sound of each file is lossless, once that was asked for.
    lossless: Vec<Option<bool>>,
    /// Whether each file is not the one that the library has for its path, but on another drive.
    elsewhere: Vec<bool>,
    /// The folder of the disc that each file is a part of, if it is one.
    discs: Vec<Option<PathBuf>>,
    custom: Custom,
    /// Folders that have more than one album or other things: library folders and those for new
    /// files in them, the home folder and those in it for downloads and the like. They stay, and so
    /// do the other files in them.
    shared: HashSet<PathBuf>,
    /// The library folders.
    libraries: Vec<PathBuf>,
    folders: Folders,
    looked: bool,
}

/// What a template does with files.
#[derive(Debug)]
pub struct Plan {
    /// The files, in the order they were given.
    pub songs: Vec<Row>,
    /// Files that come along, such as covers.
    pub others: Vec<Row>,
    /// Why the template cannot be used now, whatever the files are.
    pub trouble: Option<String>,
    action: Action,
    /// Folders that can be empty afterwards, each before the one it is in.
    emptied: Vec<PathBuf>,
}

/// What happens to one file.
#[derive(Debug, Eq, PartialEq)]
pub struct Row {
    /// Where it is now.
    pub from: PathBuf,
    /// The folder at the top: a library folder, or another one.
    pub base: PathBuf,
    /// Its new folder within that.
    pub folder: PathBuf,
    /// Its new name to show.
    pub name: String,
    /// Its new path, if it gets one.
    pub to: Option<PathBuf>,
    /// Why it cannot be renamed.
    pub errors: Vec<String>,
    /// What else there is to know.
    pub warnings: Vec<String>,
    /// What changes in the file, if it names other files.
    rewrite: Option<Rewrite>,
    /// What only the library has for it.
    kept: Kept,
}

/// Texts as they are listed in a sentence.
fn joined(texts: &[Cow<'_, str>], word: &str) -> String {
    match texts {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} {word} {last}", first.join(", ")),
    }
}

/// Files as they are listed in a sentence, only the first ones by their names.
fn listed(names: &[String]) -> String {
    let count = if names.len() > NAMED + 1 {
        NAMED
    } else {
        names.len()
    };
    let mut texts: Vec<Cow<'_, str>> = names[..count].iter().map(Into::into).collect();
    if count < names.len() {
        texts.push(format!("{} other files", names.len() - count).into());
    }
    joined(&texts, "and")
}

impl Selection {
    /// Take files to be renamed. The `shared` folders are never removed, and other files in them do
    /// not belong to the songs. The same goes for the folder for [new files](incoming) of a library
    /// folder. The library folders are `libraries`.
    #[must_use]
    pub fn new(
        songs: Vec<Song>,
        custom: Custom,
        mut shared: HashSet<PathBuf>,
        libraries: Vec<PathBuf>,
    ) -> Self {
        // The folder for new files is one that the user goes on using.
        let incoming = songs.iter().filter(|song| song.in_library);
        let incoming = incoming.filter_map(|song| incoming::around(&song.path, &song.base));
        shared.extend(incoming);
        Self {
            lossless: vec![None; songs.len()],
            elsewhere: vec![false; songs.len()],
            discs: vec![None; songs.len()],
            songs,
            custom,
            shared,
            libraries,
            folders: Folders::default(),
            looked: false,
        }
    }

    /// Have the next [`plan`](Self::plan) look at the files and folders again, as they may have
    /// changed.
    pub fn refresh(&mut self) {
        self.folders = Folders::default();
        self.looked = false;
    }

    /// Read the files again that have changed since the library did.
    fn look(&mut self) {
        let mut folders = HashMap::new();
        let discs = self.songs.iter().map(|song| {
            let folder = parent(&song.path);
            let around = folders
                .entry(folder)
                .or_insert_with(|| disc::around(folder));
            let disc = around.or_else(|| disc::folder(&song.path));
            let disc = disc.or_else(|| disc::directly_around(&song.path));
            disc.map(Path::to_owned)
        });
        self.discs = discs.collect();
        for (song, elsewhere) in self.songs.iter_mut().zip(&mut self.elsewhere) {
            let Ok(stamp) = Stamp::of(&song.path) else {
                continue;
            };
            let known = song.entry.stamp.filter(|_| song.in_library);
            *elsewhere = known.is_some_and(|known| stamp.is_elsewhere(&known));
            if *elsewhere {
                continue;
            }
            let known = song
                .entry
                .stamp
                .filter(|known| stamp.seems_unchanged(known));
            if known.is_none() || matches!(song.entry.content, Known::Unread) {
                song.entry.content = match tags::summary(&song.path) {
                    Ok(summary) => Known::Readable(Arc::new(Info::from(summary))),
                    Err(error) => Known::from(&error),
                };
                song.entry.stamp = Some(stamp);
            }
            song.entry.presence = Presence::Found;
        }
    }

    /// Find out whether the sound of the files is lossless, for a template that says so.
    fn hear(&mut self) {
        for (song, lossless) in self.songs.iter().zip(&mut self.lossless) {
            if let (None, Some(info)) = (&lossless, song.entry.content.info()) {
                *lossless = is_lossless(info.format).or_else(|| {
                    let found = tags::has_lossless_sound(&song.path, info.format);
                    found.ok().flatten()
                });
            }
        }
    }

    /// Work out what a template does with the files. This reads their folders and those that they go
    /// to, and changes nothing. If none of them can be moved, a template that does that copies them.
    pub fn plan(&mut self, template: &Template, replacements: &Replacements) -> Plan {
        if !std::mem::replace(&mut self.looked, true) {
            self.look();
        }
        if template.values().any(|value| value == Value::Quality) {
            self.hear();
        }
        let mut access = Permissions::default();
        let copying;
        let template = if self.can_only_be_copied(template, &mut access) {
            copying = Template {
                action: Action::Copy,
                ..template.clone()
            };
            &copying
        } else {
            template
        };
        let mut limits = HashMap::new();
        let naming = Naming {
            template,
            replacements,
            custom: &self.custom,
        };
        let songs = self.songs.iter().zip(&self.lossless).zip(&self.discs);
        let songs = songs.map(|((song, sound), disc)| {
            if let Some(disc) = disc {
                return Row::of_disc(song, disc);
            }
            let base = match &template.place {
                Place::Folder(folder) if template.action != Action::Rename => folder,
                _ => &song.base,
            };
            let limit = limits.entry(base);
            let limit = limit.or_insert_with(|| system::longest_name(existing(base)));
            naming.row(song, base, *limit, &|value| {
                value.of(&song.entry, *sound, &self.custom)
            })
        });
        let mut plan = Plan {
            songs: songs.collect(),
            others: Vec::new(),
            trouble: trouble(template),
            action: template.action,
            emptied: Vec::new(),
        };
        self.find_errors(&mut plan, template, &mut access);
        self.find_others(&mut plan, template);
        plan
    }

    /// Whether a template that moves files can only copy each of these.
    fn can_only_be_copied(&self, template: &Template, access: &mut Permissions) -> bool {
        let songs = self.songs.iter().zip(&self.discs);
        // The files of a disc stay in any case.
        let songs = songs.filter(|(_, disc)| disc.is_none());
        let mut songs = songs.map(|(song, _)| song).peekable();
        songs.peek().is_some() && songs.all(|song| can_only_be_copied(song, template, access))
    }

    /// Find what is in the way of the new names.
    fn find_errors(&mut self, plan: &mut Plan, template: &Template, access: &mut Permissions) {
        let copies = plan.action == Action::Copy;
        let mut twins = HashMap::<_, Vec<usize>>::new();
        for (index, row) in plan.songs.iter().enumerate() {
            if let Some(to) = &row.to {
                twins.entry(key(to)).or_default().push(index);
            }
        }
        let leaving = plan.songs.iter().filter(|_| !copies);
        let leaving: HashSet<_> = leaving.map(|row| key(&row.from)).collect();
        let mut names = Names::default();
        let mut links = HashMap::new();
        for index in 0..plan.songs.len() {
            let song = &self.songs[index];
            if self.discs[index].is_some() {
                continue;
            }
            let format = song.entry.content.info().map(|info| info.format);
            if cfg!(windows) && format == Some(Format::Cd) {
                let error = "Windows has no files for the songs on a CD. Rip Songs can make them.";
                plan.songs[index].errors.push(error.to_owned());
                continue;
            }
            let row = &plan.songs[index];
            let mut errors = Vec::new();
            let (own, name) = (parent(&song.path), song.path.file_name());
            let mut there = true;
            match self.folders.get(own) {
                Listing::Found(items) => {
                    let item = items.iter().find(|item| Some(&*item.name) == name);
                    there = item.is_some();
                    let elsewhere = |to: &Path| parent(to) != own;
                    if item.is_some_and(|item| item.tied)
                        && !copies
                        && row.to.as_deref().is_some_and(elsewhere)
                    {
                        errors.push(
                            "It is a link to another file, which it would not find from the new \
                             folder."
                                .to_owned(),
                        );
                    }
                }
                Listing::Absent => there = false,
                Listing::Failed(reason) => {
                    errors.push(format!("Its folder cannot be read: {reason}."));
                }
            }
            if !there {
                errors.push("It is not in its folder any more.".to_owned());
            } else if self.elsewhere[index] {
                // What the library has for that one must not go with this one, or be forgotten.
                errors.push(
                    "It is on another drive than the file that the library has here. Refresh the \
                     library first."
                        .to_owned(),
                );
            } else if let Known::Unreadable { reason, .. } = &song.entry.content {
                errors.push(format!("Its tags could not be read: {reason}"));
            }
            if !copies && format == Some(Format::Cd) {
                errors.push("The songs on a CD can only be copied.".to_owned());
            } else if !copies && !access.allows(own) {
                errors.push("You are not allowed to change its folder.".to_owned());
            }
            if can_only_be_copied(song, template, access) {
                errors.push(SEPARATELY.to_owned());
            }
            if let Some(to) = &row.to {
                let same = twins[&key(to)].iter().filter(|&&other| other != index);
                let same: Vec<_> = same.map(|&other| plan.songs[other].place()).collect();
                if !same.is_empty() {
                    errors.push(format!("{} would get the same name.", listed(&same)));
                }
                errors.extend(names.problem(&mut self.folders, to, &leaving));
                let folder = parent(to);
                let link = links.entry(folder.to_owned());
                let link = link.or_insert_with(|| linked(folder, &self.libraries));
                if let Some(reason) = link.as_ref().filter(|_| folder != own) {
                    errors.push(format!("{reason}."));
                }
                if row.from != *to
                    && let folder = existing(parent(to))
                    && folder != own
                    && !access.allows(folder)
                {
                    let folder = folder.display();
                    errors.push(format!(
                        "You are not allowed to change the folder {folder}."
                    ));
                }
            }
            plan.songs[index].errors.extend(errors);
        }
    }
}

/// Whether a template that moves files into one folder can only copy this one, as it cannot leave its
/// own. If it is in that folder already, a copy would only be the same song twice.
fn can_only_be_copied(song: &Song, template: &Template, access: &mut Permissions) -> bool {
    let Place::Folder(place) = &template.place else {
        return false;
    };
    let info = song.entry.content.info();
    let is_on_cd = info.is_some_and(|info| info.format == Format::Cd);
    template.action == Action::Move
        && !song.path.starts_with(place)
        && (is_on_cd || !access.allows(parent(&song.path)))
}

/// The folders and the name that a template gives a new file with these tags, without an extension. The
/// name is empty if the file has none of the values in it. No name is longer than the `limit`.
pub(crate) fn names_for(
    entry: &Entry,
    template: &Template,
    (replacements, custom): (&Replacements, &Custom),
    limit: usize,
) -> (PathBuf, String) {
    let info = entry.content.info();
    let lossless = info.and_then(|info| is_lossless(info.format));
    let naming = Naming {
        template,
        replacements,
        custom,
    };
    let find = |value: Value| value.of(entry, lossless, custom);
    let folders = if template.action == Action::Rename {
        PathBuf::new()
    } else {
        naming.folders(limit, &find)
    };
    (folders, naming.write(&template.file, false, &find))
}

/// What names are made with.
struct Naming<'a> {
    template: &'a Template,
    replacements: &'a Replacements,
    custom: &'a Custom,
}

impl Naming<'_> {
    /// The name of one folder or file.
    fn write(&self, parts: &[Part], folder: bool, find: name::Find<'_>) -> String {
        self.replacements.clean(&name::level(parts, find), folder)
    }

    /// The folders of the template, below its place.
    fn folders(&self, limit: usize, find: name::Find<'_>) -> PathBuf {
        let folders = self.template.folders.iter();
        let folders = folders.map(|parts| self.write(parts, true, find));
        folders.map(|name| shorten(&name, "", limit)).collect()
    }

    /// What a file is to be called, without a look at what is there.
    fn row(&self, song: &Song, base: &Path, limit: usize, find: name::Find<'_>) -> Row {
        let template = self.template;
        let folder = if template.action == Action::Rename {
            let folder = parent(&song.path);
            folder.strip_prefix(base).unwrap_or(folder).to_owned()
        } else {
            self.folders(limit, find)
        };
        let extension = extension(song, template);
        let mut errors = Vec::new();
        let name = shorten(&self.write(&template.file, false, find), &extension, limit);
        let mut to = Some(base.join(&folder).join(format!("{name}{extension}")));
        if name.is_empty() {
            to = None;
            // Without its tags, that says it all.
            if !matches!(song.entry.content, Known::Unreadable { .. }) {
                errors.push(self.emptiness(find));
            }
        }
        if template.action != Action::Rename && template.place == Place::Own && !song.in_library {
            let error = "It is not in a library folder, so this template has no place to put it.";
            errors.push(error.to_owned());
        }
        let long = |to: &PathBuf| to.as_os_str().len() > LONGEST_PATH;
        if to.as_ref().is_some_and(long) {
            errors.push("Its new path would be too long.".to_owned());
        }
        let shown = if name.is_empty() { "(empty)" } else { &name };
        Row {
            from: song.path.clone(),
            base: base.to_owned(),
            folder,
            name: format!("{shown}{extension}"),
            to,
            errors,
            warnings: Vec::new(),
            rewrite: None,
            kept: song.entry.kept.clone(),
        }
    }

    /// Why a file name is empty.
    fn emptiness(&self, find: name::Find<'_>) -> String {
        let mut missing = Vec::new();
        for part in &self.template.file {
            if let Content::Value(written) = &part.content
                && find(written.value).is_empty()
            {
                let title = written.value.title(self.custom);
                if !missing.contains(&title) {
                    missing.push(title);
                }
            }
        }
        if missing.is_empty() {
            return "The new name is empty.".to_owned();
        }
        let missing = joined(&missing, "or");
        format!("The new name is empty, as the file has no {missing}.")
    }
}

/// The extension that a file gets, with its full stop.
fn extension(song: &Song, template: &Template) -> String {
    let own = song.path.extension().unwrap_or_default().to_string_lossy();
    let info = song.entry.content.info().filter(|_| template.extensions);
    match info {
        Some(info) if info.format.goes_by(&own) => format!(".{}", own.to_lowercase()),
        Some(info) => format!(".{}", info.format.extension().to_lowercase()),
        None => format!(".{own}"),
    }
}

/// Why the library would not find new files in a folder of it, if a link leads out of the library
/// on the way there. A sentence without a full stop.
pub(crate) fn linked(folder: &Path, libraries: &[PathBuf]) -> Option<String> {
    let library = libraries
        .iter()
        .find(|library| folder.starts_with(library))?;
    let mut within = folder.ancestors().take_while(|folder| folder != library);
    let link = within.find(|folder| folder.is_symlink())?;
    Some(format!(
        "The folder {} is a link, and the library does not follow links",
        link.display()
    ))
}

/// Whether a folder is there, and not only the empty one where its drive would be mounted.
pub(crate) fn is_there(folder: &Path) -> bool {
    folder.is_dir() && !mounts::unmounted().iter().any(|at| folder.starts_with(at))
}

/// Why nothing can go to the place of a template now.
fn trouble(template: &Template) -> Option<String> {
    let Place::Folder(folder) = &template.place else {
        return None;
    };
    if template.action == Action::Rename {
        return None;
    }
    let shown = folder.display();
    (!is_there(folder))
        .then(|| format!("The folder {shown} is not there. Its drive may not be connected."))
}

/// The names in folders, to tell which of them are taken.
#[derive(Default)]
struct Names(HashMap<PathBuf, HashMap<String, bool>>);

impl Names {
    /// The names in a folder without regard to capitals, each with whether a folder has it.
    fn of(&mut self, folders: &mut Folders, folder: &Path) -> &HashMap<String, bool> {
        self.0.entry(folder.to_owned()).or_insert_with(|| {
            let items = folders.items(folder).iter();
            let name = |item: &super::folders::Item| item.name.to_string_lossy().to_lowercase();
            let is_folder = |kind: &Kind| matches!(kind, Kind::Folder | Kind::Foreign);
            items
                .map(|item| (name(item), is_folder(&item.kind)))
                .collect()
        })
    }

    /// Whether something that does not leave has a path.
    fn taken(
        &mut self,
        folders: &mut Folders,
        path: &Path,
        leaving: &HashSet<String>,
    ) -> Option<bool> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        let folder = *self.of(folders, parent(path)).get(&name)?;
        (!leaving.contains(&key(path))).then_some(folder)
    }

    /// Why a file cannot have this path, if that is about what is there already.
    fn problem(
        &mut self,
        folders: &mut Folders,
        to: &Path,
        leaving: &HashSet<String>,
    ) -> Option<String> {
        if let Listing::Failed(reason) = folders.get(parent(to)) {
            let folder = parent(to).display();
            return Some(format!("The folder {folder} cannot be used: {reason}."));
        }
        let folder = self.taken(folders, to, leaving)?;
        let what = if folder { "folder" } else { "file" };
        Some(format!("There is a {what} with this name already."))
    }
}

/// Which folders can be changed, as far as that was asked.
#[derive(Default)]
struct Permissions(HashMap<PathBuf, bool>);

impl Permissions {
    fn allows(&mut self, folder: &Path) -> bool {
        let known = self.0.entry(folder.to_owned());
        *known.or_insert_with(|| {
            use io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
            let denied = system::can_change(folder).map_err(|error| error.kind());
            // Any other failure shows when the folder is read.
            !matches!(denied, Err(PermissionDenied | ReadOnlyFilesystem))
        })
    }
}

impl Row {
    /// The files of a disc have names that belong to it.
    fn of_disc(song: &Song, disc: &Path) -> Self {
        let folder = parent(&song.path);
        let name = song.path.file_name().unwrap_or_default();
        let what = if disc::folder(&song.path).is_some() {
            "is"
        } else {
            "is a part of"
        };
        Self {
            from: song.path.clone(),
            base: song.base.clone(),
            folder: folder.strip_prefix(&song.base).unwrap_or(folder).to_owned(),
            name: name.to_string_lossy().into_owned(),
            to: None,
            errors: Vec::new(),
            warnings: vec![format!(
                "It {what} the disc {}. The files and folders of a disc stay as they are.",
                disc.file_name().unwrap_or_default().display()
            )],
            rewrite: None,
            kept: Kept::default(),
        }
    }

    /// Where the file is now, as far as it is not clear from the folder at the top.
    fn place(&self) -> String {
        let path = self.from.strip_prefix(&self.base);
        path.unwrap_or(&self.from).display().to_string()
    }

    /// Whether the file gets new names in its text.
    #[must_use]
    pub fn follows(&self) -> bool {
        self.rewrite.is_some()
    }

    /// Whether anything happens to the file, other than that it is copied.
    fn changes(&self) -> bool {
        self.rewrite.is_some() || self.to.as_ref().is_some_and(|to| *to != self.from)
    }
}

impl Plan {
    /// What happens to the files. Those that cannot be moved are copied, whatever the template says.
    #[must_use]
    pub const fn action(&self) -> Action {
        self.action
    }

    /// How many files have an error. None can be renamed while there is one.
    #[must_use]
    pub fn errors(&self) -> usize {
        self.songs
            .iter()
            .filter(|row| !row.errors.is_empty())
            .count()
    }

    /// All the files shown in the preview, including playlists that stay in their folder.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.songs.iter().chain(&self.others)
    }

    /// How many files have a warning.
    #[must_use]
    pub fn warnings(&self) -> usize {
        let warned = self.rows().filter(|row| !row.warnings.is_empty());
        warned.count()
    }

    /// How many of the songs get another name or a copy.
    #[must_use]
    pub fn changed(&self) -> usize {
        let copies = self.action == Action::Copy;
        let changed = |row: &&Row| copies && row.to.is_some() || row.changes();
        self.songs.iter().filter(changed).count()
    }

    /// Whether the plan can be carried out, and does something.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.trouble.is_none() && self.errors() == 0 && self.changed() > 0
    }

    /// What there is to do for this, if it [can be done](Self::is_ready).
    #[must_use]
    pub fn work(self) -> Option<Work> {
        if !self.is_ready() {
            return None;
        }
        let copies = self.action == Action::Copy;
        let songs = self.songs.into_iter().map(|row| (row, true));
        let files = songs.chain(self.others.into_iter().map(|row| (row, false)));
        let files = files.filter(|(row, _)| copies || row.changes());
        let files = files.filter_map(|(row, song)| {
            Some(work::File {
                to: row.to?,
                from: row.from,
                base: row.base,
                song,
                sheet: row.rewrite,
                kept: row.kept,
            })
        });
        Some(Work {
            copies,
            files: files.collect(),
            emptied: self.emptied,
            ..Work::default()
        })
    }
}

#[cfg(test)]
mod tests;

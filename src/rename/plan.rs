//! What a template does with files, before anything happens to them: their new names, what is in the
//! way, and which other files go along.

mod others;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{
    existing,
    folders::{Folders, Inside, Kind, Listing, inside},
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
    mounts::{self, Mounts},
    stat::Stat,
    tags::{self, Custom, Format, Kept},
    tr, tr_count, tr_mark, translation,
};

/// What to do with a file that can only be copied, if others in the selection can be moved.
const SEPARATELY: &str = tr_mark!(
    // Translators: “it” is a file in the Rename Files preview.
    "This template would copy it, but not together with files that it can move."
);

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

/// What a selected file has to do with a disc that is a folder.
#[derive(Debug)]
enum OfDisc {
    /// It is the index of the disc, which is renamed by its folder with all that is in it.
    Whole {
        folder: PathBuf,
        inside: Arc<Inside>,
        /// Why the folder cannot leave its place, whoever asks.
        held: Option<&'static str>,
    },
    /// It stays as it is, with this warning.
    Stays(String),
}

/// The files to be renamed, with what is learned about them and their folders.
#[derive(Debug)]
pub struct Selection {
    songs: Vec<Song>,
    /// Whether the sound of each file is lossless, once that was asked for.
    lossless: Vec<Option<bool>>,
    /// Whether each file is not the one that the library has for its path, but on another drive.
    elsewhere: Vec<bool>,
    /// What each file has to do with a disc that is a folder, if anything.
    discs: Vec<Option<OfDisc>>,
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

/// What happens to one file, or to a disc that is a folder.
#[derive(Debug, Eq, PartialEq)]
pub struct Row {
    /// Where it is now. For a disc, that is its folder.
    pub from: PathBuf,
    /// The folder at the top: a library folder, or another one.
    pub base: PathBuf,
    /// Its new folder within that.
    pub folder: PathBuf,
    /// Its new name to show, or a text that says it gets none.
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
    /// What is in it, if it is the folder of a disc. All of that goes where the folder goes.
    disc: Option<Arc<Inside>>,
}

/// Texts as they are listed in a sentence. Join the last one to the others with “and” or “or”.
fn joined(texts: &[Cow<'_, str>], join: impl FnOnce(String, &str) -> String) -> String {
    match texts {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => join(first.join(", "), last),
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
        texts.push(
            tr_count!(
                "{other} other file",
                "{other} other files",
                other = names.len() - count
            )
            .into(),
        );
    }
    joined(&texts, |files, last| tr!("{files} and {last}", files, last))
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
            discs: songs.iter().map(|_| None).collect(),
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
        let mut places = None;
        let discs = self.songs.iter().map(|song| {
            let folder = parent(&song.path);
            let around = folders
                .entry(folder)
                .or_insert_with(|| disc::around(folder));
            let disc = around.or_else(|| disc::folder(&song.path));
            let disc = disc.or_else(|| disc::directly_around(&song.path))?;
            let places = places.get_or_insert_with(|| {
                let kept = self.shared.iter().chain(&self.libraries);
                (Mounts::now(), kept.map(|kept| real(kept)).collect())
            });
            Some(Self::of_disc(song, disc, places))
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

    /// What a file has to do with the disc whose folder it is in. The drives come with the real
    /// paths of the folders that stay where they are.
    fn of_disc(song: &Song, disc: &Path, places: &(Mounts, Vec<PathBuf>)) -> OfDisc {
        const DRIVE: &str = tr_mark!(
            // Translators: This is the case for a DVD in its drive, for example.
            "The disc can only be copied, as its files are directly on a drive and not in a folder \
             that can be renamed or moved."
        );
        let (mounts, kept) = places;
        let name = disc.file_name().unwrap_or(disc.as_os_str()).display();
        let stays =
            |why: &str| OfDisc::Stays(tr!("The disc {name} stays as it is, as {why}.", name, why));
        if disc::folder(&song.path) != Some(disc) {
            let warning = tr!(
                // Translators: “It” is a file in the Rename Files preview.
                "It is a part of the disc {name}, which only moves as a whole.",
                name
            );
            return OfDisc::Stays(warning);
        }
        let inside = match inside(disc, &song.path) {
            Ok(inside) => Arc::new(inside),
            Err(why) => return stays(&why),
        };
        // A folder can have another path through a link, which is how a library folder can be
        // given.
        let (place, base) = (&inside.real, real(&song.base));
        let mut kept = kept.iter().chain([&base]);
        let held = match mounts::mounted_in(place) {
            _ if mounts.of(disc) == disc => Some(DRIVE),
            Ok(Some(drive)) if drive == *place => Some(DRIVE),
            Ok(Some(_)) => {
                return stays(tr!(
                    // Translators: In “The disc {name} stays as it is, as a part of it is another drive.”
                    "a part of it is another drive"
                ));
            }
            _ if kept.any(|kept| kept.starts_with(place)) => Some(tr_mark!(
                // Translators: “it” is a disc in the Rename Files preview.
                "Its folder stays where it is, as a library folder or the folder in view does. \
                 So it can only be copied.",
            )),
            _ => None,
        };
        OfDisc::Whole {
            folder: disc.to_owned(),
            inside,
            held,
        }
    }

    /// The disc that a file is, with its folder and what is in that.
    fn disc(&self, index: usize) -> Option<(&Path, &Arc<Inside>)> {
        match &self.discs[index] {
            Some(OfDisc::Whole { folder, inside, .. }) => Some((folder, inside)),
            _ => None,
        }
    }

    /// What gets the new name: the file, or the folder of the disc that it is.
    fn unit(&self, index: usize) -> &Path {
        self.disc(index)
            .map_or(&self.songs[index].path, |(folder, _)| folder)
    }

    /// Why a file cannot leave its folder, if it cannot. It can still be copied.
    fn held(&self, index: usize, access: &mut Permissions) -> Option<String> {
        let denied = tr!(
            // Translators: “its” refers to the file or disc being renamed.
            "You are not allowed to change its folder."
        );
        let song = &self.songs[index];
        let Some(OfDisc::Whole {
            folder,
            inside,
            held,
        }) = &self.discs[index]
        else {
            let info = song.entry.content.info();
            if info.is_some_and(|info| info.format == Format::Cd) {
                return Some(tr!("The songs on a CD can only be copied.").to_owned());
            }
            let allowed = access.allows(parent(&song.path));
            return (!allowed).then(|| denied.to_owned());
        };
        if let Some(held) = held {
            return Some(translation::find(held).to_owned());
        }
        if !access.allows(parent(folder)) || !access.allows(folder) {
            return Some(denied.to_owned());
        }
        // Every file in the disc leaves its folder.
        let denied = inside
            .folders
            .iter()
            .find(|inner| !access.allows(&folder.join(inner)))?;
        let denied = denied.display();
        Some(tr!(
            // Translators: “it” is a disc in the Rename Files preview.
            "You are not allowed to change the folder {denied} in it.",
            denied
        ))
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
        let songs = self.songs.iter().zip(&self.lossless).enumerate();
        let songs = songs.map(|(index, (song, sound))| {
            if let Some(OfDisc::Stays(warning)) = &self.discs[index] {
                return Row::staying(song, warning);
            }
            let base = match &template.place {
                Place::Folder(folder) if template.action != Action::Rename => folder,
                _ => &song.base,
            };
            let limit = limits.entry(base);
            let limit = limit.or_insert_with(|| system::longest_name(existing(base)));
            let disc = self.disc(index);
            naming.row((song, disc), base, *limit, &|value| match (value, disc) {
                // The path that the library has for it can be without that folder.
                (Value::FileName, Some((folder, _))) => {
                    let name = folder.file_name().unwrap_or_default();
                    name.to_string_lossy().into_owned()
                }
                _ => value.of(&song.entry, *sound, &self.custom),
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
        // What stays with its disc does so in any case.
        let stays = |index: &usize| matches!(self.discs[*index], Some(OfDisc::Stays(_)));
        let mut songs = (0..self.songs.len())
            .filter(|index| !stays(index))
            .peekable();
        songs.peek().is_some() && songs.all(|index| self.is_only_copied(index, template, access))
    }

    /// Whether a template that moves files into one folder can only copy this one, as it cannot
    /// leave its own. If it is in that folder already, a copy would only be the same song twice.
    fn is_only_copied(&self, index: usize, template: &Template, access: &mut Permissions) -> bool {
        let Place::Folder(place) = &template.place else {
            return false;
        };
        template.action == Action::Move
            && !self.unit(index).starts_with(place)
            && self.held(index, access).is_some()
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
        // What a file leaves is free for a file, and the folder of a disc for another disc. That
        // folder is still there when the files get their names.
        let files = plan
            .songs
            .iter()
            .filter(|row| row.disc.is_none() && !copies);
        let leaving: HashSet<_> = files.map(|row| key(&row.from)).collect();
        let left = plan.left_by_discs();
        let discs = plan.songs.iter().enumerate().filter_map(|(index, row)| {
            let to = row.to.as_ref().filter(|_| row.disc.is_some())?;
            Some((index, PathBuf::from(key(to))))
        });
        let discs: Vec<_> = discs.collect();
        let mut names = Names::default();
        let mut links = HashMap::new();
        for index in 0..plan.songs.len() {
            if matches!(self.discs[index], Some(OfDisc::Stays(_))) {
                continue;
            }
            let info = self.songs[index].entry.content.info();
            if cfg!(windows) && info.is_some_and(|info| info.format == Format::Cd) {
                let error =
                    tr!("Windows has no files for the songs on a CD. Rip Songs can make them.");
                plan.songs[index].errors.push(error.to_owned());
                continue;
            }
            let row = &plan.songs[index];
            // The folder that it leaves. That of a disc is not the one that has its index.
            let own = parent(self.unit(index)).to_owned();
            let leaves = !copies && row.to.as_deref().is_some_and(|to| parent(to) != own);
            let mut errors = self.missing(index, leaves);
            if !copies && let Some(held) = self.held(index, access) {
                errors.push(held);
            }
            if self.is_only_copied(index, template, access) {
                errors.push(translation::find(SEPARATELY).to_owned());
            }
            if let Some(to) = &row.to {
                let same = twins[&key(to)].iter().filter(|&&other| other != index);
                let same: Vec<_> = same.map(|&other| plan.songs[other].place()).collect();
                if !same.is_empty() {
                    errors.push(tr!(
                        "{files} would get the same name.",
                        files = listed(&same)
                    ));
                }
                let place = PathBuf::from(key(to));
                let around = |(other, disc): &&(usize, PathBuf)| {
                    *other != index && place != *disc && place.starts_with(disc)
                };
                if let Some((other, _)) = discs.iter().find(around) {
                    let disc = &plan.songs[*other].name;
                    errors.push(tr!(
                        // Translators: This is about a file in the Rename Files preview.
                        "It would be in the folder of the disc {disc}, which moves as a whole.",
                        disc
                    ));
                }
                errors.extend(match &row.disc {
                    Some(_) => unusable(&mut self.folders, to)
                        .or_else(|| occupied(&mut self.folders, to, &left)),
                    None => names.problem(&mut self.folders, to, &leaving),
                });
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
                    errors.push(tr!(
                        "You are not allowed to change the folder {folder}.",
                        folder
                    ));
                }
            }
            plan.songs[index].errors.extend(errors);
        }
    }

    /// What is wrong with a file where it is now. A link only counts if the file `leaves` its
    /// folder.
    fn missing(&mut self, index: usize, leaves: bool) -> Vec<String> {
        let song = &self.songs[index];
        let mut errors = Vec::new();
        let name = song.path.file_name();
        let mut there = true;
        match self.folders.get(parent(&song.path)) {
            Listing::Found(items) => {
                let item = items.iter().find(|item| Some(&*item.name) == name);
                there = item.is_some();
                if item.is_some_and(|item| item.tied) && leaves {
                    errors.push(
                        tr!(
                            // Translators: “It” is a file in the Rename Files preview.
                            "It is a link to another file, which it would not find from the new folder."
                        )
                        .to_owned(),
                    );
                }
            }
            Listing::Absent => there = false,
            Listing::Failed(reason) => {
                errors.push(tr!(
                    // Translators: This is about a file in the Rename Files preview.
                    "Its folder cannot be read: {reason}.",
                    reason
                ));
            }
        }
        if !there {
            errors.push(
                tr!(
                    // Translators: This is about a file in the Rename Files preview.
                    "It is not in its folder any more."
                )
                .to_owned(),
            );
        } else if self.elsewhere[index] {
            // What the library has for that one must not go with this one, or be forgotten.
            errors.push(
                tr!(
                    // Translators: This is about a file in the Rename Files preview.
                    "It is on another drive than the file that the library has here. Refresh the \
                     library first."
                )
                .to_owned(),
            );
        } else if let Known::Unreadable { reason, .. } = &song.entry.content {
            errors.push(tr!(
                // Translators: “Its” refers to the file waiting to be renamed.
                "Its tags could not be read: {reason}",
                reason = tags::display_reason(reason)
            ));
        }
        errors
    }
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

    /// What a file is to be called, without a look at what is there. A disc that is a folder is
    /// named like a file without an extension, by the rules for folders.
    fn row(
        &self,
        (song, disc): (&Song, Option<(&Path, &Arc<Inside>)>),
        base: &Path,
        limit: usize,
        find: name::Find<'_>,
    ) -> Row {
        let template = self.template;
        let from = disc.map_or(song.path.as_path(), |(folder, _)| folder);
        let folder = if template.action == Action::Rename {
            let folder = parent(from);
            folder.strip_prefix(base).unwrap_or(folder).to_owned()
        } else {
            self.folders(limit, find)
        };
        let extension = match disc {
            Some(_) => String::new(),
            None => extension(song, template),
        };
        let mut errors = Vec::new();
        let is_known = !matches!(song.entry.content, Known::Unreadable { .. });
        let name = self.write(&template.file, disc.is_some(), find);
        let name = shorten(&name, &extension, limit);
        let mut to = Some(base.join(&folder).join(format!("{name}{extension}")));
        if name.is_empty() {
            to = None;
            // Without its tags, that says it all.
            if is_known {
                errors.push(self.emptiness(find));
            }
        }
        if template.action != Action::Rename && template.place == Place::Own && !song.in_library {
            let error = tr!(
                // Translators: This is about a file in the Rename Files preview.
                "It is not in a library folder, so this template has no place to put it."
            );
            errors.push(error.to_owned());
        }
        // The longest path in a disc counts.
        let inner = disc.map_or(0, |(_, inside)| inside.longest());
        let long = |to: &PathBuf| to.as_os_str().len() + inner > LONGEST_PATH;
        if to.as_ref().is_some_and(long) {
            errors.push(
                tr!(
                    // Translators: This is about a file in the Rename Files preview.
                    "Its new path would be too long."
                )
                .to_owned(),
            );
        }
        let shown = if name.is_empty() {
            let lacks_tags = self.missing(find).iter().any(|value| value.is_in_tags());
            nameless(from, is_known && lacks_tags)
        } else {
            format!("{name}{extension}")
        };
        Row {
            from: from.to_owned(),
            base: base.to_owned(),
            folder,
            name: shown,
            to,
            errors,
            warnings: Vec::new(),
            rewrite: None,
            kept: song.entry.kept.clone(),
            disc: disc.map(|(_, inside)| Arc::clone(inside)),
        }
    }

    /// The values that this file does not have, although its name would have them.
    fn missing(&self, find: name::Find<'_>) -> Vec<Value> {
        let mut missing = Vec::new();
        for part in &self.template.file {
            if let Content::Value(written) = &part.content
                && name::is_used(&part.when, find)
                && find(written.value).is_empty()
                && !missing.contains(&written.value)
            {
                missing.push(written.value);
            }
        }
        missing
    }

    /// Why a file name is empty.
    fn emptiness(&self, find: name::Find<'_>) -> String {
        let missing = self.missing(find);
        if missing.is_empty() {
            return tr!("The new name is empty.").to_owned();
        }
        let titles: Vec<_> = missing
            .iter()
            .map(|value| value.title(self.custom))
            .collect();
        let missing = joined(&titles, |tags, last| tr!("{tags} or {last}", tags, last));
        tr!(
            "The new name is empty, as the file has no {missing}.",
            missing
        )
    }
}

/// What stands for the new name of a file that gets none.
fn nameless(from: &Path, lacks_tags: bool) -> String {
    let file = from.file_name().unwrap_or_default().to_string_lossy();
    if lacks_tags {
        tr!(
            // Translators: This stands in place of the new name of a file in Rename Files.
            "{file} gets no name, as the tags for it are missing",
            file
        )
    } else {
        tr!("{file} gets no name", file)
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
    Some(tr!(
        "The folder {folder} is a link, and the library does not follow links",
        folder = link.display()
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
    (!is_there(folder)).then(|| {
        tr!(
            "The folder {shown} is not there. Its drive may not be connected.",
            shown
        )
    })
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
        if let Some(unusable) = unusable(folders, to) {
            return Some(unusable);
        }
        let folder = self.taken(folders, to, leaving)?;
        Some(taken(folder))
    }
}

/// Why nothing can be put at this path, if its folder cannot be read.
fn unusable(folders: &mut Folders, to: &Path) -> Option<String> {
    let Listing::Failed(reason) = folders.get(parent(to)) else {
        return None;
    };
    let folder = parent(to).display();
    Some(tr!(
        "The folder {folder} cannot be used: {reason}.",
        folder,
        reason
    ))
}

/// Why a disc cannot have this folder, if something is there already. A disc never goes into a
/// folder that is there, or it would be one with what that has. As for files, a name that differs
/// only in capitals is the same. The folders that discs leave are not in the way. They are known by
/// their numbers on the drive, as a name tells too little where capitals count: beside `live`
/// there can be another `Live`.
fn occupied(folders: &mut Folders, to: &Path, left: &HashSet<(u64, u64)>) -> Option<String> {
    let folder = parent(to);
    let name = to.file_name()?.to_string_lossy().to_lowercase();
    let items = folders.items(folder).iter();
    let mut alike = items.filter(|item| item.name.to_string_lossy().to_lowercase() == name);
    let found = alike.find(|item| {
        let found = Stat::at(&folder.join(&item.name));
        !found.is_ok_and(|found| left.contains(&found.id))
    })?;
    Some(taken(matches!(found.kind, Kind::Folder | Kind::Foreign)))
}

fn taken(folder: bool) -> String {
    if folder {
        tr!("There is a folder with this name already.").to_owned()
    } else {
        tr!("There is a file with this name already.").to_owned()
    }
}

/// The path of a folder without links, or the given one if that cannot be told.
fn real(folder: &Path) -> PathBuf {
    fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned())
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
    /// A part of a disc, or a disc whose folder has more than the disc, stays as it is.
    fn staying(song: &Song, warning: &str) -> Self {
        let folder = parent(&song.path);
        let name = song.path.file_name().unwrap_or_default();
        Self {
            from: song.path.clone(),
            base: song.base.clone(),
            folder: folder.strip_prefix(&song.base).unwrap_or(folder).to_owned(),
            name: name.to_string_lossy().into_owned(),
            to: None,
            errors: Vec::new(),
            warnings: vec![warning.to_owned()],
            rewrite: None,
            kept: Kept::default(),
            disc: None,
        }
    }

    /// Where the file is now, as far as it is not clear from the folder at the top.
    fn place(&self) -> String {
        let path = self.from.strip_prefix(&self.base);
        path.unwrap_or(&self.from).display().to_string()
    }

    /// Whether it is a disc that is a folder, which gets the new name with all that is in it.
    #[must_use]
    pub fn is_disc(&self) -> bool {
        self.disc.is_some()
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

    /// The folders that discs leave or keep as their own, by their numbers on the drive.
    fn left_by_discs(&self) -> HashSet<(u64, u64)> {
        let copies = self.action == Action::Copy;
        let discs = self.songs.iter().filter(|row| row.disc.is_some());
        let leaving = discs.filter(|row| !copies && row.to.is_some());
        let ids = leaving.filter_map(|row| Stat::at(&row.from).ok());
        ids.map(|found| found.id).collect()
    }

    /// Why the plan is not true any more, if a disc is not as it was when the plan was made: the
    /// files of a disc are only renamed together, so each of them has to be known, and the folder
    /// has to be the one that the plan was made of. This reads the folders of the discs.
    fn outdated(&self) -> Option<String> {
        let copies = self.action == Action::Copy;
        let left = self.left_by_discs();
        let mut folders = Folders::default();
        let mut rows = self.songs.iter().filter(|row| copies || row.changes());
        rows.find_map(|row| {
            let (known, to) = (row.disc.as_ref()?, row.to.as_ref()?);
            let now = inside(&row.from, &row.from.join(&known.index));
            let free = occupied(&mut folders, to, &left).is_none();
            let same = now.is_ok_and(|now| now == **known) && free;
            let name = row.from.file_name().unwrap_or(row.from.as_os_str());
            (!same).then(|| {
                tr!(
                    "The disc {name} or its new place is not as it was when this preview was made. \
                     Nothing was renamed.",
                    name = name.display()
                )
            })
        })
    }

    /// What there is to do for this.
    ///
    /// # Errors
    /// Returns why there is nothing to do: the plan [cannot be done](Self::is_ready), or a disc has
    /// changed since it was made.
    pub fn work(self) -> Result<Work, Refused> {
        if !self.is_ready() {
            return Err(Refused::NotReady);
        }
        if let Some(outdated) = self.outdated() {
            return Err(Refused::Outdated(outdated));
        }
        let copies = self.action == Action::Copy;
        let mut work = Work {
            copies,
            emptied: self.emptied,
            ..Work::default()
        };
        let songs = self.songs.into_iter().map(|row| (row, true));
        let files = songs.chain(self.others.into_iter().map(|row| (row, false)));
        for (row, song) in files.filter(|(row, _)| copies || row.changes()) {
            let Some(to) = row.to else { continue };
            let Some(inside) = row.disc else {
                work.files.push(work::File {
                    to,
                    from: row.from,
                    base: row.base,
                    song,
                    sheet: row.rewrite,
                    kept: row.kept,
                });
                continue;
            };
            // Each file of a disc gets its path in the new folder, as the files of an album do. The
            // library has the disc by its index.
            let file = |path: &PathBuf, song, kept| work::File {
                from: row.from.join(path),
                to: to.join(path),
                base: row.base.clone(),
                song,
                sheet: None,
                kept,
            };
            work.discs.push((row.from.clone(), to.clone()));
            work.files.push(file(&inside.index, true, row.kept));
            let others = inside.files.iter();
            work.files
                .extend(others.map(|path| file(path, false, Kept::default())));
            // Those without files are to be there too.
            let folders = inside.folders.iter().map(|folder| to.join(folder));
            work.folders.extend(folders);
        }
        Ok(work)
    }
}

/// Why a plan gives no work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refused {
    /// It has an error, or it changes nothing.
    NotReady,
    /// What it was made of has changed. This says so to the user, and a new plan is needed.
    Outdated(String),
}

#[cfg(test)]
mod tests;

//! The other files of a folder, such as covers and logs, which go along with its songs.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use super::{
    super::{
        folders::{Folders, Item, Kind, Within},
        key,
        lists::{self, Followed, Moves, Rewrite},
        parent,
        system::LONGEST_NAME,
        template::{Action, Place, Template},
    },
    Names, Plan, Row, Selection, listed,
};
use crate::{
    folder::Album,
    paths,
    stat::Stat,
    tags::{Kept, SEPARATOR},
    tr, tr_mark, translation,
};

const UNSELECTED: &str = tr_mark!(
    // Translators: In “{names} stay in {place}, as …”. “it” is a file or folder.
    "not all audio and video files of the folder are selected"
);
const SCATTERED: &str = tr_mark!(
    // Translators: In “{names} stay in {place}, as …”. “it” is a file or folder.
    "the audio and video files of the folder go to different folders"
);
const TAKEN: &str = tr_mark!(
    // Translators: In “{names} stay in {place}, as …”. “it” is a file or folder.
    "there is a file with this name already"
);
const IN_DISC: &str = tr_mark!(
    // Translators: In “{names} stay in {place}, as …”. “it” is a file or folder.
    "it would be in the folder of a disc, which moves as a whole"
);
const LINK: &str = tr_mark!(
    // Translators: In “{names} stay in {place}, as …”. “it” is a file or folder.
    "it is a link to another file"
);
const LONG: &str = tr_mark!(
    // Translators: In “{names} stay in {place}, as …”. “it” is a file or folder.
    "its new name would be too long"
);

/// Another file that is to go along with songs.
struct Companion {
    from: PathBuf,
    to: PathBuf,
    /// The folder at the top of the new path.
    base: PathBuf,
    /// The songs that it belongs to.
    songs: Vec<usize>,
}

/// Something that stays although its songs go.
struct Left {
    path: PathBuf,
    why: &'static str,
    songs: Vec<usize>,
}

/// The selected songs of one folder.
struct Group {
    folder: PathBuf,
    songs: Vec<usize>,
}

#[derive(Default)]
struct Found {
    going: Vec<Companion>,
    left: Vec<Left>,
    /// Folders with CUE sheets, and whether their playlists belong to the selection too.
    folders: Vec<(PathBuf, bool)>,
    emptied: Vec<PathBuf>,
}

impl Selection {
    /// Find the other files that come along, and say which ones do not.
    pub(super) fn find_others(&mut self, plan: &mut Plan, template: &Template) {
        let mut groups = Vec::<Group>::new();
        let mut places = HashMap::new();
        let songs = self.songs.iter().zip(&self.discs).enumerate();
        // What is in the folder of a disc stays with it, and what is beside that folder is not its
        // own.
        for (index, (song, _)) in songs.filter(|(_, (_, disc))| disc.is_none()) {
            let folder = parent(&song.path);
            let group = *places.entry(folder).or_insert_with(|| {
                groups.push(Group {
                    folder: folder.to_owned(),
                    songs: Vec::new(),
                });
                groups.len() - 1
            });
            groups[group].songs.push(index);
        }
        let mut found = Found::default();
        for group in &groups {
            self.follow_songs(plan, group, &mut found);
            if template.action != Action::Rename
                && template.others
                && !self.shared.contains(&group.folder)
            {
                self.follow_folder(plan, group, &mut found);
            }
            found.folders.push((group.folder.clone(), true));
            found.emptied.push(group.folder.clone());
        }
        self.follow_discs(plan, template, &groups, &mut found);
        let (left, wanted) = left_by_discs(plan, &mut found);
        self.settle(plan, &mut found);
        self.follow_lists(plan, &found);
        warn(plan, found.left);
        let mut emptied = match template.action {
            Action::Move => {
                found.emptied.extend(left);
                self.emptied(found.emptied, &template.place)
            }
            Action::Rename => self.emptied(left, &template.place),
            Action::Copy => Vec::new(),
        };
        // That list also has the folders around those that are left.
        if !wanted.is_empty() {
            let is_wanted = |folder: &PathBuf| {
                let found = Stat::at(folder);
                found.is_ok_and(|found| wanted.contains(&found.id))
            };
            emptied.retain(|folder| !is_wanted(folder));
        }
        plan.emptied = emptied;
    }

    /// The folders to remove if they are empty in the end, each before the one it is in. In a
    /// library folder that includes those around them.
    fn emptied(&self, folders: Vec<PathBuf>, place: &Place) -> Vec<PathBuf> {
        let stays = |folder: &Path| {
            self.shared.contains(folder)
                || matches!(place, Place::Folder(place) if place.starts_with(folder))
        };
        let songs = self.songs.iter().filter(|song| song.in_library);
        let roots: HashSet<_> = songs.map(|song| song.base.as_path()).collect();
        let mut emptied = HashSet::new();
        for folder in folders {
            let root = folder.ancestors().find(|folder| roots.contains(folder));
            let around = folder.ancestors().take_while(|around| match root {
                Some(root) => *around != root,
                None => *around == folder,
            });
            emptied.extend(around.filter(|folder| !stays(folder)).map(Path::to_owned));
        }
        let mut emptied: Vec<_> = emptied.into_iter().collect();
        emptied.sort_unstable_by_key(|folder| Reverse(folder.components().count()));
        emptied
    }

    /// Have files with the name of a song go with it, such as its lyrics.
    fn follow_songs(&mut self, plan: &Plan, group: &Group, found: &mut Found) {
        let selected: HashMap<_, _> = group
            .songs
            .iter()
            .filter_map(|&index| Some((self.songs[index].path.file_name()?, index)))
            .collect();
        let items = self.folders.items(&group.folder);
        let songs = songs(items);
        for item in items.iter().filter(|item| is_other(item)) {
            let Some((song, rest)) = owner(&songs, &item.name) else {
                continue;
            };
            let Some(&index) = selected.get(song) else {
                continue;
            };
            let row = &plan.songs[index];
            let Some(to) = &row.to else { continue };
            let mut name = to.file_stem().unwrap_or_default().to_owned();
            name.push(rest);
            let long = name.len() > LONGEST_NAME;
            let from = group.folder.join(&item.name);
            let to = to.with_file_name(name);
            let tied = item.tied && plan.action != Action::Copy && parent(&to) != group.folder;
            let songs = vec![index];
            match long.then_some(LONG).or(tied.then_some(LINK)) {
                Some(why) => found.left.push(Left {
                    path: from,
                    why,
                    songs,
                }),
                None => found.going.push(Companion {
                    from,
                    to,
                    base: row.base.clone(),
                    songs,
                }),
            }
        }
    }

    /// Have the rest of a folder go with its songs, if they all go to the same place.
    fn follow_folder(&mut self, plan: &Plan, group: &Group, found: &mut Found) {
        let mut names: HashSet<_> = songs(self.folders.items(&group.folder))
            .into_iter()
            .collect();
        for &index in &group.songs {
            if let Some(name) = self.songs[index].path.file_name() {
                names.remove(name);
            }
        }
        let all = names.is_empty();
        self.follow(plan, &group.folder, &group.songs, all, found);
    }

    /// Have what is beside the folders for the discs of an album go with those, if all of them go to
    /// the same folder.
    fn follow_discs(
        &mut self,
        plan: &Plan,
        template: &Template,
        groups: &[Group],
        found: &mut Found,
    ) {
        let mut albums = Vec::<(&Path, Vec<&Group>)>::new();
        for group in groups {
            let folder = parent(&group.folder);
            if groups.iter().any(|group| group.folder == folder) {
                continue;
            }
            match albums.iter_mut().find(|(known, _)| *known == folder) {
                Some((_, discs)) => discs.push(group),
                None => albums.push((folder, vec![group])),
            }
        }
        for (folder, discs) in albums {
            let songs: Vec<_> = discs.iter().flat_map(|disc| &disc.songs).copied().collect();
            let album = discs.len() >= 2 && self.are_one_album(&songs);
            found.folders.push((folder.to_owned(), album));
            // Nothing else is in the way of removing it once its last folder has gone.
            if !self.shared.contains(folder) {
                found.emptied.push(folder.to_owned());
            }
            if !album
                || template.action == Action::Rename
                || !template.others
                || self.shared.contains(folder)
            {
                continue;
            }
            let mut all = true;
            for disc in &discs {
                let count = self::songs(self.folders.items(&disc.folder)).len();
                all &= count == disc.songs.len();
            }
            let is_disc = |path: &Path| discs.iter().any(|disc| disc.folder == path);
            let items = self.folders.items(folder).iter();
            let others = items.filter(|item| matches!(item.kind, Kind::Song | Kind::Folder));
            let others: Vec<_> = others.map(|item| folder.join(&item.name)).collect();
            for path in others.iter().filter(|path| !is_disc(path)) {
                all &= path.is_dir() && !matches!(self.folders.within(path), Within::Songs);
            }
            self.follow(plan, folder, &songs, all, found);
        }
    }

    /// Whether all of these are of the same album.
    fn are_one_album(&self, songs: &[usize]) -> bool {
        let mut albums = songs.iter().map(|&index| {
            let song = &self.songs[index];
            let text = |field| song.entry.values(field, &self.custom).join(SEPARATOR);
            // Without an album artist, the folder with the discs decides.
            Album::of(text, parent(&song.path))
        });
        let first = albums.next().flatten();
        first.is_some() && albums.all(|album| album == first)
    }

    /// Have the other files of a folder go where its `songs` go, or say why they stay.
    fn follow(
        &mut self,
        plan: &Plan,
        folder: &Path,
        songs: &[usize],
        all: bool,
        found: &mut Found,
    ) {
        let rows = songs.iter().map(|&index| &plan.songs[index]);
        let mut targets = rows.filter_map(|row| Some((parent(row.to.as_deref()?), &row.base)));
        let Some((target, base)) = targets.next() else {
            return;
        };
        let together = targets.all(|(other, _)| key(other) == key(target));
        if together && target == folder {
            return;
        }
        let why = match (all, together) {
            (false, _) => Some(UNSELECTED),
            (true, false) => Some(SCATTERED),
            (true, true) => None,
        };
        let items = self.folders.items(folder);
        let known = self::songs(items);
        let others: Vec<_> = items
            .iter()
            .filter(|item| {
                is_other(item) && owner(&known, &item.name).is_none()
                    || matches!(item.kind, Kind::Folder)
            })
            .map(|item| {
                let inner = matches!(item.kind, Kind::Folder);
                let tied = item.tied && plan.action != Action::Copy;
                (item.name.clone(), inner, tied)
            })
            .collect();
        for (name, inner, tied) in others {
            let path = folder.join(&name);
            let (files, why) = if inner {
                match self.folders.within(&path) {
                    Within::Songs => continue,
                    Within::Unknown(reason) => (Vec::new(), why.or(Some(reason))),
                    Within::Files(files, folders) => {
                        if why.is_none() {
                            found
                                .emptied
                                .extend(folders.iter().map(|inner| path.join(inner)));
                            found.emptied.push(path.clone());
                        }
                        let files = files.iter().map(|file| Path::new(&name).join(file));
                        (files.collect(), why)
                    }
                }
            } else {
                (vec![PathBuf::from(&name)], why.or(tied.then_some(LINK)))
            };
            match why {
                Some(why) => found.left.push(Left {
                    path,
                    why,
                    songs: songs.to_vec(),
                }),
                None => found.going.extend(files.into_iter().map(|file| Companion {
                    from: folder.join(&file),
                    to: target.join(&file),
                    base: base.clone(),
                    songs: songs.to_vec(),
                })),
            }
        }
    }

    /// Leave those that would have the name of another file. That can keep the place of one that
    /// still another was to have.
    fn settle(&mut self, plan: &Plan, found: &mut Found) {
        let mut names = Names::default();
        let songs: HashSet<_> = plan
            .songs
            .iter()
            .filter_map(|row| row.to.as_deref())
            .collect();
        let songs: HashSet<_> = songs.into_iter().map(key).collect();
        // Only a disc is in the folder that it gets.
        let discs = plan.songs.iter().filter(|row| row.disc.is_some());
        let discs = discs.filter_map(|row| row.to.as_deref());
        let discs: Vec<_> = discs.map(|to| PathBuf::from(key(to))).collect();
        let in_disc = |other: &mut Companion| {
            let to = PathBuf::from(key(&other.to));
            discs.iter().any(|disc| to.starts_with(disc))
        };
        let blocked = found.going.extract_if(.., in_disc);
        let blocked: Vec<_> = blocked.collect();
        found.left.extend(blocked.into_iter().map(|other| Left {
            path: other.from,
            why: IN_DISC,
            songs: other.songs,
        }));
        loop {
            let mut leaving = HashSet::new();
            if plan.action != Action::Copy {
                // The folder of a disc that leaves is still there when the files get their names.
                let files = plan.songs.iter().filter(|row| row.disc.is_none());
                leaving.extend(files.map(|row| key(&row.from)));
                leaving.extend(found.going.iter().map(|other| key(&other.from)));
            }
            let mut claimed = songs.clone();
            let folders: &mut Folders = &mut self.folders;
            let blocked = found.going.extract_if(.., |other| {
                names.taken(folders, &other.to, &leaving).is_some()
                    || !claimed.insert(key(&other.to))
            });
            let blocked: Vec<_> = blocked.collect();
            if blocked.is_empty() {
                return;
            }
            found.left.extend(blocked.into_iter().map(|other| Left {
                path: other.from,
                why: TAKEN,
                songs: other.songs,
            }));
        }
    }

    /// Add the other files, including CUE sheets and playlists whose names change only inside.
    fn follow_lists(&mut self, plan: &mut Plan, found: &Found) {
        let mut moved = Moves::default();
        for row in &plan.songs {
            if let Some(to) = &row.to {
                moved.add(&row.from, to, true);
                if let Some(inside) = &row.disc {
                    let index = &inside.index;
                    moved.add(&row.from.join(index), &to.join(index), true);
                }
            }
        }
        for other in &found.going {
            moved.add(&other.from, &other.to, false);
        }
        let mut lists = HashMap::new();
        for (folder, playlists) in &found.folders {
            for item in self.folders.items(folder) {
                if let Some(content) = item.list(folder, *playlists) {
                    lists.insert(folder.join(&item.name), content);
                }
            }
        }
        let mut others = Vec::new();
        for other in &found.going {
            let from = &other.from;
            let mut row = along(from.clone(), &other.to, &other.base);
            let content = lists.remove(from).or_else(|| {
                // A sheet in a subfolder can go along too.
                if !crate::subtracks::is_sheet(from.as_os_str()) {
                    return None;
                }
                let folder = parent(from);
                let mut items = self.folders.items(folder).iter();
                let item = items.find(|item| from.file_name() == Some(&item.name))?;
                item.list(folder, false)
            });
            if let Some(content) = content {
                self.update_list(plan, &mut row, &other.songs, content, &moved);
            }
            others.push(row);
        }
        if plan.action != Action::Copy {
            let mut stay: Vec<_> = lists.into_iter().collect();
            stay.sort_unstable();
            for (path, content) in stay {
                let songs = plan.songs.iter().enumerate();
                let near = songs.filter(|(_, row)| parent(&row.from) == parent(&path));
                let near: Vec<_> = near.map(|(index, _)| index).collect();
                // There may be no songs beside a list around the discs. Show it where it stays.
                let mut roots = self.libraries.iter().map(PathBuf::as_path);
                let base = roots.find(|root| path.starts_with(root));
                let mut row = along(path.clone(), &path, base.unwrap_or_else(|| parent(&path)));
                self.update_list(plan, &mut row, &near, content, &moved);
                if row.follows() || !row.warnings.is_empty() {
                    others.push(row);
                }
            }
        }
        plan.others = others;
    }

    fn update_list(
        &mut self,
        plan: &mut Plan,
        row: &mut Row,
        songs: &[usize],
        before: Vec<u8>,
        moved: &Moves,
    ) {
        let playlist = lists::is_playlist(&row.from);
        let mut names = None;
        let find = |path: &Path, same| {
            if !playlist {
                return self.folders.find(path, same);
            }
            // Only a guessed encoding needs this check. Use the listing we already have.
            let names = names.get_or_insert_with(|| {
                let items = self.folders.items(parent(&row.from)).iter();
                let files = items.filter(|item| !matches!(item.kind, Kind::Folder | Kind::Foreign));
                files
                    .map(|item| lists::key(Path::new(&item.name)).into_owned())
                    .collect::<HashSet<_>>()
            });
            names
                .get(&*lists::key(Path::new(path.file_name()?)))
                .cloned()
        };
        let to = row.to.as_deref().expect("a companion has a destination");
        let followed = lists::follow(&before, (&row.from, to), find, moved);
        complain(plan, row, songs, &followed);
        row.rewrite = followed.after.map(|after| Rewrite { before, after });
    }
}

/// The folders that discs leave, also if they only get other names. Playlists beside them can name
/// them. With them come the folders that are to be there in the end although one of these is the
/// same: a folder of a disc can have nothing in it, and be the one that another disc leaves, or the
/// same one in other capitals.
fn left_by_discs(plan: &Plan, found: &mut Found) -> (Vec<PathBuf>, HashSet<(u64, u64)>) {
    let discs = plan.songs.iter().filter_map(|row| {
        let inside = row.disc.as_ref().filter(|_| row.changes())?;
        Some((&row.from, row.to.as_ref()?, inside))
    });
    let mut left = Vec::new();
    let mut wanted = HashSet::new();
    for (from, to, inside) in discs {
        found.folders.push((parent(from).to_owned(), true));
        left.push(from.clone());
        for inner in &inside.folders {
            left.push(from.join(inner));
            wanted.extend(Stat::at(&to.join(inner)).map(|found| found.id));
        }
    }
    (left, wanted)
}

fn is_other(item: &Item) -> bool {
    matches!(item.kind, Kind::Other | Kind::List(_))
}

/// The names of the songs in a folder.
fn songs(items: &[Item]) -> Vec<&OsStr> {
    let songs = items.iter().filter(|item| matches!(item.kind, Kind::Song));
    songs.map(|item| item.name.as_os_str()).collect()
}

/// The song whose name another file has, with the rest of that name, such as `.en.lrc`. Where one
/// name goes on with another, that is the longest one.
fn owner<'a>(songs: &[&'a OsStr], name: &OsStr) -> Option<(&'a OsStr, PathBuf)> {
    let named = songs.iter().filter_map(|song| {
        let rest = after(name, Path::new(song).file_stem()?)?;
        rest.starts_with(b".").then_some((*song, rest))
    });
    let (song, rest) = named.min_by_key(|(_, rest)| rest.len())?;
    Some((song, paths::from_bytes(rest.to_vec())?))
}

/// What a name has after this start, which on Windows can be in another case.
fn after<'a>(name: &'a OsStr, start: &OsStr) -> Option<&'a [u8]> {
    let first = paths::to_bytes(Path::new(start));
    let rest = paths::to_bytes(Path::new(name)).strip_prefix(first);
    if rest.is_some() || !cfg!(windows) {
        return rest;
    }
    let mut rest = name.to_str()?.chars();
    let alike = |one: char, other: char| one.to_lowercase().eq(other.to_lowercase());
    let mut start = start.to_str()?.chars();
    let same = start.all(|one| rest.next().is_some_and(|other| alike(one, other)));
    same.then_some(rest.as_str().as_bytes())
}

fn along(from: PathBuf, to: &Path, base: &Path) -> Row {
    let folder = parent(to);
    Row {
        from,
        base: base.to_owned(),
        folder: folder.strip_prefix(base).unwrap_or(folder).to_owned(),
        name: name_of(to),
        to: Some(to.to_owned()),
        errors: Vec::new(),
        warnings: Vec::new(),
        rewrite: None,
        kept: Kept::default(),
        disc: None,
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().map(OsString::from);
    name.unwrap_or_default().to_string_lossy().into_owned()
}

/// Warn on the playlist itself. A sheet has its warnings on the songs that it belongs to.
fn complain(plan: &mut Plan, list: &mut Row, songs: &[usize], followed: &Followed) {
    let name = name_of(&list.from);
    if followed.invalid {
        list.warnings.push(tr!(
            // Translators: {name} is the playlist whose entries cannot be updated.
            "{name} keeps its old names because it is not UTF-8.",
            name
        ));
    }
    if followed.unsure {
        let warning = tr!(
            // Translators: {name} is a playlist or CUE sheet.
            "{name} may keep old names in it, as its encoding is not known.",
            name
        );
        if lists::is_playlist(&list.from) {
            list.warnings.push(warning);
        } else {
            for &song in songs {
                plan.songs[song].warnings.push(warning.clone());
            }
        }
    }
    if !followed.unwritable.is_empty() {
        let (about, names): (HashSet<_>, Vec<_>) = followed.unwritable.iter().cloned().unzip();
        if lists::is_playlist(&list.from) {
            let files = listed(&names);
            list.warnings.push(if names.len() == 1 {
                tr!(
                    "The playlist keeps an old name because its encoding cannot store {files}.",
                    files
                )
            } else {
                tr!(
                    "The playlist keeps old names because its encoding cannot store {files}.",
                    files
                )
            });
            return;
        }
        let warning = tr!(
            // Translators: {name} is a CUE sheet, {files} lists the new file names.
            "{name} keeps an old name in it, as its encoding does not have all characters of {files}.",
            name,
            files = listed(&names)
        );
        for (index, row) in plan.songs.iter_mut().enumerate() {
            if songs.contains(&index) || about.contains(&row.from) {
                row.warnings.push(warning.clone());
            }
        }
    }
}

/// Say at each song what stays in its folder, and why.
fn warn(plan: &mut Plan, left: Vec<Left>) {
    let mut warnings = HashMap::<_, Vec<_>>::new();
    let mut order = Vec::new();
    for Left { path, why, songs } in left {
        for song in songs {
            let about = (song, parent(&path).to_owned(), why);
            let names = warnings.entry(about.clone()).or_insert_with(|| {
                order.push(about);
                Vec::new()
            });
            names.push(name_of(&path));
        }
    }
    for about in order {
        let names = &warnings[&about];
        let (song, folder, why) = about;
        let row = &mut plan.songs[song];
        let place = folder.strip_prefix(&row.base).unwrap_or(&folder);
        let place = if place.as_os_str().is_empty() {
            &folder
        } else {
            place
        };
        let why = translation::find(why);
        let place = place.display();
        let warning = if let [name] = &names[..] {
            tr!("{name} stays in {place}, as {why}.", name, place, why)
        } else {
            tr!(
                "{names} stay in {place}, as {why}.",
                names = listed(names),
                place,
                why
            )
        };
        row.warnings.push(warning);
    }
}

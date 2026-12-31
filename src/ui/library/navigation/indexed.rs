//! The navigation tree's rows for indexed files: all of them, the libraries with their library
//! folders, the files that are unavailable by folder, and every file by its tags.
//!
//! Rows are made when the row above them is expanded. From then on only those that differ are
//! replaced, so the tree keeps its place and its expanded rows while files are being read.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    library::{
        Choice, Condition, Folder, Level, Library, LibraryId, Request, Root, RootId, SortOrder,
    },
    tags::{Custom, DatePart, Field, of_half_stars, release},
    tr,
};

use super::{Icon, Node, Target, layout::Group, printable};
use crate::ui::{soon, stars};

/// A way to browse files by their tags. Each is a row of its own, which lists no files itself, apart
/// from the favorites.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(in crate::ui) enum Browse {
    Artist,
    AlbumArtist,
    Album,
    Title,
    Genre,
    ReleaseYear,
    RecordingYear,
    ReleaseType,
    Label,
    Favorite,
    Rating,
}

impl Browse {
    pub(super) const ALL: [Self; 11] = [
        Self::Artist,
        Self::AlbumArtist,
        Self::Album,
        Self::Title,
        Self::Genre,
        Self::ReleaseYear,
        Self::RecordingYear,
        Self::ReleaseType,
        Self::Label,
        Self::Favorite,
        Self::Rating,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Artist => Field::Artist.display_name(),
            Self::AlbumArtist => Field::AlbumArtist.display_name(),
            Self::Album => Field::Album.display_name(),
            Self::Title => Field::Title.display_name(),
            Self::Genre => Field::Genre.display_name(),
            Self::ReleaseYear => Field::ReleaseDate.display_part_name(DatePart::Year),
            Self::RecordingYear => Field::RecordingDate.display_part_name(DatePart::Year),
            Self::ReleaseType => Field::ReleaseType.display_name(),
            Self::Label => Field::Label.display_name(),
            Self::Favorite => Field::Favorite.display_name(),
            Self::Rating => Field::Rating.display_name(),
        }
    }

    /// What its own row leads to.
    fn description(self) -> &'static str {
        match self {
            Self::Artist => tr!("The files of every library by artist"),
            Self::AlbumArtist => tr!("The files of every library by album artist"),
            Self::Album => tr!("The files of every library by album"),
            Self::Title => tr!("The files of every library by title"),
            Self::Genre => tr!("The files of every library by genre"),
            Self::ReleaseYear => tr!("The files of every library by release year"),
            Self::RecordingYear => tr!("The files of every library by recording year"),
            Self::ReleaseType => tr!("The files of every library by release type"),
            // Translators: This label is the company that has released the music.
            Self::Label => tr!("The files of every library by label"),
            Self::Favorite => tr!("The favorites of every library"),
            Self::Rating => tr!("The files of every library by rating"),
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Self::Artist => Icon::Artist,
            Self::AlbumArtist => Icon::AlbumArtist,
            Self::Album => Icon::Album,
            Self::Title => Icon::Title,
            Self::Genre => Icon::Genre,
            Self::ReleaseYear => Icon::ReleaseYear,
            Self::RecordingYear => Icon::RecordingYear,
            Self::ReleaseType => Icon::ReleaseType,
            Self::Label => Icon::Label,
            Self::Favorite => Icon::Heart(true),
            Self::Rating => Icon::Star(2),
        }
    }

    /// Its name in the settings file.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::AlbumArtist => "album-artist",
            Self::Album => "album",
            Self::Title => "title",
            Self::Genre => "genre",
            Self::ReleaseYear => "release-year",
            Self::RecordingYear => "recording-year",
            Self::ReleaseType => "release-type",
            Self::Label => "label",
            Self::Favorite => "favorite",
            Self::Rating => "rating",
        }
    }

    /// What each level of rows below tells files apart by, from the top.
    fn levels(self) -> &'static [Level] {
        use Level::{Decade, HalfStars, Initial, Value, Year};
        const ALBUM: Level = Value(Field::Album);
        match self {
            Self::Artist => &[Initial(Field::Artist), Value(Field::Artist), ALBUM],
            Self::AlbumArtist => &[
                Initial(Field::AlbumArtist),
                Value(Field::AlbumArtist),
                ALBUM,
            ],
            Self::Album => &[Initial(Field::Album), ALBUM],
            Self::Title => &[Initial(Field::Title), Value(Field::Title)],
            Self::Genre => &[Value(Field::Genre), Value(Field::Artist), ALBUM],
            Self::ReleaseYear => &[Decade(Field::ReleaseDate), Year(Field::ReleaseDate), ALBUM],
            Self::RecordingYear => &[
                Decade(Field::RecordingDate),
                Year(Field::RecordingDate),
                ALBUM,
            ],
            Self::ReleaseType => &[Value(Field::ReleaseType), Initial(Field::Album), ALBUM],
            Self::Label => &[Initial(Field::Label), Value(Field::Label), ALBUM],
            Self::Favorite => &[Value(Field::Favorite)],
            Self::Rating => &[HalfStars(Field::Rating)],
        }
    }

    /// What the files have that its own row lists, if it lists any. There are no rows below it then.
    pub(super) fn own(self) -> Option<Condition> {
        (self == Self::Favorite).then(|| Condition::Value(Field::Favorite, Some("1".to_owned())))
    }

    /// The row for the files with this name or year.
    pub(in crate::ui::library) fn with(self, value: &str, order: &SortOrder) -> Option<Target> {
        let mut within = Vec::new();
        for level in self.levels() {
            within.push(level.choice(value, order)?);
            if matches!(level, Level::Value(_) | Level::Year(_)) {
                break;
            }
        }
        Some(Target::Tagged { by: self, within })
    }

    /// The field whose names it groups under their first character.
    pub(in crate::ui::library) fn sorted_by(self) -> Option<Field> {
        match self.levels()[0] {
            Level::Initial(field) => Some(field),
            _ => None,
        }
    }

    /// The level of the rows below the one with these conditions. The row for files without a
    /// name is among the groups of names, and has the level that names have below it.
    fn below(self, within: &[Condition], tags: &Custom) -> Option<Level> {
        let levels = self.levels();
        let Some(last) = within.last().map(Condition::level) else {
            return levels.first().copied();
        };
        let rest = levels.iter().skip_while(|level| **level != last);
        rest.skip(1).copied().find(|level| available(*level, tags))
    }

    pub(in crate::ui) fn available(self, tags: &Custom) -> bool {
        available(self.levels()[0], tags)
    }
}

fn available(level: Level, tags: &Custom) -> bool {
    match level {
        Level::Initial(field)
        | Level::Value(field)
        | Level::Decade(field)
        | Level::Year(field)
        | Level::HalfStars(field) => !tags.hidden(field),
    }
}

/// What a row calls a condition.
fn name(condition: &Condition) -> String {
    match condition {
        Condition::Initial(_, initial) => initial.to_string(),
        Condition::Value(Field::ReleaseType, Some(value)) => {
            printable(release::display_name(value))
        }
        Condition::Value(_, Some(value)) => printable(value),
        Condition::Value(field, None) => match field {
            Field::Artist => tr!("No Artist"),
            Field::AlbumArtist => tr!("No Album Artist"),
            Field::Album => tr!("No Album"),
            Field::Title => tr!("No Title"),
            Field::Genre => tr!("No Genre"),
            // Translators: This label is the company that has released the music.
            Field::Label => tr!("No Label"),
            Field::ReleaseType => tr!("No Release Type"),
            _ => unreachable!("no rows are made for this field"),
        }
        .to_owned(),
        // Translators: A decade by its first year, as in “1990s”.
        Condition::Decade(_, year) => tr!("{year}s", year),
        Condition::Year(_, Some(year)) => year.to_string(),
        Condition::Year(Field::RecordingDate, None) => tr!("No Recording Year").to_owned(),
        Condition::Year(_, None) => tr!("No Release Year").to_owned(),
        Condition::HalfStars(_, halves) => of_half_stars(*halves),
    }
}

/// Finds the choices for several lists of rows at once, as
/// [`choices`](media_organizer::library::choices) does.
pub(super) type Choices = Box<dyn Fn(&[Request<'_>]) -> Vec<Vec<Choice>>>;

/// The rows for indexed files.
#[derive(Default)]
pub(super) struct Indexed {
    shown: RefCell<Shown>,
    pub(super) tags: RefCell<Custom>,
    choices: RefCell<Option<Choices>>,
    /// The rows under each expanded item. Lists the tree has dropped stay until the next
    /// refresh.
    lists: RefCell<HashMap<Target, glib::WeakRef<gio::ListStore>>>,
    /// Whether a row is shown only because it or one below it is chosen. No file has its value
    /// any more.
    outdated: Cell<bool>,
}

/// The libraries and folders to show.
#[derive(Default)]
pub(in crate::ui::library) struct Shown {
    pub(in crate::ui::library) libraries: Vec<Library>,
    pub(in crate::ui::library) roots: Vec<Root>,
    /// The tree of each of the `roots`.
    pub(in crate::ui::library) folders: Vec<Folder>,
    /// The trees of the library folders with files that are unavailable.
    pub(in crate::ui::library) unavailable: Vec<Folder>,
}

impl Shown {
    fn root(&self, id: RootId) -> Option<&Root> {
        self.roots.iter().find(|root| root.id == id)
    }

    /// The name of a library folder.
    fn name(&self, id: RootId) -> Option<&str> {
        let folder = self.folders.iter().find(|folder| folder.root == id)?;
        Some(&folder.name)
    }

    /// The rows for library folders.
    fn root_rows<'a>(
        &self,
        folders: impl Iterator<Item = &'a Folder>,
        target: fn(RootId, PathBuf) -> Target,
    ) -> Vec<Node> {
        let rows = folders.filter_map(|folder| {
            let path = &self.root(folder.root)?.path;
            Some(folder_row(folder, path, target))
        });
        rows.collect()
    }
}

/// The rows for the subfolders of the folder at `path` in the library folder `root`.
fn subfolder_rows(
    trees: &[Folder],
    root: RootId,
    path: &Path,
    target: fn(RootId, PathBuf) -> Target,
) -> Vec<Node> {
    let mut folder = trees.iter().find(|folder| folder.root == root);
    while let Some(above) = folder.filter(|folder| folder.path != path) {
        let mut children = above.children.iter();
        folder = children.find(|child| path.starts_with(&child.path));
    }
    let children = folder.into_iter().flat_map(|folder| &folder.children);
    children
        .map(|folder| folder_row(folder, &folder.path, target))
        .collect()
}

fn folder_row(folder: &Folder, path: &Path, target: fn(RootId, PathBuf) -> Target) -> Node {
    Node {
        icon: Some(Icon::Folder),
        target: target(folder.root, folder.path.clone()),
        name: printable(&folder.name),
        tooltip: printable(&path.to_string_lossy()),
        first: false,
        leaf: folder.children.is_empty(),
    }
}

/// A folder under its library.
fn in_library(root: RootId, path: PathBuf) -> Target {
    Target::Folder { root, path }
}

/// A folder under **Unavailable files**.
fn unavailable(root: RootId, path: PathBuf) -> Target {
    Target::UnavailableIn { root, path }
}

impl Indexed {
    /// Find the rows to browse by with `choices`.
    pub(super) fn set_choices(&self, choices: Choices) {
        self.choices.replace(Some(choices));
    }

    /// Show these libraries and folders. The `chosen` row is replaced only if it differs.
    pub(super) fn set(&self, shown: Shown, chosen: Option<&Target>) {
        self.shown.replace(shown);
        self.update(chosen, |target| !matches!(target, Target::Tagged { .. }));
    }

    /// The expanded rows in library folders that have another name in `shown`, which replaces the
    /// rows of these.
    pub(super) fn renamed(&self, shown: &Shown) -> Vec<Target> {
        let before = self.shown.borrow();
        let renamed = |root: &RootId| before.name(*root) != shown.name(*root);
        let lists = self.lists().into_iter().map(|(target, _)| target);
        let expanded = lists.filter(|target| match target {
            Target::Folder { root, .. } | Target::UnavailableIn { root, .. } => renamed(root),
            _ => false,
        });
        expanded.collect()
    }

    /// Bring the rows for what files have in their tags up to date. The one that is `chosen`,
    /// and those above it, stay even if no file has their value any more.
    pub(super) fn refresh_values(&self, chosen: Option<&Target>) {
        self.outdated.set(false);
        self.update(chosen, |target| matches!(target, Target::Tagged { .. }));
    }

    /// Bring the lists of rows under some items up to date. Rows that are chosen or expanded are
    /// replaced only if they differ.
    fn update(&self, chosen: Option<&Target>, which: impl Fn(&Target) -> bool) {
        let lists = self.lists();
        let expanded = lists.iter().map(|(target, _)| target);
        let kept = expanded.chain(chosen).cloned().collect();
        let due: Vec<_> = lists.iter().filter(|(target, _)| which(target)).collect();
        let targets: Vec<_> = due.iter().map(|(target, _)| target).collect();
        for ((_, list), rows) in due.iter().zip(self.rows(&targets, chosen)) {
            update(list, &rows, &kept);
        }
    }

    /// Whether the last refresh left a row for a value that no file has.
    pub(super) fn outdated(&self) -> bool {
        self.outdated.get()
    }

    /// The lists of rows the tree still has.
    fn lists(&self) -> Vec<(Target, gio::ListStore)> {
        let mut lists = self.lists.borrow_mut();
        lists.retain(|_, list| list.upgrade().is_some());
        let live = lists.iter();
        live.filter_map(|(target, list)| Some((target.clone(), list.upgrade()?)))
            .collect()
    }

    /// The library that a library folder belongs to.
    pub(super) fn library_of(&self, root: RootId) -> Option<LibraryId> {
        Some(self.shown.borrow().root(root)?.library)
    }

    pub(super) fn with_libraries<R>(&self, read: impl FnOnce(&[Library]) -> R) -> R {
        read(&self.shown.borrow().libraries)
    }

    /// The row of a group, if there is anything to show in it.
    pub(super) fn group(&self, group: Group) -> Option<Node> {
        let shown = self.shown.borrow();
        let name = group.name(&shown.libraries);
        let tooltip = match group {
            Group::AllFiles => tr!("Every file of every library").to_owned(),
            // Translators: {name} is a library.
            Group::Library(_) => tr!("Every file in {name}", name),
            Group::Locations => {
                tr!("Folders on this computer and its drives, outside the library").to_owned()
            }
            Group::Unavailable if shown.unavailable.is_empty() => return None,
            Group::Unavailable => {
                tr!("Files that are missing or whose folder cannot be read now").to_owned()
            }
            Group::Tags(by) if !by.available(&self.tags.borrow()) => return None,
            Group::Tags(by) => by.description().to_owned(),
        };
        Some(Node {
            icon: Some(group.icon()),
            target: group.target(),
            name: name.to_owned(),
            tooltip,
            first: shown.libraries.len() > 1 && group == Group::Library(shown.libraries[0].id),
            leaf: matches!(group, Group::AllFiles | Group::Tags(Browse::Favorite)),
        })
    }

    /// The rows under an item.
    pub(super) fn children(self: &Rc<Self>, node: &Node) -> Option<gio::ListModel> {
        if node.leaf {
            return None;
        }
        let list = gio::ListStore::new::<glib::BoxedAnyObject>();
        let target = node.target.clone();
        let mut lists = self.lists.borrow_mut();
        lists.insert(target.clone(), list.downgrade());
        drop(lists);
        if matches!(target, Target::Tagged { .. }) {
            // Finding values takes a pass over all files. The tree also asks for the rows to
            // learn whether a row can be expanded, and then drops them at once. Rows that are
            // still wanted a moment later arrive before the next frame is drawn.
            let (this, wanted) = (Rc::downgrade(self), list.downgrade());
            soon(move || {
                if let (Some(this), Some(list)) = (this.upgrade(), wanted.upgrade())
                    && list.n_items() == 0
                {
                    this.fill(&list, &target);
                }
            });
        } else {
            self.fill(&list, &target);
        }
        Some(list.upcast())
    }

    /// Have the rows under an item that was just expanded at once.
    pub(super) fn hurry(&self, target: &Target) {
        let list = self.lists.borrow().get(target).cloned();
        let list = list.and_then(|list| list.upgrade());
        if let Some(list) = list.filter(|list| list.n_items() == 0) {
            self.fill(&list, target);
        }
    }

    /// Show the rows under an item in a new list.
    fn fill(&self, list: &gio::ListStore, target: &Target) {
        for rows in self.rows(&[target], None) {
            update(list, &rows, &HashSet::new());
        }
    }

    /// The rows under each of these items.
    fn rows(&self, targets: &[&Target], chosen: Option<&Target>) -> Vec<Vec<Node>> {
        let tagged = targets.iter().filter_map(|target| match target {
            Target::Tagged { by, within } => Some((*by, &within[..])),
            _ => None,
        });
        let mut tagged = self
            .tag_rows(&tagged.collect::<Vec<_>>(), chosen)
            .into_iter();
        let rows = targets.iter().map(|target| match target {
            Target::Tagged { .. } => tagged.next().unwrap_or_default(),
            _ => self.folder_rows(target),
        });
        rows.collect()
    }

    /// The rows for folders under an item.
    fn folder_rows(&self, target: &Target) -> Vec<Node> {
        let shown = self.shown.borrow();
        match target {
            Target::Library(library) => {
                let roots = shown.roots.iter().zip(&shown.folders);
                let roots = roots.filter(|(root, _)| root.library == *library);
                shown.root_rows(roots.map(|(_, folder)| folder), in_library)
            }
            Target::Folder { root, path } => {
                subfolder_rows(&shown.folders, *root, path, in_library)
            }
            Target::Unavailable => shown.root_rows(shown.unavailable.iter(), unavailable),
            Target::UnavailableIn { root, path } => {
                subfolder_rows(&shown.unavailable, *root, path, unavailable)
            }
            Target::All
            | Target::Locations
            | Target::Place(_)
            | Target::Drive(_)
            | Target::Tagged { .. } => Vec::new(),
        }
    }

    /// The rows below each of these, which have a way to browse and the conditions down to them.
    fn tag_rows(
        &self,
        parents: &[(Browse, &[Condition])],
        chosen: Option<&Target>,
    ) -> Vec<Vec<Node>> {
        let requests: Vec<_> = parents
            .iter()
            .filter_map(|(by, above)| {
                Some(Request {
                    above,
                    level: by.below(above, &self.tags.borrow())?,
                    chosen: chosen_below(chosen, *by, above).first(),
                })
            })
            .collect();
        let find = self.choices.borrow();
        let lists = find.as_ref().filter(|_| !requests.is_empty());
        let lists = lists.map_or_else(Vec::new, |find| find(&requests));
        let mut lists = lists.into_iter();
        let rows = parents.iter().map(|(by, above)| {
            // A previously expanded row can lose its last level when a tag is hidden.
            if by.below(above, &self.tags.borrow()).is_none() {
                return Vec::new();
            }
            let choices = lists.next().unwrap_or_default();
            let chosen = chosen_below(chosen, *by, above);
            let rows = choices.into_iter();
            rows.map(|choice| self.tag_row(*by, above, choice, chosen))
                .collect()
        });
        rows.collect()
    }

    /// The row for a choice below the conditions `above`, where `chosen` leads to the chosen row.
    fn tag_row(
        &self,
        by: Browse,
        above: &[Condition],
        choice: Choice,
        chosen: &[Condition],
    ) -> Node {
        let Choice { condition, empty } = choice;
        let group = matches!(condition, Condition::Initial(..) | Condition::HalfStars(..));
        // Every group is there at the top, but further down only those with a name are.
        if empty && !(group && above.is_empty()) {
            self.outdated.set(true);
        }
        let leads_to_chosen = chosen.len() > 1 && chosen[0] == condition;
        let name = name(&condition);
        let tooltip = match condition {
            Condition::HalfStars(..) => stars::text(&name),
            _ => name.clone(),
        };
        let mut within = above.to_vec();
        within.push(condition);
        Node {
            // A group without names shows that it has nothing to expand.
            first: false,
            leaf: by.below(&within, &self.tags.borrow()).is_none()
                || group && empty && !leads_to_chosen,
            icon: None,
            target: Target::Tagged { by, within },
            tooltip,
            name,
        }
    }
}

/// The chosen row and those on the way to it, if it is below the one with the conditions `above`.
fn chosen_below<'a>(
    chosen: Option<&'a Target>,
    by: Browse,
    above: &[Condition],
) -> &'a [Condition] {
    match chosen {
        Some(Target::Tagged { by: chosen, within }) if *chosen == by => {
            within.strip_prefix(above).unwrap_or_default()
        }
        _ => &[],
    }
}

/// The most separate changes to make in one list. The tree takes a fraction of a millisecond for
/// each, and more in a longer list.
const MAX_CHANGES: usize = 128;

/// Rows of a list to replace with new ones.
struct Change {
    old: Range<usize>,
    new: Range<usize>,
}

/// Show `rows` in a list, replacing only those that differ, so that the others stay selected
/// and expanded.
///
/// When many rows differ, those between two close changes are replaced along with them, unless
/// one of them is `kept`.
pub(super) fn update(list: &gio::ListStore, rows: &[Node], kept: &HashSet<Target>) {
    let mut changes = changes(list, rows);
    if changes.len() > MAX_CHANGES {
        // So few rows lie between each two changes that are joined that at most as many changes
        // as allowed are left, and one more for each kept row.
        let close = rows.len() / MAX_CHANGES;
        changes.dedup_by(|next, change| {
            let between = &rows[change.new.end..next.new.start];
            let join =
                between.len() <= close && !between.iter().any(|row| kept.contains(&row.target));
            if join {
                change.old.end = next.old.end;
                change.new.end = next.new.end;
            }
            join
        });
    }
    let index = |index| u32::try_from(index).expect("row count fits u32");
    // From the end, so that the rows before stay where they are.
    for Change { old, new } in changes.into_iter().rev() {
        let new: Vec<_> = rows[new]
            .iter()
            .map(|node| glib::BoxedAnyObject::new(node.clone()))
            .collect();
        list.splice(index(old.start), index(old.len()), &new);
    }
}

/// The changes that make a list show `rows`, in order.
fn changes(list: &gio::ListStore, rows: &[Node]) -> Vec<Change> {
    let places: HashMap<_, _> = rows.iter().zip(0..).collect();
    let mut changes = Vec::new();
    // The rows after the last one in both, in the list and in `rows`.
    let (mut old, mut new) = (0, 0);
    for (index, item) in list.iter::<glib::BoxedAnyObject>().enumerate() {
        let item = item.expect("the list does not change meanwhile");
        let Some(&place) = places.get(&*item.borrow::<Node>()) else {
            continue;
        };
        if place < new {
            continue;
        }
        changes.push(Change {
            old: old..index,
            new: new..place,
        });
        (old, new) = (index + 1, place + 1);
    }
    changes.push(Change {
        old: old..list.n_items() as usize,
        new: new..rows.len(),
    });
    changes.retain(|change| !change.old.is_empty() || !change.new.is_empty());
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str) -> Node {
        Node {
            icon: Some(Icon::Folder),
            target: Target::Place(name.into()),
            name: name.to_owned(),
            tooltip: String::new(),
            first: false,
            leaf: true,
        }
    }

    /// Changes made to a list: their position, rows removed and rows added.
    type Log = Rc<RefCell<Vec<(u32, u32, u32)>>>;

    fn list() -> (gio::ListStore, Log) {
        let list = gio::ListStore::new::<glib::BoxedAnyObject>();
        let changes = Rc::new(RefCell::new(Vec::new()));
        list.connect_items_changed({
            let changes = Rc::clone(&changes);
            move |_, position, removed, added| {
                changes.borrow_mut().push((position, removed, added));
            }
        });
        (list, changes)
    }

    fn shown(list: &gio::ListStore) -> Vec<Node> {
        let items = list.iter::<glib::BoxedAnyObject>();
        items
            .map(|item| item.unwrap().borrow::<Node>().clone())
            .collect()
    }

    #[test]
    fn updating_a_list_replaces_only_what_differs() {
        let (list, changes) = list();
        for (names, expected) in [
            ("bdf", &[(0, 0, 3)][..]),
            ("bdf", &[]),
            ("abcdfg", &[(3, 0, 1), (1, 0, 1), (0, 0, 1)]),
            ("acxf", &[(5, 1, 0), (3, 1, 1), (1, 1, 0)]),
            ("fa", &[(1, 3, 0), (0, 0, 1)]),
            ("", &[(0, 2, 0)]),
        ] {
            let names = names.split("").filter(|name| !name.is_empty());
            let rows: Vec<_> = names.map(row).collect();
            update(&list, &rows, &HashSet::new());
            assert_eq!(shown(&list), rows);
            assert_eq!(changes.take(), expected);
        }
    }

    #[test]
    fn many_changes_to_a_list_are_joined_around_kept_rows() {
        let (list, changes) = list();
        let names = |step| {
            (0..100 * MAX_CHANGES)
                .step_by(step)
                .map(|n| format!("{n:05}"))
        };
        let rows = |step| names(step).map(|name| row(&name)).collect::<Vec<_>>();
        let kept = ["00300", "03100"].map(|name| Target::Place(name.into()));
        let kept = HashSet::from(kept);
        update(&list, &rows(2), &kept);
        let position = |name: &str| shown(&list).iter().position(|row| row.name == name);
        let item = |name| list.item(u32::try_from(position(name).unwrap()).unwrap());
        let (first, second, other) = (item("00300"), item("03100"), item("03102"));
        changes.take();

        update(&list, &rows(1), &kept);
        assert_eq!(shown(&list), rows(1));
        assert_eq!(changes.take().len(), 3, "one on each side of a kept row");
        assert_eq!((item("00300"), item("03100")), (first, second));
        assert_ne!(item("03102"), other);

        // Changes far from each other stay apart, so that the rows between them do too.
        let mut fewer = rows(1);
        fewer.retain(|row| {
            let number: usize = row.name.parse().unwrap();
            number % 1000 >= 60 || number % 2 == 1
        });
        let between = item("03500");
        update(&list, &fewer, &kept);
        assert_eq!(shown(&list), fewer);
        assert_eq!(changes.take().len(), MAX_CHANGES.div_ceil(10));
        assert_eq!(item("03500"), between);
    }
}

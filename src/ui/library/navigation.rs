//! The navigation pane: all files, the libraries with their library folders, **Locations** with the
//! folders outside the library, the unavailable files, every file by artist and other tags, and
//! the choice of including subfolders.

mod indexed;
mod locations;

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{gdk, gio, glib, graphene, prelude::*};
use slop_media_organizer::library::{Choice, Condition, Level, LibraryId, RootId, Scope};

pub(super) use self::indexed::{Browse, Shown};
#[cfg(test)]
use self::locations::Drive;
pub(in crate::ui) use self::locations::Places;
use self::{
    indexed::{Indexed, update},
    locations::Locations,
};

/// What a navigation item shows.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Target {
    /// **All files** of every library.
    All,
    /// Every file of a library.
    Library(LibraryId),
    /// A folder of a library folder, given relative to it.
    Folder { root: RootId, path: PathBuf },
    /// **Unavailable files** of every library, which were not found when last looked for.
    Unavailable,
    /// The unavailable files in a folder of a library folder, given relative to it.
    UnavailableIn { root: RootId, path: PathBuf },
    /// The files of every library that meet these conditions, one for each level of rows from
    /// the top, such as a letter, an artist and one of the artist's albums. Without conditions it
    /// is the row above them, such as **Artist**, which lists nothing.
    Tagged { by: Browse, within: Vec<Condition> },
    /// **Locations** itself, which lists nothing.
    Locations,
    /// A folder under **Locations**, by its full path. Several rows can lead to one folder.
    Place(PathBuf),
    /// A drive under **Locations** that is not mounted, by its number.
    Drive(u32),
}

impl Target {
    /// Whether this is **Locations** or a folder under it, rather than part of a library.
    pub(super) fn in_locations(&self) -> bool {
        matches!(self, Self::Locations | Self::Place(_) | Self::Drive(_))
    }

    /// The items above this one and itself, from the top, where that can be told from the item.
    /// `library_of` finds the library of a library folder.
    fn trail(&self, library_of: impl Fn(RootId) -> Option<LibraryId>) -> Option<Vec<Self>> {
        let folders = |root: RootId, path: &Path, target: fn(RootId, PathBuf) -> Self| {
            let mut folders: Vec<_> = path
                .ancestors()
                .map(|path| target(root, path.into()))
                .collect();
            folders.reverse();
            folders
        };
        Some(match self {
            Self::All | Self::Library(_) | Self::Unavailable => vec![self.clone()],
            Self::Folder { root, path } => {
                let mut trail = vec![Self::Library(library_of(*root)?)];
                trail.extend(folders(*root, path, |root, path| Self::Folder {
                    root,
                    path,
                }));
                trail
            }
            Self::UnavailableIn { root, path } => {
                let mut trail = vec![Self::Unavailable];
                trail.extend(folders(*root, path, |root, path| Self::UnavailableIn {
                    root,
                    path,
                }));
                trail
            }
            Self::Tagged { by, within } => (0..=within.len())
                .map(|levels| Self::Tagged {
                    by: *by,
                    within: within[..levels].to_vec(),
                })
                .collect(),
            Self::Locations | Self::Place(_) | Self::Drive(_) => return None,
        })
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Node {
    target: Target,
    name: String,
    tooltip: String,
    /// Whether the row can never be expanded.
    leaf: bool,
}

/// Text as GTK can show it, which is without NUL characters.
pub(super) fn printable(text: &str) -> String {
    text.replace('\0', "\u{2400}")
}

/// The navigation tree and the Include Subfolders switch.
pub(super) struct Navigation {
    pub(super) widget: gtk::Box,
    pub(super) subfolders: gtk::CheckButton,
    /// The top rows.
    top: gio::ListStore,
    selection: gtk::SingleSelection,
    indexed: Rc<Indexed>,
    #[cfg(test)]
    list: gtk::ListView,
    locations: Rc<Locations>,
    /// The row of **Locations**, held so that its first expansion is noticed.
    _locations_row: gtk::TreeListRow,
    shared: Rc<Shared>,
}

/// Builds the context menu of an item, if it has one.
type ItemMenu = Box<dyn Fn(&Target) -> Option<gio::MenuModel>>;

/// What the tree's signal handlers share with the pane.
#[derive(Default)]
struct Shared {
    /// Set while the tree is rebuilt or a setting is put back, when changes are not the user's.
    quiet: Cell<bool>,
    /// Whether the Include Subfolders switch shows the setting of **Locations** rather than the
    /// one of the libraries, and the value of the setting it does not show.
    locations_setting: Cell<bool>,
    other_setting: Cell<bool>,
    /// The library selected last, itself or through one of its folders.
    library: Cell<Option<LibraryId>>,
    /// The selected row and the rows above it.
    trail: RefCell<Trail>,
    /// The name of a selected folder under **Locations** that went away, until it is asked for.
    gone: RefCell<Option<String>>,
    changed: RefCell<Option<Rc<dyn Fn()>>>,
    menu: RefCell<Option<ItemMenu>>,
    popover: RefCell<Option<gtk::PopoverMenu>>,
}

impl Shared {
    /// What the selected row shows.
    fn chosen_target(&self) -> Option<Target> {
        self.trail.borrow().first().map(trail_target)
    }

    fn changed(&self) {
        let changed = self.changed.borrow().clone();
        if let Some(changed) = changed {
            changed();
        }
    }

    /// Close the context menu, which is about the row that was selected when it opened.
    fn close_menu(&self) {
        if let Some(menu) = &*self.popover.borrow() {
            menu.popdown();
        }
    }

    /// Follow a new selected item: remember it, show its side's Include Subfolders setting, and
    /// tell the window unless the change is not the user's.
    fn selected(
        &self,
        selection: &gtk::SingleSelection,
        subfolders: &gtk::CheckButton,
        locations: &Locations,
    ) {
        let row = selection.selected_item().and_downcast::<gtk::TreeListRow>();
        let mut trail = Trail::new();
        let mut above = row.clone();
        while let Some(row) = above {
            above = row.parent();
            if let Some(node) = row_node(&row) {
                trail.push((row, node));
            }
        }
        let previous = self.trail.replace(trail);
        let target = row.as_ref().and_then(row_target);
        if target != previous.first().map(trail_target) {
            self.close_menu();
        }
        if !self.quiet.get() && self.follow_removal(&previous, selection, locations) {
            return;
        }
        let in_locations = target.as_ref().is_some_and(Target::in_locations);
        if self.locations_setting.replace(in_locations) != in_locations {
            let quiet = self.quiet.replace(true);
            subfolders.set_active(self.other_setting.replace(subfolders.is_active()));
            self.quiet.set(quiet);
        }
        subfolders.set_sensitive(matches!(
            target,
            Some(Target::Folder { .. } | Target::UnavailableIn { .. } | Target::Place(_))
        ));
        let top = self.trail.borrow().last().map(trail_target);
        if let Some(Target::Library(library)) = top {
            self.library.set(Some(library));
        }
        if !self.quiet.get() {
            self.changed();
        }
    }

    /// When the selected row has gone, as after a row above it collapsed, its folder under
    /// **Locations** was deleted or its drive unmounted, the tree selects whatever took its place.
    /// Select the nearest remaining row above it instead, given the rows `previous`ly selected
    /// and above. Return whether that led to another selection, which is then followed on its
    /// own.
    ///
    /// Rows are found again by what they show: the tree makes a new row for a folder whose
    /// properties change on disk, and that folder has not gone. Nor has a drive that was opened.
    fn follow_removal(
        &self,
        previous: &Trail,
        selection: &gtk::SingleSelection,
        locations: &Locations,
    ) -> bool {
        // Only the top rows, which stay, have no row above them.
        if previous.len() < 2 || previous[0].0.parent().is_some() {
            return false;
        }
        let old = trail_target(&previous[0]);
        if selection_target(selection)
            .is_some_and(|new| new == old || locations.has_replaced(&old, &new))
        {
            return false;
        }
        let rows = || {
            let rows = (0..selection.n_items()).filter_map(|index| selection.item(index));
            rows.filter_map(|row| row.downcast::<gtk::TreeListRow>().ok())
        };
        let kept = (1..previous.len()).find_map(|index| {
            let target = Some(trail_target(&previous[index]));
            let row = rows().find(|row| row_target(row) == target)?;
            Some((index, row))
        });
        let Some((index, row)) = kept else {
            return false;
        };
        // A collapsed row took its folders along. Otherwise the one below it was removed.
        if row.is_expanded() {
            self.gone.replace(Some(previous[index - 1].1.name.clone()));
        }
        if selection.selected() == row.position() {
            return false;
        }
        selection.set_selected(row.position());
        true
    }
}

/// A selected row and the rows above it, nearest first, each with what it showed.
type Trail = Vec<(gtk::TreeListRow, Node)>;

fn trail_target((_, node): &(gtk::TreeListRow, Node)) -> Target {
    node.target.clone()
}

fn selection_target(selection: &gtk::SingleSelection) -> Option<Target> {
    let row = selection.selected_item();
    row_target(&row.and_downcast::<gtk::TreeListRow>()?)
}

/// The row for the last of `targets`, each in a row below the one before, expanding the rows
/// above it.
fn reach(selection: &gtk::SingleSelection, targets: &[Target]) -> Option<gtk::TreeListRow> {
    let tree = selection.model().and_downcast::<gtk::TreeListModel>()?;
    let (top, below) = targets.split_first()?;
    let mut row = (0..tree.model().n_items())
        .filter_map(|index| tree.child_row(index))
        .find(|row| row_target(row).as_ref() == Some(top))?;
    for target in below {
        row.set_expanded(true);
        row = (0..row.children()?.n_items())
            .filter_map(|index| row.child_row(index))
            .find(|row| row_target(row).as_ref() == Some(target))?;
    }
    Some(row)
}

/// Select an item, expanding the rows above it, and return whether it exists.
fn select(selection: &gtk::SingleSelection, indexed: &Indexed, target: &Target) -> bool {
    let trail = target.trail(|root| indexed.library_of(root));
    let row = trail.and_then(|trail| reach(selection, &trail));
    if let Some(row) = &row {
        selection.set_selected(row.position());
    }
    row.is_some()
}

/// Bring the rows for what files have in their tags up to date and keep the selected one, which
/// may have to be replaced.
fn refresh_values(shared: &Shared, selection: &gtk::SingleSelection, indexed: &Indexed) {
    let chosen = shared.chosen_target();
    let quiet = shared.quiet.replace(true);
    indexed.refresh_values(chosen.as_ref());
    let kept = chosen.is_none_or(|chosen| {
        selection_target(selection).as_ref() == Some(&chosen) || select(selection, indexed, &chosen)
    });
    shared.quiet.set(quiet);
    if !kept {
        shared.changed();
    }
}

/// Follow the selected row: open a drive that is not mounted, and drop rows that were only kept
/// because they were selected.
fn follow_selection(
    selection: &gtk::SingleSelection,
    shared: &Rc<Shared>,
    subfolders: &gtk::CheckButton,
    indexed: &Rc<Indexed>,
    locations: &Rc<Locations>,
) {
    selection.connect_selected_item_notify({
        let (shared, subfolders) = (Rc::clone(shared), subfolders.clone());
        let (indexed, locations) = (Rc::clone(indexed), Rc::clone(locations));
        move |selection| {
            if let Some(Target::Drive(number)) = selection_target(selection) {
                locations.choose(number);
            }
            shared.selected(selection, &subfolders, &locations);
            if indexed.outdated() && !shared.quiet.get() {
                // The rows must not change while the tree still reports this change.
                let (shared, indexed) = (Rc::clone(&shared), Rc::clone(&indexed));
                let selection = selection.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(selection) = selection.upgrade() {
                        refresh_values(&shared, &selection, &indexed);
                    }
                });
            }
        }
    });
}

impl Navigation {
    /// Build the pane, with **Locations** listing `places`.
    pub(super) fn new(places: Places) -> Self {
        let top = gio::ListStore::new::<glib::BoxedAnyObject>();
        let indexed = Rc::new(Indexed::default());
        let locations = Locations::new(places);
        let tree = gtk::TreeListModel::new(top.clone(), false, false, {
            let (indexed, locations) = (Rc::clone(&indexed), Rc::clone(&locations));
            move |item| {
                let node = item
                    .downcast_ref::<glib::BoxedAnyObject>()?
                    .borrow::<Node>();
                if node.target.in_locations() {
                    locations.children(&node.target)
                } else {
                    indexed.children(&node)
                }
            }
        });
        let selection = gtk::SingleSelection::builder()
            .model(&tree)
            .autoselect(true)
            .can_unselect(false)
            .build();
        let shared = Rc::new(Shared::default());
        shared.quiet.set(true);
        shared.other_setting.set(false);
        let list = gtk::ListView::builder()
            .model(&selection)
            .css_classes(["navigation-sidebar"])
            .build();
        let factory = row_factory(&shared, &list);
        list.set_factory(Some(&factory));
        list.update_property(&[gtk::accessible::Property::Label(
            "Libraries, folders and tags",
        )]);
        install_menu_keys(&shared, &list);
        locations.set_list(&list);
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        let subfolders = gtk::CheckButton::builder()
            .label("Include Subfolders")
            .active(true)
            .tooltip_text("Also list the files in the subfolders of the selected folder")
            .margin_start(6)
            .margin_end(6)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&scrolled);
        widget.append(&subfolders);
        subfolders.set_sensitive(false);
        follow_selection(&selection, &shared, &subfolders, &indexed, &locations);
        subfolders.connect_toggled({
            let shared = Rc::clone(&shared);
            move |_| {
                if !shared.quiet.get() {
                    shared.changed();
                }
            }
        });
        // The first row is selected as it arrives, which is not the user's choice.
        update(&top, &indexed.top(Locations::node()), &HashSet::new());
        shared.quiet.set(false);
        let locations_row = reach(&selection, &[Target::Locations]).expect("the row of Locations");
        locations_row.connect_expanded_notify({
            let locations = Rc::clone(&locations);
            move |row| {
                if row.is_expanded() {
                    locations.load();
                }
            }
        });
        Self {
            widget,
            subfolders,
            top,
            selection,
            indexed,
            #[cfg(test)]
            list,
            locations,
            _locations_row: locations_row,
            shared,
        }
    }

    /// Call `changed` when the user chooses another item or switches Include Subfolders, and
    /// when a chosen folder under **Locations** goes away, which selects a row above it.
    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.shared.changed.replace(Some(Rc::new(changed)));
    }

    /// Call `progressed` when a chosen drive is being opened and when that fails.
    pub(super) fn connect_progressed(&self, progressed: impl Fn() + 'static) {
        self.locations.connect_progressed(progressed);
    }

    /// How opening the chosen drive goes, if one that is not mounted is chosen.
    pub(super) fn drive_status(&self) -> Option<String> {
        match self.target()? {
            Target::Drive(number) => Some(self.locations.status(number, &self.name())),
            _ => None,
        }
    }

    /// Open the chosen drive, if one that is not mounted is chosen. Return whether it is.
    pub(super) fn open_drive(&self) -> bool {
        let Some(Target::Drive(number)) = self.target() else {
            return false;
        };
        self.locations.open(number);
        true
    }

    /// Build the context menu of an item with `menu` each time it opens. An item for which it
    /// returns `None` has none.
    pub(super) fn set_menu(&self, menu: impl Fn(&Target) -> Option<gio::MenuModel> + 'static) {
        self.shared.menu.replace(Some(Box::new(menu)));
    }

    /// Find the artists, albums and other rows to browse by with `choices`, which lists those of a
    /// level for the files that meet some conditions, in the order to show them. It is also given
    /// the one to keep although no file may have it any more.
    pub(super) fn set_choices(
        &self,
        choices: impl Fn(&[Condition], Level, Option<&Condition>) -> Vec<Choice> + 'static,
    ) {
        self.indexed.set_choices(Box::new(choices));
    }

    /// Show what files have in their tags by now. The selected row stays even if no file has its
    /// value any more, until another row is selected.
    pub(super) fn refresh_values(&self) {
        refresh_values(&self.shared, &self.selection, &self.indexed);
    }

    /// The name of a chosen folder under **Locations** that has gone away since it was last
    /// asked for.
    pub(super) fn take_gone(&self) -> Option<String> {
        self.shared.gone.take()
    }

    /// Show the libraries with their library folders, and the folders with unavailable files.
    ///
    /// The current item stays selected where it remains. Otherwise the nearest remaining row
    /// above it is selected, or else **All files**. Rows that remain stay expanded or collapsed.
    /// New libraries start with their library folders in view, and new folders collapsed. Return
    /// whether the selected item changed. Selection changes here do not reach
    /// [`connect_changed`](Self::connect_changed).
    ///
    /// **Locations** and the rows under it are left alone, as is a selection there.
    pub(super) fn show(&self, shown: Shown) -> bool {
        let current = self.target();
        let library = self.library();
        self.shared.quiet.set(true);
        let rows = || {
            let top = self.top.iter::<glib::BoxedAnyObject>().flatten();
            top.map(|node| node.borrow::<Node>().target.clone())
        };
        let known: HashSet<_> = rows().collect();
        self.indexed.set(shown, current.as_ref());
        update(
            &self.top,
            &self.indexed.top(Locations::node()),
            &HashSet::new(),
        );
        for target in rows().filter(|target| !known.contains(target)) {
            if matches!(target, Target::Library(_))
                && let Some(row) = reach(&self.selection, &[target])
            {
                row.set_expanded(true);
            }
        }
        if self.target() != current {
            // The library of a library folder that was removed is the one it was selected in.
            let library_of = |root| self.indexed.library_of(root).or(library);
            let trail = current.as_ref().and_then(|item| item.trail(library_of));
            let mut above = trail.into_iter().flatten().rev();
            if !above.any(|target| self.select(&target)) {
                self.selection.set_selected(0);
            }
        }
        self.shared.quiet.set(false);
        self.target() != current
    }

    /// The selected item.
    pub(super) fn target(&self) -> Option<Target> {
        Some(self.selected_node()?.borrow::<Node>().target.clone())
    }

    /// The name of the selected item.
    pub(super) fn name(&self) -> String {
        self.selected_node()
            .map_or_else(String::new, |node| node.borrow::<Node>().name.clone())
    }

    /// The library of the selected row. While **Locations** is selected, it is the library that was
    /// selected last.
    pub(super) fn library(&self) -> Option<LibraryId> {
        self.shared.library.get()
    }

    /// The indexed files that the selected item shows, if it shows any.
    pub(super) fn scope(&self) -> Option<Scope> {
        Some(match self.target()? {
            Target::All => Scope::All,
            Target::Library(library) => Scope::Library(library),
            Target::Unavailable => Scope::Unavailable,
            Target::Tagged { within, .. } if !within.is_empty() => Scope::Tagged(within),
            Target::Folder { root, path } => Scope::Folder {
                root,
                path,
                subfolders: self.subfolders.is_active(),
                unavailable: false,
            },
            Target::UnavailableIn { root, path } => Scope::Folder {
                root,
                path,
                subfolders: self.subfolders.is_active(),
                unavailable: true,
            },
            // A row such as Artist would list what All files does, and folders under Locations are
            // not in the index.
            Target::Tagged { .. } | Target::Locations | Target::Place(_) | Target::Drive(_) => {
                return None;
            }
        })
    }

    fn selected_node(&self) -> Option<glib::BoxedAnyObject> {
        selected_node(&self.selection)
    }

    /// Select an item for indexed files, expanding the rows above it, and return whether it
    /// exists. Rows for tags exist once the row above them has been expanded for a moment.
    pub(super) fn select(&self, target: &Target) -> bool {
        select(&self.selection, &self.indexed, target)
    }
}

#[cfg(test)]
impl Navigation {
    /// The rows in view, each with its depth and name.
    pub(super) fn rows(&self) -> Vec<(u32, String)> {
        let rows = (0..self.selection.n_items()).filter_map(|index| {
            let row = self
                .selection
                .item(index)
                .and_downcast::<gtk::TreeListRow>()?;
            let node = row.item().and_downcast::<glib::BoxedAnyObject>()?;
            Some((row.depth(), node.borrow::<Node>().name.clone()))
        });
        rows.collect()
    }

    /// The last row in view at `depth` with `name`, which is the one under **Locations** where a
    /// library has the folder too.
    fn row_named(&self, depth: u32, name: &str) -> Option<gtk::TreeListRow> {
        let rows = (0..self.selection.n_items()).filter_map(|index| {
            let row = self.selection.item(index);
            row.and_downcast::<gtk::TreeListRow>()
        });
        let mut rows = rows.filter(|row| row.depth() == depth);
        rows.rfind(|row| row_node(row).is_some_and(|node| node.name == name))
    }

    /// The row in view with the last of `names`, below rows with the others.
    fn row_below(&self, names: &[&str]) -> Option<gtk::TreeListRow> {
        (0..self.selection.n_items()).find_map(|index| {
            let row = self.selection.item(index);
            let row = row.and_downcast::<gtk::TreeListRow>()?;
            let above = std::iter::successors(Some(row.clone()), gtk::TreeListRow::parent);
            let path: Vec<_> = above.filter_map(|row| Some(row_node(&row)?.name)).collect();
            path.iter().rev().eq(names).then_some(row)
        })
    }

    /// The names of the rows in view directly below the row with the last of `names`.
    pub(super) fn below(&self, names: &[&str]) -> Vec<String> {
        let Some(children) = self.row_below(names).and_then(|row| row.children()) else {
            return Vec::new();
        };
        (0..children.n_items())
            .filter_map(|index| children.item(index).and_downcast::<glib::BoxedAnyObject>())
            .map(|node| node.borrow::<Node>().name.clone())
            .collect()
    }

    /// Whether the row with the last of `names`, below rows with the others, has an expander.
    pub(super) fn is_expandable(&self, names: &[&str]) -> bool {
        self.row_below(names).unwrap().is_expandable()
    }

    /// Expand or collapse the row with the last of `names`, below rows with the others.
    pub(super) fn expand_below(&self, names: &[&str], expanded: bool) {
        self.row_below(names).unwrap().set_expanded(expanded);
    }

    /// Choose the row with the last of `names`, below rows with the others.
    pub(super) fn choose_below(&self, names: &[&str]) {
        let row = self.row_below(names).unwrap();
        self.selection.set_selected(row.position());
    }

    /// Expand or collapse the row in view at `depth` with `name`, as its expander does.
    pub(super) fn expand(&self, depth: u32, name: &str, expanded: bool) {
        self.row_named(depth, name).unwrap().set_expanded(expanded);
    }

    /// Whether the row in view at `depth` with `name` is expanded.
    pub(super) fn is_expanded(&self, depth: u32, name: &str) -> bool {
        self.row_named(depth, name).unwrap().is_expanded()
    }

    /// Choose the row in view at `depth` with `name`, as a click or the arrow keys do.
    pub(super) fn choose(&self, depth: u32, name: &str) {
        let row = self.row_named(depth, name).unwrap();
        self.selection.set_selected(row.position());
    }

    /// Show these drives under **Locations**, as when the desktop mounts and unmounts them.
    pub(super) fn set_drives(&self, drives: &[(&str, &Path)]) {
        let drives = drives.iter().map(|(name, path)| Drive {
            number: None,
            name: (*name).to_owned(),
            folder: Some(path.to_path_buf()),
        });
        self.locations.set_drives(drives.collect());
    }

    /// Show a drive under **Locations** that is mounted at `folder` or not mounted.
    pub(super) fn set_drive(&self, name: &str, folder: Option<&Path>) {
        self.locations.set_drives(vec![Drive {
            number: Some(0),
            name: name.to_owned(),
            folder: folder.map(Path::to_path_buf),
        }]);
    }

    /// Open drives with `opener`.
    pub(super) fn set_opener(&self, opener: impl AsyncFn(u32) -> Result<(), String> + 'static) {
        self.locations.set_opener(opener);
    }

    /// Right-click the row in view at `depth` with `name` and return its menu, if one opened.
    pub(super) fn right_click(&self, depth: u32, name: &str) -> Option<gtk::PopoverMenu> {
        let position = self.row_named(depth, name).unwrap().position();
        self.list
            .scroll_to(position, gtk::ListScrollFlags::NONE, None);
        let mut rows = Vec::new();
        let mut pending = vec![self.list.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = pending.pop() {
            let mut child = widget.first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                pending.push(widget.clone());
                rows.extend(widget.downcast::<gtk::TreeExpander>().ok());
            }
        }
        let expander = rows.into_iter().find(|expander| {
            expander
                .list_row()
                .is_some_and(|row| row.position() == position)
        })?;
        let controllers = expander.observe_controllers();
        let clicks = (0..controllers.n_items())
            .find_map(|index| controllers.item(index).and_downcast::<gtk::GestureClick>())
            .unwrap();
        clicks.emit_by_name::<()>("pressed", &[&1i32, &4f64, &4f64]);
        self.open_menu()
    }

    /// Press a key in the tree and return its menu if the key opened one.
    pub(super) fn press(
        &self,
        key: gdk::Key,
        modifiers: gdk::ModifierType,
    ) -> Option<gtk::PopoverMenu> {
        if let Some(menu) = self.open_menu() {
            menu.popdown();
        }
        let controllers = self.list.observe_controllers();
        let keys = (0..controllers.n_items())
            .filter_map(|index| {
                controllers
                    .item(index)
                    .and_downcast::<gtk::EventControllerKey>()
            })
            .find(|keys| keys.name().as_deref() == Some(MENU_KEYS))
            .unwrap();
        let handled: bool = keys.emit_by_name("key-pressed", &[&key, &0u32, &modifiers]);
        self.open_menu().filter(|_| handled)
    }

    fn open_menu(&self) -> Option<gtk::PopoverMenu> {
        let menu = self.shared.popover.borrow().clone();
        menu.filter(WidgetExt::is_visible)
    }
}

/// Build the rows: a name with an expander, and a right-click that opens the context menu.
fn row_factory(shared: &Rc<Shared>, list: &gtk::ListView) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup({
        let (shared, list) = (Rc::downgrade(shared), list.downgrade());
        move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
            // A value can have several lines, which show as one.
            let label = gtk::Label::builder()
                .xalign(0.0)
                .single_line_mode(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let expander = gtk::TreeExpander::builder().child(&label).build();
            // A right-click selects the row, so that the menu acts on what is highlighted.
            let clicks = gtk::GestureClick::builder()
                .button(gdk::BUTTON_SECONDARY)
                .build();
            let (shared, list, item_ref) = (shared.clone(), list.clone(), item.downgrade());
            clicks.connect_pressed(move |gesture, _, x, y| {
                let (Some(shared), Some(list), Some(item)) =
                    (shared.upgrade(), list.upgrade(), item_ref.upgrade())
                else {
                    return;
                };
                let Some(row) = gesture.widget() else {
                    return;
                };
                gesture.set_state(gtk::EventSequenceState::Claimed);
                if let Some(selection) = list.model() {
                    selection.select_item(item.position(), true);
                }
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "pointer positions are small"
                )]
                let point = graphene::Point::new(x as f32, y as f32);
                let point = row.compute_point(&list, &point).unwrap_or(point);
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "pointer positions are small"
                )]
                popup_menu(&shared, &list, point.x() as i32, point.y() as i32);
            });
            expander.add_controller(clicks);
            item.set_child(Some(&expander));
        }
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let Some(row) = item.item().and_downcast::<gtk::TreeListRow>() else {
            return;
        };
        let expander = item
            .child()
            .and_downcast::<gtk::TreeExpander>()
            .expect("expander");
        expander.set_list_row(Some(&row));
        let label = expander
            .child()
            .and_downcast::<gtk::Label>()
            .expect("label");
        if let Some(node) = row.item().and_downcast::<glib::BoxedAnyObject>() {
            let node = node.borrow::<Node>();
            label.set_text(&node.name);
            label.set_tooltip_text(Some(&node.tooltip));
            let dimmed = matches!(node.target, Target::Drive(_));
            label.set_css_classes(if dimmed { &["dim-label"] } else { &[] });
        }
    });
    factory
}

/// The name of the key controller that opens the context menu.
const MENU_KEYS: &str = "navigation-menu-keys";

/// Open the context menu of the selected row with the Menu key and Shift+F10.
fn install_menu_keys(shared: &Rc<Shared>, list: &gtk::ListView) {
    let keys = gtk::EventControllerKey::new();
    keys.set_name(Some(MENU_KEYS));
    let shared = Rc::downgrade(shared);
    keys.connect_key_pressed(move |keys, key, _, modifiers| {
        let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        if key != gdk::Key::Menu && !(key == gdk::Key::F10 && shift) {
            return glib::Propagation::Proceed;
        }
        let (Some(shared), Some(list)) = (
            shared.upgrade(),
            keys.widget().and_downcast::<gtk::ListView>(),
        ) else {
            return glib::Propagation::Proceed;
        };
        // The focused row is the selected one, as the arrow keys move both.
        let bounds = list.focus_child().and_then(|row| row.compute_bounds(&list));
        #[expect(
            clippy::cast_possible_truncation,
            reason = "widget positions are small"
        )]
        let (x, y) = bounds.map_or((0, 0), |bounds| {
            (
                bounds.x() as i32 + 24,
                (bounds.y() + bounds.height() / 2.0) as i32,
            )
        });
        if popup_menu(&shared, &list, x, y) {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    list.add_controller(keys);
}

/// Open the context menu of the selected row at a point of the list, if the row has one.
fn popup_menu(shared: &Shared, list: &gtk::ListView, x: i32, y: i32) -> bool {
    let Some(target) = shared.chosen_target() else {
        return false;
    };
    let model = shared.menu.borrow().as_ref().and_then(|menu| menu(&target));
    let Some(model) = model else {
        return false;
    };
    let mut popover = shared.popover.borrow_mut();
    let menu = popover.get_or_insert_with(|| {
        let menu = gtk::PopoverMenu::builder()
            .has_arrow(false)
            .halign(gtk::Align::Start)
            .build();
        menu.set_parent(list);
        let weak = menu.downgrade();
        list.connect_destroy(move |_| {
            if let Some(menu) = weak.upgrade() {
                menu.unparent();
            }
        });
        menu
    });
    menu.set_menu_model(Some(&model));
    menu.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
    menu.popup();
    true
}

fn row_node(row: &gtk::TreeListRow) -> Option<Node> {
    let node = row.item().and_downcast::<glib::BoxedAnyObject>()?;
    Some(node.borrow::<Node>().clone())
}

fn row_target(row: &gtk::TreeListRow) -> Option<Target> {
    Some(row_node(row)?.target)
}

fn selected_node(selection: &gtk::SingleSelection) -> Option<glib::BoxedAnyObject> {
    selection
        .selected_item()
        .and_downcast::<gtk::TreeListRow>()?
        .item()
        .and_downcast()
}

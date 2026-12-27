//! The rows of the Navigation panel, which of them is chosen, and whether subfolders are included.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

use gtk::{glib, prelude::*};
use media_organizer::library::LibraryId;

use super::{
    Menus, Node, Places, Target, indexed::Indexed, layout::Layout, locations::Locations, row_node,
    row_target, selection_target, subfolders::Subfolders, top::Top,
};
use crate::ui::soon;

/// A selected row and the rows above it, nearest first, each with what it showed.
type Trail = Vec<(gtk::TreeListRow, Node)>;

fn trail_target((_, node): &(gtk::TreeListRow, Node)) -> Target {
    node.target.clone()
}

pub(super) struct Tree {
    pub(super) selection: gtk::SingleSelection,
    pub(super) indexed: Rc<Indexed>,
    pub(super) locations: Rc<Locations>,
    pub(super) subfolders: Subfolders,
    pub(super) menus: Rc<Menus>,
    top: Rc<Top>,
    /// The row of **This device**, held so that its first expansion is noticed.
    locations_row: RefCell<Option<gtk::TreeListRow>>,
    /// Set while a change is not the user's.
    quiet: Cell<bool>,
    /// Set while the rows change, when the selection can go through others.
    changing: Cell<bool>,
    /// Whether the files in the subfolders of library folders are listed too.
    library_subfolders: Cell<bool>,
    /// The chosen folder under **This device**, if the files in its subfolders are listed too.
    place_subfolders: RefCell<Option<PathBuf>>,
    /// The library selected last, itself or through one of its folders.
    library: Cell<Option<LibraryId>>,
    /// The selected row and the rows above it.
    trail: RefCell<Trail>,
    /// The name of a selected folder under **This device** that went away, until it is asked for.
    gone: RefCell<Option<String>>,
    changed: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Tree {
    pub(super) fn new(places: Places, layout: Layout, subfolders: Subfolders) -> Rc<Self> {
        let top = Rc::new(Top::new(layout));
        let indexed = Rc::new(Indexed::default());
        let locations = Locations::new(places);
        let rows = gtk::TreeListModel::new(top.rows.clone(), false, false, {
            let (top, indexed) = (Rc::clone(&top), Rc::clone(&indexed));
            let locations = Rc::clone(&locations);
            move |item| {
                let node = item
                    .downcast_ref::<glib::BoxedAnyObject>()?
                    .borrow::<Node>();
                if let Some(rows) = top.held(&node.target) {
                    Some(rows)
                } else if node.target.in_locations() {
                    locations.children(&node.target)
                } else {
                    indexed.children(&node)
                }
            }
        });
        let selection = gtk::SingleSelection::builder()
            .model(&rows)
            .autoselect(true)
            .can_unselect(false)
            .build();
        let tree = Rc::new(Self {
            library_subfolders: Cell::new(subfolders.is_active()),
            selection,
            indexed,
            locations,
            subfolders,
            menus: Rc::default(),
            top,
            locations_row: RefCell::default(),
            quiet: Cell::default(),
            changing: Cell::default(),
            place_subfolders: RefCell::default(),
            library: Cell::default(),
            trail: RefCell::default(),
            gone: RefCell::default(),
            changed: RefCell::default(),
        });
        let weak = Rc::downgrade(&tree);
        tree.selection.connect_selected_item_notify(move |_| {
            if let Some(tree) = weak.upgrade().filter(|tree| !tree.changing.get()) {
                tree.follow_selection();
            }
        });
        let weak = Rc::downgrade(&tree);
        tree.subfolders.connect_toggled(move || {
            if let Some(tree) = weak.upgrade().filter(|tree| !tree.quiet.get()) {
                tree.include_subfolders();
            }
        });
        tree.change(|| {});
        tree
    }

    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.changed.replace(Some(Rc::new(changed)));
    }

    fn changed(&self) {
        let changed = self.changed.borrow().clone();
        if let Some(changed) = changed {
            changed();
        }
    }

    /// Do something that the user did not ask for, such as following the library.
    fn quietly<R>(&self, act: impl FnOnce() -> R) -> R {
        let quiet = self.quiet.replace(true);
        let result = act();
        self.quiet.set(quiet);
        result
    }

    pub(super) fn target(&self) -> Option<Target> {
        selection_target(&self.selection)
    }

    pub(super) fn library(&self) -> Option<LibraryId> {
        self.library.get()
    }

    pub(super) fn take_gone(&self) -> Option<String> {
        self.gone.take()
    }

    /// Change the rows with `change`, then bring the top ones up to date. The chosen row stays, or
    /// else the nearest one above it that is left, or else the one that has every file. Return
    /// whether another one is chosen now.
    pub(super) fn change(&self, change: impl FnOnce()) -> bool {
        let model = self.selection.model().and_downcast::<gtk::TreeListModel>();
        let model = model.expect("the selection is in a tree");
        let trail: Vec<_> = {
            let trail = self.trail.borrow();
            trail.iter().rev().map(trail_target).collect()
        };
        let before = self.top.targets();
        self.changing.set(true);
        change();
        self.top.update(&model, &self.indexed);
        let added = |target: &Target| !before.contains(target);
        for target in self.top.targets().into_iter().filter(added) {
            // A library starts with its folders in view.
            if matches!(target, Target::Library(_))
                && let Some(row) = self.reach(&[target])
            {
                row.set_expanded(true);
            }
        }
        self.follow_locations();
        let left = (1..=trail.len()).rev();
        let mut left = left.filter_map(|length| self.reach(&trail[..length]));
        if let Some(row) = left.next().or_else(|| self.reach(&[self.fallback()])) {
            self.selection.set_selected(row.position());
        }
        self.changing.set(false);
        self.quietly(|| self.selected());
        self.target().as_ref() != trail.last()
    }

    /// The top row that has files whatever else is hidden.
    fn fallback(&self) -> Target {
        let mut targets = self.top.targets();
        let all_files = targets.iter().position(|target| *target == Target::All);
        let library = |target: &Target| matches!(target, Target::Library(_));
        let index = all_files.or_else(|| targets.iter().position(library));
        targets.swap_remove(index.expect("one of them is always shown"))
    }

    /// Have the places under **This device** listed once its row is expanded, also after it has got
    /// a new one.
    fn follow_locations(&self) {
        let row = self.reach(&[Target::Locations]);
        if *self.locations_row.borrow() == row {
            return;
        }
        if let Some(row) = &row {
            let locations = Rc::clone(&self.locations);
            row.connect_expanded_notify(move |row| {
                if row.is_expanded() {
                    locations.load();
                }
            });
        }
        self.locations_row.replace(row);
    }

    /// Arrange the groups by `layout`. Return whether another row is chosen now.
    pub(super) fn set_layout(&self, layout: Layout) -> bool {
        self.change(|| self.top.set_layout(layout))
    }

    /// Have library folders list the files in their subfolders too, or no longer. Return whether
    /// that is about the chosen row.
    pub(super) fn set_library_subfolders(&self, include: bool) -> bool {
        let changed = self.library_subfolders.replace(include) != include;
        let target = self.target();
        self.show_subfolders(target.as_ref());
        changed
            && matches!(
                target,
                Some(Target::Folder { .. } | Target::UnavailableIn { .. })
            )
    }

    /// Show the group of an item even if it is hidden, for as long as one of its rows is chosen.
    pub(super) fn reveal(&self, target: &Target) {
        let group = target.group(|root| self.indexed.library_of(root));
        if group.is_some_and(|group| self.top.reveal(group)) {
            self.change(|| {});
        }
    }

    /// The row for the last of `targets`, each in a row below the one before, expanding the rows
    /// above it.
    fn reach(&self, targets: &[Target]) -> Option<gtk::TreeListRow> {
        let tree = self
            .selection
            .model()
            .and_downcast::<gtk::TreeListModel>()?;
        let (top, below) = targets.split_first()?;
        let mut row = (0..tree.model().n_items())
            .filter_map(|index| tree.child_row(index))
            .find(|row| row_target(row).as_ref() == Some(top))?;
        for (above, target) in targets.iter().zip(below) {
            row.set_expanded(true);
            self.indexed.hurry(above);
            row = (0..row.children()?.n_items())
                .filter_map(|index| row.child_row(index))
                .find(|row| row_target(row).as_ref() == Some(target))?;
        }
        Some(row)
    }

    /// Expand the rows for these items, as far as they are in the tree.
    pub(super) fn expand(&self, targets: &[Target]) {
        for target in targets {
            let trail = target.trail(|root| self.indexed.library_of(root));
            if let Some(row) = trail.and_then(|trail| self.reach(&trail)) {
                row.set_expanded(true);
            }
        }
    }

    /// Select an item for indexed files, expanding the rows above it, and return whether it is in
    /// the tree.
    pub(super) fn select(&self, target: &Target) -> bool {
        let trail = target.trail(|root| self.indexed.library_of(root));
        let row = trail.and_then(|trail| self.reach(&trail));
        if let Some(row) = &row {
            self.selection.set_selected(row.position());
        }
        row.is_some()
    }

    /// Bring the rows for what files have in their tags up to date and keep the selected one,
    /// which may have to be replaced.
    pub(super) fn refresh_values(&self) {
        let chosen = self.target();
        let kept = self.quietly(|| {
            self.indexed.refresh_values(chosen.as_ref());
            chosen.is_none_or(|chosen| {
                self.target().as_ref() == Some(&chosen) || self.select(&chosen)
            })
        });
        if !kept {
            self.changed();
        }
    }

    /// Follow the selected row: open a drive that is not mounted, and drop rows that were only kept
    /// because they were selected.
    fn follow_selection(self: &Rc<Self>) {
        if let Some(Target::Drive(number)) = self.target() {
            self.locations.choose(number);
        }
        self.selected();
        if !self.quiet.get() && (self.indexed.outdated() || self.has_left_revealed()) {
            // The rows must not change while the tree still reports this change.
            let weak = Rc::downgrade(self);
            soon(move || {
                let Some(tree) = weak.upgrade() else {
                    return;
                };
                if tree.has_left_revealed() {
                    tree.change(|| tree.top.conceal());
                }
                if tree.indexed.outdated() {
                    tree.refresh_values();
                }
            });
        }
    }

    /// Whether a hidden group is still shown although none of its rows is chosen any more.
    fn has_left_revealed(&self) -> bool {
        let group = |target: Target| target.group(|root| self.indexed.library_of(root));
        let revealed = self.top.revealed();
        revealed.is_some() && revealed != self.target().and_then(group)
    }

    /// Remember the selected item, show whether its subfolders are included, and tell the window
    /// unless the change is not the user's.
    fn selected(&self) {
        let row = self.selection.selected_item();
        let row = row.and_downcast::<gtk::TreeListRow>();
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
            self.menus.close();
        }
        if !self.quiet.get() && self.follow_removal(&previous) {
            return;
        }
        self.show_subfolders(target.as_ref());
        let top = self.trail.borrow().last().map(trail_target);
        if let Some(Target::Library(library)) = top {
            self.library.set(Some(library));
        }
        if !self.quiet.get() {
            self.changed();
        }
    }

    /// Show whether the files in the subfolders of the chosen item are listed too.
    ///
    /// Library folders have one setting. A folder under **This device** starts without, so that
    /// choosing a drive never searches all of it. In the rows below a folder that is listed with
    /// its subfolders the switch stays on, as that covers no more. A link on the way can lead to
    /// another drive, so it starts without again.
    fn show_subfolders(&self, target: Option<&Target>) {
        let include = match target {
            Some(Target::Place(folder)) => {
                let above = self.place_subfolders.take();
                let include = above.is_some_and(|above| {
                    let above = Target::Place(above);
                    let trail = self.trail.borrow();
                    let index = trail.iter().position(|(_, node)| node.target == above);
                    index.is_some_and(|index| !trail[..index].iter().any(|(_, node)| node.link))
                });
                self.place_subfolders
                    .replace(include.then(|| folder.clone()));
                include
            }
            Some(Target::Locations | Target::Drive(_)) | None => {
                self.place_subfolders.take();
                false
            }
            Some(_) => {
                self.place_subfolders.take();
                self.library_subfolders.get()
            }
        };
        self.quietly(|| self.subfolders.set_active(include));
        self.subfolders.set_sensitive(matches!(
            target,
            Some(Target::Folder { .. } | Target::UnavailableIn { .. } | Target::Place(_))
        ));
    }

    /// Take what the user has set the switch to, which is for one side only.
    fn include_subfolders(&self) {
        let include = self.subfolders.is_active();
        if let Some(Target::Place(folder)) = self.target() {
            self.place_subfolders.replace(include.then_some(folder));
        } else {
            self.library_subfolders.set(include);
        }
        self.changed();
    }

    /// When the selected row has gone, as after a row above it collapsed, its folder under
    /// **This device** was deleted or its drive unmounted, the tree selects whatever took its place.
    /// Select the nearest remaining row above it instead, given the rows `previous`ly selected
    /// and above. Return whether that led to another selection, which is then followed on its
    /// own.
    ///
    /// Rows are found again by what they show: the tree makes a new row for a folder whose
    /// properties change on disk, and that folder has not gone. Nor has a drive that was opened.
    fn follow_removal(&self, previous: &Trail) -> bool {
        // Only the top rows, which stay, have no row above them.
        if previous.len() < 2 || previous[0].0.parent().is_some() {
            return false;
        }
        let old = trail_target(&previous[0]);
        if self
            .target()
            .is_some_and(|new| new == old || self.locations.has_replaced(&old, &new))
        {
            return false;
        }
        let rows = || {
            let rows = (0..self.selection.n_items()).filter_map(|index| self.selection.item(index));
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
        if self.selection.selected() == row.position() {
            return false;
        }
        self.selection.set_selected(row.position());
        true
    }
}

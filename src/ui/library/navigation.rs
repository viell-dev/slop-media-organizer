//! The navigation pane: the libraries, under each its library folders and their folder trees,
//! then **This PC** with the folders outside the library, and the choice of including
//! subfolders.

mod this_pc;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{gdk, gio, glib, graphene, prelude::*};
use slop_media_organizer::library::{Folder, Library, LibraryId, Root, RootId, Scope};

pub(in crate::ui) use self::this_pc::Places;
use self::this_pc::ThisPc;

/// What a navigation item shows.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Target {
    /// Every file of a library.
    Library(LibraryId),
    /// A folder of a library folder, given relative to it.
    Folder { root: RootId, path: PathBuf },
    /// **This PC** itself, which lists nothing.
    ThisPc,
    /// A folder under **This PC**, by its full path. Several rows can lead to one folder.
    Place(PathBuf),
}

impl Target {
    /// Whether this is **This PC** or a folder under it, rather than part of a library.
    pub(super) fn on_this_pc(&self) -> bool {
        matches!(self, Self::ThisPc | Self::Place(_))
    }
}

#[derive(Clone)]
struct Node {
    target: Target,
    name: String,
    tooltip: String,
    children: Rc<[Node]>,
}

impl Node {
    fn folder(folder: &Folder, tooltip: String) -> Self {
        Self {
            target: Target::Folder {
                root: folder.root,
                path: folder.path.clone(),
            },
            name: folder.name.clone(),
            tooltip,
            children: folder
                .children
                .iter()
                .map(|child| Self::folder(child, child.path.display().to_string()))
                .collect(),
        }
    }
}

/// The navigation tree and the Include Subfolders switch.
pub(super) struct Navigation {
    pub(super) widget: gtk::Box,
    pub(super) subfolders: gtk::CheckButton,
    /// The libraries, then **This PC**.
    top: gio::ListStore,
    selection: gtk::SingleSelection,
    #[cfg(test)]
    list: gtk::ListView,
    #[cfg(test)]
    this_pc: Rc<ThisPc>,
    /// The row of **This PC**, held so that its first expansion is noticed.
    _this_pc_row: gtk::TreeListRow,
    shared: Rc<Shared>,
}

/// Builds the context menu of a folder under **This PC**, given its path.
type PlaceMenu = Box<dyn Fn(&Path) -> gio::MenuModel>;

/// What the tree's signal handlers share with the pane.
#[derive(Default)]
struct Shared {
    /// Set while the tree is rebuilt or a setting is put back, when changes are not the user's.
    quiet: Cell<bool>,
    /// Whether the user has chosen an item. Until then the selection is only where the tree
    /// put it.
    chosen: Cell<bool>,
    /// Whether the Include Subfolders switch shows the setting of **This PC** rather than the
    /// one of the libraries, and the value of the setting it does not show.
    this_pc_setting: Cell<bool>,
    other_setting: Cell<bool>,
    /// The library selected last, itself or through one of its folders.
    library: Cell<Option<LibraryId>>,
    /// The selected row and the rows above it.
    trail: RefCell<Trail>,
    /// The name of a selected folder under **This PC** that went away, until it is asked for.
    gone: RefCell<Option<String>>,
    changed: RefCell<Option<Rc<dyn Fn()>>>,
    /// Builds the context menu of a folder under **This PC**.
    menu: RefCell<Option<PlaceMenu>>,
    popover: RefCell<Option<gtk::PopoverMenu>>,
}

impl Shared {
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
    fn selected(&self, selection: &gtk::SingleSelection, subfolders: &gtk::CheckButton) {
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
        if !self.quiet.get()
            && self.this_pc_setting.get()
            && self.follow_removal(&previous, selection)
        {
            return;
        }
        let this_pc = target.as_ref().is_some_and(Target::on_this_pc);
        if self.this_pc_setting.replace(this_pc) != this_pc {
            let quiet = self.quiet.replace(true);
            subfolders.set_active(self.other_setting.replace(subfolders.is_active()));
            self.quiet.set(quiet);
        }
        subfolders.set_sensitive(matches!(
            target,
            Some(Target::Folder { .. } | Target::Place(_))
        ));
        let top = self.trail.borrow().last().map(trail_target);
        if let Some(Target::Library(library)) = top {
            self.library.set(Some(library));
        }
        if !self.quiet.get() {
            self.chosen.set(true);
            self.changed();
        }
    }

    /// When the selected row under **This PC** has gone, as after its folder was deleted, its
    /// drive unmounted or a row above it collapsed, the tree selects whatever took its place.
    /// Select the nearest remaining row above it instead, given the rows `previous`ly selected
    /// and above. Return whether that led to another selection, which is then followed on its
    /// own.
    ///
    /// Rows are found again by what they show: the tree makes a new row for a folder whose
    /// properties change on disk, and that folder has not gone.
    fn follow_removal(&self, previous: &Trail, selection: &gtk::SingleSelection) -> bool {
        // Only the row of This PC itself has no row above it.
        let gone = previous.len() > 1 && previous[0].0.parent().is_none();
        if !gone || selection_target(selection) == Some(trail_target(&previous[0])) {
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

impl Navigation {
    /// Build the pane, with **This PC** listing `places`.
    pub(super) fn new(places: Places) -> Self {
        let top = gio::ListStore::new::<glib::BoxedAnyObject>();
        let this_pc = ThisPc::new(places);
        let tree = gtk::TreeListModel::new(top.clone(), false, false, {
            let this_pc = Rc::clone(&this_pc);
            move |item| {
                let node = item
                    .downcast_ref::<glib::BoxedAnyObject>()?
                    .borrow::<Node>();
                if node.target.on_this_pc() {
                    return this_pc.children(&node.target);
                }
                (!node.children.is_empty()).then(|| children(&node.children).upcast())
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
        list.update_property(&[gtk::accessible::Property::Label("Libraries and folders")]);
        install_menu_keys(&shared, &list);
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
        selection.connect_selected_item_notify({
            let (shared, subfolders) = (Rc::clone(&shared), subfolders.clone());
            move |selection| shared.selected(selection, &subfolders)
        });
        subfolders.connect_toggled({
            let shared = Rc::clone(&shared);
            move |_| {
                if !shared.quiet.get() {
                    shared.changed();
                }
            }
        });
        // The first row is selected as it arrives, which is not the user's choice.
        top.append(&glib::BoxedAnyObject::new(ThisPc::node()));
        shared.quiet.set(false);
        let this_pc_row = tree.child_row(0).expect("the row of This PC");
        this_pc_row.connect_expanded_notify({
            let this_pc = Rc::clone(&this_pc);
            move |row| {
                if row.is_expanded() {
                    this_pc.load();
                }
            }
        });
        Self {
            widget,
            subfolders,
            top,
            selection,
            #[cfg(test)]
            list,
            #[cfg(test)]
            this_pc,
            _this_pc_row: this_pc_row,
            shared,
        }
    }

    /// Call `changed` when the user chooses another item or switches Include Subfolders, and
    /// when a chosen folder under **This PC** goes away, which selects a row above it.
    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.shared.changed.replace(Some(Rc::new(changed)));
    }

    /// Build the context menu of a folder under **This PC** with `menu` each time it opens.
    /// Other rows have none.
    pub(super) fn set_place_menu(&self, menu: impl Fn(&Path) -> gio::MenuModel + 'static) {
        self.shared.menu.replace(Some(Box::new(menu)));
    }

    /// The name of a chosen folder under **This PC** that has gone away since it was last
    /// asked for.
    pub(super) fn take_gone(&self) -> Option<String> {
        self.shared.gone.take()
    }

    /// Show the libraries with their library folders and trees. `folders` has the tree of each
    /// of `roots`, in their order.
    ///
    /// The current item stays selected where it remains. Otherwise the nearest remaining folder
    /// above it is selected, then its library, then the first library. Rows stay expanded or
    /// collapsed as they were, except that the selected one is always in view. New libraries
    /// start expanded and new folders collapsed. Return whether the selected item changed.
    /// Selection changes here do not reach [`connect_changed`](Self::connect_changed).
    ///
    /// **This PC** and the rows under it are left alone, as is a selection the user made there.
    pub(super) fn show(&self, libraries: &[Library], roots: &[Root], folders: &[Folder]) -> bool {
        // Before the user chooses, the selection is on This PC only for want of a library.
        let chosen = self.shared.chosen.get();
        let current = self
            .target()
            .filter(|target| chosen || !target.on_this_pc());
        let on_this_pc = current.as_ref().is_some_and(Target::on_this_pc);
        let library = self.library();
        let tree = self.tree();
        let library_rows = || {
            let rows = (0..tree.n_items()).filter_map(|position| tree.row(position));
            rows.take_while(|row| row_target(row) != Some(Target::ThisPc))
        };
        let expanded: HashMap<_, _> = library_rows()
            .filter(gtk::TreeListRow::is_expandable)
            .filter_map(|row| Some((row_target(&row)?, row.is_expanded())))
            .collect();
        self.shared.quiet.set(true);
        let nodes: Vec<_> = libraries
            .iter()
            .map(|library| {
                glib::BoxedAnyObject::new(Node {
                    target: Target::Library(library.id),
                    name: library.name.clone(),
                    tooltip: format!("Every file in {}", library.name),
                    children: roots
                        .iter()
                        .zip(folders)
                        .filter(|(root, _)| root.library == library.id)
                        .map(|(root, folder)| Node::folder(folder, root.path.display().to_string()))
                        .collect(),
                })
            })
            .collect();
        self.top.splice(0, self.top.n_items() - 1, &nodes);
        // Expanding a row puts its children next, so that they get their turn after it.
        let mut position = 0;
        while let Some(row) = tree.row(position) {
            let Some(target) = row_target(&row).filter(|target| !target.on_this_pc()) else {
                break;
            };
            let new = matches!(target, Target::Library(_));
            row.set_expanded(expanded.get(&target).copied().unwrap_or(new));
            position += 1;
        }
        let kept = on_this_pc
            || current.as_ref().is_some_and(|current| {
                self.select(current)
                    || matches!(current, Target::Folder { root, path }
                    if path.ancestors().skip(1).any(|path| {
                        self.select(&Target::Folder {
                            root: *root,
                            path: path.into(),
                        })
                    }))
            });
        if !kept && !library.is_some_and(|library| self.select(&Target::Library(library))) {
            self.selection.set_selected(0);
        }
        self.shared.quiet.set(false);
        self.target() != current
    }

    /// The selected item. Nothing is selected until the libraries are shown.
    pub(super) fn target(&self) -> Option<Target> {
        Some(self.selected_node()?.borrow::<Node>().target.clone())
    }

    /// The name of the selected item.
    pub(super) fn name(&self) -> String {
        self.selected_node()
            .map_or_else(String::new, |node| node.borrow::<Node>().name.clone())
    }

    /// The selected library, or the library of the selected folder. While **This PC** is
    /// selected, it is the library that was selected last.
    pub(super) fn library(&self) -> Option<LibraryId> {
        self.shared.library.get()
    }

    /// The files the selected item shows.
    pub(super) fn scope(&self) -> Option<Scope> {
        Some(match self.target()? {
            Target::Library(library) => Scope::Library(library),
            Target::Folder { root, path } => Scope::Folder {
                root,
                path,
                subfolders: self.subfolders.is_active(),
            },
            // Folders under This PC are not in the index.
            Target::ThisPc | Target::Place(_) => return None,
        })
    }

    fn selected_node(&self) -> Option<glib::BoxedAnyObject> {
        selected_node(&self.selection)
    }

    fn tree(&self) -> gtk::TreeListModel {
        self.selection
            .model()
            .and_downcast()
            .expect("the selection wraps the tree")
    }

    /// Select `target`, expanding the rows above it, and return whether it exists.
    pub(super) fn select(&self, target: &Target) -> bool {
        let tree = self.tree();
        // The rows to pass on the way down: the library folder, then each folder of the path.
        let steps: Vec<_> = match target {
            Target::ThisPc | Target::Place(_) => return false,
            Target::Library(_) => Vec::new(),
            Target::Folder { root, path } => path
                .ancestors()
                .map(|path| Target::Folder {
                    root: *root,
                    path: path.into(),
                })
                .collect(),
        };
        let top = (0..self.top.n_items()).find_map(|index| {
            let row = tree.child_row(index)?;
            let node = row.item().and_downcast::<glib::BoxedAnyObject>()?;
            let node = node.borrow::<Node>();
            let found = match steps.last() {
                None => node.target == *target,
                Some(folder) => node.children.iter().any(|child| child.target == *folder),
            };
            found.then_some(row)
        });
        let Some(mut row) = top else {
            return false;
        };
        for wanted in steps.iter().rev() {
            row.set_expanded(true);
            let Some(children) = row.children() else {
                return false;
            };
            let child = (0..children.n_items()).find_map(|index| {
                let child = row.child_row(index)?;
                (row_target(&child)? == *wanted).then_some(child)
            });
            let Some(child) = child else {
                return false;
            };
            row = child;
        }
        self.selection.set_selected(row.position());
        true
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

    /// Expand or collapse a top-level row, as its expander does.
    pub(super) fn set_expanded(&self, index: u32, expanded: bool) {
        self.tree().child_row(index).unwrap().set_expanded(expanded);
    }

    /// The row in view at `depth` with `name`.
    fn row_named(&self, depth: u32, name: &str) -> Option<gtk::TreeListRow> {
        let rows = (0..self.selection.n_items()).filter_map(|index| {
            let row = self.selection.item(index);
            row.and_downcast::<gtk::TreeListRow>()
        });
        let mut rows = rows.filter(|row| row.depth() == depth);
        rows.find(|row| row_node(row).is_some_and(|node| node.name == name))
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

    /// Show these drives under **This PC**, as when the desktop mounts and unmounts them.
    pub(super) fn set_drives(&self, drives: &[(&str, &Path)]) {
        let drives = drives
            .iter()
            .map(|(name, path)| ((*name).to_owned(), path.to_path_buf()));
        self.this_pc.set_drives(&drives.collect::<Vec<_>>());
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
            let label = gtk::Label::builder()
                .xalign(0.0)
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
    let selected = shared.trail.borrow().first().map(trail_target);
    let Some(Target::Place(folder)) = selected else {
        return false;
    };
    let Some(model) = shared.menu.borrow().as_ref().map(|menu| menu(&folder)) else {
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

fn children(nodes: &[Node]) -> gio::ListStore {
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    for node in nodes {
        store.append(&glib::BoxedAnyObject::new(node.clone()));
    }
    store
}

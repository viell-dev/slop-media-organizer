//! The navigation pane: the libraries, under each its library folders and their folder trees,
//! and the choice of including subfolders.

use std::{cell::Cell, collections::HashMap, path::PathBuf, rc::Rc};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::library::{Folder, Library, LibraryId, Root, RootId, Scope};

/// What a navigation item shows.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Target {
    /// Every file of a library.
    Library(LibraryId),
    /// A folder of a library folder, given relative to it.
    Folder { root: RootId, path: PathBuf },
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
    top: gio::ListStore,
    selection: gtk::SingleSelection,
    /// Set while the tree is rebuilt, when selection changes are not the user's.
    rebuilding: Rc<Cell<bool>>,
}

impl Navigation {
    pub(super) fn new() -> Self {
        let top = gio::ListStore::new::<glib::BoxedAnyObject>();
        let tree = gtk::TreeListModel::new(top.clone(), false, false, |item| {
            let node = item
                .downcast_ref::<glib::BoxedAnyObject>()?
                .borrow::<Node>();
            (!node.children.is_empty()).then(|| children(&node.children).upcast())
        });
        let selection = gtk::SingleSelection::builder()
            .model(&tree)
            .autoselect(true)
            .can_unselect(false)
            .build();
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
            let label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            item.set_child(Some(&gtk::TreeExpander::builder().child(&label).build()));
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
        let list = gtk::ListView::builder()
            .model(&selection)
            .factory(&factory)
            .css_classes(["navigation-sidebar"])
            .build();
        list.update_property(&[gtk::accessible::Property::Label("Libraries and folders")]);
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
        let navigation = Self {
            widget,
            subfolders,
            top,
            selection,
            rebuilding: Rc::default(),
        };
        navigation.subfolders.set_sensitive(false);
        navigation
    }

    /// Call `changed` when the user chooses another item or switches Include Subfolders.
    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        let changed = Rc::new(changed);
        let rebuilding = Rc::clone(&self.rebuilding);
        let subfolders = self.subfolders.clone();
        self.selection.connect_selected_item_notify({
            let changed = Rc::clone(&changed);
            move |selection| {
                let target =
                    selected_node(selection).map(|node| node.borrow::<Node>().target.clone());
                subfolders.set_sensitive(matches!(target, Some(Target::Folder { .. })));
                if !rebuilding.get() {
                    changed();
                }
            }
        });
        self.subfolders.connect_toggled(move |_| changed());
    }

    /// Show the libraries with their library folders and trees. `folders` has the tree of each
    /// of `roots`, in their order.
    ///
    /// The current item stays selected where it remains. Otherwise the nearest remaining folder
    /// above it is selected, then its library, then the first library. Rows stay expanded or
    /// collapsed as they were, except that the selected one is always in view. New libraries
    /// start expanded and new folders collapsed. Return whether the selected item changed.
    /// Selection changes here do not reach [`connect_changed`](Self::connect_changed).
    pub(super) fn show(&self, libraries: &[Library], roots: &[Root], folders: &[Folder]) -> bool {
        let current = self.target();
        let library = self.library();
        let tree = self.tree();
        let expanded: HashMap<_, _> = (0..tree.n_items())
            .filter_map(|position| tree.row(position))
            .filter(gtk::TreeListRow::is_expandable)
            .filter_map(|row| Some((row_target(&row)?, row.is_expanded())))
            .collect();
        self.rebuilding.set(true);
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
        self.top.splice(0, self.top.n_items(), &nodes);
        // Expanding a row puts its children next, so that they get their turn after it.
        let mut position = 0;
        while let Some(row) = tree.row(position) {
            row.set_expanded(row_target(&row).is_some_and(|target| {
                let new = matches!(target, Target::Library(_));
                expanded.get(&target).copied().unwrap_or(new)
            }));
            position += 1;
        }
        let kept = current.as_ref().is_some_and(|current| {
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
        self.rebuilding.set(false);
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

    /// The selected library, or the library of the selected folder.
    pub(super) fn library(&self) -> Option<LibraryId> {
        let mut row = self
            .selection
            .selected_item()
            .and_downcast::<gtk::TreeListRow>()?;
        while let Some(parent) = row.parent() {
            row = parent;
        }
        match row_target(&row)? {
            Target::Library(library) => Some(library),
            Target::Folder { .. } => None,
        }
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
}

fn row_target(row: &gtk::TreeListRow) -> Option<Target> {
    let node = row.item().and_downcast::<glib::BoxedAnyObject>()?;
    Some(node.borrow::<Node>().target.clone())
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

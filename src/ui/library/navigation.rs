//! The navigation pane: All Music and the folder tree of each library folder, with the choice of
//! including subfolders.

use std::{cell::Cell, path::PathBuf, rc::Rc};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::library::{Folder, Root, RootId, Scope};

/// What a navigation item shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Target {
    /// Every indexed file.
    All,
    /// A folder of a library folder, given relative to it.
    Folder { root: RootId, path: PathBuf },
}

struct Node {
    target: Target,
    name: String,
    tooltip: String,
    children: Rc<[Folder]>,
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
        list.update_property(&[gtk::accessible::Property::Label("Library folders")]);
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
        navigation.show(&[], &[]);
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
                subfolders.set_sensitive(selected_target(selection) != Target::All);
                if !rebuilding.get() {
                    changed();
                }
            }
        });
        self.subfolders.connect_toggled(move |_| changed());
    }

    /// Show the library folders and their trees, keeping the current item where it remains.
    /// Otherwise the nearest remaining folder above it is selected, or All Music. Return whether
    /// the selected item changed. Selection changes here do not reach
    /// [`connect_changed`](Self::connect_changed).
    pub(super) fn show(&self, roots: &[Root], folders: &[Folder]) -> bool {
        let current = self.target();
        self.rebuilding.set(true);
        let mut nodes = vec![glib::BoxedAnyObject::new(Node {
            target: Target::All,
            name: "All Music".to_owned(),
            tooltip: "Every file in the library".to_owned(),
            children: Rc::new([]),
        })];
        nodes.extend(roots.iter().zip(folders).map(|(root, folder)| {
            glib::BoxedAnyObject::new(Node {
                target: Target::Folder {
                    root: root.id,
                    path: PathBuf::new(),
                },
                name: folder.name.clone(),
                tooltip: root.path.display().to_string(),
                children: folder.children.clone().into(),
            })
        }));
        self.top.splice(0, self.top.n_items(), &nodes);
        if !self.select(&current)
            && let Target::Folder { root, path } = &current
        {
            let found = path.ancestors().skip(1).any(|path| {
                self.select(&Target::Folder {
                    root: *root,
                    path: path.into(),
                })
            });
            if !found {
                self.select(&Target::All);
            }
        }
        self.rebuilding.set(false);
        self.target() != current
    }

    /// The selected item.
    pub(super) fn target(&self) -> Target {
        selected_target(&self.selection)
    }

    /// The name of the selected item.
    pub(super) fn name(&self) -> String {
        self.selected_node().map_or_else(
            || "All Music".to_owned(),
            |node| node.borrow::<Node>().name.clone(),
        )
    }

    /// The files the selected item shows.
    pub(super) fn scope(&self) -> Scope {
        match self.target() {
            Target::All => Scope::All,
            Target::Folder { root, path } => Scope::Folder {
                root,
                path,
                subfolders: self.subfolders.is_active(),
            },
        }
    }

    fn selected_node(&self) -> Option<glib::BoxedAnyObject> {
        self.selection
            .selected_item()
            .and_downcast::<gtk::TreeListRow>()?
            .item()
            .and_downcast()
    }

    /// Select `target`, expanding the folders above it, and return whether it exists.
    pub(super) fn select(&self, target: &Target) -> bool {
        let tree = self.selection.model().and_downcast::<gtk::TreeListModel>();
        let Some(tree) = tree else {
            return false;
        };
        let node_target = |row: &gtk::TreeListRow| {
            row.item()
                .and_downcast::<glib::BoxedAnyObject>()
                .map(|node| node.borrow::<Node>().target.clone())
        };
        let top = (0..self.top.n_items()).find_map(|index| {
            let row = tree.child_row(index)?;
            let found = match (node_target(&row)?, target) {
                (Target::All, Target::All) => true,
                (Target::Folder { root, .. }, Target::Folder { root: wanted, .. }) => {
                    root == *wanted
                }
                _ => false,
            };
            found.then_some(row)
        });
        let Some(mut row) = top else {
            return false;
        };
        if let Target::Folder { root, path } = target {
            let mut prefix = PathBuf::new();
            for component in path {
                prefix.push(component);
                row.set_expanded(true);
                let Some(children) = row.children() else {
                    return false;
                };
                let wanted = Target::Folder {
                    root: *root,
                    path: prefix.clone(),
                };
                let child = (0..children.n_items()).find_map(|index| {
                    let child = row.child_row(index)?;
                    (node_target(&child)? == wanted).then_some(child)
                });
                let Some(child) = child else {
                    return false;
                };
                row = child;
            }
        }
        self.selection.set_selected(row.position());
        true
    }
}

fn selected_target(selection: &gtk::SingleSelection) -> Target {
    selection
        .selected_item()
        .and_downcast::<gtk::TreeListRow>()
        .and_then(|row| row.item())
        .and_downcast::<glib::BoxedAnyObject>()
        .map_or(Target::All, |node| node.borrow::<Node>().target.clone())
}

fn children(folders: &[Folder]) -> gio::ListStore {
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    for folder in folders {
        store.append(&glib::BoxedAnyObject::new(Node {
            target: Target::Folder {
                root: folder.root,
                path: folder.path.clone(),
            },
            name: folder.name.clone(),
            tooltip: folder.path.display().to_string(),
            children: folder.children.clone().into(),
        }));
    }
    store
}

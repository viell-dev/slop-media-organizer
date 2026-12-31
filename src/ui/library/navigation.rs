//! The Navigation panel: all files, the libraries with their library folders, **This device** with
//! folders outside the library, the unavailable files, and every file by artist and other tags.

mod busy;
mod indexed;
mod layout;
mod locations;
mod top;
mod tree;

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};

use gtk::{gdk, gio, glib, graphene, prelude::*};
use media_organizer::{
    library::{Choice, Condition, LibraryId, Request, RootId, Scope},
    tags::Custom,
    tr, tr_in,
};

pub(super) use self::indexed::{Browse, Shown};
#[cfg(test)]
use self::locations::Drive;
#[cfg(test)]
pub(super) use self::locations::Failure;
use self::{busy::Busy, tree::Tree};
pub(in crate::ui) use self::{
    layout::{Group, Layout},
    locations::Places,
};
use super::{printable, progress::Work};
use crate::ui::{context_menu, icons::Icon};

/// What a navigation item shows.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Target {
    /// **Entire collection** of every library.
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
    /// is the row above them, such as **Artist**, which lists nothing, or the **Favorite** one,
    /// which lists the favorites.
    Tagged { by: Browse, within: Vec<Condition> },
    /// **This device** itself, which lists nothing.
    Locations,
    /// A folder under **This device**, by its full path. Several rows can lead to one folder.
    Place(PathBuf),
    /// A drive under **This device** that is not mounted, by its number.
    Drive(u32),
}

impl Target {
    /// Whether this is **This device** or a folder under it, rather than part of a library.
    pub(super) fn in_locations(&self) -> bool {
        matches!(self, Self::Locations | Self::Place(_) | Self::Drive(_))
    }

    /// Whether it lists files that can be played.
    pub(super) fn can_play(&self) -> bool {
        match self {
            Self::All | Self::Library(_) | Self::Folder { .. } | Self::Place(_) => true,
            Self::Tagged { by, within } => !within.is_empty() || by.own().is_some(),
            Self::Unavailable | Self::UnavailableIn { .. } | Self::Locations | Self::Drive(_) => {
                false
            }
        }
    }

    /// The group it belongs to, if `library_of` finds the library of a library folder.
    fn group(&self, library_of: impl Fn(RootId) -> Option<LibraryId>) -> Option<Group> {
        Some(match self {
            Self::All => Group::AllFiles,
            Self::Library(library) => Group::Library(*library),
            Self::Folder { root, .. } => Group::Library(library_of(*root)?),
            Self::Unavailable | Self::UnavailableIn { .. } => Group::Unavailable,
            Self::Tagged { by, .. } => Group::Tags(*by),
            Self::Locations | Self::Place(_) | Self::Drive(_) => Group::Locations,
        })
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
    icon: Option<Icon>,
    name: String,
    tooltip: String,
    /// Mark the first library once there is another one.
    first: bool,
    /// Whether the row can never be expanded.
    leaf: bool,
}

/// The navigation tree.
pub(super) struct Navigation {
    pub(super) widget: gtk::ScrolledWindow,
    busy: Rc<Busy>,
    #[cfg(test)]
    list: gtk::ListView,
    tree: Rc<Tree>,
}

/// Builds the context menu of an item, if it has one.
type ItemMenu = Box<dyn Fn(&Target) -> Option<gio::MenuModel>>;

/// The context menus of the rows.
#[derive(Default)]
struct Menus {
    build: RefCell<Option<ItemMenu>>,
    popover: RefCell<Option<gtk::PopoverMenu>>,
}

impl Menus {
    /// The open one.
    fn opened(&self) -> Option<gtk::PopoverMenu> {
        self.popover.borrow().clone().filter(WidgetExt::is_visible)
    }

    /// Close the open one, which is about the row that was selected when it opened.
    fn close(&self) {
        if let Some(menu) = &*self.popover.borrow() {
            menu.popdown();
        }
    }
}

fn selection_target(selection: &gtk::SingleSelection) -> Option<Target> {
    let row = selection.selected_item();
    row_target(&row.and_downcast::<gtk::TreeListRow>()?)
}

impl Navigation {
    /// Build the panel with its groups arranged by `layout` and **This device** listing `places`.
    pub(super) fn new(places: Places, layout: Layout) -> Self {
        let tree = Tree::new(places, layout);
        let list = gtk::ListView::builder()
            .model(&tree.selection)
            .css_classes(["navigation-sidebar", "navigation-tree"])
            .build();
        let busy = Rc::default();
        let factory = row_factory(&tree.menus, &list, &busy);
        list.set_factory(Some(&factory));
        list.update_property(&[gtk::accessible::Property::Label(tr!(
            "Libraries, folders and tags"
        ))]);
        install_menu_keys(&tree.menus, &list);
        tree.locations.set_list(&list);
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        Self {
            widget,
            busy,
            #[cfg(test)]
            list,
            tree,
        }
    }

    /// Only changes to the available levels require rebuilding the tree. Each nested level
    /// also has a group of its own.
    pub(super) fn levels_changed(old: &Custom, new: &Custom) -> bool {
        Browse::ALL
            .into_iter()
            .any(|by| by.available(old) != by.available(new))
    }

    pub(super) fn set_tags(&self, tags: &Custom) -> bool {
        self.tree.change(|| {
            self.tree.indexed.tags.replace(tags.clone());
            self.tree.indexed.refresh_values(None);
        })
    }

    /// Arrange the groups by `layout`. The chosen item stays, unless its group is hidden now.
    /// Return whether another one is chosen.
    pub(super) fn set_layout(&self, layout: Layout) -> bool {
        self.tree.set_layout(layout)
    }

    /// Call `changed` when the user chooses another item and
    /// when a chosen folder under **This device** goes away, which selects a row above it.
    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.tree.connect_changed(changed);
    }

    /// Call `progressed` when a chosen drive is being opened and when that fails.
    pub(super) fn connect_progressed(&self, progressed: impl Fn() + 'static) {
        self.tree.locations.connect_progressed(progressed);
    }

    /// How opening the chosen drive goes, if one that is not mounted is chosen.
    pub(super) fn drive_status(&self) -> Option<String> {
        match self.target()? {
            Target::Drive(number) => Some(self.tree.locations.status(number, &self.name())),
            _ => None,
        }
    }

    /// Open the chosen drive, if one that is not mounted is chosen. Return whether it is.
    pub(super) fn open_drive(&self) -> bool {
        let Some(Target::Drive(number)) = self.target() else {
            return false;
        };
        self.tree.locations.open(number);
        true
    }

    /// Build the context menu of an item with `menu` each time it opens. An item for which it
    /// returns `None` has none.
    pub(super) fn set_menu(&self, menu: impl Fn(&Target) -> Option<gio::MenuModel> + 'static) {
        self.tree.menus.build.replace(Some(Box::new(menu)));
    }

    /// Find the artists, albums and other rows to browse by with `choices`, which lists them for
    /// each request in the order to show them.
    pub(super) fn set_choices(
        &self,
        choices: impl Fn(&[Request<'_>]) -> Vec<Vec<Choice>> + 'static,
    ) {
        self.tree.indexed.set_choices(Box::new(choices));
    }

    /// Show what files have in their tags by now. The selected row stays even if no file has its
    /// value any more, until another row is selected.
    pub(super) fn refresh_values(&self) {
        self.tree.refresh_values();
    }

    /// Whether a folder is one of the places right under **This device**, such as a drive.
    pub(super) fn is_place(&self, target: &Target) -> bool {
        matches!(target, Target::Place(folder) if self.tree.locations.is_place(folder))
    }

    /// Take the rows of folders away that are `gone` as the app has deleted them. On a network drive,
    /// they do not follow changes by themselves.
    pub(super) fn forget_places(&self, gone: impl Fn(&Path) -> bool) {
        self.tree.locations.forget(gone);
    }

    /// The name of a chosen folder under **This device** that has gone away since it was last
    /// asked for.
    pub(super) fn take_gone(&self) -> Option<String> {
        self.tree.take_gone()
    }

    /// Show the libraries with their library folders, and the folders with unavailable files.
    ///
    /// The current item stays selected where it remains. Otherwise the nearest remaining row
    /// above it is selected, or else **Entire collection**. Rows that remain stay expanded or collapsed.
    /// New libraries start with their library folders in view, and new folders collapsed. Return
    /// whether the selected item changed. Selection changes here do not reach
    /// [`connect_changed`](Self::connect_changed).
    ///
    /// **This device** and the rows under it are left alone, as is a selection there.
    pub(super) fn show(&self, shown: Shown) -> bool {
        let chosen = self.target();
        let tree = &self.tree;
        let renamed = tree.indexed.renamed(&shown);
        tree.change(|| {
            tree.indexed.set(shown, chosen.as_ref());
            tree.expand(&renamed);
        })
    }

    /// Show what a refresh does with library folders and libraries, given for those that it has
    /// something to do with. The row of a library shows it while it is collapsed.
    pub(super) fn show_work(&self, work: HashMap<Target, Work>) {
        self.busy.set(work);
    }

    /// The selected item.
    pub(super) fn target(&self) -> Option<Target> {
        self.tree.target()
    }

    /// The name of the selected item.
    pub(super) fn name(&self) -> String {
        self.selected_node()
            .map_or_else(String::new, |node| node.borrow::<Node>().name.clone())
    }

    /// Only a library or one of its folders decides where a new folder goes.
    pub(super) fn library(&self) -> Option<LibraryId> {
        match self.target()? {
            Target::Library(id) => Some(id),
            Target::Folder { root, .. } | Target::UnavailableIn { root, .. } => {
                self.tree.indexed.library_of(root)
            }
            _ => None,
        }
    }

    /// The indexed files that the selected item shows, if it shows any.
    pub(super) fn scope(&self, subfolders: bool) -> Option<Scope> {
        Some(match self.target()? {
            Target::All => Scope::All,
            Target::Library(library) => Scope::Library(library),
            Target::Unavailable => Scope::Unavailable,
            // A row such as Artist would list what Entire collection does.
            Target::Tagged { by, within } if within.is_empty() => Scope::Tagged(vec![by.own()?]),
            Target::Tagged { within, .. } => Scope::Tagged(within),
            Target::Folder { root, path } => Scope::Folder {
                root,
                path,
                subfolders,
                unavailable: false,
            },
            Target::UnavailableIn { root, path } => Scope::Folder {
                root,
                path,
                subfolders,
                unavailable: true,
            },
            // Folders under This device are not in the index.
            Target::Locations | Target::Place(_) | Target::Drive(_) => return None,
        })
    }

    fn selected_node(&self) -> Option<glib::BoxedAnyObject> {
        let row = self.tree.selection.selected_item();
        row.and_downcast::<gtk::TreeListRow>()?
            .item()
            .and_downcast()
    }

    /// Select an item for indexed files, expanding the rows above it, and return whether it
    /// exists. Rows for tags exist once the row above them has been expanded for a moment.
    ///
    /// If its group is hidden, it is shown until an item of another group is selected.
    pub(super) fn select(&self, target: &Target) -> bool {
        self.tree.reveal(target);
        self.tree.select(target)
    }
}

#[cfg(test)]
impl Navigation {
    /// The rows in view, each with its depth and name.
    pub(super) fn rows(&self) -> Vec<(u32, String)> {
        let rows = (0..self.tree.selection.n_items()).filter_map(|index| {
            let row = self
                .tree
                .selection
                .item(index)
                .and_downcast::<gtk::TreeListRow>()?;
            let node = row.item().and_downcast::<glib::BoxedAnyObject>()?;
            Some((row.depth(), node.borrow::<Node>().name.clone()))
        });
        rows.collect()
    }

    /// The last row in view at `depth` with `name`, which is the one under **This device** where a
    /// library has the folder too.
    fn row_named(&self, depth: u32, name: &str) -> Option<gtk::TreeListRow> {
        let rows = (0..self.tree.selection.n_items()).filter_map(|index| {
            let row = self.tree.selection.item(index);
            row.and_downcast::<gtk::TreeListRow>()
        });
        let mut rows = rows.filter(|row| row.depth() == depth);
        rows.rfind(|row| row_node(row).is_some_and(|node| node.name == name))
    }

    /// The row in view with the last of `names`, below rows with the others.
    fn row_below(&self, names: &[&str]) -> Option<gtk::TreeListRow> {
        (0..self.tree.selection.n_items()).find_map(|index| {
            let row = self.tree.selection.item(index);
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

    /// What the row with the last of `names`, below rows with the others, shows a refresh to do:
    /// whether its spinner turns, and the tooltip.
    pub(super) fn work(&self, names: &[&str]) -> Option<(bool, String)> {
        self.busy.shown(&self.row_below(names)?)
    }

    /// Have the rows of folders under **This device** no longer follow changes on disk, as on a network
    /// drive.
    pub(super) fn stop_following(&self) {
        self.tree.locations.stop_following();
    }

    /// Expand or collapse the row with the last of `names`, below rows with the others.
    #[track_caller]
    pub(super) fn expand_below(&self, names: &[&str], expanded: bool) {
        self.row_below(names).unwrap().set_expanded(expanded);
    }

    /// Choose the row with the last of `names`, below rows with the others.
    #[track_caller]
    pub(super) fn choose_below(&self, names: &[&str]) {
        let row = self.row_below(names).unwrap();
        self.tree.selection.set_selected(row.position());
    }

    /// Expand or collapse the row in view at `depth` with `name`, as its expander does.
    #[track_caller]
    pub(super) fn expand(&self, depth: u32, name: &str, expanded: bool) {
        self.row_named(depth, name).unwrap().set_expanded(expanded);
    }

    /// Whether the row in view at `depth` with `name` is expanded.
    pub(super) fn is_expanded(&self, depth: u32, name: &str) -> bool {
        self.row_named(depth, name).unwrap().is_expanded()
    }

    /// Choose the row in view at `depth` with `name`, as a click or the arrow keys do.
    #[track_caller]
    pub(super) fn choose(&self, depth: u32, name: &str) {
        let row = self.row_named(depth, name).unwrap();
        self.tree.selection.set_selected(row.position());
    }

    /// Show these drives under **This device**, as when the desktop mounts and unmounts them.
    pub(super) fn set_drives(&self, drives: &[(&str, &Path)]) {
        let drives = drives.iter().map(|(name, path)| Drive {
            number: None,
            icon: Icon::HardDisk,
            name: (*name).to_owned(),
            folder: Some(path.to_path_buf()),
        });
        self.tree.locations.set_drives(drives.collect());
    }

    /// Show a drive under **This device** that is mounted at `folder` or not mounted.
    pub(super) fn set_drive(&self, name: &str, folder: Option<&Path>) {
        self.tree.locations.set_drives(vec![Drive {
            number: Some(0),
            icon: Icon::NetworkDrive,
            name: name.to_owned(),
            folder: folder.map(Path::to_path_buf),
        }]);
    }

    /// Open drives with `opener`.
    pub(super) fn set_opener(&self, opener: impl AsyncFn(u32) -> Result<(), Failure> + 'static) {
        self.tree.locations.set_opener(opener);
    }

    /// The expander that shows the row, once it is in view.
    fn expander(&self, depth: u32, name: &str) -> Option<gtk::TreeExpander> {
        let position = self.row_named(depth, name)?.position();
        let rows = crate::ui::widgets::<gtk::TreeExpander>(&self.list);
        rows.into_iter().find(|expander| {
            expander
                .list_row()
                .is_some_and(|row| row.position() == position)
        })
    }

    /// The icon drawn before a row's name, if any.
    pub(super) fn icon(&self, depth: u32, name: &str) -> Option<Icon> {
        let content = self.expander(depth, name)?.child()?;
        let image = content.first_child().and_downcast::<gtk::Image>()?;
        image.is_visible().then(|| Icon::in_image(&image)).flatten()
    }

    /// Whether the row shows its tooltip under the pointer.
    pub(super) fn has_tip(&self, depth: u32, name: &str) -> bool {
        let content = self.expander(depth, name).unwrap().child().unwrap();
        let labels = crate::ui::widgets::<gtk::Label>(&content);
        let label = labels.iter().find(|label| label.text() == name).unwrap();
        let tooltip = glib::Object::new::<gtk::Tooltip>();
        label.emit_by_name("query-tooltip", &[&0, &0, &false, &tooltip])
    }

    /// Right-click the row in view at the given depth with this name and return its menu.
    pub(super) fn right_click(&self, depth: u32, name: &str) -> Option<gtk::PopoverMenu> {
        let position = self.row_named(depth, name).unwrap().position();
        self.list
            .scroll_to(position, gtk::ListScrollFlags::NONE, None);
        let expander = self.expander(depth, name)?;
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
        self.tree.menus.opened()
    }
}

/// The icon, name and optional mark of a row. A value with several lines shows as one.
fn row_content(menus: &Weak<Menus>) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    content.append(&Icon::default().image());
    let name = gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .single_line_mode(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let mark = gtk::Label::builder()
        .label(tr_in!("library", "First"))
        .tooltip_text(tr!("The first library can be renamed but not removed."))
        .css_classes(["dim-label"])
        .build();
    mark.update_property(&[gtk::accessible::Property::Label(tr!("First library"))]);
    for label in [name, mark] {
        content.append(&label);
        let menus = menus.clone();
        context_menu::keep_tip_off(&label, move || {
            menus
                .upgrade()
                .is_some_and(|menus| menus.opened().is_some())
        });
    }
    content
}

/// Build the rows: a name with an expander, what a refresh does with it, and a right-click that opens
/// the context menu.
fn row_factory(
    menus: &Rc<Menus>,
    list: &gtk::ListView,
    busy: &Rc<Busy>,
) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup({
        let (menus, list) = (Rc::downgrade(menus), list.downgrade());
        let busy = Rc::clone(busy);
        move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
            let content = row_content(&menus);
            busy.add_row(item, &content);
            let expander = gtk::TreeExpander::builder().child(&content).build();
            // A right-click selects the row, so that the menu acts on what is highlighted.
            let clicks = gtk::GestureClick::builder()
                .button(gdk::BUTTON_SECONDARY)
                .build();
            let (menus, list, item_ref) = (menus.clone(), list.clone(), item.downgrade());
            clicks.connect_pressed(move |gesture, _, x, y| {
                let (Some(menus), Some(list), Some(item)) =
                    (menus.upgrade(), list.upgrade(), item_ref.upgrade())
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
                popup_menu(&menus, &list, point.x() as i32, point.y() as i32);
            });
            expander.add_controller(clicks);
            item.set_child(Some(&expander));
        }
    });
    let binding = Rc::clone(busy);
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let Some(row) = item.item().and_downcast::<gtk::TreeListRow>() else {
            return;
        };
        let expander = item
            .child()
            .and_downcast::<gtk::TreeExpander>()
            .expect("expander");
        expander.set_list_row(Some(&row));
        let content = expander.child().expect("icon and label");
        let image: gtk::Image = content.first_child().and_downcast().expect("icon");
        let label = image.next_sibling().and_downcast::<gtk::Label>();
        let label = label.expect("label");
        if let Some(node) = row.item().and_downcast::<glib::BoxedAnyObject>() {
            let node = node.borrow::<Node>();
            image.set_visible(node.icon.is_some());
            content.set_margin_start(if node.icon.is_some() { 4 } else { 8 });
            if let Some(icon) = node.icon {
                let size = if row.depth() == 0 {
                    crate::ui::icons::SIZE
                } else {
                    16
                };
                image.set_pixel_size(size);
                icon.show(&image);
            }
            label.set_text(&node.name);
            label.set_tooltip_text(Some(&node.tooltip));
            label
                .next_sibling()
                .expect("library mark")
                .set_visible(node.first);
            let dimmed = matches!(node.target, Target::Drive(_));
            content.set_css_classes(if dimmed { &["dim-label"] } else { &[] });
        }
        binding.bind(item);
    });
    let busy = Rc::clone(busy);
    factory.connect_unbind(move |_, item| {
        busy.unbind(item.downcast_ref().expect("list item"));
    });
    factory
}

/// The name of the key controller that opens the context menu.
const MENU_KEYS: &str = "navigation-menu-keys";

/// Open the context menu of the selected row with the Menu key and Shift+F10.
fn install_menu_keys(menus: &Rc<Menus>, list: &gtk::ListView) {
    let keys = gtk::EventControllerKey::new();
    keys.set_name(Some(MENU_KEYS));
    let menus = Rc::downgrade(menus);
    keys.connect_key_pressed(move |keys, key, _, modifiers| {
        let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        if key != gdk::Key::Menu && !(key == gdk::Key::F10 && shift) {
            return glib::Propagation::Proceed;
        }
        let (Some(menus), Some(list)) = (
            menus.upgrade(),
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
        if popup_menu(&menus, &list, x, y) {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    list.add_controller(keys);
}

/// Open the context menu of the selected row at a point of the list, if the row has one.
fn popup_menu(menus: &Menus, list: &gtk::ListView, x: i32, y: i32) -> bool {
    let selection = list.model().and_downcast::<gtk::SingleSelection>();
    let Some(target) = selection.as_ref().and_then(selection_target) else {
        return false;
    };
    let model = menus.build.borrow().as_ref().and_then(|menu| menu(&target));
    let Some(model) = model else {
        return false;
    };
    let mut popover = menus.popover.borrow_mut();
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

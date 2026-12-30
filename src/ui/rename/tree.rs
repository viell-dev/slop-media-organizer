//! The new names of the files, as a tree of the folders that they are going to be in.

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    natural,
    rename::{Plan, Row},
    tr,
};

use crate::ui::{icons::Icon, library::printable};

/// What there is to know about a file. A folder has that of the worst one in it.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum State {
    #[default]
    Fine,
    Warning,
    Error,
}

impl State {
    pub(super) fn of(row: &Row) -> Self {
        if !row.errors.is_empty() {
            Self::Error
        } else if !row.warnings.is_empty() {
            Self::Warning
        } else {
            Self::Fine
        }
    }

    /// The class of a widget with its color.
    pub(super) const fn class(self) -> Option<&'static str> {
        match self {
            Self::Fine => None,
            Self::Warning => Some("warning"),
            Self::Error => Some("error"),
        }
    }
}

/// What is wrong with a file, with the errors first.
pub(super) fn problems(row: &Row) -> impl Iterator<Item = (State, String)> {
    let errors = row.errors.iter();
    let errors = errors.map(|text| (State::Error, tr!("Error: {text}", text)));
    let warnings = row.warnings.iter();
    errors.chain(warnings.map(|text| (State::Warning, tr!("Warning: {text}", text))))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    /// The folder at the top, which is a library folder.
    Library,
    /// The folder at the top, which is another one.
    Place,
    Folder,
    /// The song at this place in the plan.
    Song(usize),
    /// The disc at this place in the plan, which is a folder.
    Disc(usize),
    /// A file that comes along.
    Other(usize),
}

/// A folder or file.
#[derive(Debug)]
struct Node {
    name: String,
    kind: Kind,
    state: State,
    tooltip: Option<String>,
    within: Vec<Rc<Node>>,
}

/// A folder while the tree is made.
#[derive(Default)]
struct Folder {
    folders: HashMap<OsString, Folder>,
    files: Vec<Node>,
}

impl Folder {
    fn add(&mut self, folder: &Path, file: Node) {
        let mut at = self;
        for name in folder {
            at = at.folders.entry(name.to_owned()).or_default();
        }
        at.files.push(file);
    }

    /// The folders in it, and then the files, each in the order of their names.
    fn finish(self, name: String, kind: Kind) -> Node {
        let folders = self.folders.into_iter();
        let folders = folders.map(|(name, folder)| {
            let name = printable(&name.to_string_lossy());
            folder.finish(name, Kind::Folder)
        });
        let mut folders: Vec<_> = folders.collect();
        let mut files = self.files;
        for nodes in [&mut folders, &mut files] {
            nodes.sort_by(|a, b| natural::compare(&a.name, &b.name));
        }
        let within: Vec<_> = folders.into_iter().chain(files).map(Rc::new).collect();
        let state = within.iter().map(|node| node.state).max();
        Node {
            name,
            kind,
            state: state.unwrap_or_default(),
            tooltip: None,
            within,
        }
    }
}

/// The folders at the top, with everything in them. `libraries` are the library folders.
fn nodes(plan: &Plan, libraries: &[PathBuf]) -> Vec<Rc<Node>> {
    let mut tops: Vec<(&Path, Folder)> = Vec::new();
    let mut places = HashMap::new();
    for (index, row) in plan.rows().enumerate() {
        let kind = match () {
            () if row.is_disc() => Kind::Disc(index),
            () if index < plan.songs.len() => Kind::Song(index),
            () => Kind::Other(index),
        };
        let place = *places.entry(row.base.as_path()).or_insert_with(|| {
            tops.push((&row.base, Folder::default()));
            tops.len() - 1
        });
        let mut tooltip = vec![tr!(
            // Translators: The path that a file has before it is renamed.
            "Now: {path}",
            path = printable(&row.from.to_string_lossy())
        )];
        if row.follows() {
            let text = tr!(
                // Translators: What happens to a playlist or a CUE sheet.
                "Updates the file names inside."
            );
            tooltip.push(text.to_owned());
        }
        if row.is_disc() {
            let text = tr!("A disc. Its folder gets this name, with all that is in it.");
            tooltip.push(text.to_owned());
        }
        tooltip.extend(problems(row).map(|(_, problem)| problem));
        let file = Node {
            name: printable(&row.name),
            kind,
            state: State::of(row),
            tooltip: Some(tooltip.join("\n")),
            within: Vec::new(),
        };
        tops[place].1.add(&row.folder, file);
    }
    let tops = tops.into_iter().map(|(base, folder)| {
        let name = base
            .file_name()
            .filter(|_| libraries.iter().any(|library| library == base));
        let (name, kind) = match name {
            Some(name) => (name, Kind::Library),
            None => (base.as_os_str(), Kind::Place),
        };
        let mut node = folder.finish(printable(&name.to_string_lossy()), kind);
        node.tooltip = Some(printable(&base.to_string_lossy()));
        Rc::new(node)
    });
    tops.collect()
}

fn store(nodes: &[Rc<Node>]) -> gio::ListStore {
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let nodes = nodes
        .iter()
        .map(|node| glib::BoxedAnyObject::new(Rc::clone(node)));
    store.extend_from_slice(&nodes.collect::<Vec<_>>());
    store
}

fn node_of(row: &gtk::TreeListRow) -> Option<Rc<Node>> {
    let node = row.item().and_downcast::<glib::BoxedAnyObject>()?;
    Some(Rc::clone(&node.borrow::<Rc<Node>>()))
}

/// The list that shows the tree.
pub(super) struct Tree {
    pub(super) list: gtk::ListView,
    selection: gtk::SingleSelection,
    nodes: RefCell<Vec<Rc<Node>>>,
}

impl Tree {
    pub(super) fn new() -> Self {
        let selection = gtk::SingleSelection::builder()
            .autoselect(false)
            .can_unselect(true)
            .build();
        let list = gtk::ListView::builder()
            .model(&selection)
            .factory(&factory())
            .css_classes(["navigation-tree", "new-names"])
            .build();
        list.update_property(&[gtk::accessible::Property::Label(tr!("New names"))]);
        list.connect_activate(|list, position| {
            let row = list.model().and_then(|model| model.item(position));
            if let Some(row) = row.and_downcast::<gtk::TreeListRow>() {
                row.set_expanded(!row.is_expanded());
            }
        });
        Self {
            list,
            selection,
            nodes: RefCell::default(),
        }
    }

    pub(super) fn clear(&self) {
        self.nodes.take();
        self.selection.set_model(None::<&gio::ListModel>);
    }

    /// Show what a plan does. Nothing is selected then.
    pub(super) fn show(&self, plan: &Plan, libraries: &[PathBuf]) {
        let nodes = nodes(plan, libraries);
        let model = gtk::TreeListModel::new(store(&nodes), false, true, |item| {
            let node = item.downcast_ref::<glib::BoxedAnyObject>()?;
            let node = node.borrow::<Rc<Node>>();
            (!node.within.is_empty()).then(|| store(&node.within).upcast())
        });
        self.nodes.replace(nodes);
        self.selection.set_model(Some(&model));
        self.selection.set_selected(gtk::INVALID_LIST_POSITION);
    }

    /// Call `changed` with the place in the plan of the file that is selected, if one is.
    pub(super) fn connect_selected(&self, changed: impl Fn(Option<usize>) + 'static) {
        self.selection
            .connect_selected_item_notify(move |selection| changed(file(selection)));
    }

    /// Select the next file with this state after the selected row, or else the first one, and
    /// scroll to it. Folders on the way to it are opened.
    pub(super) fn go_to_next(&self, state: State) {
        let Some(model) = self.selection.model().and_downcast::<gtk::TreeListModel>() else {
            return;
        };
        let here = self.selection.selected_item().and_downcast();
        let mut search = Search {
            state,
            here: here.and_then(|row| node_of(&row)),
            passed: false,
            at: Vec::new(),
            first: None,
            next: None,
        };
        search.visit(&self.nodes.borrow());
        let mut trail = search.next.or(search.first).into_iter().flatten();
        let mut row = trail.next().and_then(|index| model.child_row(index));
        for index in trail {
            row = row.and_then(|row| {
                row.set_expanded(true);
                row.child_row(index)
            });
        }
        if let Some(row) = row {
            self.list
                .scroll_to(row.position(), gtk::ListScrollFlags::SELECT, None);
        }
    }
}

/// The file that is selected.
fn file(selection: &gtk::SingleSelection) -> Option<usize> {
    let row = selection.selected_item().and_downcast()?;
    match node_of(&row)?.kind {
        Kind::Song(index) | Kind::Disc(index) | Kind::Other(index) => Some(index),
        _ => None,
    }
}

/// Looks for a file in the order of the tree. A trail has the place of each folder on the way, and
/// then that of the file.
struct Search {
    state: State,
    /// The row to start after, and whether that has come.
    here: Option<Rc<Node>>,
    passed: bool,
    at: Vec<u32>,
    first: Option<Vec<u32>>,
    next: Option<Vec<u32>>,
}

impl Search {
    fn visit(&mut self, nodes: &[Rc<Node>]) {
        for (index, node) in (0..).zip(nodes) {
            if self.next.is_some() {
                return;
            }
            self.at.push(index);
            let file = matches!(node.kind, Kind::Song(_) | Kind::Disc(_) | Kind::Other(_));
            if file && node.state == self.state {
                let found = if self.passed {
                    &mut self.next
                } else {
                    &mut self.first
                };
                found.get_or_insert_with(|| self.at.clone());
            }
            self.passed |= self
                .here
                .as_ref()
                .is_some_and(|here| Rc::ptr_eq(here, node));
            self.visit(&node.within);
            self.at.pop();
        }
    }
}

/// Build the rows as those of the navigation are.
fn factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let label = gtk::Label::builder()
            .xalign(0.0)
            .single_line_mode(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let content = gtk::Box::builder().spacing(6).margin_start(4).build();
        content.append(&Icon::Folder.image());
        content.append(&label);
        item.set_child(Some(&gtk::TreeExpander::builder().child(&content).build()));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let row = item.item().and_downcast::<gtk::TreeListRow>();
        let Some((row, node)) = row.and_then(|row| Some((row.clone(), node_of(&row)?))) else {
            return;
        };
        let expander = item.child().and_downcast::<gtk::TreeExpander>();
        let expander = expander.expect("expander");
        expander.set_list_row(Some(&row));
        let content = expander.child().expect("icon and label");
        let icon = match node.kind {
            Kind::Library => Icon::Library,
            Kind::Place => Icon::Device,
            Kind::Folder => Icon::Folder,
            Kind::Song(_) => Icon::Genre,
            Kind::Disc(_) => Icon::Disc,
            Kind::Other(_) => Icon::File,
        };
        icon.show(&content.first_child().and_downcast().expect("icon"));
        let label = content.last_child().and_downcast::<gtk::Label>();
        label.expect("label").set_text(&node.name);
        let dimmed = matches!(node.kind, Kind::Other(_)).then_some("dim-label");
        let class = node.state.class().or(dimmed);
        content.set_css_classes(&class.into_iter().collect::<Vec<_>>());
        content.set_tooltip_text(node.tooltip.as_deref());
        item.set_accessible_label(&describe(&node));
    });
    factory
}

/// What a row says to those who do not see its color.
fn describe(node: &Node) -> String {
    let name = &node.name;
    match node.state {
        State::Fine => name.clone(),
        State::Warning => tr!("{name}, warning", name),
        State::Error => tr!("{name}, error", name),
    }
}

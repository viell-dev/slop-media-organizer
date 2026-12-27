//! Which groups the Navigation panel has at its top level, and in what order.

use std::borrow::Cow;

use gtk::glib;
use slop_media_organizer::{
    library::{Library, LibraryId},
    order,
};

use super::{Target, indexed::Browse, locations};

/// Where the settings file has the order of the groups and the hidden ones among them.
const ORDER: (&str, &str) = ("Navigation", "order");
const HIDDEN: (&str, &str) = ("Navigation", "hidden");

/// A row at the top level, with the rows below it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(in crate::ui) enum Group {
    AllFiles,
    Library(LibraryId),
    /// In the panel only while there are such files.
    Videos,
    Locations,
    /// As for the videos.
    Unavailable,
    Tags(Browse),
}

impl Group {
    /// Every group in the order they have until the user changes it.
    fn all(libraries: &[Library]) -> Vec<Self> {
        let mut groups = vec![Self::AllFiles];
        groups.extend(libraries.iter().map(|library| Self::Library(library.id)));
        groups.extend([Self::Videos, Self::Locations, Self::Unavailable]);
        groups.extend(Browse::ALL.map(Self::Tags));
        groups
    }

    /// The name the settings file has for it, which stays the same when a library is renamed.
    fn key(self) -> Cow<'static, str> {
        match self {
            Self::AllFiles => "all-files".into(),
            Self::Library(LibraryId(id)) => format!("library-{id}").into(),
            Self::Videos => "videos".into(),
            Self::Locations => "locations".into(),
            Self::Unavailable => "unavailable-files".into(),
            Self::Tags(by) => by.key().into(),
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        if let Some(id) = key.strip_prefix("library-") {
            return Some(Self::Library(LibraryId(id.parse().ok()?)));
        }
        let mut groups = Self::all(&[]).into_iter();
        groups.find(|group| group.key() == key)
    }

    /// The name that its row has.
    pub(in crate::ui) fn name(self, libraries: &[Library]) -> &str {
        match self {
            Self::AllFiles => "Entire collection",
            Self::Library(id) => libraries
                .iter()
                .find(|library| library.id == id)
                .map_or("Library", |library| &library.name),
            Self::Videos => "Videos",
            Self::Locations => locations::NAME,
            Self::Unavailable => "Unavailable files",
            Self::Tags(by) => by.name(),
        }
    }

    pub(super) fn target(self) -> Target {
        match self {
            Self::AllFiles => Target::All,
            Self::Library(library) => Target::Library(library),
            Self::Videos => Target::Videos,
            Self::Locations => Target::Locations,
            Self::Unavailable => Target::Unavailable,
            Self::Tags(by) => Target::Tagged {
                by,
                within: Vec::new(),
            },
        }
    }

    /// Whether the panel has it only while there are files for it.
    pub(in crate::ui) fn comes_and_goes(self) -> bool {
        matches!(self, Self::Videos | Self::Unavailable)
    }

    /// Whether it leads to the files of a library on its own. One such group is always shown.
    fn has_files(self) -> bool {
        matches!(self, Self::AllFiles | Self::Library(_))
    }
}

/// The order of the groups, and which of them are shown.
///
/// A layout from the settings file can lack groups, such as a library that was added since, and
/// have some that are gone. [`complete`](Self::complete) settles that.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::ui) struct Layout {
    groups: Vec<(Group, bool)>,
}

impl Layout {
    /// The layout with each group there is, once. A group it lacks is shown after the one that it
    /// follows by default.
    pub(in crate::ui) fn complete(&self, libraries: &[Library]) -> Self {
        let known = self.groups.iter();
        let order = order::complete(known.map(|(group, _)| *group), &Group::all(libraries));
        let shown = |group| {
            let mut known = self.groups.iter();
            known
                .find(|(known, _)| *known == group)
                .is_none_or(|(_, shown)| *shown)
        };
        let groups = order.into_iter().map(|group| (group, shown(group)));
        let mut layout = Self {
            groups: groups.collect(),
        };
        if !layout.shown().any(Group::has_files) {
            let all_files = |(group, _): &&mut (Group, bool)| *group == Group::AllFiles;
            let all_files = layout.groups.iter_mut().find(all_files);
            all_files.expect("it is among the groups").1 = true;
        }
        layout
    }

    pub(in crate::ui) fn groups(&self) -> &[(Group, bool)] {
        &self.groups
    }

    pub(super) fn shown(&self) -> impl Iterator<Item = Group> {
        let groups = self.groups.iter().filter(|(_, shown)| *shown);
        groups.map(|(group, _)| *group)
    }

    /// Whether a group is shown. One that the layout does not know yet is.
    pub(super) fn shows(&self, group: Group) -> bool {
        let known = self.groups.iter().find(|(known, _)| *known == group);
        known.is_none_or(|(_, shown)| *shown)
    }

    /// Whether the group at `index` is the only one left that leads to the files, so that it
    /// cannot be hidden.
    pub(in crate::ui) fn is_needed(&self, index: usize) -> bool {
        let (group, shown) = self.groups[index];
        shown && group.has_files() && self.shown().filter(|group| group.has_files()).count() == 1
    }

    /// Show a group that may be hidden.
    pub(in crate::ui) fn show(&mut self, group: Group) {
        let known = self.groups.iter_mut().find(|(known, _)| *known == group);
        if let Some((_, shown)) = known {
            *shown = true;
        }
    }

    /// Show or hide the group at `index`, unless it is needed.
    pub(in crate::ui) fn set_shown(&mut self, index: usize, shown: bool) {
        if shown || !self.is_needed(index) {
            self.groups[index].1 = shown;
        }
    }

    /// Move the group at one index to another.
    pub(in crate::ui) fn move_group(&mut self, from: usize, to: usize) {
        let group = self.groups.remove(from);
        self.groups.insert(to, group);
    }

    /// Read the layout from the settings file. Names that no group has are passed over.
    pub(in crate::ui) fn load(file: &glib::KeyFile) -> Self {
        let groups = |(section, key)| -> Vec<_> {
            let names = file.string(section, key).unwrap_or_default();
            names.split(',').filter_map(Group::from_key).collect()
        };
        let hidden = groups(HIDDEN);
        let order = groups(ORDER).into_iter();
        Self {
            groups: order
                .map(|group| (group, !hidden.contains(&group)))
                .collect(),
        }
    }

    pub(in crate::ui) fn store(&self, file: &glib::KeyFile) {
        let names = |hidden_only: bool| {
            let groups = self.groups.iter();
            let groups = groups.filter(|(_, shown)| !(hidden_only && *shown));
            let names: Vec<_> = groups.map(|(group, _)| group.key()).collect();
            names.join(",")
        };
        file.set_string(ORDER.0, ORDER.1, &names(false));
        file.set_string(HIDDEN.0, HIDDEN.1, &names(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn libraries(ids: &[i64]) -> Vec<Library> {
        let library = |id: &i64| Library {
            id: LibraryId(*id),
            name: format!("Library {id}"),
        };
        ids.iter().map(library).collect()
    }

    fn names(layout: &Layout, libraries: &[Library]) -> String {
        let names = layout.groups.iter().map(|(group, shown)| {
            let name = group.name(libraries);
            if *shown {
                name.to_owned()
            } else {
                format!("({name})")
            }
        });
        names.collect::<Vec<_>>().join(", ")
    }

    const TAGS: &str = "Artist, Album artist, Album, Title, Genre, Release year, Recording year, \
                        Release type, Label, Favorite, Rating";

    #[test]
    fn without_settings_every_group_is_shown_in_the_default_order() {
        let libraries = libraries(&[1, 4]);
        assert_eq!(
            names(&Layout::default().complete(&libraries), &libraries),
            format!(
                "Entire collection, Library 1, Library 4, Videos, This device, Unavailable files, {TAGS}"
            ),
        );
    }

    #[test]
    fn the_settings_file_keeps_the_order_and_the_places_of_hidden_groups() {
        let libraries = libraries(&[1]);
        let mut layout = Layout::default().complete(&libraries);
        layout.move_group(5, 0);
        layout.set_shown(0, false);
        layout.set_shown(4, false);
        let expected = format!(
            "(Artist), Entire collection, Library 1, Videos, (This device), Unavailable files, {}",
            TAGS.strip_prefix("Artist, ").unwrap()
        );
        assert_eq!(names(&layout, &libraries), expected);

        let file = glib::KeyFile::new();
        layout.store(&file);
        let stored = file.to_data();
        let file = glib::KeyFile::new();
        file.load_from_data(&stored, glib::KeyFileFlags::NONE)
            .unwrap();
        let loaded = Layout::load(&file);
        assert_eq!(loaded, layout);
        assert_eq!(loaded.complete(&libraries), layout);
    }

    #[test]
    fn a_new_library_follows_the_one_before_it_and_one_that_is_gone_is_dropped() {
        let known = libraries(&[1, 2]);
        let mut layout = Layout::default().complete(&known);
        // Both libraries go to the end, with the second one above the first.
        layout.move_group(1, layout.groups.len() - 1);
        layout.move_group(1, layout.groups.len() - 2);
        let now = libraries(&[1, 3]);
        assert_eq!(
            names(&layout.complete(&now), &now),
            format!(
                "Entire collection, Videos, This device, Unavailable files, {TAGS}, Library 1, Library 3"
            ),
        );
    }

    #[test]
    fn unknown_and_repeated_names_are_passed_over() {
        let file = glib::KeyFile::new();
        let order = "genre,nonsense,library-x,genre,,all-files";
        file.set_string(ORDER.0, ORDER.1, order);
        file.set_string(HIDDEN.0, HIDDEN.1, "genre,unknown");
        let layout = Layout::load(&file).complete(&[]);
        assert_eq!(
            names(&layout, &[]),
            "(Genre), Release year, Recording year, Release type, Label, Favorite, Rating, \
             Entire collection, Videos, This device, Unavailable files, Artist, Album artist, Album, Title",
        );
    }

    /// Settings from before there were recording years and release types.
    #[test]
    fn a_stored_order_gets_new_groups_after_the_release_year() {
        let file = glib::KeyFile::new();
        let order = "release-year,label,artist,all-files,locations,unavailable-files,album-artist,\
                     album,title,genre";
        file.set_string(ORDER.0, ORDER.1, order);
        file.set_string(HIDDEN.0, HIDDEN.1, "release-year,title");
        assert_eq!(
            names(&Layout::load(&file).complete(&[]), &[]),
            "(Release year), Recording year, Release type, Label, Favorite, Rating, Artist, \
             Entire collection, Videos, This device, Unavailable files, Album artist, Album, (Title), Genre",
        );
    }

    #[test]
    fn all_files_or_a_library_stays_shown() {
        let libraries = libraries(&[1]);
        let mut layout = Layout::default().complete(&libraries);
        assert!(!layout.is_needed(0) && !layout.is_needed(1));
        layout.set_shown(0, false);
        assert!(layout.is_needed(1));
        layout.set_shown(1, false);
        assert!(layout.groups[1].1, "it cannot be hidden");
        assert!(
            !layout.is_needed(2),
            "This device does not lead to the library"
        );

        // The library is not there yet while the index opens.
        assert_eq!(layout.complete(&[]).shown().next(), Some(Group::AllFiles));
        assert_eq!(layout.complete(&libraries), layout);
    }
}

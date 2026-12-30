//! What searches look at, and the page about it.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use gtk::{glib, prelude::*};
use media_organizer::{
    library::Targets,
    tags::{Custom, Field},
    tr, tr_in,
};

use super::{
    Settings,
    dialog::{Category, Draft, Page, heading, note},
    flag,
};

/// Where the settings file has whether file names and folders are searched, which tags are, which
/// custom tags are not, and whether any other custom tag is.
const FILE_NAME: (&str, &str) = ("Search", "file-name");
const FOLDER: (&str, &str) = ("Search", "folder");
const TAGS: (&str, &str) = ("Search", "tags");
const LEFT_OUT: (&str, &str) = ("Search", "left-out");
const NEW_TAGS: (&str, &str) = ("Search", "new-tags");

/// The tags that are searched until the user chooses otherwise.
const COMMON: [Field; 4] = [
    Field::Title,
    Field::Artist,
    Field::AlbumArtist,
    Field::Album,
];

/// How many check buttons are beside each other.
const COLUMNS: usize = 3;

/// The choice of what searches look at.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::ui) struct Search {
    targets: Targets,
    /// The custom tags that the user has left out. One that is neither here nor among the targets
    /// was defined later.
    left_out: BTreeSet<Field>,
    /// Whether to search custom tags that were defined later.
    new_tags: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            targets: Targets {
                file_name: true,
                folder: true,
                fields: COMMON.into(),
            },
            left_out: BTreeSet::new(),
            new_tags: false,
        }
    }
}

impl Search {
    /// The choice with each of the custom tags settled, and without those that are gone.
    pub(super) fn complete(&self, custom: &Custom) -> Self {
        let mut search = self.clone();
        let known = |field: &Field| match field {
            Field::Custom(id) => custom.get(*id).is_some(),
            _ => true,
        };
        search.targets.fields.retain(known);
        search.left_out.retain(known);
        for tag in custom.iter().map(|tag| Field::Custom(tag.id)) {
            if self.new_tags && !search.left_out.contains(&tag) {
                search.targets.fields.insert(tag);
            } else if !search.targets.fields.contains(&tag) {
                search.left_out.insert(tag);
            }
        }
        search
    }

    pub(in crate::ui) fn searched(&self) -> impl Iterator<Item = Field> + '_ {
        self.targets.fields.iter().copied()
    }

    /// What searches look at, given the custom tags there are.
    pub(in crate::ui) fn targets(&self, custom: &Custom) -> Targets {
        let mut targets = self.complete(custom).targets;
        targets.fields.retain(|field| !custom.hidden(*field));
        targets
    }

    /// The names of what searches look at, in the order of the page.
    pub(in crate::ui) fn names(&self, custom: &Custom) -> Vec<String> {
        let targets = self.targets(custom);
        let files = [
            (targets.file_name, tr!("File name")),
            (targets.folder, tr!("Folder")),
        ];
        let files = files
            .into_iter()
            .filter_map(|(searched, name)| searched.then_some(name));
        let fields = custom.text_columns();
        let fields = fields.filter(|field| targets.fields.contains(field));
        let fields = fields.map(|field| custom.display_name(field));
        files.chain(fields).map(str::to_owned).collect()
    }

    pub(super) fn load(file: &glib::KeyFile) -> Self {
        let default = Self::default();
        let fields = |(section, key)| {
            let names = file.string(section, key).ok()?;
            Some(
                names
                    .split(',')
                    .filter_map(crate::ui::column_settings::saved_tag)
                    .collect(),
            )
        };
        Self {
            targets: Targets {
                file_name: flag(file, FILE_NAME).unwrap_or(default.targets.file_name),
                folder: flag(file, FOLDER).unwrap_or(default.targets.folder),
                fields: fields(TAGS).unwrap_or(default.targets.fields),
            },
            left_out: fields(LEFT_OUT).unwrap_or_default(),
            new_tags: flag(file, NEW_TAGS).unwrap_or(default.new_tags),
        }
    }

    pub(super) fn store(&self, file: &glib::KeyFile) {
        let flag = |(section, key), value| file.set_boolean(section, key, value);
        let fields = |(section, key), fields: &BTreeSet<Field>| {
            let names: Vec<_> = fields.iter().map(|field| field.key()).collect();
            file.set_string(section, key, &names.join(","));
        };
        flag(FILE_NAME, self.targets.file_name);
        flag(FOLDER, self.targets.folder);
        fields(TAGS, &self.targets.fields);
        fields(LEFT_OUT, &self.left_out);
        flag(NEW_TAGS, self.new_tags);
    }

    fn has(&self, target: Target) -> bool {
        match target {
            Target::FileName => self.targets.file_name,
            Target::Folder => self.targets.folder,
            Target::Tag(field) => self.targets.fields.contains(&field),
        }
    }

    fn set(&mut self, target: Target, searched: bool) {
        match target {
            Target::FileName => self.targets.file_name = searched,
            Target::Folder => self.targets.folder = searched,
            Target::Tag(field) => {
                if searched {
                    self.targets.fields.insert(field);
                    self.left_out.remove(&field);
                } else {
                    self.targets.fields.remove(&field);
                    if matches!(field, Field::Custom(_)) {
                        self.left_out.insert(field);
                    }
                }
            }
        }
    }
}

/// One thing that can be searched, with a check button of its own.
#[derive(Clone, Copy)]
enum Target {
    FileName,
    Folder,
    Tag(Field),
}

/// The check buttons of the page with what each is about.
type Checks = Rc<RefCell<Vec<(Target, gtk::CheckButton)>>>;

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&note(tr!(
        "A search finds the files that have each of its words in at least one of the places checked \
         here. It makes no difference which columns are shown."
    )));
    let files = [
        (Target::FileName, tr!("File name")),
        (Target::Folder, tr!("Folder")),
    ];
    let label = gtk::Label::with_mnemonic(tr!("Also search custom tags that are added _later"));
    let new_tags = gtk::CheckButton::builder().child(&label).build();
    let nothing = note(tr!("Nothing is checked, so a search finds no files."));

    let checks = Checks::default();
    content.append(&select_buttons(&checks));
    content.append(&nothing);
    let title = heading(tr!("Files"));
    content.append(&title);
    content.append(&check_grid(draft, &checks, &title, &files));
    let title = heading(tr!("Tags"));
    content.append(&title);
    content.append(&tags(draft, &checks, &title));
    content.append(&new_tags);
    new_tags.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |check| draft.change(|settings| settings.search.new_tags = check.is_active())
    ));

    let follow = glib::clone!(
        #[weak]
        nothing,
        move |settings: &Settings| {
            nothing.set_visible(settings.search.targets(&settings.tags) == Targets::default());
        }
    );
    draft.connect_changed(follow.clone());
    let show = glib::clone!(
        #[weak]
        draft,
        #[weak]
        new_tags,
        move || {
            let search = draft.read(|settings| settings.search.clone());
            for (target, check) in &*checks.borrow() {
                check.set_active(search.has(*target));
            }
            new_tags.set_active(search.new_tags);
            draft.read(&follow);
        }
    );
    Page {
        category: Category::Views,
        key: "search",
        name: tr_in!("settings", "Search"),
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.search = Search::default().complete(&settings.tags)),
    }
}

/// The buttons that check all or none of `checks`.
fn select_buttons(checks: &Checks) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for (label, searched) in [(tr!("_Select All"), true), (tr!("Select _None"), false)] {
        let button = gtk::Button::with_mnemonic(label);
        let checks = Rc::clone(checks);
        button.connect_clicked(move |_| {
            for (_, check) in &*checks.borrow() {
                check.set_active(searched);
            }
        });
        buttons.append(&button);
    }
    buttons
}

/// The check buttons of the tags below `title`. They follow the **Tags** page, which adds, renames
/// and removes custom ones and puts all of them in order.
fn tags(draft: &Rc<Draft>, checks: &Checks, title: &gtk::Label) -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let list = glib::clone!(
        #[weak]
        draft,
        #[strong]
        checks,
        #[weak]
        section,
        #[weak]
        title,
        move |custom: &Custom| {
            while let Some(child) = section.first_child() {
                section.remove(&child);
            }
            checks
                .borrow_mut()
                .retain(|(target, _)| !matches!(target, Target::Tag(_)));
            let tags: Vec<_> = custom
                .text_columns()
                .map(|tag| (Target::Tag(tag), custom.display_name(tag)))
                .collect();
            section.append(&check_grid(&draft, &checks, &title, &tags));
        }
    );
    let custom = draft.read(|settings| settings.tags.clone());
    list(&custom);
    let known = RefCell::new(custom);
    draft.connect_changed(move |settings| {
        if *known.borrow() != settings.tags {
            known.replace(settings.tags.clone());
            list(&settings.tags);
        }
    });
    section
}

/// Check buttons that choose whether `targets` are searched, which are added to `checks`.
fn check_grid(
    draft: &Rc<Draft>,
    checks: &Checks,
    title: &gtk::Label,
    targets: &[(Target, &str)],
) -> gtk::Grid {
    let grid = gtk::Grid::builder()
        .accessible_role(gtk::AccessibleRole::Group)
        .column_homogeneous(true)
        .column_spacing(12)
        .row_spacing(2)
        .build();
    grid.update_relation(&[gtk::accessible::Relation::LabelledBy(&[title.upcast_ref()])]);
    for (index, (target, name)) in targets.iter().enumerate() {
        let label = gtk::Label::builder()
            .label(*name)
            .tooltip_text(*name)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .xalign(0.0)
            .build();
        // It is as chosen from the start, as the draft cannot change while others follow it.
        let check = gtk::CheckButton::builder()
            .child(&label)
            .active(draft.read(|settings| settings.search.has(*target)))
            .build();
        // The draft holds the buttons, through what follows its changes.
        check.connect_toggled(glib::clone!(
            #[weak]
            draft,
            #[strong]
            target,
            move |check| draft.change(|settings| settings.search.set(target, check.is_active()))
        ));
        let place = |index| i32::try_from(index).expect("there are few tags");
        grid.attach(&check, place(index % COLUMNS), place(index / COLUMNS), 1, 1);
        checks.borrow_mut().push((*target, check));
    }
    // The columns are as wide as in a grid that fills them.
    for column in targets.len()..COLUMNS {
        let column = i32::try_from(column).expect("there are few columns");
        grid.attach(&gtk::Box::default(), column, 0, 1, 1);
    }
    grid
}

#[cfg(test)]
mod tests {
    use media_organizer::tags::{CustomId, CustomTag};

    use super::*;

    fn custom(ids: &[u32]) -> Custom {
        let tag = |id: &u32| CustomTag::named(CustomId(*id), &format!("Tag {id}"));
        ids.iter().map(tag).collect()
    }

    const fn tag(id: u32) -> Field {
        Field::Custom(CustomId(id))
    }

    #[test]
    fn a_search_starts_with_names_folders_and_the_common_tags() {
        let targets = Search::default().targets(&custom(&[1]));
        assert!(targets.file_name && targets.folder);
        assert_eq!(targets.fields, COMMON.into());
        assert_eq!(Search::load(&glib::KeyFile::new()), Search::default());
    }

    #[test]
    fn custom_tags_defined_later_are_searched_if_asked_for() {
        // The user has chosen about the first two.
        let mut search = Search::default().complete(&custom(&[1, 2]));
        search.set(Target::Tag(tag(2)), true);
        let searched = |search: &Search, ids: &[u32]| -> Vec<_> {
            let fields = search.targets(&custom(ids)).fields.into_iter();
            fields.filter(|field| !COMMON.contains(field)).collect()
        };
        assert_eq!(searched(&search, &[1, 2, 3]), [tag(2)]);
        search.new_tags = true;
        assert_eq!(searched(&search, &[1, 2, 3]), [tag(2), tag(3)]);
        assert_eq!(searched(&search, &[1]), []);

        // Once settled, the choice about a tag stays.
        let mut search = search.complete(&custom(&[1, 2, 3]));
        search.new_tags = false;
        assert_eq!(searched(&search, &[1, 2, 3, 4]), [tag(2), tag(3)]);
        search.set(Target::Tag(tag(2)), false);
        search.new_tags = true;
        assert_eq!(searched(&search, &[1, 2, 3, 4]), [tag(3), tag(4)]);
    }

    #[test]
    fn the_settings_file_keeps_the_choice() {
        let mut search = Search::default().complete(&custom(&[1, 2]));
        search.set(Target::Folder, false);
        search.set(Target::Tag(Field::Genre), true);
        search.set(Target::Tag(tag(2)), true);
        search.new_tags = true;
        let file = glib::KeyFile::new();
        search.store(&file);
        assert_eq!(Search::load(&file), search);

        for target in [
            Target::FileName,
            Target::Tag(tag(2)),
            Target::Tag(Field::Genre),
        ]
        .into_iter()
        .chain(COMMON.map(Target::Tag))
        {
            search.set(target, false);
        }
        search.store(&file);
        let loaded = Search::load(&file);
        assert_eq!(loaded, search, "nothing is not the default");
        assert_eq!(loaded.targets, Targets::default());

        file.set_string(TAGS.0, TAGS.1, "nonsense,,genre,custom-x");
        assert_eq!(Search::load(&file).targets.fields, [Field::Genre].into());
    }
}

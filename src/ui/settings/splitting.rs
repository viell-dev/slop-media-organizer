//! The page about how the tag editor splits a text into names or values.

mod joiners;
mod names;
mod separators;

use std::rc::Rc;

use gtk::{glib, prelude::*};
use media_organizer::{
    folder::splitting::{Joiner, Rules, WholeNames},
    tr,
};

use self::{joiners::Joiners, names::Names, separators::Fields};
use super::{
    Settings,
    dialog::{Category, Draft, Page, heading, note},
    flag, lists,
};
use crate::ui::key_file;

/// The parts of the settings file with these rules. Until 0.1.0-beta.3, artists and the other tags had
/// a page and names of their own.
const GROUP: &str = "Multiple Artists";
const VALUES: &str = "Multiple Values";
const REPLACE: &str = "replace-joiners";
/// Where it has the joiners that differ from those of the app: for each its text, replacement and
/// whether it is in sort orders, one after the other.
const JOINERS: &str = "joiners";
/// Where it has those of the app that the user has removed.
const WITHOUT_JOINERS: &str = "removed-joiners";
/// Where it has the names that the user has added to those that stay whole.
const NAMES: &str = "never-split";
/// Where it has those of the app that the user has removed.
const WITHOUT_NAMES: &str = "removed-never-split";
const YES: &str = "yes";
const NO: &str = "no";

pub(super) fn load(file: &glib::KeyFile) -> Rules {
    let texts = |key| key_file::texts(file, GROUP, key).unwrap_or_default();
    let names = |key| {
        let groups = [GROUP, VALUES].into_iter();
        let names = groups.filter_map(|group| key_file::texts(file, group, key));
        names.flatten().collect::<Vec<_>>()
    };
    let mut rules = Rules::default();
    for text in texts(WITHOUT_JOINERS) {
        rules.joiners.retain(|joiner| !joiner.is_like(&text));
    }
    for [text, replacement, in_sort_orders] in texts(JOINERS).as_chunks().0 {
        let changed = Joiner {
            text: text.clone(),
            replacement: replacement.clone(),
            in_sort_orders: in_sort_orders != NO,
        };
        let mut joiners = rules.joiners.iter_mut();
        match joiners.find(|joiner| joiner.is_like(text)) {
            Some(joiner) => *joiner = changed,
            None => rules.joiners.push(changed),
        }
    }
    rules.replace = flag(file, (GROUP, REPLACE)).unwrap_or(rules.replace);
    rules.separators = separators::load(file);
    rules.whole = WholeNames::new(&names(NAMES), &names(WITHOUT_NAMES));
    rules
}

pub(super) fn store(rules: &Rules, file: &glib::KeyFile) {
    let usual = Rules::default().joiners;
    let changed = rules.joiners.iter();
    let changed = changed.filter(|joiner| !usual.contains(joiner));
    let changed = changed.flat_map(|joiner| {
        let in_sort_orders = if joiner.in_sort_orders { YES } else { NO };
        [&*joiner.text, &joiner.replacement, in_sort_orders]
    });
    let set = |key, texts: &mut dyn Iterator<Item = &str>| {
        key_file::set_texts(file, GROUP, key, texts);
    };
    set(JOINERS, &mut { changed });
    let removed = usual.iter().map(|joiner| &*joiner.text);
    let there = |text: &&str| rules.joiners.iter().any(|joiner| joiner.is_like(text));
    set(WITHOUT_JOINERS, &mut removed.filter(|text| !there(text)));
    file.set_boolean(GROUP, REPLACE, rules.replace);
    separators::store(&rules.separators, file);
    // In both parts, so that a name that goes from the list is in neither.
    for group in [GROUP, VALUES] {
        key_file::set_texts(file, group, NAMES, rules.whole.added());
        key_file::set_texts(file, group, WITHOUT_NAMES, rules.whole.removed());
    }
}

/// The rules without joiners that have no text or the same one as another.
pub(super) fn tidy(rules: &Rules) -> Rules {
    let mut tidy = rules.clone();
    tidy.joiners.clear();
    for joiner in &rules.joiners {
        let known = tidy.joiners.iter().any(|other| other.is_like(&joiner.text));
        if !known && !joiner.text.is_empty() {
            tidy.joiners.push(joiner.clone());
        }
    }
    tidy
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let section = |text| {
        let title = heading(text);
        title.set_margin_top(if content.first_child().is_some() {
            6
        } else {
            0
        });
        content.append(&title);
        title
    };
    // Translators: The texts between two artists, such as feat. and &.
    let title = section(tr!("Joiners of artists"));
    content.append(&note(tr!(
        // Translators: Split Cell and Split Selected Cells are commands.
        "In the tag editor, Split Cell and Split Selected Cells split the artists of a song, such as \
         A feat. B, where one of these texts is between two names. Their letter case does not \
         matter, but their spaces do, which are shown as ␣. Of two that fit, the longer one counts. \
         Sort orders are only split where the artists are."
    )));
    let joiners = Joiners::new(draft, &title);
    content.append(&joiners.table());
    content.append(&lists::buttons(
        &joiners,
        [
            tr!("Add a joiner to the end of the list"),
            tr!("Remove the selected joiner"),
        ],
        Joiners::add,
        Joiners::remove,
    ));
    content.append(&joiners.fields);
    let about = note(tr!(
        "A split then writes the replacements into the tag. Otherwise the tag keeps its text. The \
         dialog that splits a single tag can choose differently."
    ));
    let label = tr!("Replace _joiners when splitting");
    let replace = crate::ui::dialog::option(&content, label, &about);
    replace.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |replace| draft.change(|settings| settings.splitting.replace = replace.is_active())
    ));

    section(tr!("Separators of other tags"));
    content.append(&note(tr!(
        "The same commands split a genre such as Rock/Pop at any of these characters, and other tags \
         that can have several values. Spaces around them are left out, and the tag editor shows \
         Rock; Pop."
    )));
    let separators = Fields::new(draft, &content);

    let title = section(tr!("Never split"));
    content.append(&note(tr!(
        "These names stay whole in every tag, also where they are in a longer text. Many come with \
         the app. One that you remove does not come back with an update."
    )));
    let names = Names::new(draft, &title, &content);

    let show = glib::clone!(
        #[weak]
        draft,
        move || {
            joiners.fill(0);
            separators.fill(&draft);
            names.fill();
            replace.set_active(draft.read(|settings| settings.splitting.replace));
        }
    );
    Page {
        category: Category::Tagging,
        key: "splitting",
        // Translators: The page of the settings about how a text becomes several names or values.
        name: tr!("Splitting"),
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.splitting = Settings::default().splitting),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_both_former_pages_are_kept_and_can_be_removed() {
        let file = glib::KeyFile::new();
        let set = |group, key, name| key_file::set_texts(&file, group, key, [name].into_iter());
        set(GROUP, NAMES, "Paper & Glass");
        set(VALUES, NAMES, "Folk/Rock");
        set(GROUP, WITHOUT_NAMES, "Simon & Garfunkel");
        set(VALUES, WITHOUT_NAMES, "AC/DC");
        let mut rules = load(&file);
        let whole = |rules: &Rules| {
            let names = ["paper & glass", "folk/rock", "simon & garfunkel", "ac/dc"];
            names.map(|name| rules.whole.contains(name))
        };
        assert_eq!(whole(&rules), [true, true, false, false]);
        rules.whole.remove("Folk/Rock");
        rules.whole.insert("AC/DC");
        store(&rules, &file);
        assert_eq!(whole(&load(&file)), [true, false, false, true]);
        assert_eq!(load(&file), rules);
    }

    #[test]
    fn separators_round_trip() {
        let file = glib::KeyFile::new();
        let mut rules = load(&file);
        assert_eq!(rules, Rules::default());
        rules.separators.characters = ";,·".into();
        rules.separators.lines = false;
        rules.separators.nul = false;
        store(&rules, &file);
        assert_eq!(load(&file), rules);
    }
}

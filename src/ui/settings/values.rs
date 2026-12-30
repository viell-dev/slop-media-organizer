//! Settings for splitting tags into independent values.

use std::rc::Rc;

use gtk::{glib, prelude::*};
use media_organizer::{folder::values::Rules, tr};

use super::{
    artists::{For, Names},
    dialog::{Category, Draft, Page, heading, note},
    flag,
};
use crate::ui::key_file;

const GROUP: &str = "Multiple Values";

pub(super) fn load(file: &glib::KeyFile) -> Rules {
    let mut rules = Rules::default();
    if let Ok(text) = file.string(GROUP, "separators") {
        rules.separators = text.into();
    }
    rules.lines = flag(file, (GROUP, "lines")).unwrap_or(rules.lines);
    rules.nul = flag(file, (GROUP, "nul")).unwrap_or(rules.nul);
    for name in key_file::texts(file, GROUP, "never-split").unwrap_or_default() {
        rules.whole.insert(&name);
    }
    for name in key_file::texts(file, GROUP, "removed-never-split").unwrap_or_default() {
        rules.whole.remove(&name);
    }
    rules
}

pub(super) fn store(rules: &Rules, file: &glib::KeyFile) {
    file.set_string(GROUP, "separators", &rules.separators);
    file.set_boolean(GROUP, "lines", rules.lines);
    file.set_boolean(GROUP, "nul", rules.nul);
    key_file::set_texts(file, GROUP, "never-split", rules.whole.added());
    key_file::set_texts(file, GROUP, "removed-never-split", rules.whole.removed());
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&heading(tr!("Separators")));
    content.append(&note(tr!(
        // Translators: Split Cell and Split Multiple Values are commands. Multiple Artists is a
        // page of the settings.
        "Split Cell and Split Multiple Values in the tag editor divide a text such as Rock/Pop at \
         any of these characters. Spaces around them are left out. Artists have settings of their \
         own under Multiple Artists."
    )));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let label = gtk::Label::with_mnemonic(tr!("Separate at each _character"));
    let separators = gtk::Entry::builder().hexpand(true).build();
    label.set_mnemonic_widget(Some(&separators));
    row.append(&label);
    row.append(&separators);
    content.append(&row);
    let lines = gtk::CheckButton::with_mnemonic(tr!("Split at _line breaks"));
    let nul = gtk::CheckButton::with_mnemonic(tr!("Split at _NUL characters (shown as ␀)"));
    content.append(&lines);
    content.append(&nul);
    separators.connect_changed(glib::clone!(
        #[strong]
        draft,
        move |entry| draft.change(|s| s.values.separators = entry.text().into())
    ));
    lines.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |check| draft.change(|s| s.values.lines = check.is_active())
    ));
    nul.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |check| draft.change(|s| s.values.nul = check.is_active())
    ));
    let title = heading(tr!("Never split"));
    title.set_margin_top(6);
    content.append(&title);
    content.append(&note(tr!(
        "Keep these names whole, even among other values. Uppercase and lowercase count as the \
         same."
    )));
    let names = Names::new(draft, &title, &content, For::Values);
    let show = glib::clone!(
        #[weak]
        draft,
        move || {
            let rules = draft.read(|settings| settings.values.clone());
            separators.set_text(&rules.separators);
            lines.set_active(rules.lines);
            nul.set_active(rules.nul);
            names.fill();
        }
    );
    Page {
        category: Category::Tagging,
        key: "values",
        name: tr!("Multiple Values"),
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.values = Rules::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_and_protected_names_round_trip_independently_of_artists() {
        let file = glib::KeyFile::new();
        let mut rules = load(&file);
        assert_eq!(rules, Rules::default());
        rules.separators = ";,·".into();
        rules.lines = false;
        rules.nul = false;
        rules.whole.remove("ac/dc");
        rules.whole.insert("One;Two");
        store(&rules, &file);
        assert_eq!(load(&file), rules);
        assert_eq!(
            super::super::artists::load(&file),
            super::super::Rules::default()
        );
    }
}

//! The page about how tags are read from file names.

use std::{cell::Cell, rc::Rc};

use gtk::{
    accessible::{Property, Relation},
    glib,
    prelude::*,
};
use media_organizer::{
    folder::names::{Action, Options, Rule, visible},
    tr, tr_mark, translation,
};

use super::{
    Settings,
    dialog::{Category, Draft, Page, heading, note},
    lists,
};
use crate::ui::{check_list, key_file, remove_rows, reorder::Reorder};

/// The part of the settings file with how names are read.
const GROUP: &str = "File Names";
/// Where it has the rules: for each its state, action, text and replacement, one after the other.
const RULES: &str = "rules";
const ON: &str = "on";
const OFF: &str = "off";

/// What a rule can do, with the names in the settings file and on the page.
const ACTIONS: [(Action, &str, &str); 4] = [
    (Action::Replace, "replace", tr_mark!("Replace text")),
    (Action::Remove, "remove", tr_mark!("Remove text")),
    // Translators: Remove a text only if a file name starts with it.
    (Action::StripStart, "strip-prefix", tr_mark!("Strip prefix")),
    // Translators: Remove a text only if a file name ends with it.
    (Action::StripEnd, "strip-suffix", tr_mark!("Strip suffix")),
];

/// One of the other choices.
struct Choice {
    key: &'static str,
    name: &'static str,
    about: &'static str,
    of: fn(&mut Options) -> &mut bool,
}

const CHOICES: [Choice; 3] = [
    Choice {
        key: "cleanup",
        name: tr_mark!("Apply _cleanup rules"),
        about: tr_mark!("The rules above tidy names up before the pattern reads them."),
        of: |options| &mut options.cleanup,
    },
    Choice {
        key: "parent-folders",
        name: tr_mark!("Include parent _folders"),
        about: tr_mark!(
            // Translators: Leave the words between % signs as they are.
            "A pattern can start with the folders of a file, as in %album%/%track% - %title%."
        ),
        of: |options| &mut options.folders,
    },
    Choice {
        key: "overwrite",
        name: tr_mark!("_Overwrite existing values"),
        about: tr_mark!(
            "Otherwise only empty cells get a value, and not the ones you have cleared."
        ),
        of: |options| &mut options.overwrite,
    },
];

/// The height of the list, which leaves room for what comes below it.
const LIST_HEIGHT: i32 = 130;

pub(super) fn load(file: &glib::KeyFile) -> Options {
    let mut options = Options::default();
    for choice in &CHOICES {
        if let Ok(on) = file.boolean(GROUP, choice.key) {
            *(choice.of)(&mut options) = on;
        }
    }
    if let Some(texts) = key_file::texts(file, GROUP, RULES) {
        options.rules = texts.as_chunks().0.iter().filter_map(rule).collect();
    }
    options
}

/// The rule of four texts. One that a later version added is passed over.
fn rule([state, action, text, replacement]: &[String; 4]) -> Option<Rule> {
    let action = ACTIONS.into_iter().find(|(_, key, _)| key == action);
    action.map(|(action, ..)| Rule {
        enabled: state != OFF,
        action,
        text: text.clone(),
        replacement: replacement.clone(),
    })
}

pub(super) fn store(options: &Options, file: &glib::KeyFile) {
    let mut options = options.clone();
    for choice in &CHOICES {
        file.set_boolean(GROUP, choice.key, *(choice.of)(&mut options));
    }
    let texts = options.rules.iter().flat_map(|rule| {
        let (_, action, _) = ACTIONS[position(rule.action)];
        let state = if rule.enabled { ON } else { OFF };
        [state, action, &rule.text, &rule.replacement]
    });
    key_file::set_texts(file, GROUP, RULES, texts);
}

fn position(action: Action) -> usize {
    let mut actions = ACTIONS.iter();
    let found = actions.position(|(other, ..)| *other == action);
    found.expect("every action is there")
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = heading(tr!("Cleanup rules"));
    content.append(&title);
    content.append(&note(tr!(
        // Translators: Tags from File Name is a command.
        "Tags from File Name in the tag editor changes a name by the rules with a check mark, in \
         this order, before it looks for tags in it. The files keep their names."
    )));
    let rules = Rules::new(draft, &title);
    content.append(&lists::frame(&rules.list, LIST_HEIGHT));
    content.append(&rules.buttons());
    content.append(&rules.fields);

    let title = heading(tr!("Defaults"));
    title.set_margin_top(6);
    content.append(&title);
    content.append(&note(tr!(
        // Translators: Tags from File Name is a command. "These" are the choices below.
        "Tags from File Name starts with these. You can change them there for one run."
    )));
    let checks = CHOICES.map(|choice| {
        let about = note(translation::find(choice.about));
        let name = translation::find(choice.name);
        let check = crate::ui::dialog::option(&content, name, &about);
        check.connect_toggled(glib::clone!(
            #[strong]
            draft,
            move |check| {
                draft.change(|settings| *(choice.of)(&mut settings.names) = check.is_active());
            }
        ));
        (check, choice.of)
    });
    let show = glib::clone!(
        #[weak]
        draft,
        move || {
            rules.fill(0);
            let mut options = draft.read(|settings| settings.names.clone());
            for (check, of) in &checks {
                check.set_active(*of(&mut options));
            }
        }
    );
    Page {
        category: Category::Tagging,
        key: "file-names",
        name: tr!("File Names"),
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.names = Settings::default().names),
    }
}

/// The list of rules, and the fields below it for the selected one.
struct Rules {
    draft: Rc<Draft>,
    list: gtk::ListBox,
    fields: gtk::Grid,
    action: gtk::DropDown,
    text: gtk::Entry,
    replacement: (gtk::Label, gtk::Entry),
    /// Whether the fields are being filled, which is no edit.
    filling: Cell<bool>,
}

impl Rules {
    fn new(draft: &Rc<Draft>, title: &gtk::Label) -> Rc<Self> {
        let list = check_list::new();
        list.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        list.set_placeholder(Some(&note(tr!("No rules"))));
        let fields = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let actions = ACTIONS.map(|(.., name)| translation::find(name));
        let action = gtk::DropDown::from_strings(&actions);
        // A field with only spaces looks empty, so the label after it says what it has.
        let entry = |row| {
            let entry = gtk::Entry::builder().hexpand(true).build();
            let shown = gtk::Label::builder()
                .width_chars(12)
                .max_width_chars(12)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build();
            entry
                .bind_property("text", &shown, "label")
                .transform_to(|_, text: &str| Some(visible(text)))
                .sync_create()
                .build();
            entry
                .bind_property("visible", &shown, "visible")
                .sync_create()
                .build();
            entry.update_relation(&[Relation::DescribedBy(&[shown.upcast_ref()])]);
            fields.attach(&shown, 2, row, 1, 1);
            entry
        };
        let (text, replacement) = (entry(1), entry(2));
        lists::field(&fields, 0, tr!("A_ction"), &action);
        lists::field(&fields, 1, tr!("_Text"), &text);
        let replacement = (
            lists::field(&fields, 2, tr!("Replace _with"), &replacement),
            replacement,
        );
        let rules = Rc::new(Self {
            draft: Rc::clone(draft),
            list,
            fields,
            action,
            text,
            replacement,
            filling: Cell::new(false),
        });
        rules.list.connect_row_selected(glib::clone!(
            #[weak]
            rules,
            move |_, row| rules.show_fields(row)
        ));
        rules.action.connect_selected_notify(glib::clone!(
            #[weak]
            rules,
            move |_| rules.edited()
        ));
        for entry in [&rules.text, &rules.replacement.1] {
            entry.connect_changed(glib::clone!(
                #[weak]
                rules,
                move |_| rules.edited()
            ));
        }
        rules
    }

    /// The buttons that add, remove and move rules.
    fn buttons(self: &Rc<Self>) -> gtk::Box {
        let tips = [
            tr!("Add a rule to the end of the list"),
            tr!("Remove the selected rule"),
        ];
        let row = lists::buttons(self, tips, Self::add, Self::remove);
        let reorder = Reorder::new(
            &self.list,
            glib::clone!(
                #[strong(rename_to = draft)]
                self.draft,
                move |from, to| {
                    draft.change(|settings| {
                        let rule = settings.names.rules.remove(from);
                        settings.names.rules.insert(to, rule);
                    });
                }
            ),
        );
        self.list.add_controller(reorder.keys());
        reorder.add_buttons(
            &row,
            tr!("Move the selected rule up (Alt+Up)"),
            tr!("Move the selected rule down (Alt+Down)"),
        );
        row
    }

    /// List the rules, replacing any rows, and select one.
    fn fill(self: &Rc<Self>, selected: usize) {
        remove_rows(&self.list);
        let rules = self.draft.read(|settings| settings.names.rules.clone());
        for rule in &rules {
            self.list.append(&self.row(rule));
        }
        let row = lists::select(&self.list, selected, rules.len());
        self.show_fields(row.as_ref());
    }

    fn row(self: &Rc<Self>, rule: &Rule) -> gtk::ListBoxRow {
        let label = gtk::Label::new(None);
        let (content, check) = check_list::content(&label, rule.enabled);
        let row = gtk::ListBoxRow::builder().child(&content).build();
        describe(&row, rule);
        check.connect_toggled(glib::clone!(
            #[weak(rename_to = rules)]
            self,
            #[weak]
            row,
            move |check| rules.change(&row, |rule| rule.enabled = check.is_active())
        ));
        row
    }

    /// Change the rule of a row.
    fn change(&self, row: &gtk::ListBoxRow, change: impl FnOnce(&mut Rule)) {
        let Ok(index) = usize::try_from(row.index()) else {
            return;
        };
        self.draft.change(|settings| {
            if let Some(rule) = settings.names.rules.get_mut(index) {
                change(rule);
                describe(row, rule);
            }
        });
    }

    /// The rule of a row.
    fn rule(&self, row: &gtk::ListBoxRow) -> Option<Rule> {
        let index = usize::try_from(row.index()).ok()?;
        self.draft
            .read(|settings| settings.names.rules.get(index).cloned())
    }

    fn show_fields(&self, row: Option<&gtk::ListBoxRow>) {
        let rule = row.and_then(|row| self.rule(row));
        self.fields.set_sensitive(rule.is_some());
        let rule = rule.unwrap_or_else(blank_rule);
        self.filling.set(true);
        let action = u32::try_from(position(rule.action)).expect("there are few");
        self.action.set_selected(action);
        self.text.set_text(&rule.text);
        self.replacement.1.set_text(&rule.replacement);
        self.show_replacement(rule.action);
        self.filling.set(false);
    }

    fn show_replacement(&self, action: Action) {
        let (label, entry) = &self.replacement;
        label.set_visible(action == Action::Replace);
        entry.set_visible(action == Action::Replace);
    }

    /// Take what is in the fields.
    fn edited(&self) {
        let Some(row) = self.list.selected_row().filter(|_| !self.filling.get()) else {
            return;
        };
        self.change(&row, |rule| {
            if let Some((action, ..)) = ACTIONS.get(self.action.selected() as usize) {
                rule.action = *action;
            }
            rule.text = self.text.text().into();
            rule.replacement = self.replacement.1.text().into();
            self.show_replacement(rule.action);
        });
    }

    fn add(self: &Rc<Self>) {
        let rule = blank_rule();
        self.draft
            .change(|settings| settings.names.rules.push(rule));
        self.fill(usize::MAX);
        self.text.grab_focus();
    }

    fn remove(self: &Rc<Self>) {
        let Some(row) = self.list.selected_row() else {
            return;
        };
        let index = usize::try_from(row.index()).expect("the row is in the list");
        self.draft.change(|settings| {
            settings.names.rules.remove(index);
        });
        self.fill(index);
    }
}

fn blank_rule() -> Rule {
    Rule {
        enabled: true,
        action: Action::Replace,
        text: String::new(),
        replacement: String::new(),
    }
}

/// Say in a row what its rule does.
fn describe(row: &gtk::ListBoxRow, rule: &Rule) {
    let text = rule.to_string();
    if let Some(label) = check_list::label_of(row) {
        label.set_text(&text);
    }
    row.update_property(&[Property::Label(&text)]);
}

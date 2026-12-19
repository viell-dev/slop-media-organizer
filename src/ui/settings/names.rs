//! The page about how tags are read from file names.

use std::{cell::Cell, rc::Rc};

use gtk::{
    accessible::{Property, Relation},
    glib,
    prelude::*,
};
use slop_media_organizer::folder::names::{Action, Options, Rule, visible};

use super::{
    Settings,
    dialog::{Draft, Page, heading, note},
};
use crate::ui::reorder::Reorder;

/// The part of the settings file with how names are read.
const GROUP: &str = "File Names";
/// Where it has the rules: for each its state, action, text and replacement, one after the other.
const RULES: &str = "rules";
const ON: &str = "on";
const OFF: &str = "off";

/// What a rule can do, with the names in the settings file and on the page.
const ACTIONS: [(Action, &str, &str); 4] = [
    (Action::Replace, "replace", "Replace text"),
    (Action::Remove, "remove", "Remove text"),
    (Action::StripStart, "strip-prefix", "Strip prefix"),
    (Action::StripEnd, "strip-suffix", "Strip suffix"),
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
        name: "Apply _cleanup rules",
        about: "The rules above tidy names up before the pattern reads them.",
        of: |options| &mut options.cleanup,
    },
    Choice {
        key: "parent-folders",
        name: "Include parent _folders",
        about: "A pattern can start with the folders of a file, as in %album%/%track% - %title%.",
        of: |options| &mut options.folders,
    },
    Choice {
        key: "overwrite",
        name: "_Overwrite existing values",
        about: "Otherwise only empty cells get a value, and not the ones you have cleared.",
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
    if let Ok(texts) = file.string_list(GROUP, RULES) {
        let texts: Vec<_> = texts.iter().map(ToString::to_string).collect();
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
    let list: String = texts.map(|text| escaped(text) + ";").collect();
    file.set_value(GROUP, RULES, &list);
}

/// A text as it is written in a list of a settings file.
fn escaped(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            ';' => escaped.push_str("\\;"),
            ' ' => escaped.push_str("\\s"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn position(action: Action) -> usize {
    let mut actions = ACTIONS.iter();
    let found = actions.position(|(other, ..)| *other == action);
    found.expect("every action is there")
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = heading("Cleanup rules");
    content.append(&title);
    content.append(&note(
        "Tags from File Name in the tag editor changes a name by the rules with a check mark, in \
         this order, before it looks for tags in it. The files keep their names.",
    ));
    let rules = Rules::new(draft, &title);
    content.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .height_request(LIST_HEIGHT)
            .has_frame(true)
            .child(&rules.list)
            .build(),
    );
    content.append(&rules.buttons());
    content.append(&rules.fields);

    let title = heading("Defaults");
    title.set_margin_top(6);
    content.append(&title);
    content.append(&note(
        "Tags from File Name starts with these. You can change them there for one run.",
    ));
    let checks = CHOICES.map(|choice| {
        let check = gtk::CheckButton::with_mnemonic(choice.name);
        let about = note(choice.about);
        about.set_margin_start(24);
        check.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
        check.connect_toggled(glib::clone!(
            #[strong]
            draft,
            move |check| {
                draft.change(|settings| *(choice.of)(&mut settings.names) = check.is_active());
            }
        ));
        let option = gtk::Box::new(gtk::Orientation::Vertical, 2);
        option.append(&check);
        option.append(&about);
        content.append(&option);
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
        category: "Tagging",
        name: "File Names",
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
        let list = gtk::ListBox::builder()
            // A click selects a row. Its check button, Enter and Space turn the rule on or off.
            .activate_on_single_click(false)
            .build();
        list.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        list.set_placeholder(Some(&note("No rules")));
        list.connect_row_activated(|_, row| {
            if let Some((check, _)) = parts(row) {
                check.set_active(!check.is_active());
            }
        });
        let fields = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let action = gtk::DropDown::from_strings(&ACTIONS.map(|(.., name)| name));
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
        let label = |row, name, field: &gtk::Widget| {
            let label = gtk::Label::builder()
                .label(name)
                .use_underline(true)
                .mnemonic_widget(field)
                .xalign(0.0)
                .build();
            fields.attach(&label, 0, row, 1, 1);
            fields.attach(field, 1, row, 1, 1);
            label
        };
        let (text, replacement) = (entry(1), entry(2));
        label(0, "A_ction", action.upcast_ref());
        label(1, "_Text", text.upcast_ref());
        let replacement = (
            label(2, "Replace _with", replacement.upcast_ref()),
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
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let button = |label, tooltip| {
            let button = gtk::Button::builder()
                .label(label)
                .tooltip_text(tooltip)
                .build();
            row.append(&button);
            button
        };
        button("Add", "Add a rule to the end of the list").connect_clicked(glib::clone!(
            #[weak(rename_to = rules)]
            self,
            move |_| rules.add()
        ));
        let remove = button("Remove", "Remove the selected rule");
        remove.connect_clicked(glib::clone!(
            #[weak(rename_to = rules)]
            self,
            move |_| rules.remove()
        ));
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
            "Move the selected rule up (Alt+Up)",
            "Move the selected rule down (Alt+Down)",
        );
        row
    }

    /// List the rules, replacing any rows, and select one.
    fn fill(self: &Rc<Self>, selected: usize) {
        self.list.remove_all();
        let rules = self.draft.read(|settings| settings.names.rules.clone());
        for rule in &rules {
            self.list.append(&self.row(rule));
        }
        let last = rules.len().checked_sub(1);
        let selected = last.and_then(|last| i32::try_from(selected.min(last)).ok());
        let row = selected.and_then(|index| self.list.row_at_index(index));
        self.list.select_row(row.as_ref());
        self.show_fields(row.as_ref());
    }

    fn row(self: &Rc<Self>, rule: &Rule) -> gtk::ListBoxRow {
        let check = gtk::CheckButton::builder()
            .active(rule.enabled)
            // The row has the focus and passes activation on.
            .focusable(false)
            .build();
        let label = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        check.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        content.append(&check);
        content.append(&label);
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
        let rule = rule.unwrap_or(Rule {
            enabled: true,
            action: Action::Replace,
            text: String::new(),
            replacement: String::new(),
        });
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
        let rule = Rule {
            enabled: true,
            action: Action::Replace,
            text: String::new(),
            replacement: String::new(),
        };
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

/// Say in a row what its rule does.
fn describe(row: &gtk::ListBoxRow, rule: &Rule) {
    let text = rule.to_string();
    if let Some((_, label)) = parts(row) {
        label.set_text(&text);
    }
    row.update_property(&[Property::Label(&text)]);
}

fn parts(row: &gtk::ListBoxRow) -> Option<(gtk::CheckButton, gtk::Label)> {
    let check = row.child()?.first_child()?;
    let label = check.next_sibling()?;
    Some((check.downcast().ok()?, label.downcast().ok()?))
}

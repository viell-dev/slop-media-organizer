//! The window for one part of a name: a text, or a tag with the way it is written.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{
    accessible::{Property, Relation},
    glib,
    prelude::*,
};
use media_organizer::{
    rename::{Case, Condition, Content, Kind, Missing, Part, Test, Value, When, Written},
    tags::Field,
    tr, tr_in, tr_mark, tr_mark_in,
    translation::{find, find_in},
};

use super::picker::{Offer, Picker};
use crate::ui::{dialog, icons::Icon, settings::note, show_hand, spaces};

const CASES: [(Case, &str); 5] = [
    (Case::Same, tr_mark!("As in the tag")),
    (Case::Sentence, tr_mark!("Sentence case")),
    (Case::Title, tr_mark!("Title Case")),
    (Case::Upper, tr_mark!("UPPERCASE")),
    (Case::Lower, tr_mark!("lowercase")),
];

/// What a part can depend on.
const TESTS: [&str; 7] = [
    // Translators: A condition, after the name of a tag.
    tr_mark_in!("condition", "is there"),
    // Translators: A condition, after the name of a tag.
    tr_mark_in!("condition", "is missing"),
    // Translators: Between a tag and a text that it is compared with.
    tr_mark_in!("condition", "is"),
    // Translators: Between a tag and a text that it is compared with.
    tr_mark_in!("condition", "is not"),
    // Translators: Between a tag and a number: “Total discs is more than 1”.
    tr_mark_in!("condition", "is more than"),
    // Translators: Between two tags.
    tr_mark_in!("condition", "is the same as"),
    // Translators: Between two tags.
    tr_mark_in!("condition", "is not the same as"),
];

/// How several conditions go together.
const TOGETHER: [&str; 2] = [
    // Translators: Between two conditions.
    tr_mark_in!("condition", "and"),
    // Translators: Between two conditions.
    tr_mark_in!("condition", "or"),
];

/// Those of the tests that compare with a text. The ones after them compare with another tag.
const WITH_TEXT: std::ops::Range<usize> = 2..5;

/// The width of a field for a few characters.
const SHORT: i32 = 6;

/// The part as the window has it. What is not chosen now is kept until the window closes.
#[derive(Clone)]
struct Draft {
    text: String,
    written: Written,
    /// What is written in place of a missing tag, and the tag that is.
    missing: String,
    other: Value,
    /// Whether the part depends on the conditions, of which there is one at least.
    only: bool,
    conditions: Vec<Asked>,
    /// Whether one of the conditions is enough.
    any: bool,
    /// Whether this is a text.
    is_text: bool,
}

/// A condition as the window has it.
#[derive(Clone)]
struct Asked {
    value: Value,
    test: usize,
    /// What the test compares with.
    with: String,
    with_value: Value,
}

impl Asked {
    fn new(value: Value, test: Test) -> Self {
        let (test, with, with_value) = match test {
            Test::There => (0, None, None),
            Test::Missing => (1, None, None),
            Test::Is(with) => (2, Some(with), None),
            Test::IsNot(with) => (3, Some(with), None),
            Test::MoreThan(with) => (4, Some(with), None),
            Test::SameAs(value) => (5, None, Some(value)),
            Test::DiffersFrom(value) => (6, None, Some(value)),
        };
        Self {
            value,
            test,
            with: with.unwrap_or_default(),
            with_value: with_value.unwrap_or(Value::Tag(Field::AlbumArtist)),
        }
    }

    fn condition(&self) -> Condition {
        let test = match self.test {
            0 => Test::There,
            1 => Test::Missing,
            2 => Test::Is(self.with.clone()),
            3 => Test::IsNot(self.with.clone()),
            4 => Test::MoreThan(self.with.clone()),
            5 => Test::SameAs(self.with_value),
            _ => Test::DiffersFrom(self.with_value),
        };
        Condition {
            value: self.value,
            test,
        }
    }
}

impl Draft {
    fn new(part: Part) -> Self {
        let mut draft = Self {
            text: String::new(),
            written: Written::new(Value::FileName),
            missing: String::new(),
            other: Value::Tag(Field::Artist),
            only: !part.when.conditions.is_empty(),
            conditions: Vec::new(),
            any: part.when.any,
            is_text: false,
        };
        match part.content {
            Content::Text(text) => {
                draft.text = text;
                draft.is_text = true;
            }
            Content::Value(written) => {
                match &written.missing {
                    Missing::LeaveOut => {}
                    Missing::Text(text) => draft.missing.clone_from(text),
                    Missing::Other(other, text) => {
                        draft.other = *other;
                        draft.missing.clone_from(text);
                    }
                }
                draft.written = written;
            }
        }
        let conditions = part.when.conditions.into_iter();
        draft.conditions = conditions
            .map(|condition| Asked::new(condition.value, condition.test))
            .collect();
        if !draft.only {
            let discs = Value::Tag(Field::DiscTotal);
            let several = Asked::new(discs, Test::MoreThan("1".to_owned()));
            draft.conditions.push(several);
        }
        draft
    }

    /// The part, or `None` for a text without anything in it.
    fn part(&self) -> Option<Part> {
        let content = if self.is_text {
            Content::Text(self.text.clone())
        } else {
            let missing = match &self.written.missing {
                Missing::LeaveOut => Missing::LeaveOut,
                Missing::Text(_) => Missing::Text(self.missing.clone()),
                Missing::Other(..) => Missing::Other(self.other, self.missing.clone()),
            };
            Content::Value(Written {
                missing,
                ..self.written.clone()
            })
        };
        let mut when = When::default();
        if self.only {
            when.conditions = self.conditions.iter().map(Asked::condition).collect();
            when.any = self.any && when.conditions.len() > 1;
        }
        (content != Content::Text(String::new())).then_some(Part { content, when })
    }
}

/// The rows of the window: a name, and what is beside it.
struct Rows {
    grid: gtk::Grid,
    count: i32,
}

impl Rows {
    fn new() -> Self {
        let grid = gtk::Grid::builder()
            .row_spacing(8)
            .column_spacing(12)
            .vexpand(true)
            .valign(gtk::Align::Start)
            .build();
        Self { grid, count: 0 }
    }

    /// Add a row, with an explanation after the field, which is returned.
    fn add(&mut self, name: &str, field: &impl IsA<gtk::Widget>, hint: &str) -> gtk::Label {
        let label = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .valign(gtk::Align::Start)
            .margin_top(7)
            .build();
        let field = field.upcast_ref::<gtk::Widget>();
        if !name.is_empty() {
            field.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        }
        field.set_valign(gtk::Align::Start);
        let hint = explanation(hint);
        hint.set_hexpand(true);
        hint.set_visible(!hint.text().is_empty());
        field.update_relation(&[Relation::DescribedBy(&[hint.upcast_ref()])]);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(field);
        row.append(&hint);
        self.grid.attach(&label, 0, self.count, 1, 1);
        self.grid.attach(&row, 1, self.count, 1, 1);
        self.count += 1;
        hint
    }

    fn line(&mut self) {
        let line = gtk::Separator::new(gtk::Orientation::Horizontal);
        self.grid.attach(&line, 0, self.count, 2, 1);
        self.count += 1;
    }
}

/// The most characters in a line of an explanation.
const HINT_WIDTH: i32 = 40;

/// An explanation that is broken into the same lines however wide the window is. Its height would
/// depend on the width otherwise, and GTK does not find the right height for such a window.
fn explanation(text: &str) -> gtk::Label {
    let label = note("");
    label.set_max_width_chars(HINT_WIDTH);
    label.set_halign(gtk::Align::Start);
    explain(&label, text);
    label
}

fn explain(label: &gtk::Label, text: &str) {
    let characters = i32::try_from(text.chars().count()).unwrap_or(HINT_WIDTH);
    label.set_width_chars(characters.min(HINT_WIDTH));
    label.set_text(text);
}

/// Shows what the draft has in a widget.
type Follower = Box<dyn Fn(&Draft)>;

struct Window {
    offer: Offer,
    draft: RefCell<Draft>,
    followers: RefCell<Vec<Follower>>,
    conditions: Conditions,
    commit: gtk::Button,
}

/// Where the conditions are.
struct Conditions {
    /// What is beside **Only if**.
    first: gtk::Box,
    others: gtk::Box,
    /// What is at the start of each line, which is equally wide.
    starts: gtk::SizeGroup,
}

/// Edit a part in a window over `parent`. `done` gets it once the user is done, or nothing if there
/// is nothing in it.
pub(super) fn open(
    parent: &gtk::Window,
    offer: &Offer,
    part: Part,
    done: impl FnOnce(Option<Part>) + 'static,
) {
    let draft = Draft::new(part);
    let (icon, title) = if draft.is_text {
        (Icon::Title, tr_in!("part of a name", "Text").to_owned())
    } else {
        let title = draft.written.value.title(&offer.custom).into_owned();
        (Icon::EditTags, title)
    };
    let (dialog, content) = dialog::titled(parent, icon, &title, 680);
    let this = Rc::new(Window {
        offer: offer.clone(),
        draft: RefCell::new(draft),
        followers: RefCell::default(),
        conditions: Conditions {
            first: gtk::Box::default(),
            others: gtk::Box::new(gtk::Orientation::Vertical, 6),
            starts: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
        },
        commit: gtk::Button::with_label(tr!("OK")),
    });
    content.append(&this.rows());
    let custom = offer.custom.clone();
    this.follow(&dialog, move |dialog, draft| {
        if !draft.is_text {
            dialog.set_title(Some(&draft.written.value.title(&custom)));
        }
    });
    this.show();
    dialog::buttons(&dialog, &content, &this.commit);
    let done = Cell::new(Some(done));
    this.commit.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[weak]
        this,
        move |_| {
            let part = this.draft.borrow().part();
            dialog.close();
            if let Some(done) = done.take() {
                done(part);
            }
        }
    ));
    dialog.present();
    // It is as high as the rows that show, unless the user makes it higher.
    let height = Cell::new(dialog::fit_height(&dialog, 0));
    this.follow(&dialog, move |dialog, _| {
        height.set(dialog::fit_height(dialog, height.get()));
    });
    // The window holds what it edits.
    let held = Cell::new(Some(this));
    dialog.connect_destroy(move |_| drop(held.take()));
}

impl Window {
    fn rows(self: &Rc<Self>) -> gtk::Grid {
        let mut rows = Rows::new();
        let draft = self.draft.borrow().clone();
        if draft.is_text {
            let text = self.field(&draft.text, |draft| &mut draft.text);
            rows.add(tr_in!("part of a name", "Text"), &text, "");
            if self.offer.names {
                let hint = tr!("A slash is replaced here too. It does not start a new folder.");
                rows.add("", &explanation(hint), "");
            }
        } else {
            self.add_tag(&mut rows, &draft);
        }
        rows.line();
        rows.add(tr!("Use this part"), &self.usage(&draft), "");
        rows.grid
    }

    /// Change the draft, and show it.
    fn change(&self, change: impl FnOnce(&mut Draft)) {
        change(&mut self.draft.borrow_mut());
        self.show();
    }

    fn show(&self) {
        // A widget that shows something else says so, and then changes the draft to the same.
        let draft = self.draft.borrow().clone();
        for show in &*self.followers.borrow() {
            show(&draft);
        }
    }

    /// Have a widget show what the draft has.
    fn follow<W: IsA<gtk::Widget>>(&self, widget: &W, show: impl Fn(&W, &Draft) + 'static) {
        let widget = widget.downgrade();
        self.followers.borrow_mut().push(Box::new(move |draft| {
            if let Some(widget) = widget.upgrade() {
                show(&widget, draft);
            }
        }));
    }

    /// A field for one of the texts of the draft. Enter presses **OK**.
    fn field(
        self: &Rc<Self>,
        text: &str,
        place: impl Fn(&mut Draft) -> &mut String + 'static,
    ) -> gtk::Entry {
        let entry = spaces::entry();
        entry.set_text(text);
        entry.set_activates_default(true);
        entry.connect_changed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |entry| *place(&mut this.draft.borrow_mut()) = entry.text().into()
        ));
        entry
    }

    /// A field for a few characters.
    fn short(
        self: &Rc<Self>,
        text: &str,
        place: impl Fn(&mut Draft) -> &mut String + 'static,
    ) -> gtk::Entry {
        let entry = self.field(text, place);
        entry.set_hexpand(false);
        entry.set_width_chars(SHORT);
        entry.set_max_width_chars(SHORT);
        entry
    }

    /// The choice of a value of the draft.
    fn picker(
        self: &Rc<Self>,
        name: &'static str,
        value: impl Fn(&Draft) -> Option<Value> + 'static,
        set: impl Fn(&mut Draft, Value) + 'static,
    ) -> gtk::MenuButton {
        let picker = Picker::new(
            name,
            &self.offer,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |value| this.change(|draft| set(draft, value))
            ),
        );
        let button = picker.button.clone();
        button.set_width_request(190);
        let (label, custom) = (picker.label, self.offer.custom.clone());
        self.follow(&button, move |button, draft| {
            if let Some(value) = value(draft) {
                Picker::show(button, &label, name, &value.title(&custom));
            }
        });
        button
    }

    /// Add the rows for a tag.
    fn add_tag(self: &Rc<Self>, rows: &mut Rows, draft: &Draft) {
        let written = &draft.written;
        let tag = self.picker(
            tr!("Tag"),
            |draft| Some(draft.written.value),
            |draft, value| {
                draft.written.digits = value.usual_digits();
                draft.written.value = value;
            },
        );
        let hint = rows.add(tr!("Tag"), &tag, "");
        let custom = self.offer.custom.clone();
        self.follow(&hint, move |hint, draft| {
            let name = draft.written.value.stand_in();
            hint.set_visible(name.is_some());
            if let Some(name) = name {
                let name = name.title(&custom);
                let text = tr!(
                    // Translators: {name} is another tag. A file without “Artist sort” uses “Artist”.
                    "A file without it uses {name}.",
                    name
                );
                explain(hint, &text);
            }
        });
        let before = self.short(&written.before, |draft| &mut draft.written.before);
        rows.add(tr!("Text before"), &before, "");
        let after = self.short(&written.after, |draft| &mut draft.written.after);
        let hint = tr!(
            // Translators: Both are the text before the tag and the one after it.
            "Both are only written together with the tag."
        );
        rows.add(tr!("Text after"), &after, hint);
        rows.line();

        let case = tr!(
            // Translators: Uppercase or lowercase letters are chosen after this.
            "Case"
        );
        rows.add(case, &self.case(written.case), "");
        self.only_for(rows, Kind::Text);
        let hint = tr!("With 2 digits, 3 becomes 03.");
        rows.add(tr!("Digits"), &self.digits(), hint);
        self.only_for(rows, Kind::Number);
        let between = self.short(&written.between, |draft| &mut draft.written.between);
        let example = |between: &str| format!("2019{between}11{between}12");
        let hint = rows.add(
            tr!(
                // Translators: What is written between the year, the month and the day of a date.
                "Between parts"
            ),
            &between,
            &example(&written.between),
        );
        between.connect_changed(move |between| explain(&hint, &example(&between.text())));
        self.only_for(rows, Kind::Date);
        let unknown = self.short(&written.unknown, |draft| &mut draft.written.unknown);
        unknown.set_max_length(1);
        let hint = tr!("Only before a part that is known: 2019.xx.12, but 2019.11 without a day.");
        rows.add(tr!("Unknown digits"), &unknown, hint);
        self.only_for(rows, Kind::Date);
        let hint = tr!("Characters of the tag. The rest is cut off.");
        rows.add(tr!("Max length"), &self.length(written.length), hint);
        rows.line();
        rows.add(tr!("If it is missing"), &self.missing(draft), "");
    }

    /// Only show the last row for tags of one kind.
    fn only_for(&self, rows: &Rows, kind: Kind) {
        for column in 0..2 {
            if let Some(widget) = rows.grid.child_at(column, rows.count - 1) {
                self.follow(&widget, move |widget, draft| {
                    widget.set_visible(draft.written.value.kind() == kind);
                });
            }
        }
    }

    fn case(self: &Rc<Self>, case: Case) -> gtk::DropDown {
        let choice = gtk::DropDown::from_strings(&CASES.map(|(_, name)| find(name)));
        let chosen = (0..).zip(CASES).find(|(_, (known, _))| *known == case);
        choice.set_selected(chosen.map_or(0, |(index, _)| index));
        choice.connect_selected_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |choice| {
                if let Some((case, _)) = CASES.get(choice.selected() as usize) {
                    this.draft.borrow_mut().written.case = *case;
                }
            }
        ));
        choice
    }

    fn digits(self: &Rc<Self>) -> gtk::SpinButton {
        let field = gtk::SpinButton::with_range(1.0, 9.0, 1.0);
        field.set_activates_default(true);
        field.connect_value_changed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |field| {
                let digits = u8::try_from(field.value_as_int()).unwrap_or(1);
                this.draft.borrow_mut().written.digits = digits;
            }
        ));
        self.follow(&field, |field, draft| {
            field.set_value(draft.written.digits.into());
        });
        field
    }

    fn length(self: &Rc<Self>, length: u16) -> gtk::Entry {
        let none = tr!("No limit");
        let width = i32::try_from(none.chars().count()).unwrap_or(8);
        let field = gtk::Entry::builder()
            .input_purpose(gtk::InputPurpose::Digits)
            .max_length(3)
            .width_chars(width)
            .max_width_chars(width)
            .placeholder_text(none)
            .activates_default(true)
            .build();
        if length > 0 {
            field.set_text(&length.to_string());
        }
        field.connect_changed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |field| {
                let text = field.text();
                let length = text.trim().parse();
                // What is no number is no limit either.
                let wrong = length.is_err() && !text.trim().is_empty();
                if wrong {
                    field.add_css_class("error");
                } else {
                    field.remove_css_class("error");
                }
                this.commit.set_sensitive(!wrong);
                this.draft.borrow_mut().written.length = length.unwrap_or(0);
            }
        ));
        field
    }

    /// The choices for a file without the tag.
    fn missing(self: &Rc<Self>, draft: &Draft) -> gtk::Box {
        let choices = Choices::new();
        let leave_out = choices.add(tr!("Leave it out, with the text before and after it"));
        let write = choices.add(tr!(
            // Translators: A choice for a file without the tag. The field for the text comes after it.
            "Write"
        ));
        let field = self.field(&draft.missing, |draft| &mut draft.missing);
        field.update_property(&[Property::Label(tr!("Text for a file without it"))]);
        self.follow(&field, |field, draft| {
            field.set_sensitive(matches!(draft.written.missing, Missing::Text(_)));
            follow_text(field, &draft.missing);
        });
        write.beside(&field);
        let use_other = choices.add(tr!("Use another tag"));
        let is_other = |draft: &Draft| matches!(draft.written.missing, Missing::Other(..));
        self.follow(&use_other.check, move |check, draft| {
            let name = if is_other(draft) {
                tr!(
                    // Translators: A choice for a file without the tag. The other tag comes after it.
                    "Use"
                )
            } else {
                tr!("Use another tag")
            };
            check.set_label(Some(name));
        });
        let other = self.picker(
            tr!("Other tag"),
            |draft| Some(draft.other),
            |draft, value| draft.other = value,
        );
        let last = self.field(&draft.missing, |draft| &mut draft.missing);
        last.set_placeholder_text(Some(tr!(
            // Translators: No text is written.
            "Nothing"
        )));
        last.set_width_chars(SHORT);
        last.update_property(&[Property::Label(tr!("Text for a file that has neither tag"))]);
        self.follow(&last, |field, draft| follow_text(field, &draft.missing));
        let without = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = tr!(
            // Translators: Goes on after “Use” and another tag. The field for a text comes after this.
            "and without that, write"
        );
        without.append(&gtk::Label::new(Some(label)));
        without.append(&last);
        use_other.beside(&other);
        use_other.below(&without);
        for widget in [other.upcast_ref::<gtk::Widget>(), without.upcast_ref()] {
            self.follow(widget, move |widget, draft| {
                widget.set_visible(is_other(draft));
            });
        }
        let active = match draft.written.missing {
            Missing::LeaveOut => &leave_out,
            Missing::Text(_) => &write,
            Missing::Other(..) => &use_other,
        };
        active.check.set_active(true);
        self.when_chosen(&leave_out, None, |draft| {
            draft.written.missing = Missing::LeaveOut;
        });
        self.when_chosen(&write, Some(&field), |draft| {
            draft.written.missing = Missing::Text(String::new());
        });
        self.when_chosen(&use_other, None, |draft| {
            draft.written.missing = Missing::Other(draft.other, String::new());
        });
        choices.0
    }

    /// Change the draft once a choice is taken, and then go to its field.
    fn when_chosen(
        self: &Rc<Self>,
        choice: &Choice,
        field: Option<&gtk::Entry>,
        change: impl Fn(&mut Draft) + 'static,
    ) {
        let field = field.map(ObjectExt::downgrade);
        choice.check.connect_toggled(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |check| {
                if check.is_active() {
                    this.change(&change);
                    if let Some(field) = field.as_ref().and_then(glib::WeakRef::upgrade) {
                        field.grab_focus();
                    }
                }
            }
        ));
    }

    /// The choices for when the part is used.
    fn usage(self: &Rc<Self>, draft: &Draft) -> gtk::Box {
        let choices = Choices::new();
        let always = choices.add(tr!("Always"));
        let only_if = choices.add(tr!(
            // Translators: A condition comes after this, as in “Only if Total discs is more than 1”.
            "Only if"
        ));
        let active = if draft.only { &only_if } else { &always };
        active.check.set_active(true);
        self.when_chosen(&always, None, |draft| draft.only = false);
        self.when_chosen(&only_if, None, |draft| draft.only = true);
        let Conditions {
            first,
            others,
            starts,
        } = &self.conditions;
        starts.add_widget(&only_if.check);
        only_if.beside(first);
        only_if.lines.append(others);
        for conditions in [first, others] {
            self.follow(conditions, |conditions, draft| {
                conditions.set_visible(draft.only);
            });
        }
        self.list_conditions();
        choices.0
    }

    /// Add a condition or remove one, and go to the last one.
    fn change_conditions(self: &Rc<Self>, change: impl FnOnce(&mut Vec<Asked>)) {
        change(&mut self.draft.borrow_mut().conditions);
        let last = self.list_conditions();
        self.show();
        if let Some(last) = last {
            last.child_focus(gtk::DirectionType::TabForward);
        }
    }

    /// List the conditions, and return the line of the last one.
    fn list_conditions(self: &Rc<Self>) -> Option<gtk::Box> {
        let Conditions { first, others, .. } = &self.conditions;
        for list in [first, others] {
            while let Some(line) = list.first_child() {
                list.remove(&line);
            }
        }
        let conditions = self.draft.borrow().conditions.clone();
        let mut last = None;
        for (index, asked) in conditions.iter().enumerate() {
            let line = self.condition(index, asked);
            if conditions.len() > 1 {
                line.append(&self.remove_button(index));
            }
            match index {
                0 => first.append(&line),
                1 => self.add_line(&self.together(), &line),
                _ => {
                    // The choice of the line before counts for this one too.
                    let word = gtk::Label::builder().xalign(0.0).margin_start(11).build();
                    self.follow(&word, |word, draft| {
                        word.set_text(find_in("condition", TOGETHER[usize::from(draft.any)]));
                    });
                    self.add_line(&word, &line);
                }
            }
            last = Some(line);
            let other = self.picker(
                tr!("Compared with"),
                move |draft| Some(draft.conditions.get(index)?.with_value),
                move |draft, value| draft.conditions[index].with_value = value,
            );
            self.add_line(&gtk::Box::default(), &other);
            if let Some(line) = other.parent() {
                self.follow(&line, move |line, draft| {
                    let asked = draft.conditions.get(index);
                    line.set_visible(asked.is_some_and(|asked| asked.test >= WITH_TEXT.end));
                });
            }
        }
        let add = gtk::Button::with_label(tr!("Add Condition"));
        add.connect_clicked(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                let album = Asked::new(Value::Tag(Field::Album), Test::There);
                this.change_conditions(|conditions| conditions.push(album));
            }
        ));
        self.add_line(&gtk::Box::default(), &add);
        last
    }

    /// Add a line below the first condition, with what is below **Only if** at its start.
    fn add_line(&self, start: &impl IsA<gtk::Widget>, line: &impl IsA<gtk::Widget>) {
        let Conditions { others, starts, .. } = &self.conditions;
        starts.add_widget(start);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(start);
        row.append(line);
        others.append(&row);
    }

    /// The choice of whether a file has to be like all conditions, or like one of them.
    fn together(self: &Rc<Self>) -> gtk::DropDown {
        let together =
            gtk::DropDown::from_strings(&TOGETHER.map(|word| find_in("condition", word)));
        together.set_selected(self.draft.borrow().any.into());
        together.update_property(&[Property::Label(tr!("How the conditions go together"))]);
        together.connect_selected_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |together| this.change(|draft| draft.any = together.selected() == 1)
        ));
        together
    }

    fn remove_button(self: &Rc<Self>, index: usize) -> gtk::Button {
        let remove = gtk::Button::builder()
            .child(&Icon::Close.image())
            .tooltip_text(tr!("Remove this condition"))
            .has_frame(false)
            .build();
        remove.update_property(&[Property::Label(tr!("Remove this condition"))]);
        show_hand(&remove);
        remove.connect_clicked(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.change_conditions(|conditions| drop(conditions.remove(index)))
        ));
        remove
    }

    /// The fields of a condition, without the other tag that it can compare with.
    fn condition(self: &Rc<Self>, index: usize, asked: &Asked) -> gtk::Box {
        let line = gtk::Box::builder()
            .spacing(8)
            .hexpand(true)
            .accessible_role(gtk::AccessibleRole::Group)
            .build();
        let name = tr!("Condition {number}", number = index + 1);
        line.update_property(&[Property::Label(&name)]);
        let value = self.picker(
            tr!("Tag to look at"),
            move |draft| Some(draft.conditions.get(index)?.value),
            move |draft, value| draft.conditions[index].value = value,
        );
        line.append(&value);
        let tests = gtk::DropDown::from_strings(&TESTS.map(|test| find_in("condition", test)));
        tests.set_selected(u32::try_from(asked.test).unwrap_or(0));
        tests.update_property(&[Property::Label(tr!("What it has to be"))]);
        tests.connect_selected_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |tests| this
                .change(|draft| draft.conditions[index].test = tests.selected() as usize)
        ));
        line.append(&tests);
        let with = self.short(&asked.with, move |draft| &mut draft.conditions[index].with);
        with.set_hexpand(true);
        with.update_property(&[Property::Label(tr!("Compared with"))]);
        self.follow(&with, move |with, draft| {
            let asked = draft.conditions.get(index);
            with.set_visible(asked.is_some_and(|asked| WITH_TEXT.contains(&asked.test)));
        });
        // The button at the end stays there without the field.
        let place = gtk::Box::builder().hexpand(true).build();
        place.append(&with);
        line.append(&place);
        line
    }
}

/// Have a field show a text that was typed in another one.
fn follow_text(field: &gtk::Entry, text: &str) {
    if field.text() != text {
        field.set_text(text);
    }
}

/// Choices of which one is taken.
struct Choices(gtk::Box);

/// One of them, with what belongs to it at its right and below.
struct Choice {
    check: gtk::CheckButton,
    row: gtk::Box,
    lines: gtk::Box,
}

impl Choices {
    fn new() -> Self {
        let choices = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .accessible_role(gtk::AccessibleRole::RadioGroup)
            .build();
        Self(choices)
    }

    fn add(&self, name: &str) -> Choice {
        let check = gtk::CheckButton::with_label(name);
        let first = self.0.first_child().and_then(|lines| lines.first_child());
        let first = first.and_then(|row| row.first_child());
        check.set_group(first.and_downcast::<gtk::CheckButton>().as_ref());
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&check);
        let lines = gtk::Box::new(gtk::Orientation::Vertical, 6);
        lines.append(&row);
        self.0.append(&lines);
        Choice { check, row, lines }
    }
}

impl Choice {
    fn beside(&self, widget: &impl IsA<gtk::Widget>) {
        self.row.append(widget);
    }

    fn below(&self, widget: &impl IsA<gtk::Widget>) {
        widget.set_margin_start(24);
        self.lines.append(widget);
    }
}

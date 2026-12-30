//! A tag in the form: its lock, its name, and what its value is typed or chosen in.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{
    accessible::{Property, Relation},
    gdk, gio,
    prelude::*,
};
use media_organizer::{
    folder::{Records, bpm, pictures::Summary, values},
    grid::{CellId, FieldId, Grid},
    tags::{self, Field as Tag, Split},
    tempo::Level,
    tr, tr_in, tr_mark, translation,
};

use super::{files::set_class, pictures::Line as Pictures};
use crate::ui::{
    cells::{LyricsText, entry_limit, joiners, tempo},
    dialog,
    icons::Icon,
    stars::Stars,
};

/// The height of a text with several lines, such as a comment.
const LINES: i32 = 66;
/// The least height of the lyrics.
const LYRICS: i32 = 180;

/// A value that is there or not, such as that of a favorite.
const ON: &str = "1";

/// What a value is typed or chosen in.
pub(super) enum Input {
    Line(gtk::Entry),
    /// The number of stars, with the stars beside it.
    Stars(gtk::Entry, Stars),
    Lines(gtk::TextView),
    Lyrics(LyricsText),
    Heart(gtk::ToggleButton),
    Check(gtk::CheckButton),
    /// Nothing, as these have a window of their own.
    Pictures(Rc<Pictures>),
}

/// What is in an input before it is entered.
pub(super) enum Typed {
    Text(String),
    /// The input may not have all of it.
    Cut,
}

/// What the button beside a value opens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum More {
    /// The dialog that divides it into names.
    Split,
    /// The list of its values.
    Values,
    /// The choices for it.
    Choices,
    /// The window that counts the beats which the user taps.
    Tap,
}

/// What only the tempo has beside its value.
pub(super) struct Tempo {
    pub(super) calculate: gtk::Button,
    /// The commands of the context menu, in the order of [`TEMPO`].
    pub(super) commands: [gio::SimpleAction; 3],
    /// Says that a calculated value is unsure.
    unsure: gtk::Label,
}

/// The actions, with their names in English.
const TEMPO: [(&str, &str); 3] = [
    ("calculate", tr_mark!("Calculate BPM")),
    ("halve", tr_mark!("Halve BPM")),
    ("double", tr_mark!("Double BPM")),
];

pub(super) struct Field {
    pub(super) tag: Tag,
    pub(super) id: FieldId,
    pub(super) lock: gtk::ToggleButton,
    pub(super) label: gtk::Label,
    pub(super) input: Input,
    /// What is in the form for the input.
    pub(super) widget: gtk::Widget,
    pub(super) more: Option<(gtk::Button, More)>,
    pub(super) tempo: Option<Tempo>,
    /// The command **Keep Empty** of the context menu, which only some values of subtracks have.
    pub(super) empty: gio::SimpleAction,
    shown: RefCell<State>,
    /// What the input returned for the shown value, before anything was typed.
    untouched: RefCell<String>,
    /// Whether the end of a long text may be missing in the input.
    cut: Option<Rc<Cell<bool>>>,
    /// Whether the value changes without the user.
    filling: Cell<bool>,
    /// Whether what was typed is entered, which can leave the file with another text than that.
    entered: Cell<bool>,
    /// Whether the user has undone what they typed, which **Redo** is for then.
    undone: Cell<bool>,
    /// Whether an input method is putting together a text, for which it needs all keys.
    composing: Rc<Cell<bool>>,
    /// Whether the clipboard was asked for a text.
    pasting: Rc<Cell<bool>>,
}

/// What a file has for a tag, as the form shows it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct State {
    pub(super) cell: Option<CellId>,
    text: String,
    /// The split of the text, which is not typed into.
    split: Option<String>,
    /// What to show in place of an empty text.
    stand_in: String,
    tip: Option<String>,
    /// Whether it is a calculated tempo that can be wrong.
    unsure: bool,
    editable: bool,
    /// Whether it can be empty and not have the value of the recording.
    keeps_empty: bool,
    /// Whether the lock is closed, or `None` if it cannot be used.
    lock: Option<bool>,
    classes: Vec<&'static str>,
    pictures: Summary,
}

impl State {
    pub(super) fn read(grid: &Grid, cell: CellId, lock: Option<bool>) -> Self {
        let editable = grid.editable(cell);
        let invalid = grid.invalid_reason(cell);
        let classes = [
            ("changed", grid.is_pending(cell)),
            ("invalid", invalid.is_some()),
            ("locked", lock == Some(true)),
            ("inherited", grid.subdued(cell)),
        ];
        let classes = classes.into_iter().filter(|(_, has)| *has);
        let is_read = |records: &Records| records.metadata(cell.record).is_some();
        let read = grid.source::<Records>().is_some_and(is_read);
        let tip = match invalid {
            // Translators: {reason} is a sentence.
            Some(reason) => Some(tr!("Cannot save this value. {reason}", reason)),
            None if read && !editable => {
                let reason = grid.no_place(cell);
                Some(reason.unwrap_or_else(|| tr!("Read-only")).to_owned())
            }
            None => match tempo::hint(grid, cell) {
                Some(hint) => Some(hint.to_owned()),
                None => grid.remark(cell).map(Cow::into_owned),
            },
        };
        let stand_in = match grid.stand_in(cell) {
            Some(text) => text.into_owned(),
            None if grid.is_kept_empty(cell) => tr!("(empty)").to_owned(),
            None => String::new(),
        };
        Self {
            cell: Some(cell),
            text: grid.value(cell).into_owned(),
            split: grid.split(cell).map(Cow::into_owned),
            stand_in,
            tip,
            unsure: bpm::level(grid, cell) == Some(Level::Unsure),
            editable,
            keeps_empty: grid.can_keep_empty(cell),
            lock: lock.filter(|closed| *closed || editable),
            classes: classes.map(|(class, _)| class).collect(),
            pictures: Summary::default(),
        }
    }

    /// The pictures of a file. They have no lock, as files with the same cover can have other pictures
    /// too.
    pub(super) fn of_pictures(grid: &Grid, cell: CellId) -> Self {
        let pictures = Summary::new(grid, cell.record);
        let invalid = grid.invalid_reason(cell);
        let is_song = |records: &Records| records.is_song(cell.record);
        let classes = [
            ("changed", grid.is_pending(cell)),
            ("invalid", invalid.is_some()),
            ("inherited", grid.source::<Records>().is_some_and(is_song)),
        ];
        let classes = classes.into_iter().filter(|(_, has)| *has);
        // Translators: {reason} is a sentence.
        let invalid = invalid.map(|reason| tr!("Cannot save this edit. {reason}", reason));
        Self {
            cell: Some(cell),
            text: pictures.text.clone(),
            tip: invalid.or_else(|| pictures.refusal.clone()),
            classes: classes.map(|(class, _)| class).collect(),
            pictures,
            ..Self::default()
        }
    }

    pub(super) fn is_changed(&self) -> bool {
        self.classes.contains(&"changed")
    }
}

impl Field {
    /// The field of a form for so many files.
    pub(super) fn new(tag: Tag, id: FieldId, title: &str, files: usize) -> Self {
        let label = gtk::Label::builder().label(title).xalign(0.0).build();
        let input = Input::of(tag, files);
        let main = input.main();
        main.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        let lock = gtk::ToggleButton::builder()
            .child(&Icon::Lock(false).image())
            .css_classes(["icon-only", "lock"])
            .has_frame(false)
            // Tab goes from value to value, and Ctrl+L is for the lock.
            .focusable(false)
            .has_tooltip(true)
            .valign(gtk::Align::Center)
            .build();
        // Translators: The lock of a tag, for screen readers. {title} is the name of the tag.
        let locked = tr!("{title}: the same in all files", title);
        lock.update_property(&[Property::Label(&locked)]);
        let more = match tag {
            Tag::ReleaseType | Tag::ReleaseStatus | Tag::Medium => Some((
                More::Choices,
                tr_in!("button", "Choose"),
                tr!("Choose a value (F4)"),
            )),
            Tag::Bpm => Some((
                More::Tap,
                tr_in!("button", "Tap"),
                tr!("Tap along to the song (F4)"),
            )),
            tag if tag.split().is_some() => Some((
                More::Split,
                tr_in!("button", "Split"),
                tr!("Split into names (F4)"),
            )),
            tag if values::is_list(tag) => Some((
                More::Values,
                tr_in!("button", "Split"),
                tr!("Split into values (F4)"),
            )),
            _ => None,
        };
        let more = more.map(|(more, label, tip)| (beside(label, tip), more));
        let empty = gio::SimpleAction::new("keep-empty", None);
        empty.set_enabled(false);
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&empty);
        main.insert_action_group("field", Some(&actions));
        let item = gio::MenuItem::new(
            // Translators: Leave the value empty, and do not take that of the parent file.
            Some(tr!("Keep Empty")),
            Some("field.keep-empty"),
        );
        item.set_attribute_value("hidden-when", Some(&"action-disabled".to_variant()));
        let menu = gio::Menu::new();
        menu.append_item(&item);
        let tempo = (tag == Tag::Bpm).then(|| Tempo::new(&actions, &menu));
        if let Some(entry) = input.entry() {
            entry.set_extra_menu(Some(&menu));
        } else if let Some(view) = main.downcast_ref::<gtk::TextView>() {
            view.set_extra_menu(Some(&menu));
        }
        let (composing, pasting) = input.watch();
        Self {
            tag,
            id,
            lock,
            label,
            empty,
            cut: input.entry().map(entry_limit::watch),
            widget: input.widget(),
            input,
            more,
            tempo,
            shown: RefCell::default(),
            untouched: RefCell::default(),
            filling: Cell::default(),
            entered: Cell::default(),
            undone: Cell::default(),
            composing,
            pasting,
        }
    }

    /// The part of the input that has the focus.
    pub(super) fn main(&self) -> gtk::Widget {
        self.input.main()
    }

    pub(super) fn cell(&self) -> Option<CellId> {
        self.shown.borrow().cell
    }

    /// Whether the text can have several lines, in which some keys go from one to another.
    pub(super) fn has_lines(&self) -> bool {
        matches!(self.input, Input::Lines(_) | Input::Lyrics(_))
    }

    pub(super) fn has_pictures(&self) -> bool {
        matches!(self.input, Input::Pictures(_))
    }

    pub(super) fn has_focus(&self) -> bool {
        let main = self.main();
        let focus = main.root().and_then(|root| root.focus());
        focus.is_some_and(|focus| focus == main || focus.is_ancestor(&main))
    }

    pub(super) fn is_composing(&self) -> bool {
        self.composing.get()
    }

    /// Have the input method give what it has, or drop it.
    pub(super) fn finish_composing(&self) {
        if self.is_composing() {
            if let Some(entry) = self.input.entry() {
                entry.reset_im_context();
            } else if let Some(view) = self.main().downcast_ref::<gtk::TextView>() {
                view.reset_im_context();
            }
        }
    }

    /// Whether the user has pasted a text into it, which may still have to arrive.
    pub(super) fn is_pasting(&self) -> bool {
        self.pasting.get()
    }

    /// Note whether the user has undone some of what they typed.
    pub(super) fn set_undone(&self, undone: bool) {
        self.undone.set(undone);
    }

    /// Bring back what the user typed and has undone. It returns whether there was any.
    pub(super) fn redo_typed(&self) -> bool {
        let undone = self.undone.get();
        if undone {
            let _ = self.input.text_widget().activate_action("text.redo", None);
        }
        undone
    }

    /// Whether the form is showing another value in it at the moment.
    pub(super) fn is_filling(&self) -> bool {
        self.filling.get()
    }

    /// The text as it is typed, or as the value was if nothing was typed.
    fn text(&self) -> String {
        self.input.text(&self.shown.borrow().text)
    }

    /// What the user has typed, but not entered yet.
    pub(super) fn typed(&self) -> Option<Typed> {
        let text = self.text();
        let is_typed = self.shown.borrow().editable && text != *self.untouched.borrow();
        let cut = self.cut.as_ref().is_some_and(|cut| cut.get());
        is_typed.then_some(if cut { Typed::Cut } else { Typed::Text(text) })
    }

    /// Show what the file has next time, and not what was typed.
    pub(super) fn set_entered(&self) {
        self.entered.set(true);
    }

    /// Choose this many stars.
    pub(super) fn set_text(&self, text: &str) {
        self.input.set_text(text);
    }

    /// Bring back what was there before the user typed. It returns whether they had.
    pub(super) fn restore(&self) -> bool {
        let is_typed = self.typed().is_some();
        if is_typed {
            let text = self.shown.borrow().text.clone();
            self.fill(&text);
            self.select();
        }
        is_typed
    }

    fn fill(&self, text: &str) {
        self.filling.set(true);
        self.input.set_text(text);
        self.filling.set(false);
        self.undone.set(false);
        self.untouched.replace(self.input.text(text));
    }

    /// Go to the value, with all of it selected if it is in one line.
    pub(super) fn focus(&self) {
        self.main().grab_focus();
        self.select();
    }

    /// Whether typing replaces all of the text. So it is before the file has been read.
    fn is_all_selected(&self) -> bool {
        self.input.entry().is_some_and(|entry| {
            let selected = entry.selection_bounds().unwrap_or_default();
            selected == (0, entry.text_length().into())
        })
    }

    fn select(&self) {
        match &self.input {
            Input::Line(entry) | Input::Stars(entry, _) => entry.select_region(0, -1),
            Input::Lines(_) | Input::Lyrics(_) => {
                let buffer = self.main().downcast::<gtk::TextView>();
                let buffer = buffer.expect("the text has a view").buffer();
                buffer.place_cursor(&buffer.start_iter());
            }
            Input::Heart(_) | Input::Check(_) | Input::Pictures(_) => {}
        }
    }

    /// Show what a file has. Text that the user is typing stays, as long as the file has the value
    /// that it had before.
    pub(super) fn show(&self, state: &State) {
        let before = self.shown.borrow().clone();
        let entered = self.entered.take();
        if before == *state && !entered {
            return;
        }
        let same_cell = before.cell == state.cell;
        let typing = !entered && same_cell && before.text == state.text && self.typed().is_some();
        self.shown.replace(state.clone());
        if !typing {
            if self.text() != state.text || !same_cell {
                let goes_on = same_cell && !self.is_all_selected();
                // The end of a value that was just entered is where the user may go on.
                let position = self.input.entry().map(EditableExt::position);
                self.fill(&state.text);
                if !goes_on && self.has_focus() {
                    self.select();
                } else if let (Some(position), Some(entry)) = (position, self.input.entry()) {
                    entry.set_position(position.min(entry.text_length().into()));
                }
            } else {
                self.untouched.replace(self.text());
            }
        }
        self.decorate(state);
    }

    fn decorate(&self, state: &State) {
        let main = self.main();
        let marked = match &self.input {
            Input::Pictures(line) => line.text.clone().upcast(),
            _ => main.clone(),
        };
        for class in ["changed", "invalid", "locked", "inherited"] {
            set_class(&marked, class, state.classes.contains(&class));
        }
        let fits = entry_limit::fits(&state.text) || self.input.entry().is_none();
        let tip = if fits {
            state.tip.as_deref()
        } else {
            Some(tr!("This text is too long to edit here"))
        };
        self.widget.set_tooltip_text(tip);
        main.update_property(&[Property::Description(tip.unwrap_or_default())]);
        let split = state.split.as_deref().and_then(Split::new);
        self.input
            .set_editable(state.editable && split.is_none() && fits);
        if let Some(entry) = self.input.entry() {
            entry.set_attributes(&split.map_or_else(Default::default, joiners));
            entry.set_placeholder_text(Some(&state.stand_in));
        }
        match &self.input {
            Input::Stars(_, stars) => {
                stars.show(&state.text, false);
                stars.set_sensitive(state.editable);
            }
            Input::Heart(button) => Icon::Heart(state.text == ON).show_in(button),
            Input::Check(button) => {
                button.set_inconsistent(!["", "0", ON].contains(&&*state.text));
            }
            Input::Pictures(line) => line.show(&state.pictures),
            Input::Line(_) | Input::Lines(_) | Input::Lyrics(_) => {}
        }
        if let Some((button, _)) = &self.more {
            button.set_sensitive(state.editable);
        }
        if let Some(tempo) = &self.tempo {
            tempo.calculate.set_sensitive(state.editable);
            tempo.unsure.set_visible(state.unsure);
        }
        self.empty.set_enabled(state.keeps_empty);
        let closed = state.lock == Some(true);
        self.filling.set(true);
        self.lock.set_active(closed);
        self.filling.set(false);
        Icon::Lock(closed).show_in(&self.lock);
        self.lock.set_sensitive(state.lock.is_some());
    }

    /// How wide the input is, in characters. Otherwise it takes all the width there is.
    pub(super) fn width(&self) -> Option<i32> {
        match self.tag {
            Tag::TrackNumber
            | Tag::TrackTotal
            | Tag::DiscNumber
            | Tag::DiscTotal
            | Tag::MovementNumber
            | Tag::MovementTotal
            | Tag::Bpm
            | Tag::PlayCount
            | Tag::Rating => Some(7),
            tag if tag.is_date() => Some(20),
            _ if matches!(self.input, Input::Heart(_) | Input::Check(_)) => Some(0),
            _ => None,
        }
    }
}

impl Tempo {
    fn new(actions: &gio::SimpleActionGroup, menu: &gio::Menu) -> Self {
        let commands = TEMPO.map(|(name, label)| {
            let action = gio::SimpleAction::new(name, None);
            actions.add_action(&action);
            menu.append(
                Some(translation::find(label)),
                Some(&format!("field.{name}")),
            );
            action
        });
        let tip = tr!("Calculate the tempo from the sound. Check it by ear");
        // Translators: The calculated tempo beside this may be wrong.
        let unsure = gtk::Label::builder().label(tr!("? Unsure")).visible(false);
        Self {
            calculate: beside(tr_in!("button", "Calculate"), tip),
            commands,
            unsure: unsure.build(),
        }
    }

    /// What is beside the value and the button to tap.
    pub(super) fn widgets(&self) -> [&gtk::Widget; 2] {
        [self.calculate.upcast_ref(), self.unsure.upcast_ref()]
    }
}

/// A button beside a value. Tab goes from value to value, so there is another way with the keyboard.
fn beside(label: &str, tip: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(label)
        .tooltip_text(tip)
        .focusable(false)
        .css_classes(["field-more"])
        .build();
    button.update_property(&[Property::Label(tip)]);
    button
}

impl Input {
    /// The input for a tag.
    fn of(tag: Tag, files: usize) -> Self {
        match tag {
            Tag::Pictures => Self::Pictures(Pictures::new(files)),
            Tag::Rating => {
                let stars = Stars::new();
                // The arrow keys are for the number beside it.
                stars.set_focusable(false);
                Self::Stars(gtk::Entry::new(), stars)
            }
            Tag::Favorite => Self::Heart(
                gtk::ToggleButton::builder()
                    .child(&Icon::Heart(false).image())
                    .css_classes(["icon-only", "favorite"])
                    .has_frame(false)
                    .build(),
            ),
            Tag::Compilation => Self::Check(gtk::CheckButton::new()),
            Tag::Lyrics => Self::Lyrics(LyricsText::default()),
            Tag::Comment | Tag::Description => {
                let view = gtk::TextView::builder()
                    .wrap_mode(gtk::WrapMode::WordChar)
                    .accepts_tab(false)
                    .top_margin(4)
                    .bottom_margin(4)
                    .left_margin(7)
                    .right_margin(7)
                    .build();
                Self::Lines(view)
            }
            _ => Self::Line(gtk::Entry::new()),
        }
    }

    /// The part that has the focus.
    fn main(&self) -> gtk::Widget {
        match self {
            Self::Line(entry) | Self::Stars(entry, _) => entry.clone().upcast(),
            Self::Lines(view) => view.clone().upcast(),
            Self::Lyrics(text) => text.view.clone().upcast(),
            Self::Heart(button) => button.clone().upcast(),
            Self::Check(button) => button.clone().upcast(),
            Self::Pictures(line) => line.edit.clone().upcast(),
        }
    }

    /// All of it.
    fn widget(&self) -> gtk::Widget {
        match self {
            Self::Pictures(line) => line.widget.clone().upcast(),
            Self::Stars(entry, stars) => {
                let both = gtk::Box::new(gtk::Orientation::Horizontal, 2);
                both.append(entry);
                both.append(stars);
                both.upcast()
            }
            Self::Lines(view) => gtk::ScrolledWindow::builder()
                .child(view)
                .has_frame(true)
                .min_content_height(LINES)
                .build()
                .upcast(),
            Self::Lyrics(text) => {
                let scrolled = dialog::scrolled(&text.view)
                    .has_frame(true)
                    .vexpand(true)
                    .min_content_height(LYRICS)
                    .build();
                let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                buttons.append(&text.from_file);
                buttons.append(&text.remove);
                let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
                all.append(&scrolled);
                all.append(&text.message);
                all.append(&buttons);
                all.upcast()
            }
            _ => self.main(),
        }
    }

    /// The part that text is typed into, or else the one that has the focus.
    fn text_widget(&self) -> gtk::Widget {
        let within = self.entry().and_then(EditableExt::delegate);
        within.map_or_else(|| self.main(), Cast::upcast)
    }

    /// Keep track of whether an input method is composing a text, and of whether the clipboard was
    /// asked for one. GTK does not tell when that arrives.
    fn watch(&self) -> (Rc<Cell<bool>>, Rc<Cell<bool>>) {
        let composing = Rc::<Cell<bool>>::default();
        let pasting = Rc::<Cell<bool>>::default();
        let widget = self.text_widget();
        let compose = {
            let composing = Rc::clone(&composing);
            move |text: &str| composing.set(!text.is_empty())
        };
        let paste = {
            let pasting = Rc::clone(&pasting);
            move || pasting.set(true)
        };
        // The middle button pastes the text that is selected elsewhere.
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_MIDDLE)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        click.connect_pressed({
            let paste = paste.clone();
            move |_, _, _, _| paste()
        });
        if let Some(text) = widget.downcast_ref::<gtk::Text>() {
            text.connect_preedit_changed(move |_, text| compose(text));
            text.connect_paste_clipboard(move |_| paste());
        } else if let Some(view) = widget.downcast_ref::<gtk::TextView>() {
            view.connect_preedit_changed(move |_, text| compose(text));
            view.connect_paste_clipboard(move |_| paste());
        } else {
            return (composing, pasting);
        }
        widget.add_controller(click);
        (composing, pasting)
    }

    fn entry(&self) -> Option<&gtk::Entry> {
        match self {
            Self::Line(entry) | Self::Stars(entry, _) => Some(entry),
            _ => None,
        }
    }

    /// The text that is in it. Of one that is on or off, it is `shown` unless the user has changed
    /// it.
    fn text(&self, shown: &str) -> String {
        let switched = |is_on: bool| match is_on {
            is_on if is_on == (shown == ON) => shown.to_owned(),
            true => ON.to_owned(),
            false => String::new(),
        };
        match self {
            Self::Line(entry) | Self::Stars(entry, _) => entry.text().into(),
            Self::Lines(view) => {
                let buffer = view.buffer();
                let (start, end) = buffer.bounds();
                buffer.text(&start, &end, true).into()
            }
            Self::Lyrics(text) => text.get(),
            Self::Heart(button) => switched(button.is_active()),
            Self::Check(button) => switched(button.is_active()),
            Self::Pictures(_) => shown.to_owned(),
        }
    }

    fn set_text(&self, text: &str) {
        match self {
            Self::Line(entry) | Self::Stars(entry, _) => entry.set_text(text),
            Self::Lines(view) => {
                let buffer = view.buffer();
                buffer.begin_irreversible_action();
                buffer.set_text(text);
                buffer.end_irreversible_action();
                buffer.place_cursor(&buffer.start_iter());
            }
            Self::Lyrics(lyrics) => lyrics.show(text),
            Self::Heart(button) => button.set_active(text == ON),
            Self::Check(button) => button.set_active(text == ON),
            Self::Pictures(_) => {}
        }
    }

    fn set_editable(&self, editable: bool) {
        match self {
            Self::Line(entry) | Self::Stars(entry, _) => entry.set_editable(editable),
            Self::Lines(view) => view.set_editable(editable),
            Self::Lyrics(text) => {
                text.view.set_editable(editable);
                text.from_file
                    .set_sensitive(editable && text.view.is_sensitive());
                text.update();
            }
            Self::Heart(button) => button.set_sensitive(editable),
            Self::Check(button) => button.set_sensitive(editable),
            // The button keeps the focus while the user goes through the files, and says why.
            Self::Pictures(_) => {}
        }
    }
}

/// The rating with so many half stars.
pub(super) fn stars(halves: u8) -> String {
    tags::of_half_stars(halves)
}

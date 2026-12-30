//! **Tags from File Name**: the pattern, the options for this time, and what would change.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use gtk::{
    accessible::{Property, Relation},
    gio, glib,
    pango::EllipsizeMode,
    prelude::*,
    subclass::prelude::ObjectSubclassIsExt,
};
use media_organizer::{
    folder::{
        Records,
        names::{self, Conversion, Found, Options, Outcome, Reader, Reading},
        printable_string,
    },
    grid::{Grid, RecordId},
    tags::Field,
    tr, tr_count, tr_in,
};

use super::{Cells, changed};
use crate::ui::{TRAILING, dialog, icons::Icon, key_file};

/// How long to count what would change before letting other work run.
const SLICE: Duration = Duration::from_millis(4);

/// Patterns that the names of many files follow. The first one is there until another is used.
const PATTERNS: [&str; 5] = [
    "%track% - %title%",
    "%track%. %title%",
    "%track% %title%",
    "%artist% - %title%",
    "%track% - %artist% - %title%",
];

/// Where the settings file has the pattern that was used last.
const GROUP: &str = "File Names";
const KEY: &str = "pattern";

/// What a column of the preview shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Part {
    /// The names as they are.
    Original,
    /// The names after the cleanup.
    Cleaned,
    /// Whether the file is skipped, or how much changes.
    Result,
    /// The value for a tag.
    Tag(Field),
}

/// A text in the preview.
#[derive(Default)]
struct Text {
    shown: String,
    /// Whether nothing happens to the cell.
    dim: bool,
}

struct Preview {
    cells: Cells,
    /// The files to read the names of.
    records: Rc<[RecordId]>,
    choices: Choices,
    reader: RefCell<Reader>,
    list: gtk::ColumnView,
    /// The columns for the tags in the pattern.
    tags: RefCell<Vec<(Field, gtk::ColumnViewColumn)>>,
    cleaned: gtk::ColumnViewColumn,
    /// The cells in view, whose text follows each change.
    items: RefCell<Vec<(gtk::ListItem, Part)>>,
    summary: gtk::Label,
    /// Can be chosen while the preview is up to date, so it does what the preview shows.
    apply: glib::WeakRef<gtk::Button>,
    counting: Cell<Option<glib::SourceId>>,
}

/// The options of the dialog, which last for one run.
struct Choices {
    cleanup: gtk::CheckButton,
    folders: gtk::CheckButton,
    overwrite: gtk::CheckButton,
}

/// Open the dialog over `parent` for the files with a selected cell, or for all files if there is
/// only one such cell.
pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window) {
    let start = last_pattern(cells).unwrap_or_else(|| PATTERNS[0].to_owned());
    let mut options = cells.name_options();
    options.folders |= start.contains('/');
    let mut controls = None;
    let (dialog, apply) = cells.build_dialog(
        parent,
        Icon::Rename,
        tr!("Tags from File Name"),
        |content| {
            let (pattern, status) = pattern_row(content, cells);
            pattern.set_text(&start);
            let choices = Choices::new(content, &options);
            let preview = Preview::new(content, cells, choices, options);
            controls = Some((pattern.clone(), status, Rc::clone(&preview)));
            Box::new(move |grid| {
                let done = preview.apply(grid);
                Ok(match preview.remember(&pattern.text()) {
                    Ok(()) => done,
                    Err(reason) => tr!(
                        // Translators: {done} says what has changed, such as “3 cells changed”.
                        "{done}. Could not remember the pattern. {reason}",
                        done,
                        reason
                    ),
                })
            })
        },
    );
    let Some((pattern, status, preview)) = controls else {
        return;
    };
    dialog.set_default_width(dialog::for_text(1000, gtk::Orientation::Horizontal));
    dialog::set_height(&dialog, 600);
    apply.set_tooltip_text(Some(tr!(
        "Change the cells. The files stay as they are until you save"
    )));
    preview.apply.set(Some(&apply));
    let update = Rc::new(glib::clone!(
        #[weak]
        preview,
        #[weak]
        pattern,
        move || {
            let problem = preview.update(&pattern.text());
            status.set_text(&problem.unwrap_or_default());
        }
    ));
    update();
    pattern.connect_changed(glib::clone!(
        #[strong]
        update,
        move |_| update()
    ));
    let Choices {
        cleanup,
        folders,
        overwrite,
    } = &preview.choices;
    for check in [cleanup, folders, overwrite] {
        check.connect_toggled(glib::clone!(
            #[strong]
            update,
            move |_| update()
        ));
    }
    follow_grid(&dialog, cells, &preview);
    dialog.present();
}

/// Show what changes in the grid while the dialog is open, as more files are read.
fn follow_grid(dialog: &gtk::Window, cells: &Cells, preview: &Rc<Preview>) {
    let weak = Rc::downgrade(preview);
    let at_once = cells.connect_changing(move || {
        if let Some(preview) = weak.upgrade() {
            preview.invalidate();
        }
    });
    let weak = Rc::downgrade(preview);
    let after = cells.connect_changed(move || {
        if let Some(preview) = weak.upgrade() {
            preview.refresh();
        }
    });
    let handlers = Cell::new(Some([at_once, after]));
    dialog.connect_destroy(glib::clone!(
        #[weak]
        cells,
        move |_| {
            for handler in handlers.take().into_iter().flatten() {
                cells.disconnect(handler);
            }
        }
    ));
}

/// The pattern that was used last.
fn last_pattern(cells: &Cells) -> Option<String> {
    let file = key_file::read(cells.imp().settings.get()?);
    file.string(GROUP, KEY).ok().map(String::from)
}

/// The field for the pattern with menus of common ones and of the tags, and the line below it that
/// says what the pattern lacks.
fn pattern_row(content: &gtk::Box, cells: &Cells) -> (gtk::Entry, gtk::Label) {
    let pattern = gtk::Entry::builder()
        .activates_default(true)
        .hexpand(true)
        .placeholder_text("%track% - %artist% - %title%")
        .build();
    let label = gtk::Label::builder()
        .label(tr!("_Pattern, without the extension"))
        .use_underline(true)
        .mnemonic_widget(&pattern)
        .xalign(0.0)
        .build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&pattern);
    let tags: Vec<_> = {
        let grid = cells.grid();
        let custom = grid
            .source::<Records>()
            .map(|records| records.columns().custom());
        custom
            .into_iter()
            .flat_map(|custom| {
                names::placeholders(custom).map(|(field, key)| {
                    let name = custom.display_name(field).to_owned();
                    let english = custom.english_name(field);
                    let search = format!("{name} {key} {english}").to_lowercase();
                    Placeholder { name, key, search }
                })
            })
            .collect()
    };
    row.append(&common_button(&pattern));
    row.append(&tag_button(&pattern, tags));
    let status = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build();
    pattern.update_relation(&[Relation::DescribedBy(&[status.upcast_ref()])]);
    for widget in [
        label.upcast_ref::<gtk::Widget>(),
        row.upcast_ref(),
        status.upcast_ref(),
    ] {
        content.append(widget);
    }
    (pattern, status)
}

/// A button with a menu of common patterns, which replaces the pattern with the chosen one.
fn common_button(pattern: &gtk::Entry) -> gtk::MenuButton {
    let menu = gio::Menu::new();
    for text in PATTERNS {
        let item = gio::MenuItem::new(Some(text), None);
        item.set_action_and_target_value(Some("pattern.use"), Some(&text.to_variant()));
        menu.append_item(&item);
    }
    let choose = gio::SimpleAction::new("use", Some(glib::VariantTy::STRING));
    choose.connect_activate(glib::clone!(
        #[weak]
        pattern,
        move |_, text| {
            if let Some(text) = text.and_then(glib::Variant::str) {
                pattern.set_text(text);
                pattern.grab_focus();
            }
        }
    ));
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(&choose);
    let button = gtk::MenuButton::builder()
        .label(tr!("Co_mmon Patterns"))
        .use_underline(true)
        .menu_model(&menu)
        .build();
    button.insert_action_group("pattern", Some(&actions));
    button
}

struct Placeholder {
    name: String,
    key: String,
    search: String,
}

/// A button with a list of all tags, which puts the placeholder of the chosen one in the pattern.
fn tag_button(pattern: &gtk::Entry, tags: Vec<Placeholder>) -> gtk::MenuButton {
    let search = gtk::SearchEntry::new();
    search.update_property(&[Property::Label(tr!("Find a tag"))]);
    let list = gtk::ListBox::new();
    list.update_property(&[Property::Label(tr!("Tags"))]);
    for tag in &tags {
        let label = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .ellipsize(EllipsizeMode::End)
                .build()
        };
        let (name, placeholder) = (label(&tag.name), label(&tag.key));
        name.set_hexpand(true);
        placeholder.add_css_class("dim-label");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&name);
        row.append(&placeholder);
        list.append(&row);
    }
    let (shown, keys): (Vec<_>, Vec<_>) = tags.into_iter().map(|tag| (tag.search, tag.key)).unzip();
    let index = |row: &gtk::ListBoxRow| usize::try_from(row.index()).ok();
    list.set_filter_func(glib::clone!(
        #[weak]
        search,
        #[upgrade_or]
        true,
        move |row| {
            let text = index(row).and_then(|index| shown.get(index));
            text.is_none_or(|text| text.contains(&search.text().to_lowercase()))
        }
    ));
    // `search-changed` comes a moment later, when Enter could have been pressed already.
    search.connect_changed(glib::clone!(
        #[weak]
        list,
        move |_| list.invalidate_filter()
    ));
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .width_request(360)
        .build();
    content.append(&search);
    content.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(280)
            .child(&list)
            .build(),
    );
    let popover = gtk::Popover::builder().child(&content).build();
    let choose = glib::clone!(
        #[weak]
        popover,
        #[weak]
        pattern,
        move |row: &gtk::ListBoxRow| {
            if let Some(placeholder) = index(row).and_then(|index| keys.get(index)) {
                pattern.delete_selection();
                let mut position = pattern.position();
                pattern.insert_text(placeholder, &mut position);
                popover.popdown();
                pattern.grab_focus_without_selecting();
                pattern.set_position(position);
            }
        }
    );
    // Enter takes the first tag that was found.
    search.connect_activate(glib::clone!(
        #[weak]
        list,
        #[strong]
        choose,
        move |_| {
            let mut rows = (0..).map_while(|index| list.row_at_index(index));
            if let Some(row) = rows.find(WidgetExt::is_child_visible) {
                choose(&row);
            }
        }
    ));
    list.connect_row_activated(move |_, row| choose(row));
    popover.connect_show(glib::clone!(
        #[weak]
        search,
        move |_| {
            search.set_text("");
            search.grab_focus();
        }
    ));
    gtk::MenuButton::builder()
        .label(tr!("_Insert Tag"))
        .use_underline(true)
        .popover(&popover)
        .build()
}

impl Choices {
    fn new(content: &gtk::Box, options: &Options) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 18);
        let check = |label, tooltip, on| {
            let check = gtk::CheckButton::builder()
                .label(label)
                .use_underline(true)
                .tooltip_text(tooltip)
                .active(on)
                .build();
            row.append(&check);
            check
        };
        let choices = Self {
            cleanup: check(
                tr!("Apply _cleanup rules"),
                tr!("Tidy names up before the pattern reads them"),
                options.cleanup,
            ),
            folders: check(
                tr!("Include parent _folders"),
                // Translators: Leave the words between % signs as they are.
                tr!("Let the pattern start with folders, as in %album%/%track% - %title%"),
                options.folders,
            ),
            overwrite: check(
                tr!("_Overwrite existing values"),
                tr!("Otherwise only empty cells get a value, and not the ones you have cleared"),
                options.overwrite,
            ),
        };
        content.append(&row);
        let rules: Vec<_> = options
            .rules
            .iter()
            .filter(|rule| rule.enabled)
            .map(ToString::to_string)
            .collect();
        let rules = if rules.is_empty() {
            tr!("No cleanup rule is on. Settings has them under File Names.").to_owned()
        } else {
            // Translators: {rules} lists the names of the rules that are on.
            tr!("Cleanup, from Settings: {rules}", rules = rules.join(" · "))
        };
        let rules = gtk::Label::builder()
            .label(rules)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build();
        choices
            .cleanup
            .update_relation(&[Relation::DescribedBy(&[rules.upcast_ref()])]);
        choices
            .cleanup
            .bind_property("active", &rules, "visible")
            .sync_create()
            .build();
        content.append(&rules);
        choices
    }
}

impl Preview {
    fn new(content: &gtk::Box, cells: &Cells, choices: Choices, options: Options) -> Rc<Self> {
        let records: Rc<[RecordId]> = cells.grid().chosen_records().into();
        let items = records
            .iter()
            .map(|record| glib::BoxedAnyObject::new(*record));
        let model: gio::ListStore = items.collect();
        let list = gtk::ColumnView::builder()
            .model(&gtk::NoSelection::new(Some(model)))
            .show_column_separators(true)
            .build();
        list.update_property(&[Property::Label(tr_in!("heading", "Preview"))]);
        let summary = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let preview = Rc::new_cyclic(|weak| {
            let column = |title, part, width| {
                let column = column(weak, title, part);
                column.set_fixed_width(width);
                list.append_column(&column);
                column
            };
            column(tr!("File name"), Part::Original, 220);
            let cleaned = column(tr!("After cleanup"), Part::Cleaned, 220);
            column(tr_in!("heading", "Result"), Part::Result, 215);
            Self {
                cells: cells.clone(),
                records,
                choices,
                reader: RefCell::new(Reader::without_pattern(options)),
                list: list.clone(),
                tags: RefCell::default(),
                cleaned,
                items: RefCell::default(),
                summary,
                apply: glib::WeakRef::new(),
                counting: Cell::default(),
            }
        });
        // Unlike the lists that scroll by themselves, this one can have a bar at the bottom.
        list.set_margin_bottom(TRAILING);
        content.append(
            &dialog::scrolled(&list)
                .vexpand(true)
                .has_frame(true)
                .min_content_height(160)
                .build(),
        );
        content.append(&preview.summary);
        preview
    }

    /// Read the names by these options. Returns what is wrong with the pattern, or why there is
    /// none yet.
    fn update(self: &Rc<Self>, pattern: &str) -> Option<String> {
        let options = Options {
            cleanup: self.choices.cleanup.is_active(),
            folders: self.choices.folders.is_active(),
            overwrite: self.choices.overwrite.is_active(),
            ..self.cells.name_options()
        };
        self.cleaned.set_visible(options.cleanup);
        let reader = Reader::new(&self.cells.grid(), pattern, options.clone());
        let (reader, problem) = match reader {
            Ok(reader) => (reader, None),
            Err(_) if pattern.is_empty() => {
                let problem =
                    tr!("Write the name with a tag in place of each value. %% stands for %.");
                (Reader::without_pattern(options), Some(problem.to_owned()))
            }
            Err(error) => {
                let problem = format!("{error}.");
                (Reader::without_pattern(options), Some(problem))
            }
        };
        let fields: Vec<_> = {
            let grid = self.cells.grid();
            let records = grid.source::<Records>();
            let name =
                |field| records.map(|records| records.columns().custom().display_name(field));
            let fields = reader.fields().iter();
            fields
                .filter_map(|&field| Some((field, name(field)?.to_owned())))
                .collect()
        };
        self.reader.replace(reader);
        let mut tags = self.tags.borrow_mut();
        let shown = tags.iter().map(|(field, _)| *field);
        if !shown.eq(fields.iter().map(|(field, _)| *field)) {
            for (_, column) in tags.drain(..) {
                self.list.remove_column(&column);
            }
            let weak = Rc::downgrade(self);
            tags.extend(fields.into_iter().map(|(field, name)| {
                let column = column(&weak, &name, Part::Tag(field));
                column.set_fixed_width(160);
                self.list.append_column(&column);
                (field, column)
            }));
        }
        drop(tags);
        self.refresh();
        problem
    }

    /// Show what the cells in view have now, and count again.
    fn refresh(self: &Rc<Self>) {
        for (item, part) in &*self.items.borrow() {
            self.fill(item, *part);
        }
        self.count();
    }

    fn fill(&self, item: &gtk::ListItem, part: Part) {
        let record = item.item().and_downcast::<glib::BoxedAnyObject>();
        let reading = record.and_then(|record| {
            let record = *record.borrow::<RecordId>();
            self.reader.borrow().read(&self.cells.grid(), record)
        });
        let pattern = !self.reader.borrow().fields().is_empty();
        let text = reading.map(|reading| text(&reading, part, pattern));
        let text = text.unwrap_or_default();
        if let Some(label) = item.child().and_downcast::<gtk::Label>() {
            label.set_text(&text.shown);
            label.set_tooltip_text(
                Some(&text.shown)
                    .filter(|text| !text.is_empty())
                    .map(|t| &**t),
            );
            if text.dim {
                label.add_css_class("dim-label");
            } else {
                label.remove_css_class("dim-label");
            }
        }
    }

    /// Add up what would change. A long list takes several turns, and **Apply** waits for them.
    fn count(self: &Rc<Self>) {
        self.invalidate();
        if self.reader.borrow().fields().is_empty() {
            self.summary.set_text(&tr_count!(
                "{files} file",
                "{files} files",
                files = self.records.len()
            ));
            return;
        }
        let (mut next, mut total) = (0, Conversion::default());
        if self.count_on(&mut next, &mut total) {
            return;
        }
        self.summary.set_text(tr!("Counting the changes…"));
        let weak = Rc::downgrade(self);
        self.counting.set(Some(glib::idle_add_local(move || {
            let Some(preview) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !preview.count_on(&mut next, &mut total) {
                return glib::ControlFlow::Continue;
            }
            preview.counting.set(None);
            glib::ControlFlow::Break
        })));
    }

    /// Count for a moment, from the file at `next` on. Returns whether all are counted, which makes
    /// the preview complete.
    fn count_on(&self, next: &mut usize, total: &mut Conversion) -> bool {
        let end = Instant::now() + SLICE;
        let reader = self.reader.borrow();
        let grid = self.cells.grid();
        while let Some(record) = self.records.get(*next) {
            if let Some(reading) = reader.read(&grid, *record) {
                total.add(&reading);
            }
            *next += 1;
            if Instant::now() > end {
                break;
            }
        }
        let done = *next == self.records.len();
        if done {
            let cells = match total.changed {
                0 => tr!("No cells would change").to_owned(),
                cells => tr_count!(
                    "{cells} cell would change",
                    "{cells} cells would change",
                    cells
                ),
            };
            self.summary.set_text(&summary(cells, *total));
            self.allow(true);
        }
        done
    }

    /// Keep **Apply** from doing anything else than what the preview shows, until that is up to
    /// date.
    fn invalidate(&self) {
        self.stop_counting();
        self.allow(false);
    }

    fn allow(&self, apply: bool) {
        if let Some(button) = self.apply.upgrade() {
            button.set_sensitive(apply);
        }
    }

    fn stop_counting(&self) {
        if let Some(source) = self.counting.take() {
            source.remove();
        }
    }

    fn apply(&self, grid: &mut Grid) -> String {
        let result = self.reader.borrow().apply(grid, &self.records);
        summary(changed(result.changed), result)
    }

    /// Start with this pattern the next time.
    fn remember(&self, pattern: &str) -> Result<(), String> {
        let Some(path) = self.cells.imp().settings.get() else {
            return Ok(());
        };
        key_file::change(path, |file| file.set_string(GROUP, KEY, pattern))
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop_counting();
    }
}

/// What was done to the cells, with the values and files that are left alone.
fn summary(cells: String, conversion: Conversion) -> String {
    let mut parts = vec![cells];
    if conversion.kept > 0 {
        parts.push(tr_count!(
            // Translators: These existing values are not overwritten.
            "{values} value kept",
            "{values} values kept",
            values = conversion.kept
        ));
    }
    if conversion.skipped > 0 {
        parts.push(tr_count!(
            "{files} file skipped",
            "{files} files skipped",
            files = conversion.skipped
        ));
    }
    parts.join(" · ")
}

/// A column of the preview.
fn column(preview: &Weak<Preview>, title: &str, part: Part) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    let item = |item: &glib::Object| item.downcast_ref::<gtk::ListItem>().cloned();
    factory.connect_setup(move |_, object| {
        if let Some(item) = item(object) {
            let label = gtk::Label::builder()
                .xalign(0.0)
                // The end of a path says the most.
                .ellipsize(EllipsizeMode::Middle)
                .build();
            item.set_child(Some(&label));
        }
    });
    let weak = Weak::clone(preview);
    factory.connect_bind(move |_, object| {
        if let (Some(preview), Some(item)) = (weak.upgrade(), item(object)) {
            preview.fill(&item, part);
            preview.items.borrow_mut().push((item, part));
        }
    });
    let weak = Weak::clone(preview);
    factory.connect_unbind(move |_, object| {
        if let (Some(preview), Some(item)) = (weak.upgrade(), item(object)) {
            preview
                .items
                .borrow_mut()
                .retain(|(other, _)| *other != item);
        }
    });
    gtk::ColumnViewColumn::builder()
        .title(title)
        .factory(&factory)
        .resizable(true)
        .build()
}

/// What a column says about a file.
fn text(reading: &Reading, part: Part, pattern: bool) -> Text {
    let text = |shown: &str, dim| Text {
        shown: printable_string(shown),
        dim,
    };
    let found = reading.found.as_ref();
    match part {
        Part::Original => text(&reading.names.original, false),
        Part::Cleaned => text(
            &reading.names.cleaned,
            reading.names.cleaned == reading.names.original,
        ),
        Part::Result if !pattern => Text::default(),
        Part::Result => match found {
            Ok(found) => {
                let mut total = Conversion::default();
                total.add(reading);
                let mut parts = Vec::new();
                if total.changed > 0 {
                    parts.push(tr_count!(
                        "{changes} change",
                        "{changes} changes",
                        changes = total.changed
                    ));
                }
                if total.kept > 0 {
                    parts.push(tr_count!(
                        // Translators: How many existing values are not overwritten.
                        "{values} kept",
                        "{values} kept",
                        values = total.kept
                    ));
                }
                let lost = found
                    .iter()
                    .filter(|found| found.outcome == Outcome::NoPlace);
                let lost = lost.count();
                if lost > 0 {
                    parts.push(tr_count!(
                        // Translators: How many values have no place in the file.
                        "{values} without a place",
                        "{values} without a place",
                        values = lost
                    ));
                }
                if parts.is_empty() {
                    return text(tr!("No change"), true);
                }
                text(&parts.join(" · "), total.changed == 0)
            }
            Err(skip) => text(&tr!("Skipped: {reason}", reason = skip.reason()), true),
        },
        Part::Tag(field) => {
            let found = found.ok().and_then(|found| {
                let mut found = found.iter();
                found.find(|found| found.field == field)
            });
            let Some(Found {
                old, new, outcome, ..
            }) = found
            else {
                return Text::default();
            };
            match outcome {
                Outcome::Change if old.is_empty() => text(new, false),
                Outcome::Change => text(&format!("{old} → {new}"), false),
                Outcome::Same => text(new, true),
                Outcome::Keep if old.is_empty() => {
                    // Translators: {new} is the value that the cell does not get.
                    text(&tr!("{new} · stays empty", new), true)
                }
                // Translators: {new} is the value that the cell does not get. It has {old}.
                Outcome::Keep => text(&tr!("{new} · keeps {old}", new, old), true),
                Outcome::NoPlace => {
                    // Translators: {new} is the value that the file cannot take.
                    text(&tr!("{new} · no place in this file", new), true)
                }
            }
        }
    }
}

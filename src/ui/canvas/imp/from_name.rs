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
    subclass::prelude::*,
};
use slop_media_organizer::{
    folder::{
        Records,
        names::{self, Conversion, Found, Options, Outcome, Reader, Reading},
        printable_string,
    },
    grid::{Grid, RecordId},
    tags::Field,
};

use super::{super::Canvas as Widget, Canvas, bulk::changed};
use crate::ui::{TRAILING, dialog, editor::count, icons::Icon};

/// How long to count what would change before letting other work run.
const SLICE: Duration = Duration::from_millis(4);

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
    canvas: glib::WeakRef<Widget>,
    /// The rows with a selected cell.
    records: Rc<[RecordId]>,
    choices: Choices,
    reader: RefCell<Reader>,
    list: gtk::ColumnView,
    /// The columns for the tags in the pattern.
    tags: RefCell<Vec<(Field, gtk::ColumnViewColumn)>>,
    cleaned: gtk::ColumnViewColumn,
    /// The cells in view, whose text follows each change.
    cells: RefCell<Vec<(gtk::ListItem, Part)>>,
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

pub(super) fn open(imp: &Canvas) {
    let options = imp.name_options.borrow().clone();
    let mut controls = None;
    let dialog = imp.build_dialog(Icon::Rename, "Tags from File Name", |content| {
        let (pattern, status) = pattern_row(content, imp);
        let choices = Choices::new(content, &options);
        let preview = Preview::new(content, imp, choices, options);
        controls = Some((pattern, status, Rc::clone(&preview)));
        Box::new(move |grid| Ok(preview.apply(grid)))
    });
    let (Some((dialog, apply)), Some((pattern, status, preview))) = (dialog, controls) else {
        return;
    };
    dialog.set_default_size(1000, 600);
    apply.set_tooltip_text(Some(
        "Change the cells. The files stay as they are until you save",
    ));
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
    follow_grid(&dialog, &imp.obj(), &preview);
    dialog.present();
}

/// Show what changes in the grid while the dialog is open, as more files are read.
fn follow_grid(dialog: &gtk::Window, canvas: &Widget, preview: &Rc<Preview>) {
    let weak = Rc::downgrade(preview);
    let at_once = canvas.connect_local("grid-changed", false, move |_| {
        if let Some(preview) = weak.upgrade() {
            preview.invalidate();
        }
        None
    });
    let weak = Rc::downgrade(preview);
    let after = canvas.connect_grid_changed(move || {
        if let Some(preview) = weak.upgrade() {
            preview.refresh();
        }
    });
    let handlers = Cell::new(Some([at_once, after]));
    dialog.connect_destroy(glib::clone!(
        #[weak]
        canvas,
        move |_| {
            for handler in handlers.take().into_iter().flatten() {
                canvas.disconnect(handler);
            }
        }
    ));
}

/// The field for the pattern with a menu of the tags, and the line below it that says what the
/// pattern lacks.
fn pattern_row(content: &gtk::Box, canvas: &Canvas) -> (gtk::Entry, gtk::Label) {
    let pattern = gtk::Entry::builder()
        .activates_default(true)
        .hexpand(true)
        .placeholder_text("%track% - %artist% - %title%")
        .build();
    let label = gtk::Label::builder()
        .label("_Pattern, without the extension")
        .use_underline(true)
        .mnemonic_widget(&pattern)
        .xalign(0.0)
        .build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&pattern);
    let tags: Vec<_> = {
        let grid = canvas.grid().borrow();
        let records = grid.source::<Records>().into_iter();
        let tags = records.flat_map(|records| names::placeholders(records.columns().custom()));
        tags.map(|(name, placeholder)| (name.to_owned(), placeholder))
            .collect()
    };
    row.append(&tag_button(&pattern, &tags));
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

/// A button with a list of all tags, which puts the placeholder of the chosen one in the pattern.
fn tag_button(pattern: &gtk::Entry, tags: &[(String, String)]) -> gtk::MenuButton {
    let search = gtk::SearchEntry::new();
    search.update_property(&[Property::Label("Find a tag")]);
    let list = gtk::ListBox::new();
    list.update_property(&[Property::Label("Tags")]);
    for (name, placeholder) in tags {
        let label = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .ellipsize(EllipsizeMode::End)
                .build()
        };
        let (name, placeholder) = (label(name), label(placeholder));
        name.set_hexpand(true);
        placeholder.add_css_class("dim-label");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&name);
        row.append(&placeholder);
        list.append(&row);
    }
    let shown: Rc<[String]> = tags
        .iter()
        .map(|(name, placeholder)| format!("{name} {placeholder}").to_lowercase())
        .collect();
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
        #[to_owned]
        tags,
        move |row: &gtk::ListBoxRow| {
            if let Some((_, placeholder)) = index(row).and_then(|index| tags.get(index)) {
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
        .label("_Insert Tag")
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
                "Apply _cleanup rules",
                "Tidy names up before the pattern reads them",
                options.cleanup,
            ),
            folders: check(
                "Include parent _folders",
                "Let the pattern start with folders, as in %album%/%track% - %title%",
                options.folders,
            ),
            overwrite: check(
                "_Overwrite existing values",
                "Otherwise only empty cells get a value, and not the ones you have cleared",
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
            "No cleanup rule is on. Settings has them under File Names.".to_owned()
        } else {
            format!("Cleanup, from Settings: {}", rules.join(" · "))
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
    fn new(content: &gtk::Box, canvas: &Canvas, choices: Choices, options: Options) -> Rc<Self> {
        let records: Rc<[RecordId]> = canvas.grid().borrow().touched_records().into();
        let items = records
            .iter()
            .map(|record| glib::BoxedAnyObject::new(*record));
        let model: gio::ListStore = items.collect();
        let list = gtk::ColumnView::builder()
            .model(&gtk::NoSelection::new(Some(model)))
            .show_column_separators(true)
            .build();
        list.update_property(&[Property::Label("Preview")]);
        let summary = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let preview = Rc::new_cyclic(|weak| {
            let column = |title, part, width| {
                let column = column(weak, title, part);
                column.set_fixed_width(width);
                list.append_column(&column);
                column
            };
            column("File name", Part::Original, 220);
            let cleaned = column("After cleanup", Part::Cleaned, 220);
            column("Result", Part::Result, 200);
            Self {
                canvas: canvas.obj().downgrade(),
                records,
                choices,
                reader: RefCell::new(Reader::without_pattern(options)),
                list: list.clone(),
                tags: RefCell::default(),
                cleaned,
                cells: RefCell::default(),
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
        let canvas = self.canvas.upgrade()?;
        let options = Options {
            cleanup: self.choices.cleanup.is_active(),
            folders: self.choices.folders.is_active(),
            overwrite: self.choices.overwrite.is_active(),
            ..canvas.imp().name_options.borrow().clone()
        };
        self.cleaned.set_visible(options.cleanup);
        let reader = canvas.read_grid(|grid| Reader::new(grid, pattern, options.clone()));
        let (reader, problem) = match reader {
            Ok(reader) => (reader, None),
            Err(_) if pattern.is_empty() => {
                let problem = "Write the name with a tag in place of each value. %% stands for %.";
                (Reader::without_pattern(options), Some(problem.to_owned()))
            }
            Err(error) => {
                let problem = format!("{error}.");
                (Reader::without_pattern(options), Some(problem))
            }
        };
        let fields: Vec<_> = canvas.read_grid(|grid| {
            let records = grid.source::<Records>();
            let name = |field| records.map(|records| records.columns().custom().name(field));
            let fields = reader.fields().iter();
            fields
                .filter_map(|&field| Some((field, name(field)?.to_owned())))
                .collect()
        });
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
        for (item, part) in &*self.cells.borrow() {
            self.fill(item, *part);
        }
        self.count();
    }

    fn fill(&self, item: &gtk::ListItem, part: Part) {
        let record = item.item().and_downcast::<glib::BoxedAnyObject>();
        let reading = record.and_then(|record| {
            let canvas = self.canvas.upgrade()?;
            let record = *record.borrow::<RecordId>();
            canvas.read_grid(|grid| self.reader.borrow().read(grid, record))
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
            let files = count(self.records.len(), "file", "files");
            self.summary.set_text(&format!("{files} selected"));
            return;
        }
        let (mut next, mut total) = (0, Conversion::default());
        if self.count_on(&mut next, &mut total) {
            return;
        }
        self.summary.set_text("Counting the changes…");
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
        let Some(canvas) = self.canvas.upgrade() else {
            return true;
        };
        let end = Instant::now() + SLICE;
        let reader = self.reader.borrow();
        let done = canvas.read_grid(|grid| {
            while let Some(record) = self.records.get(*next) {
                if let Some(reading) = reader.read(grid, *record) {
                    total.add(&reading);
                }
                *next += 1;
                if Instant::now() > end {
                    break;
                }
            }
            *next == self.records.len()
        });
        if done {
            let cells = match total.changed {
                0 => "No cells would change".to_owned(),
                cells => format!("{} would change", count(cells, "cell", "cells")),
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
        let result = self.reader.borrow().apply(grid);
        summary(changed(result.changed), result)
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
        parts.push(format!(
            "{} kept",
            count(conversion.kept, "value", "values")
        ));
    }
    if conversion.skipped > 0 {
        parts.push(format!(
            "{} skipped",
            count(conversion.skipped, "file", "files")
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
            preview.cells.borrow_mut().push((item, part));
        }
    });
    let weak = Weak::clone(preview);
    factory.connect_unbind(move |_, object| {
        if let (Some(preview), Some(item)) = (weak.upgrade(), item(object)) {
            preview
                .cells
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
                    parts.push(count(total.changed, "change", "changes"));
                }
                if total.kept > 0 {
                    parts.push(format!("{} kept", total.kept));
                }
                let lost = found
                    .iter()
                    .filter(|found| found.outcome == Outcome::NoPlace);
                let lost = lost.count();
                if lost > 0 {
                    parts.push(format!("{lost} without a place"));
                }
                if parts.is_empty() {
                    return text("No change", true);
                }
                text(&parts.join(" · "), total.changed == 0)
            }
            Err(skip) => text(&format!("Skipped: {}", skip.reason()), true),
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
                Outcome::Keep if old.is_empty() => text(&format!("{new} · stays empty"), true),
                Outcome::Keep => text(&format!("{new} · keeps {old}"), true),
                Outcome::NoPlace => text(&format!("{new} · no place in this file"), true),
            }
        }
    }
}

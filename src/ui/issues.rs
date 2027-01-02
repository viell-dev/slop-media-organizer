//! The lists of issues and save changes, with a way back to their files.

use std::{path::PathBuf, rc::Rc};

use gtk::{accessible::Property, gdk, gio, glib, pango, prelude::*};
use media_organizer::{
    folder::Changed,
    grid::RecordId,
    issues::{self, Issue},
    tags::{Field, SaveChange, Split, TagKind},
    tr, tr_count, tr_mark,
    translation::{find, quoted},
};

use super::{
    appearance::Panel, context_menu, dialog, file_manager, icons::Icon, key_file, show_hand,
};

pub(super) const EDITOR_TITLE: &str = tr_mark!("Tag editor issues");
pub(super) const LIBRARY_TITLE: &str = tr_mark!("Library issues");
pub(super) const GAIN_TITLE: &str = tr_mark!("ReplayGain issues");
const CHANGES: &str = tr_mark!("Save Information");
const GROUP: &str = "Tag Editor";
const OTHER: &str = "show-other-changes";
/// The commands in the context menu.
const SHOW: &str = "issues.show";
const COPY: &str = "issues.copy";
const COPY_KEY: &str = "<Control>c";

/// The button that opens a list, dim until there is something to show.
#[derive(Clone)]
pub(super) struct ListButton {
    pub(super) widget: gtk::Button,
    label: gtk::Label,
}

impl ListButton {
    pub(super) fn issues() -> Self {
        let button = Self::with_icon(Icon::Warning, "issues");
        button.set_count(0);
        button
    }

    pub(super) fn info() -> Self {
        let button = Self::with_icon(Icon::Info, "save-info");
        button.label.set_text(tr!("Info"));
        button.set_files(0);
        button
    }

    fn with_icon(icon: Icon, class: &str) -> Self {
        let label = gtk::Label::new(None);
        let content = gtk::Box::builder().spacing(6).build();
        content.append(&icon.image());
        content.append(&label);
        let widget = gtk::Button::builder()
            .child(&content)
            .css_classes([class])
            .focus_on_click(false)
            .build();
        show_hand(&widget);
        Self { widget, label }
    }

    pub(super) fn set_count(&self, issues: usize) {
        let text = if issues > 0 {
            tr_count!("{issues} issue", "{issues} issues", issues)
        } else {
            tr!("No issues").to_owned()
        };
        self.label.set_text(&text);
        self.update(issues, &text);
    }

    pub(super) fn set_files(&self, files: usize) {
        let text = if files == 0 {
            tr!("A save does nothing beyond the edits that are shown").to_owned()
        } else {
            tr_count!(
                "Edits in hidden columns, pictures, values only in the library and other changes on \
                 save · {files} file",
                "Edits in hidden columns, pictures, values only in the library and other changes on \
                 save · {files} files",
                files
            )
        };
        self.update(files, &text);
    }

    fn update(&self, number: usize, text: &str) {
        self.widget.set_sensitive(number > 0);
        self.widget.set_tooltip_text(Some(text));
        self.widget.update_property(&[Property::Label(text)]);
    }

    /// The button whose widget is `widget`.
    #[cfg(test)]
    pub(super) fn of(widget: gtk::Button) -> Self {
        let label = widget.child().and_then(|content| content.last_child());
        let label = label.and_downcast().unwrap();
        Self { widget, label }
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        if self.widget.is_sensitive() {
            let text = self.widget.tooltip_text().unwrap();
            let number = text.rsplit(" · ").next().unwrap();
            let number = number.split(' ').next().unwrap();
            number.trim_start_matches('⟦').parse().unwrap()
        } else {
            0
        }
    }
}

/// List `issues`, the first of `total` there are, in a window called `title` over `parent`. Each
/// comes with the file it is about, if the list behind the window has one. **Show in List** closes
/// the window and passes the files of the selected issues to `show`, in the order listed and each
/// once. Closing it any other way changes nothing.
pub(super) fn open<T: Copy + PartialEq + 'static>(
    parent: &gtk::Window,
    title: &'static str,
    issues: Vec<(Issue, Option<T>)>,
    total: usize,
    show: impl Fn(Vec<T>) + 'static,
) -> gtk::Window {
    let listed = issues.len();
    let (rows, files): (Vec<_>, _) = issues.into_iter().unzip();
    let note = if total > listed {
        tr!("The first {listed} of {total} issues", listed, total)
    } else {
        tr_count!("{issues} issue", "{issues} issues", issues = total)
    };
    let label = gtk::Label::builder()
        .label(note)
        .xalign(1.0)
        .wrap(true)
        .hexpand(true)
        .build();
    let (window, selection) = list_window(
        parent,
        Icon::Warning,
        find(title),
        &label,
        None,
        files,
        show,
    );
    fill(
        &selection,
        rows.into_iter().enumerate().map(|(index, issue)| Row {
            index,
            title: issue.title(),
            path: issue.path().to_owned(),
            text: issue.reason().into_owned(),
            detail: issue.detail().map(std::borrow::Cow::into_owned),
        }),
    );
    window.present();
    window
}

/// One entry per file, with the same snapshot on either side of the toggle.
pub(super) fn preview(
    parent: &gtk::Window,
    previews: Vec<Changed>,
    settings: PathBuf,
    show: impl Fn(Vec<RecordId>) + 'static,
) {
    let is_on = key_file::read(&settings)
        .boolean(GROUP, OTHER)
        .unwrap_or(false);
    // An empty list would not say what the button to open it has lit up for.
    let active = is_on
        || previews
            .iter()
            .all(|it| Row::preview(0, it, false).is_none());
    let toggle = gtk::CheckButton::builder()
        .label(tr!("Show _other changes"))
        .use_underline(true)
        .active(active)
        .build();
    let others = previews
        .iter()
        .filter(|changed| !changed.preview.other.is_empty())
        .count();
    let note = tr_count!("({files} file)", "({files} files)", files = others);
    let note = gtk::Label::new(Some(&note));
    let name = tr_count!(
        "Show other changes in {files} file",
        "Show other changes in {files} files",
        files = others
    );
    toggle.update_property(&[Property::Label(&name)]);
    note.add_css_class("dim-label");
    let options = gtk::Box::builder()
        .spacing(6)
        .hexpand(true)
        .halign(gtk::Align::End)
        .build();
    options.append(&toggle);
    options.append(&note);
    let files = previews
        .iter()
        .map(|changed| Some(changed.record))
        .collect();
    let empty = gtk::Label::builder()
        .label(tr!(
            "There are no edits in hidden columns or pictures and no values only in the library."
        ))
        .vexpand(true)
        .css_classes(["dim-label"])
        .build();
    let empty = Some(&empty);
    let (window, selection) = list_window(
        parent,
        Icon::Info,
        find(CHANGES),
        &options,
        empty,
        files,
        show,
    );
    let update = move |all| {
        let rows = previews
            .iter()
            .enumerate()
            .filter_map(|(index, changed)| Row::preview(index, changed, all));
        fill(&selection, rows);
    };
    update(active);
    toggle.connect_toggled(move |toggle| {
        let active = toggle.is_active();
        update(active);
        if let Err(error) =
            key_file::change(&settings, |file| file.set_boolean(GROUP, OTHER, active))
        {
            note.set_text(&tr!("Could not save setting: {error}", error));
            note.set_wrap(true);
        }
    });
    window.present();
}

/// One block in either window. The index refers to the unfiltered file list.
struct Row {
    index: usize,
    title: String,
    path: PathBuf,
    text: String,
    detail: Option<String>,
}

impl Row {
    /// What it shows. The full message can be missing.
    fn lines(&self) -> [Option<String>; 4] {
        [
            Some(self.title.clone()),
            issues::place(&self.path).map(|path| tr!("Path: {path}", path)),
            Some(self.text.clone()),
            self.detail.clone(),
        ]
    }

    /// The text to copy. It has the full path, so that the file can be found by it.
    fn copied(&self) -> String {
        let mut lines = self.lines();
        lines[1] = Some(tr!("Path: {path}", path = issues::full(&self.path)));
        lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
    }

    fn preview(index: usize, changed: &Changed, all: bool) -> Option<Self> {
        let Changed {
            path,
            song,
            preview,
            ..
        } = changed;
        let hidden = preview.hidden.iter().map(|edit| {
            let split = edit.field.is_split();
            let [before, after] = [&edit.before, &edit.after].map(|values| display(values, split));
            format!("{}: {before} → {after}", edit.tag)
        });
        let library = preview.library.iter().map(|entry| {
            let split = entry.field.is_split();
            let [values, file] = [&entry.values, &entry.in_file].map(|v| display(v, split));
            let values = tr!(
                // Translators: {tag} is a tag, {values} are those that only the library has, and
                // {file} are those in the file.
                "{tag}: {values} · File: {file}",
                tag = entry.tag,
                values,
                file
            );
            format!("{values}\n{}.", entry.reason)
        });
        let pictures = preview.pictures.iter().map(change);
        let joined = preview.joined.iter().map(|edit| {
            tr!(
                "{tag} · This tag holds one value. Save writes {value}.",
                tag = edit.tag,
                value = display(&edit.after, false)
            )
        });
        let other = preview.other.iter().filter(|_| all).map(change);
        let sections = [
            (tr!("Edits in hidden columns"), hidden.collect::<Vec<_>>()),
            (Field::Pictures.display_name(), pictures.collect()),
            (tr!("Only in the library"), library.collect()),
            (tr!("Values saved together"), joined.collect()),
            (tr!("Other changes"), other.collect()),
        ];
        let mut sections = sections.into_iter().filter(|(_, lines)| !lines.is_empty());
        let (title, mut lines) = sections.next()?;
        for (title, more) in sections {
            lines.push(format!("\n{title}"));
            lines.extend(more);
        }
        Some(Self {
            index,
            title: issues::file_title(title, path, *song),
            path: path.to_owned(),
            text: lines.join("\n").replace('\0', "␀"),
            detail: None,
        })
    }
}

fn display(values: &[String], split: bool) -> String {
    if values.is_empty() {
        return tr!("(empty)").to_owned();
    }
    let quoted = values.iter().map(|value| {
        if split && let Some(split) = Split::new(value) {
            // Quote the names and leave the text around them as the artist wrote it.
            return split
                .parts()
                .enumerate()
                .map(|(index, part)| {
                    if index % 2 == 1 {
                        quoted(part)
                    } else {
                        part.to_owned()
                    }
                })
                .collect::<String>();
        }
        quoted(value)
    });
    quoted.collect::<Vec<_>>().join(", ")
}

fn change(change: &SaveChange) -> String {
    match change {
        // Translators: {format} is what a save adds to the file, such as ID3v2.
        SaveChange::Add(kind) => tr!("Add {format}", format = kind.name()),
        SaveChange::Remove(kind) => {
            let format = match kind {
                TagKind::Mp4Gnre => "MP4",
                kind => kind.name(),
            };
            // Translators: {format} is what a save removes from the file, such as APEv1.
            tr!("Remove {format}", format)
        }
        SaveChange::Mp4Genre => format!("{} (MP4 · gnre → ©gen)", Field::Genre.display_name()),
        SaveChange::Convert(old, new) => tr!(
            // Translators: {old} and {new} are formats of tags, such as APEv1 and APEv2.
            "Convert {old} to {new}",
            old = old.name(),
            new = new.name()
        ),
        SaveChange::Subtracks(lists) => subtracks(lists),
        SaveChange::MoveSubtracks { from, to } => tr!(
            // Translators: {from} and {to} are lists, such as “list in CUESHEET” and “CUE
            // sheet beside it”.
            "Subtracks: move from the {from} to the {to}",
            from,
            to
        ),
        SaveChange::CopySubtracks { from, to } => tr!(
            // Translators: {from} and {to} are fields, such as “RIFF INFO · SBTR”.
            "Subtracks: copy the list from {from} to {to}",
            from = format!("{} · {}", from.0.name(), from.1),
            to = format!("{} · {}", to.0.name(), to.1)
        ),
        SaveChange::Field {
            kind,
            tag,
            key,
            before,
            after,
        } => {
            let (kind, key) = match kind {
                TagKind::Mp4Gnre if key == "©gen" => (TagKind::Mp4, "gnre"),
                TagKind::Mp4Gnre => (TagKind::Mp4, key.as_str()),
                _ => (*kind, key.as_str()),
            };
            let (label, split) = match tag {
                Some((field, name)) => (
                    format!("{name} ({} · {key})", kind.name()),
                    field.is_split(),
                ),
                None => (key.to_owned(), false),
            };
            format!(
                "{label}: {} → {}",
                display(before, split),
                display(after, split)
            )
        }
    }
}

/// The lists of subtracks that a save changes besides the one that counts.
fn subtracks(lists: &[String]) -> String {
    match lists {
        [first, second, third] => tr!(
            // Translators: These are lists in the file, such as “list in CUESHEET”.
            "Subtracks: also change in the {first} and the {second} and the {third}",
            first,
            second,
            third
        ),
        [first, second] => tr!(
            // Translators: These are lists in the file, such as “list in CUESHEET”.
            "Subtracks: also change in the {first} and the {second}",
            first,
            second
        ),
        _ => tr!(
            // Translators: {list} is a list in the file, such as “list in CUESHEET”.
            "Subtracks: also change in the {list}",
            list = lists.join(", ")
        ),
    }
}

fn fill(selection: &gtk::MultiSelection, rows: impl Iterator<Item = Row>) {
    let model: gio::ListStore = rows.map(glib::BoxedAnyObject::new).collect();
    selection.set_model(Some(&model));
}

fn list_window<T: Copy + PartialEq + 'static>(
    parent: &gtk::Window,
    icon: Icon,
    title: &str,
    note: &impl IsA<gtk::Widget>,
    empty: Option<&gtk::Label>,
    files: Vec<Option<T>>,
    show: impl Fn(Vec<T>) + 'static,
) -> (gtk::Window, gtk::MultiSelection) {
    let selection = gtk::MultiSelection::new(None::<gio::ListStore>);
    let list = gtk::ListView::builder()
        .model(&selection)
        .show_separators(true)
        .build();
    list.set_factory(Some(&blocks(&list)));
    list.update_property(&[Property::Label(title)]);
    let body = dialog::scrolled(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .vexpand(true)
        .has_frame(true)
        .build();
    let close = gtk::Button::builder()
        .label(tr!("_Close"))
        .use_underline(true)
        .build();
    let show_button = gtk::Button::builder()
        .label(tr!("_Show in List"))
        .use_underline(true)
        .tooltip_text(tr!(
            "Close this window and select the chosen files in the list"
        ))
        .css_classes(["suggested-action"])
        .build();
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    controls.append(&show_button);
    controls.append(note);
    controls.append(&close);
    let (window, layout) = dialog::titled(parent, icon, title, 640);
    let actions = gio::SimpleActionGroup::new();
    window.insert_action_group("issues", Some(&actions));
    file_manager::install(&window);
    dialog::set_panel(&window, Panel::Files);
    dialog::set_height(&window, 480);
    if let Some(empty) = empty {
        layout.append(empty);
        selection.connect_items_changed(glib::clone!(
            #[weak]
            body,
            #[weak]
            empty,
            move |selection, _, _, _| {
                let any = selection.n_items() > 0;
                empty.set_visible(!any);
                body.set_visible(any);
            }
        ));
        body.set_visible(false);
    }
    layout.append(&body);
    layout.append(&controls);

    window.set_default_widget(Some(&show_button));
    dialog::close_on_click(&close, &window);
    connect_show(
        &window,
        &list,
        &selection,
        &show_button,
        &actions,
        files,
        show,
    );
    connect_copy(&window, &selection, &actions);
    list.connect_map(|list| {
        if list.model().is_some_and(|model| model.n_items() > 0) {
            list.scroll_to(0, gtk::ListScrollFlags::FOCUS, None);
        }
    });
    (window, selection)
}

/// Build the blocks of text in the list: what failed, the folder, which has its full path in its
/// tooltip, the reason, and the full message where it says more. A right-click opens the menu.
fn blocks(list: &gtk::ListView) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let menu = menu(list);
    let list = list.downgrade();
    factory.connect_setup(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let block = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        for class in ["heading", "dim-label", "", "dim-label"] {
            let line = gtk::Label::builder()
                .xalign(0.0)
                .halign(gtk::Align::Start)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .build();
            if !class.is_empty() {
                line.add_css_class(class);
            }
            let menu = menu.downgrade();
            context_menu::keep_tip_off(&line, move || {
                menu.upgrade().is_some_and(|menu| menu.is_visible())
            });
            block.append(&line);
        }
        let clicks = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        clicks.connect_pressed(glib::clone!(
            #[weak]
            item,
            #[weak]
            block,
            #[strong]
            list,
            #[weak]
            menu,
            move |clicks, _, x, y| {
                let Some(list) = list.upgrade() else { return };
                clicks.set_state(gtk::EventSequenceState::Claimed);
                select_for_menu(&list, item.position());
                offer(&menu, item.item().and_downcast().as_ref());
                context_menu::open(&menu, &block, x, y);
            }
        ));
        block.add_controller(clicks);
        item.set_child(Some(&block));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let (Some(issue), Some(block)) = (
            item.item().and_downcast::<glib::BoxedAnyObject>(),
            item.child(),
        ) else {
            return;
        };
        let row = issue.borrow::<Row>();
        let mut label = block.first_child().and_downcast::<gtk::Label>();
        for (index, text) in row.lines().iter().enumerate() {
            let Some(line) = label else {
                return;
            };
            line.set_text(text.as_deref().unwrap_or_default());
            line.set_visible(text.is_some());
            if index == 1 {
                line.set_tooltip_text(issues::folder(&row.path).as_deref());
            }
            label = line.next_sibling().and_downcast();
        }
        item.set_accessible_label(&row.title);
        item.set_accessible_description(&row.text);
    });
    factory
}

/// The context menu of the list, which also opens with the Menu key and Shift+F10.
fn menu(list: &gtk::ListView) -> gtk::PopoverMenu {
    let menu = context_menu::new(list, &[]);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        menu,
        #[weak]
        list,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, modifiers| {
            if !context_menu::opens(key, modifiers) {
                return glib::Propagation::Proceed;
            }
            let Some(row) = list.focus_child() else {
                return glib::Propagation::Proceed;
            };
            // As with a right-click, the menu acts on this issue if it is not selected.
            if !row.state_flags().contains(gtk::StateFlags::SELECTED) {
                let alone = (false, false).to_variant();
                row.activate_action("listitem.select", Some(&alone))
                    .expect("rows of a list can be selected");
            }
            let selection = list.model().and_downcast::<gtk::MultiSelection>();
            let first = selection.and_then(|selection| selected(&selection).into_iter().next());
            offer(&menu, first.as_ref());
            context_menu::open_for(&menu, &row);
            glib::Propagation::Stop
        }
    ));
    list.add_controller(keys);
    menu
}

/// Have the menu offer the commands for the selected issues. The file manager shows the file of only
/// one, which is `issue`.
fn offer(menu: &gtk::PopoverMenu, issue: Option<&glib::BoxedAnyObject>) {
    let show = gio::MenuItem::new(Some(tr!("Show in List")), Some(SHOW));
    let path = issue.map(|issue| issue.borrow::<Row>().path.clone());
    let select = file_manager::select_item(path.as_deref());
    let copy = gio::MenuItem::new(Some(tr!("Copy")), Some(COPY));
    copy.set_attribute_value("accel", Some(&COPY_KEY.to_variant()));
    context_menu::set(menu, &[show, select, copy]);
}

/// The menu acts on what is selected. Unless that includes the issue at `position`, select only
/// this one.
fn select_for_menu(list: &gtk::ListView, position: u32) {
    if let Some(selection) = list.model()
        && !selection.is_selected(position)
    {
        list.scroll_to(
            position,
            gtk::ListScrollFlags::SELECT | gtk::ListScrollFlags::FOCUS,
            None,
        );
    }
}

/// The selected entries, from the top.
fn selected(selection: &gtk::MultiSelection) -> Vec<glib::BoxedAnyObject> {
    let positions = selection.selection();
    (0..positions.size())
        .filter_map(|nth| {
            let position = positions.nth(u32::try_from(nth).ok()?);
            selection.item(position).and_downcast()
        })
        .collect()
}

/// Make the command in the menu and Ctrl+C put the text of the selected entries on the clipboard, with
/// an empty line between two of them.
fn connect_copy(
    window: &gtk::Window,
    selection: &gtk::MultiSelection,
    actions: &gio::SimpleActionGroup,
) {
    let copy = gio::SimpleAction::new("copy", None);
    copy.connect_activate(glib::clone!(
        #[weak]
        window,
        #[weak]
        selection,
        move |_, _| {
            let texts = selected(&selection).into_iter();
            let texts = texts.map(|item| item.borrow::<Row>().copied());
            let texts = texts.collect::<Vec<_>>();
            if !texts.is_empty() {
                window.clipboard().set_text(&texts.join("\n\n"));
            }
        }
    ));
    actions.add_action(&copy);
    let keys = gtk::ShortcutController::new();
    keys.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string(COPY_KEY),
        Some(gtk::NamedAction::new(COPY)),
    ));
    window.add_controller(keys);
}

/// Make the button, the command in the menu, and Enter and a double-click in the list, close the
/// window and pass the selected ones among `files` to `show`.
fn connect_show<T: Copy + PartialEq + 'static>(
    window: &gtk::Window,
    list: &gtk::ListView,
    selection: &gtk::MultiSelection,
    button: &gtk::Button,
    actions: &gio::SimpleActionGroup,
    files: Vec<Option<T>>,
    show: impl Fn(Vec<T>) + 'static,
) {
    let weak = selection.downgrade();
    let selected = Rc::new(move || -> Vec<T> {
        let Some(selection) = weak.upgrade() else {
            return Vec::new();
        };
        let mut selected: Vec<_> = selected(&selection)
            .into_iter()
            .filter_map(|item| files[item.borrow::<Row>().index])
            .collect();
        // Issues with the same file are listed together.
        selected.dedup();
        selected
    });
    let action = gio::SimpleAction::new("show", None);
    action.connect_activate(glib::clone!(
        #[weak]
        button,
        move |_, _| button.emit_clicked()
    ));
    actions.add_action(&action);
    let update = glib::clone!(
        #[weak]
        button,
        #[strong]
        selected,
        move || {
            let any = !selected().is_empty();
            button.set_sensitive(any);
            action.set_enabled(any);
        }
    );
    update();
    selection.connect_selection_changed({
        let update = update.clone();
        move |_, _, _| update()
    });
    selection.connect_items_changed(move |_, _, _, _| update());
    button.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| {
            let files = selected();
            // The list reaches this even while the button is insensitive.
            if !files.is_empty() {
                window.close();
                show(files);
            }
        }
    ));
    list.connect_activate(glib::clone!(
        #[weak]
        button,
        move |list, position| {
            // The keyboard can be on an issue that is not selected.
            select_for_menu(list, position);
            button.emit_clicked();
        }
    ));
}

/// The open list, for tests.
#[cfg(test)]
pub(super) struct Opened {
    pub(super) window: gtk::Window,
    pub(super) list: gtk::ListView,
    /// How many issues there are.
    pub(super) note: gtk::Label,
    /// **Show in List**.
    pub(super) show: gtk::Button,
}

#[cfg(test)]
impl Opened {
    /// Wait for the list of the library to open.
    pub(super) fn library() -> Self {
        Self::for_title(LIBRARY_TITLE)
    }

    /// Wait for the list of the editor to open.
    pub(super) fn editor() -> Self {
        Self::for_title(EDITOR_TITLE)
    }

    /// Wait for the list of a calculation to open.
    pub(super) fn gain() -> Self {
        Self::for_title(GAIN_TITLE)
    }

    pub(super) fn preview() -> Self {
        Self::for_title(CHANGES)
    }

    fn for_title(title: &'static str) -> Self {
        let window = super::opened(find(title));
        let layout = window.child().unwrap();
        let body = super::widgets::<gtk::ScrolledWindow>(&layout).remove(0);
        let controls = layout.last_child().unwrap();
        let show = controls.first_child().unwrap();
        Self {
            list: body.child().and_downcast().unwrap(),
            note: show
                .next_sibling()
                .and_then(|note| {
                    if note.is::<gtk::Box>() {
                        note.last_child()
                    } else {
                        Some(note)
                    }
                })
                .and_downcast()
                .unwrap(),
            show: show.downcast().unwrap(),
            window,
        }
    }

    /// The title, folder and reason of every issue.
    pub(super) fn issues(&self) -> Vec<[String; 3]> {
        let model = self.list.model().unwrap();
        let items = model.snapshot().into_iter();
        items
            .map(|item| {
                let item = item.downcast::<glib::BoxedAnyObject>().unwrap();
                let row = item.borrow::<Row>();
                [
                    row.title.clone(),
                    issues::place(&row.path).unwrap_or_default(),
                    row.text.clone(),
                ]
            })
            .collect()
    }

    /// Right-click the first issue, which selects it, and return the menu.
    pub(super) fn right_click(&self) -> gtk::PopoverMenu {
        let row = || {
            let first = self.list.first_child();
            let mut children = std::iter::successors(first, WidgetExt::next_sibling);
            children.find(|child| !child.is::<gtk::Popover>())
        };
        super::wait_for(|| row().is_some_and(|row| row.is_mapped()));
        let block = row().unwrap().first_child().unwrap();
        let clicks = block.observe_controllers();
        let clicks = (0..clicks.n_items())
            .find_map(|index| clicks.item(index).and_downcast::<gtk::GestureClick>())
            .unwrap();
        clicks.emit_by_name::<()>("pressed", &[&1i32, &4f64, &4f64]);
        let menu = super::widgets::<gtk::PopoverMenu>(&self.list).remove(0);
        assert!(menu.is_visible() && self.show.is_sensitive());
        menu
    }

    /// Open the menu with the keyboard for the issue that has the focus.
    pub(super) fn press_menu_key(&self) -> gtk::PopoverMenu {
        super::wait_for(|| self.list.focus_child().is_some());
        let keys = gdk::ModifierType::empty();
        assert!(super::press_key(&self.list, gdk::Key::Menu, keys));
        let menu = super::widgets::<gtk::PopoverMenu>(&self.list).remove(0);
        assert!(menu.is_visible() && self.show.is_sensitive());
        menu
    }

    /// The text that **Copy** puts on the clipboard for the selected issues.
    pub(super) fn copy(&self) -> String {
        let text = Rc::new(std::cell::RefCell::new(None));
        self.list.activate_action(COPY, None).unwrap();
        let read = Rc::clone(&text);
        let clipboard = self.window.clipboard();
        clipboard.read_text_async(gio::Cancellable::NONE, move |found| {
            *read.borrow_mut() = Some(found.unwrap().unwrap().to_string());
        });
        super::wait_for(|| text.borrow().is_some());
        text.take().unwrap()
    }

    /// Select only the issue at `position`, as a click does.
    pub(super) fn select(&self, position: u32) {
        self.list.model().unwrap().select_item(position, true);
    }
}

#[test]
fn legacy_metadata_names_the_change() {
    assert_eq!(
        change(&SaveChange::Convert(TagKind::ApeV1, TagKind::Ape)),
        "Convert APEv1 to APEv2"
    );
    assert_eq!(change(&SaveChange::Mp4Genre), "Genre (MP4 · gnre → ©gen)");
    let lists = vec![
        "list in CUESHEET".to_owned(),
        "list of chapters in its tags".to_owned(),
    ];
    assert_eq!(
        change(&SaveChange::Subtracks(lists)),
        "Subtracks: also change in the list in CUESHEET and the list of chapters in its tags"
    );
    assert_eq!(
        change(&SaveChange::CopySubtracks {
            from: (TagKind::Riff, "SBTR"),
            to: (TagKind::Id3v24, "TXXX:#Helium2 MixTag"),
        }),
        "Subtracks: copy the list from RIFF INFO · SBTR to ID3v2.4 · TXXX:#Helium2 MixTag"
    );
}

#[test]
fn preview_shows_words_gains_and_split_names() {
    use lofty::{config::WriteOptions, ogg::tag::VorbisComments, prelude::*};
    use media_organizer::{
        folder::Records,
        tags::{self, Custom, Field, Location, NativeKey, Use},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.flac");
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    std::fs::copy(source, &path).unwrap();
    let mut comments = VorbisComments::default();
    for (key, value) in [
        ("ARTIST", "Nora Vale feat. Tom Reed"),
        ("H2_MULTIPLE_ARTISTS", "|Nora Vale|feat.|Tom Reed|"),
        ("RELEASE_TYPE", "13"),
        ("R128_TRACK_GAIN", "-1664"),
    ] {
        comments.insert(key.into(), value.into());
    }
    comments
        .save_to_path(&path, WriteOptions::default())
        .unwrap();
    for usage in [Use::Read, Use::Take] {
        let mut custom = Custom::default();
        for (field, key, own) in [
            (Field::ArtistSplit, "H2_MULTIPLE_ARTISTS", "MO_ARTIST"),
            (Field::Medium, "RELEASE_TYPE", "MEDIA"),
            (
                Field::ReplayGainTrackGain,
                "R128_TRACK_GAIN",
                "REPLAYGAIN_TRACK_GAIN",
            ),
        ] {
            custom.choose(
                field,
                Some(vec![
                    NativeKey::new(Location::Vorbis, own).with(Use::Write),
                    NativeKey::new(Location::Vorbis, key).with(usage),
                ]),
            );
        }
        let mut records = Records::new(dir.path().into(), vec!["song.flac".into()], custom.clone());
        records.set(RecordId(0), tags::read(&path, &custom));
        records.review(std::iter::empty());
        let row = Row::preview(0, &records.previews(std::iter::empty())[0], true).unwrap();
        let mut expected = vec![
            "Artist names (Vorbis comment · ARTISTS): (empty) → “Nora Vale”, “Tom Reed”",
            "Medium (Vorbis comment · MEDIA): (empty) → “Digital Media”",
            "Artist split (Vorbis comment · MO_ARTIST): (empty) → “Nora Vale” feat. “Tom Reed”",
            "Track gain (Vorbis comment · REPLAYGAIN_TRACK_GAIN): (empty) → “-1.50 dB”",
        ];
        if usage == Use::Take {
            expected.extend([
                "Artist split (Vorbis comment · H2_MULTIPLE_ARTISTS): “Nora Vale” feat. “Tom Reed” → (empty)",
                "Medium (Vorbis comment · RELEASE_TYPE): “Digital Media” → (empty)",
                "Track gain (Vorbis comment · R128_TRACK_GAIN): “-1.50 dB” → (empty)",
            ]);
        }
        let mut listed: Vec<_> = row.text.lines().collect();
        expected.sort_unstable();
        listed.sort_unstable();
        assert_eq!(listed, expected);
    }
}

//! The **Settings** dialog: a list of pages and the chosen one beside it.
//!
//! The pages change a draft. **Apply** hands it to the library, and closing the dialog drops it.
//! Only the [lock](Lock) of the advanced pages is apart from that.

use std::{cell::RefCell, path::Path, rc::Rc};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::tr;

use super::{
    Known, Settings, about, advanced::Lock, artists, audio, converting, files, mapping, menu_entry,
    metadata, names, navigation, search, subtracks, tags, updates, values,
};
use crate::ui::{
    appearance::{self, Appearance, Panel},
    close_on_escape,
    custom_tags::CustomTags,
    dialog,
};

/// Told the settings after each change.
type Listener = Box<dyn Fn(&Settings)>;

/// The settings as the dialog has them.
pub(in crate::ui) struct Draft {
    settings: RefCell<Settings>,
    listeners: RefCell<Vec<Listener>>,
}

impl Draft {
    /// Call `changed` with the settings after each change.
    pub(in crate::ui) fn connect_changed(&self, changed: impl Fn(&Settings) + 'static) {
        self.listeners.borrow_mut().push(Box::new(changed));
    }

    pub(in crate::ui) fn read<R>(&self, read: impl FnOnce(&Settings) -> R) -> R {
        read(&self.settings.borrow())
    }

    pub(in crate::ui) fn change(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.borrow_mut());
        for changed in &*self.listeners.borrow() {
            self.read(changed);
        }
    }
}

/// The groups of the pages.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::ui) enum Category {
    Views,
    Tagging,
    Playback,
    App,
    Advanced,
}

impl Category {
    fn name(self) -> &'static str {
        match self {
            // Translators: A group of pages in the settings, about what the main window shows.
            Self::Views => tr!("Views"),
            // Translators: A group of pages in the settings.
            Self::Tagging => tr!("Tagging"),
            // Translators: A group of pages in the settings.
            Self::Playback => tr!("Playback"),
            // Translators: A group of pages in the settings, for this app itself.
            Self::App => tr!("App"),
            // Translators: A group of pages in the settings.
            Self::Advanced => tr!("Advanced"),
        }
    }
}

/// A page with some of the settings.
pub(in crate::ui) struct Page {
    pub(in crate::ui) category: Category,
    /// What the app calls it, in every language.
    pub(in crate::ui) key: &'static str,
    /// What the user reads.
    pub(in crate::ui) name: &'static str,
    pub(in crate::ui) content: gtk::Box,
    /// Show the settings that the draft has.
    pub(in crate::ui) show: Box<dyn Fn()>,
    /// Put the settings of the page back to their defaults.
    pub(in crate::ui) reset: Box<dyn Fn(&mut Settings)>,
}

/// Open the dialog over `parent` with `settings`, which are complete for what is in `known`.
///
/// `apply` gets the settings as they were and new ones, keeps those, puts them to use and returns
/// them as they are kept. If it fails, the reason is shown and the dialog still has them. The `file`
/// with the settings also has whether the advanced ones are unlocked.
///
/// `show` has the app look as the draft says at once, and as before if that is not applied.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    file: &Path,
    settings: Settings,
    known: &Known,
    custom_tags: &Rc<CustomTags>,
    apply: impl Fn(&Settings, &Settings) -> Result<Settings, String> + 'static,
    show: impl Fn(Appearance) + 'static,
) -> Pages {
    let draft = Rc::new(Draft {
        settings: RefCell::new(settings.clone()),
        listeners: RefCell::default(),
    });
    let applied = Rc::new(RefCell::new(settings));
    let buttons = Buttons::new();
    let lock = Lock::load(file);
    let pages = pages(&draft, known, custom_tags, &lock, &buttons.restart);
    let stack = stack(&pages, &lock);
    let list = chooser(&pages, &stack);
    let dialog = dialog::modal(parent, tr!("Settings"), 860);
    dialog::set_panel(&dialog, Panel::Files);
    dialog::set_height(&dialog, 720);
    guard_reset(&buttons.reset, &list, &pages, &lock);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&body(&dialog, &list, &stack));
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    content.append(&buttons.row);
    dialog.set_child(Some(&content));

    let show = Rc::new(show);
    let update = glib::clone!(
        #[strong]
        applied,
        #[weak(rename_to = cancel)]
        buttons.cancel,
        #[weak(rename_to = apply)]
        buttons.apply,
        #[strong]
        show,
        move |draft: &Settings| {
            show(draft.appearance);
            let changed = *draft != *applied.borrow();
            apply.set_sensitive(changed);
            // After Apply there is nothing left to cancel.
            cancel.set_label(if changed {
                tr!("_Cancel")
            } else {
                tr!("_Close")
            });
        }
    );
    draft.read(&update);
    draft.connect_changed(update);
    let chosen = Pages {
        pages: Rc::clone(&pages),
        list: list.clone(),
    };
    buttons.reset.connect_clicked(glib::clone!(
        #[weak]
        list,
        #[strong]
        draft,
        move |_| {
            if let Some(page) = list.selected_row().and_then(|row| page_of(&pages, &row)) {
                draft.change(|settings| (page.reset)(settings));
                (page.show)();
            }
        }
    ));
    dialog::close_on_click(&buttons.cancel, &dialog);
    let keep = keeping(&dialog, &draft, &applied, &chosen.pages, apply);
    if let Some(restart) = known.restart.clone() {
        // This button is on one of the pages, which `keep` has.
        let keep = Rc::downgrade(&keep);
        buttons.restart.connect_clicked(glib::clone!(
            #[weak]
            dialog,
            move |_| {
                if let Some(keep) = keep.upgrade() {
                    restart(&dialog, &*keep);
                }
            }
        ));
    }
    buttons.apply.connect_clicked(move |_| {
        keep();
    });
    let updates = known.updates.clone();
    dialog.connect_close_request(glib::clone!(
        #[strong]
        applied,
        move |_| {
            show(applied.borrow().appearance);
            if let Some(updates) = &updates {
                updates.end_choice();
            }
            glib::Propagation::Proceed
        }
    ));
    close_on_escape(&dialog);
    dialog.present();
    chosen
}

/// What has `apply` keep the settings of the draft. It says so if that fails, and returns whether
/// it has worked.
fn keeping(
    dialog: &gtk::Window,
    draft: &Rc<Draft>,
    applied: &Rc<RefCell<Settings>>,
    pages: &Rc<[Page]>,
    apply: impl Fn(&Settings, &Settings) -> Result<Settings, String> + 'static,
) -> Rc<dyn Fn() -> bool> {
    Rc::new(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        draft,
        #[strong]
        applied,
        #[strong]
        pages,
        #[upgrade_or]
        false,
        move || {
            let wanted = draft.read(Settings::clone);
            let kept = apply(&applied.borrow(), &wanted);
            match kept {
                Ok(kept) => {
                    let differs = kept != wanted;
                    applied.replace(kept.clone());
                    draft.change(|settings| *settings = kept);
                    if differs {
                        pages.iter().for_each(|page| (page.show)());
                    }
                    true
                }
                Err(error) => {
                    dialog::refuse(&dialog, tr!("Could not save the settings"), &error);
                    false
                }
            }
        }
    ))
}

/// The pages of an open dialog.
pub(in crate::ui) struct Pages {
    pages: Rc<[Page]>,
    list: gtk::ListBox,
}

impl Pages {
    /// Have the page with this key in view.
    pub(in crate::ui) fn go_to(&self, key: &str) {
        let index = self.pages.iter().position(|page| page.key == key);
        let index = index.and_then(|index| i32::try_from(index).ok());
        let row = index.and_then(|index| self.list.row_at_index(index));
        if let Some(row) = row {
            self.list.select_row(Some(&row));
            row.grab_focus();
        }
    }
}

/// The pages in the order they are listed, those of a category after each other.
fn pages(
    draft: &Rc<Draft>,
    known: &Known,
    custom_tags: &Rc<CustomTags>,
    lock: &Rc<Lock>,
    restart: &gtk::Button,
) -> Rc<[Page]> {
    let restart = known.restart.is_some().then_some(restart);
    let updates = known.updates.as_ref();
    let updates = updates.map(|updates| updates::page(draft, updates, lock));
    let entry = known.menu_entry.as_ref();
    let entry = entry.map(|entry| menu_entry::page(draft, entry));
    [
        appearance::page(draft, restart),
        navigation::page(draft, &known.libraries),
        search::page(draft),
        tags::page(draft),
        names::page(draft),
        files::page(draft),
        converting::page(draft, &known.programs),
        artists::page(draft),
        values::page(draft),
        subtracks::page(draft),
        audio::page(draft),
    ]
    .into_iter()
    .chain(updates)
    .chain(entry)
    .chain([
        about::page(),
        metadata::page(draft),
        mapping::page(draft, custom_tags),
    ])
    .collect()
}

/// The pages with the settings that the draft has, of which one is in view.
fn stack(pages: &[Page], lock: &Rc<Lock>) -> gtk::Stack {
    let stack = gtk::Stack::builder().hexpand(true).vexpand(true).build();
    for page in pages {
        (page.show)();
        let content = if lock.covers(page) {
            lock.cover(page)
        } else {
            page.content.clone()
        };
        stack.add_titled(&framed(&content), Some(page.key), page.name);
    }
    stack
}

/// Keep a page from being reset while it is locked, as nobody would see what changes, and the
/// page that has no settings.
fn guard_reset(reset: &gtk::Button, list: &gtk::ListBox, pages: &Rc<[Page]>, lock: &Rc<Lock>) {
    list.connect_row_selected(glib::clone!(
        #[weak]
        reset,
        #[strong]
        pages,
        #[strong]
        lock,
        move |_, row| {
            let page = row.and_then(|row| page_of(&pages, row));
            let resets = |page: &Page| page.key != about::KEY && !lock.covers(page);
            reset.set_sensitive(page.is_some_and(resets));
        }
    ));
    // The page in view is the one with the button that unlocks it.
    lock.connect_unlocked(glib::clone!(
        #[weak]
        reset,
        move || reset.set_sensitive(true)
    ));
}

/// The buttons below the pages, and the one that a page has for what only applies after a restart.
struct Buttons {
    row: gtk::Box,
    reset: gtk::Button,
    cancel: gtk::Button,
    apply: gtk::Button,
    restart: gtk::Button,
}

impl Buttons {
    fn new() -> Self {
        let button = |label, tooltip| {
            gtk::Button::builder()
                .label(label)
                .use_underline(true)
                .tooltip_text(tooltip)
                .build()
        };
        let reset = button(
            tr!("_Reset Page"),
            tr!("Put the settings of this page back to their defaults"),
        );
        let cancel = button(
            tr!("_Cancel"),
            tr!("Close without changes that were not applied"),
        );
        let apply = button(tr!("_Apply"), tr!("Keep these settings and use them now"));
        let restart = button(
            tr!("Apply and Re_start"),
            tr!("Keep these settings, and close the app and open it again"),
        );
        let row = gtk::Box::builder()
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        reset.set_hexpand(true);
        reset.set_halign(gtk::Align::Start);
        for button in [&reset, &cancel, &apply] {
            row.append(button);
        }
        Self {
            row,
            reset,
            cancel,
            apply,
            restart,
        }
    }
}

fn page_of<'a>(pages: &'a [Page], row: &gtk::ListBoxRow) -> Option<&'a Page> {
    pages.get(usize::try_from(row.index()).ok()?)
}

/// The list that chooses the page to show in `stack`, with the names of the categories above
/// their first page.
fn chooser(pages: &Rc<[Page]>, stack: &gtk::Stack) -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Browse)
        .css_classes(["navigation-sidebar"])
        .width_request(180)
        .build();
    list.update_property(&[Property::Label(tr!("Pages"))]);
    for page in &**pages {
        let label = gtk::Label::builder().label(page.name).xalign(0.0).build();
        list.append(&label);
    }
    let categories = Rc::clone(pages);
    list.set_header_func(move |row, before| {
        let category = |row| page_of(&categories, row).map(|page| page.category);
        let own = category(row);
        let header = own.filter(|_| before.and_then(category) != own);
        let header = header.map(|category| {
            gtk::Label::builder()
                .label(category.name())
                .css_classes(["heading", "dim-label"])
                .xalign(0.0)
                .margin_top(6)
                .margin_bottom(3)
                .margin_start(6)
                .build()
        });
        row.set_header(header.as_ref());
    });
    list.connect_row_selected(glib::clone!(
        #[weak]
        stack,
        #[strong]
        pages,
        move |_, row| {
            if let Some(page) = row.and_then(|row| page_of(&pages, row)) {
                stack.set_visible_child_name(page.key);
            }
        }
    ));
    list.select_row(list.row_at_index(0).as_ref());
    list
}

/// The list of pages and beside it the one in view with its name.
fn body(dialog: &gtk::Window, list: &gtk::ListBox, stack: &gtk::Stack) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.append(&page_heading(dialog, stack));
    page.append(stack);
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(list);
    body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    body.append(&page);
    body
}

/// The name of the page in view with the button that closes the window. The list of the pages goes
/// up to the edge of the window, so it takes the place of a title bar.
fn page_heading(window: &gtk::Window, stack: &gtk::Stack) -> gtk::WindowHandle {
    // Without a title bar of its own, the window would get one.
    window.set_titlebar(Some(&gtk::Box::builder().visible(false).build()));
    let (heading, title) = dialog::heading(window, None, "");
    let update = glib::clone!(
        #[weak]
        title,
        move |stack: &gtk::Stack| {
            let name = stack
                .visible_child()
                .and_then(|page| stack.page(&page).title());
            title.set_label(&name.unwrap_or_default());
        }
    );
    update(stack);
    stack.connect_visible_child_notify(update);
    heading
}

/// The content of a page, scrolled if it does not fit.
fn framed(page: &gtk::Box) -> gtk::ScrolledWindow {
    let content = dialog::content(0);
    content.append(page);
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build()
}

/// A heading within a page.
pub(in crate::ui) fn heading(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .css_classes(["heading"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .xalign(0.0)
        .build()
}

/// An explanation within a page.
pub(in crate::ui) fn note(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .css_classes(["dim-label"])
        .wrap(true)
        .xalign(0.0)
        .build()
}

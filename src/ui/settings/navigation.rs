//! The page about the navigation pane.

use std::rc::Rc;

use gtk::{
    accessible::{Property, Relation},
    glib,
    prelude::*,
};
use slop_media_organizer::library::Library;

use super::{
    Settings,
    dialog::{Draft, Page, heading, note},
};
use crate::ui::{library::Group, reorder::Reorder};

/// The height of the list, which leaves room for what comes below it.
const LIST_HEIGHT: i32 = 260;

pub(super) fn page(draft: &Rc<Draft>, libraries: &[Library]) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = heading("Groups");
    content.append(&title);
    content.append(&note(
        "The groups with a check mark are in the navigation pane, in this order.",
    ));
    let list = gtk::ListBox::builder()
        // A click selects a row. Its check button, Enter and Space show or hide the group.
        .activate_on_single_click(false)
        .build();
    list.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
    list.connect_row_activated(|_, row| {
        if let Some(check) = check_of(row).filter(WidgetExt::is_sensitive) {
            check.set_active(!check.is_active());
        }
    });
    let reorder = Reorder::new(
        &list,
        glib::clone!(
            #[strong]
            draft,
            move |from, to| draft.change(|settings| {
                let from = position(settings, from);
                let to = position(settings, to);
                settings.navigation.move_group(from, to);
            })
        ),
    );
    list.add_controller(reorder.keys());
    content.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .height_request(LIST_HEIGHT)
            .has_frame(true)
            .child(&list)
            .build(),
    );
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    reorder.add_buttons(
        &buttons,
        "Move the selected group up (Alt+Up)",
        "Move the selected group down (Alt+Down)",
    );
    content.append(&buttons);

    let title = heading("Library folders");
    title.set_margin_top(6);
    content.append(&title);
    let subfolders = gtk::CheckButton::with_mnemonic("Include _subfolders by default");
    let about = note(
        "Include Subfolders below the navigation pane starts this way for folders in a library. \
         Folders under Locations always start without, so that choosing a drive does not search \
         all of it.",
    );
    about.set_margin_start(24);
    subfolders.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
    subfolders.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |check| draft.change(|settings| settings.subfolders = check.is_active())
    ));
    let option = gtk::Box::new(gtk::Orientation::Vertical, 2);
    option.append(&subfolders);
    option.append(&about);
    content.append(&option);

    let libraries: Rc<[Library]> = libraries.into();
    let show = glib::clone!(
        #[weak]
        draft,
        #[strong]
        libraries,
        #[weak]
        list,
        #[weak]
        subfolders,
        move || {
            fill(&list, &draft, &libraries);
            subfolders.set_active(draft.read(|settings| settings.subfolders));
        }
    );
    let known = std::cell::RefCell::new(draft.read(|settings| settings.tags.clone()));
    let refresh = show.clone();
    draft.connect_changed(move |settings| {
        if known.borrow().columns().ne(settings.tags.columns()) {
            known.replace(settings.tags.clone());
            refresh();
        }
    });
    Page {
        category: "Views",
        name: "Navigation",
        content,
        show: Box::new(show),
        reset: Box::new(move |settings| {
            let default = Settings::default();
            settings.navigation = default.navigation.complete(&libraries);
            settings.subfolders = default.subfolders;
        }),
    }
}

fn available(settings: &Settings, group: Group) -> bool {
    !matches!(group, Group::Tags(by) if !by.available(&settings.tags))
}

/// The saved layout includes groups whose tag is hidden.
fn position(settings: &Settings, index: usize) -> usize {
    settings
        .navigation
        .groups()
        .iter()
        .enumerate()
        .filter(|(_, (group, _))| available(settings, *group))
        .nth(index)
        .expect("a listed group")
        .0
}

/// List the groups in their order, replacing any rows.
fn fill(list: &gtk::ListBox, draft: &Rc<Draft>, libraries: &[Library]) {
    list.remove_all();
    let groups = draft.read(|settings| {
        settings
            .navigation
            .groups()
            .iter()
            .copied()
            .filter(|(group, _)| available(settings, *group))
            .collect::<Vec<_>>()
    });
    for (group, shown) in groups {
        list.append(&row(list, draft, group, group.name(libraries), shown));
    }
    list.select_row(list.row_at_index(0).as_ref());
    keep_needed(list, draft);
}

fn row(
    list: &gtk::ListBox,
    draft: &Rc<Draft>,
    group: Group,
    name: &str,
    shown: bool,
) -> gtk::ListBoxRow {
    let check = gtk::CheckButton::builder()
        .active(shown)
        // The row has the focus and passes activation on.
        .focusable(false)
        .build();
    let label = gtk::Label::builder()
        .label(name)
        .hexpand(true)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    check.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    content.append(&check);
    content.append(&label);
    if group == Group::Unavailable {
        content.append(&note("while there are any"));
    }
    let row = gtk::ListBoxRow::builder().child(&content).build();
    row.update_property(&[Property::Label(name)]);
    check.connect_toggled(glib::clone!(
        #[weak]
        list,
        #[weak]
        row,
        #[strong]
        draft,
        move |check| {
            if let Ok(index) = usize::try_from(row.index()) {
                draft.change(|settings| {
                    settings
                        .navigation
                        .set_shown(position(settings, index), check.is_active());
                });
                keep_needed(&list, &draft);
            }
        }
    ));
    row
}

/// Lock the check button of the only group that leads to the files of a library.
fn keep_needed(list: &gtk::ListBox, draft: &Draft) {
    draft.read(|settings| {
        for (index, row) in (0..).map_while(|index| Some((index, list.row_at_index(index)?))) {
            let index = usize::try_from(index).expect("rows count from 0");
            let needed = settings.navigation.is_needed(position(settings, index));
            if let Some(check) = check_of(&row) {
                check.set_sensitive(!needed);
            }
            let reason = "All files or a library is always shown, so that the files can be found";
            row.set_tooltip_text(needed.then_some(reason));
        }
    });
}

fn check_of(row: &gtk::ListBoxRow) -> Option<gtk::CheckButton> {
    row.child()?.first_child().and_downcast()
}

//! What the library window consists of: the title bar, the panels with their toolbars, and the
//! player below them.

use std::rc::Rc;

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::tr;

use super::{
    Library,
    panels::{Frame, Panels, Side, WIDTH, close_button, heading, split, toggle},
    save_later::SaveLater,
    search,
};
use crate::ui::{appearance::Panel, editor::APP_NAME, icons::Icon, show_hand, toolbar::Toolbar};

/// A button of a toolbar with an icon and a name.
pub(super) fn labelled(icon: Icon, label: &str, action: &str, tooltip: &str) -> gtk::Button {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    content.append(&icon.image());
    content.append(&gtk::Label::new(Some(label)));
    let button = gtk::Button::builder()
        .child(&content)
        .tooltip_text(tooltip)
        .focus_on_click(false)
        .build();
    show_hand(&button);
    button.update_property(&[Property::Label(label)]);
    if action.is_empty() {
        button.set_sensitive(false);
    } else {
        button.set_action_name(Some(action));
    }
    button
}

pub(super) fn divider() -> gtk::Separator {
    gtk::Separator::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_start(6)
        .margin_end(6)
        .margin_top(2)
        .margin_bottom(2)
        .build()
}

fn column(panel: Panel) -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .css_classes(panel.classes())
        .build()
}

impl Library {
    /// Put the icon and the name of the app at the start of the title bar.
    pub(super) fn fill_header(&self) {
        let title = gtk::Label::builder()
            .label(APP_NAME)
            .css_classes(["title"])
            .build();
        let name = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        name.append(&Icon::App.image());
        name.append(&title);
        self.header.pack_start(&name);
        // Otherwise the bar has the title in the middle as well.
        let middle = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        self.header.set_title_widget(Some(&middle));
        self.header.add_css_class("app-title");
        if let Some(updates) = &self.updates {
            self.header.pack_end(&updates.button);
        }
    }

    /// What `window` has below the title bar.
    pub(super) fn layout(&self, window: &gtk::ApplicationWindow) -> gtk::Overlay {
        let navigation = self.navigation_panel();
        let playlist = &self.player.playlist.widget;
        let now_playing = &self.player.now_playing.widget;
        let toggles = [
            toggle(
                tr!("Navigation"),
                "navigation",
                Icon::LeftPanel,
                &navigation,
            ),
            toggle(tr!("Playlist"), "playlist", Icon::BottomPanel, playlist),
            toggle(
                tr!("Now Playing"),
                "now_playing",
                Icon::RightPanel,
                now_playing,
            ),
        ];
        let files = self.files_panel(&toggles);
        let file = &self.paths.panels;
        let (across, down) = (gtk::Orientation::Horizontal, gtk::Orientation::Vertical);
        let songs = Rc::clone(&self.player.playlist);
        let height = move |width| songs.first_height(width);
        let lists = split(down, &files, playlist);
        let lists = Side::new("playlist", Some(&toggles[1]), playlist, lists, height, file);
        let video = self.video_panel();
        let right = split(across, &lists.pair, &video.pair);
        let wide = |_| WIDTH;
        let right = Side::new(
            "now-playing",
            Some(&toggles[2]),
            &video.pair,
            right,
            wide,
            file,
        );
        let columns = split(across, &navigation, &right.pair);
        let columns = Side::new(
            "navigation",
            Some(&toggles[0]),
            &navigation,
            columns,
            wide,
            file,
        );
        let content = self.player.video.cover(&columns.pair, &self.player.widget);
        let panels = Panels {
            file: file.clone(),
            frame: Frame::new(window, file),
            sides: vec![columns, lists, right, video],
            save: SaveLater::new(&self.this, Self::store_panels),
        };
        panels.connect(window);
        assert!(self.panels.set(panels).is_ok(), "the window is built once");
        self.canvas.connect_map(|canvas| {
            canvas.grab_focus();
        });
        content
    }

    fn store_panels(&self) {
        if let Some(panels) = self.panels.get() {
            panels.store(self.player.video.was_maximized());
        }
    }

    /// The panel with the video below the one about the song. Together they are the part at the right,
    /// which is there while either of them is.
    fn video_panel(&self) -> Side {
        let video = &self.player.video;
        let panels = [&self.player.now_playing.widget, &video.panel];
        let split = split(gtk::Orientation::Vertical, panels[0], panels[1]);
        let file = &self.paths.panels;
        // As high as most videos are, with the heading.
        let height = |width| width * 9 / 16 + 30;
        let side = Side::new("video", None, &video.panel, split, height, file);
        for panel in panels {
            let pair = side.pair.downgrade();
            let others = panels.map(ObjectExt::downgrade);
            panel.connect_visible_notify(move |_| {
                if let Some(pair) = pair.upgrade() {
                    let mut panels = others.iter().filter_map(glib::WeakRef::upgrade);
                    pair.set_visible(panels.any(|panel| panel.get_visible()));
                }
            });
        }
        side
    }

    fn navigation_panel(&self) -> gtk::Box {
        let panel = column(Panel::Navigation);
        let close = close_button(tr!("Close Navigation"), &panel);
        let title = gtk::Label::new(Some(tr!("Navigation")));
        panel.append(&heading(&title, &[&close]));
        let toolbar = Toolbar::new(tr!("Navigation"));
        toolbar.append(&labelled(
            Icon::AddFolder,
            tr!("Add Folder"),
            "win.add-folder",
            tr!("Add a folder to the library (Ctrl+O)"),
        ));
        toolbar.append(&labelled(
            Icon::Refresh,
            tr!("Refresh"),
            "win.refresh",
            tr!("Look for new, changed and missing files (F5)"),
        ));
        panel.append(&toolbar);
        panel.append(&self.navigation.widget);
        panel
    }

    fn files_panel(&self, toggles: &[gtk::ToggleButton]) -> gtk::Box {
        self.canvas.cells().set_status(&self.report);
        let panel = column(Panel::Files);
        panel.append(&heading(&self.summary, &[]));
        let toolbar = Toolbar::new(tr!("Files"));
        for (icon, label, action, tooltip) in [
            (
                Icon::Settings,
                tr!("Settings"),
                "win.settings",
                tr!("Choose how the app looks and works (Ctrl+,)"),
            ),
            (
                Icon::EditTags,
                tr!("Edit Tags"),
                "win.edit-tags",
                tr!(
                    "Edit the tags of the selected files, or of all in the list if none is \
                 selected (Ctrl+E)"
                ),
            ),
            (
                Icon::Wizard,
                tr!("Edit Tags (wizard)"),
                "win.edit-in-wizard",
                tr!(
                    "Edit the selected files, or all in the list if none is selected, one after \
                 the other with all of their tags (Ctrl+Shift+E)"
                ),
            ),
            (
                Icon::Rename,
                tr!("Rename Files"),
                "win.rename-files",
                tr!(
                    "Name the selected files, or all in the list if none is selected, after their \
                 tags (F2)"
                ),
            ),
        ] {
            toolbar.append(&labelled(icon, label, action, tooltip));
        }
        toolbar.append(&divider());
        toolbar.append(&self.issues.widget);
        let switches = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        for toggle in toggles {
            switches.append(toggle);
        }
        // As much space on either side of the line, where the icon of a button starts further in.
        let divider = divider();
        divider.set_margin_start(11);
        divider.set_margin_end(4);
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        end.append(&search::magnifier(&self.search));
        end.append(&self.search);
        end.append(&divider);
        end.append(&switches);
        toolbar.append_end(&end);
        panel.append(&toolbar);
        let list = gtk::Overlay::builder()
            .child(&self.canvas.scrolled())
            .build();
        self.welcome.set_margin_top(self.canvas.row_height());
        list.add_overlay(&self.welcome);
        self.leave_search_from(&list);
        panel.append(&list);
        panel.append(&self.canvas.column_status());
        panel.append(&self.status_line());
        panel
    }

    /// The line below the files, which is there while it has something to say.
    fn status_line(&self) -> gtk::Box {
        let line = gtk::Box::builder()
            .spacing(12)
            .css_classes(["status-line"])
            .visible(false)
            .build();
        let labels = Rc::new([self.report.clone(), self.status.clone()]);
        for label in &*labels {
            line.append(label);
            let (line, labels) = (line.downgrade(), Rc::downgrade(&labels));
            label.connect_label_notify(move |_| {
                if let Some((line, labels)) = line.upgrade().zip(labels.upgrade()) {
                    line.set_visible(labels.iter().any(|label| !label.text().is_empty()));
                }
            });
        }
        // The labels are held by the line, as long as it is there.
        line.connect_destroy(move |_| {
            let _ = &labels;
        });
        line
    }
}

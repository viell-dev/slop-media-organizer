//! Match files to tracks, then choose the values to take for all matched files.

use std::{collections::BTreeSet, rc::Weak};

use media_organizer::{
    folder::lookup::{Preview, Row},
    musicbrainz::{Release, Track, match_tracks},
};

use super::{
    Cell, Edition, Field, Rc, RefCell, Window, column, count, horizontal, label, row, scroll,
    value, vertical,
};
use gtk::{glib, prelude::*};

pub(super) struct Compare {
    pub page: gtk::Box,
    owner: Weak<Window>,
    album: Release,
    files: gtk::ListBox,
    picks: Vec<gtk::DropDown>,
    warnings: Vec<gtk::Label>,
    matches: RefCell<Vec<Option<usize>>>,
    updating: Cell<bool>,
    unused: gtk::Label,
    tags: gtk::Box,
    summary: gtk::Label,
    apply: gtk::Button,
    revision: Cell<u64>,
}

fn time(ms: Option<u64>) -> String {
    ms.map_or_default(|n| format!("{}:{:02}", n / 60000, n / 1000 % 60))
}

fn track_name(track: &Track) -> String {
    let mut name = format!("{}-{}", track.disc, track.position);
    if !track.number.is_empty() && track.number != track.position.to_string() {
        name = format!("{name} ({})", track.number);
    }
    let title = track
        .tags
        .get(&Field::Title)
        .map_or_default(|v| v.join("; "));
    format!("{name}  {title}    {}", time(track.length))
}

fn heading(edition: &Edition) -> gtk::Label {
    let parts = [
        Field::Album,
        Field::AlbumArtist,
        Field::ReleaseDate,
        Field::ReleaseCountry,
        Field::Label,
        Field::CatalogNumber,
    ];
    let title = parts
        .map(|tag| value(edition, tag))
        .into_iter()
        .chain([edition.note.clone()])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    let label = column(&title, 50);
    label.add_css_class("title-3");
    label
}

impl Window {
    pub(super) fn show_release(self: &Rc<Self>, album: &Release) {
        if self.generation != self.cells.generation() {
            self.close();
            return;
        }
        self.search.page.set_visible(false);
        let compare = Compare::new(self, album);
        self.content.append(&compare.page);
        self.compare.replace(Some(compare));
    }
}

impl Compare {
    fn new(owner: &Rc<Window>, album: &Release) -> Rc<Self> {
        let page = vertical();
        page.append(&heading(&album.edition));
        if album.incomplete {
            page.append(&label(
                "MusicBrainz returned fewer tracks than listed. Check each match.",
            ));
        }
        let files = gtk::ListBox::new();
        files.set_show_separators(true);
        let mut picks = Vec::new();
        let mut warnings = Vec::new();
        let names = track_names(album);
        let files_to_match = owner.selection.files.iter().map(|file| file.song.clone());
        let matches = match_tracks(&files_to_match.collect::<Vec<_>>(), &album.tracks);
        file_header(&page);
        for file in &owner.selection.files {
            let line = row();
            line.append(&column(&file.name, 32));
            let length = column(&time(file.song.length), 7);
            line.append(&length);
            warnings.push(length);
            let pick = gtk::DropDown::builder()
                .model(&names)
                .enable_search(true)
                .hexpand(true)
                .build();
            pick.set_size_request(340, -1);
            line.append(&pick);
            picks.push(pick);
            files.append(&line);
        }
        page.append(&scroll(&files));
        let actions = horizontal();
        let unused = column("", 20);
        actions.append(&unused);
        page.append(&actions);
        page.append(&label("Take for all matched files"));
        let tags = vertical();
        tags.set_spacing(0);
        page.append(&scroll(&tags));
        let overwrite = gtk::CheckButton::with_label("Overwrite existing values");
        overwrite.set_active(owner.choices.borrow().overwrite);
        page.append(&overwrite);
        let footer = horizontal();
        let summary = column("", 24);
        footer.append(&summary);
        let back = gtk::Button::with_label("Back");
        let cancel = gtk::Button::with_label("Cancel");
        let apply = gtk::Button::with_label("Apply");
        apply.add_css_class("suggested-action");
        footer.append(&back);
        footer.append(&cancel);
        footer.append(&apply);
        page.append(&footer);
        let this = Rc::new(Self {
            page,
            owner: Rc::downgrade(owner),
            album: album.clone(),
            files,
            picks,
            warnings,
            matches: RefCell::new(matches),
            updating: Cell::new(false),
            unused,
            tags,
            summary,
            apply,
            revision: Cell::default(),
        });
        this.order_button(&actions);
        back.connect_clicked(glib::clone!(
            #[weak]
            owner,
            move |_| owner.back()
        ));
        cancel.connect_clicked(glib::clone!(
            #[weak]
            owner,
            move |_| owner.close()
        ));
        overwrite.connect_toggled(glib::clone!(
            #[weak]
            this,
            #[weak]
            owner,
            move |button| {
                owner.choices.borrow_mut().overwrite = button.is_active();
                this.refresh();
            }
        ));
        this.files.select_row(this.files.row_at_index(0).as_ref());
        this.connect();
        this.update();
        this
    }

    fn connect(self: &Rc<Self>) {
        for (i, pick) in self.picks.iter().enumerate() {
            pick.connect_selected_notify(glib::clone!(
                #[weak(rename_to=this)]
                self,
                move |pick| {
                    if this.updating.get() {
                        return;
                    }
                    let chosen = pick.selected().checked_sub(1).map(|n| n as usize);
                    let mut matches = this.matches.borrow_mut();
                    if chosen.is_some()
                        && let Some(other) = matches.iter().position(|&n| n == chosen)
                    {
                        matches.swap(i, other);
                    } else {
                        matches[i] = chosen;
                    }
                    drop(matches);
                    this.files.select_row(
                        i32::try_from(i)
                            .ok()
                            .and_then(|i| this.files.row_at_index(i))
                            .as_ref(),
                    );
                    this.update();
                }
            ));
        }
        self.files.connect_row_selected(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_, _| this.refresh()
        ));
        self.apply.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_| {
                let Some(owner) = this.owner.upgrade() else {
                    return;
                };
                if owner.generation == owner.cells.generation() {
                    if this.revision.get() != owner.cells.revision() {
                        this.refresh();
                        return;
                    }
                    let preview = this.preview(&owner);
                    owner.cells.run_bulk(|grid| preview.apply(grid));
                }
                owner.close();
            }
        ));
    }

    fn order_button(self: &Rc<Self>, actions: &gtk::Box) {
        let discs: BTreeSet<_> = self.album.tracks.iter().map(|t| t.disc).collect();
        let title = "Match in File Order";
        if discs.len() == 1 {
            let button = gtk::Button::with_label(title);
            button.connect_clicked(glib::clone!(
                #[weak(rename_to=this)]
                self,
                move |_| this.in_order(None)
            ));
            actions.append(&button);
        } else {
            let menu = gtk::MenuButton::builder().label(title).build();
            let popup = gtk::Popover::new();
            let list = vertical();
            for disc in std::iter::once(None).chain(discs.into_iter().map(Some)) {
                let choice = disc.map_or_else(|| "All discs".into(), |d| format!("Disc {d}"));
                let button = gtk::Button::with_label(&choice);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to=this)]
                    self,
                    #[weak]
                    popup,
                    move |_| {
                        popup.popdown();
                        this.in_order(disc);
                    }
                ));
                list.append(&button);
            }
            let pane = scroll(&list);
            pane.set_propagate_natural_height(true);
            pane.set_max_content_height(320);
            popup.set_child(Some(&pane));
            menu.set_popover(Some(&popup));
            actions.append(&menu);
        }
    }

    fn in_order(self: &Rc<Self>, disc: Option<usize>) {
        let mut tracks = self
            .album
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| disc.is_none_or(|d| t.disc == d));
        for index in &mut *self.matches.borrow_mut() {
            *index = tracks.next().map(|(i, _)| i);
        }
        self.update();
    }

    fn update(self: &Rc<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        self.updating.set(true);
        let matches = self.matches.borrow();
        let mut used = vec![false; self.album.tracks.len()];
        for (i, &track) in matches.iter().enumerate() {
            let index = track
                .and_then(|t| u32::try_from(t + 1).ok())
                .unwrap_or_default();
            self.picks[i].set_selected(index);
            let length = owner.selection.files[i].song.length;
            let other = track.and_then(|t| {
                used[t] = true;
                self.album.tracks[t].length
            });
            let warn = length
                .zip(other)
                .is_some_and(|(a, b)| a.abs_diff(b) > 10_000);
            let text = if warn {
                format!("{} ⚠", time(length))
            } else {
                time(length)
            };
            self.warnings[i].set_text(&text);
            self.warnings[i]
                .set_tooltip_text(warn.then_some("Lengths differ by more than ten seconds"));
        }
        self.updating.set(false);
        let missing: Vec<_> = self
            .album
            .tracks
            .iter()
            .zip(used)
            .filter(|(_, used)| !*used)
            .map(|(track, _)| track_name(track))
            .collect();
        let text = if missing.is_empty() {
            "All tracks matched".into()
        } else {
            format!("Not used: {}", missing.join(", "))
        };
        self.unused.set_text(&text);
        self.unused.set_tooltip_text(Some(&text));
        self.refresh();
    }

    fn preview(&self, owner: &Window) -> Preview {
        let focus = self
            .files
            .selected_row()
            .map_or(0, |r| usize::try_from(r.index()).unwrap_or_default());
        Preview::new(
            &owner.cells.grid(),
            &owner.selection,
            &self.album,
            &self.matches.borrow(),
            focus,
            &owner.choices.borrow(),
        )
    }

    pub(super) fn refresh(self: &Rc<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        if owner.generation != owner.cells.generation() {
            owner.close();
            return;
        }
        self.revision.set(owner.cells.revision());
        let preview = self.preview(&owner);
        let message = format!(
            "{} in {} would change.",
            count(preview.cells(), "cell", "cells"),
            count(preview.files, "file", "files")
        );
        self.summary.set_text(&message);
        self.summary.set_tooltip_text(Some(&message));
        self.apply.set_sensitive(preview.cells() > 0);
        while let Some(child) = self.tags.first_child() {
            self.tags.remove(&child);
        }
        let tags: Vec<_> = preview.rows.keys().copied().collect();
        let active = tags
            .iter()
            .filter(|tag| owner.choices.borrow().take.contains(tag))
            .count();
        let all = gtk::CheckButton::with_label("Tag");
        all.set_active(!tags.is_empty() && active == tags.len());
        all.set_inconsistent(active > 0 && active < tags.len());
        let header = tag_line(&all, "In the file", "From MusicBrainz", "Changes");
        header.add_css_class("heading");
        self.tags.append(&header);
        all.connect_toggled(glib::clone!(
            #[weak(rename_to=this)]
            self,
            #[weak]
            owner,
            move |button| {
                for &field in &tags {
                    set(&owner, field, button.is_active());
                }
                owner.remember();
                this.refresh();
            }
        ));
        for (tag, values) in preview.rows {
            self.tag(&owner, tag, &values);
        }
    }

    fn tag(self: &Rc<Self>, owner: &Rc<Window>, field: Field, values: &Row) {
        let button = gtk::CheckButton::with_label(field.title());
        button.set_active(owner.choices.borrow().take.contains(&field));
        let mut changes = if !button.is_active() {
            "—".into()
        } else if values.changes == 0 {
            "(kept)".into()
        } else {
            count(values.changes, "file", "files")
        };
        if values.library > 0 {
            changes = format!("{changes} · {} library only", values.library);
        }
        let line = tag_line(&button, &values.old, &values.new, &changes);
        self.tags.append(&line);
        button.connect_toggled(glib::clone!(
            #[weak(rename_to=this)]
            self,
            #[weak]
            owner,
            move |button| {
                set(&owner, field, button.is_active());
                owner.remember();
                this.refresh();
            }
        ));
    }
}

fn set(owner: &Window, field: Field, take: bool) {
    if take {
        owner.choices.borrow_mut().take.insert(field);
    } else {
        owner.choices.borrow_mut().take.remove(&field);
    }
}

fn tag_line(button: &gtk::CheckButton, old: &str, new: &str, changes: &str) -> gtk::Box {
    let line = row();
    button.set_size_request(178, -1);
    line.append(button);
    line.append(&column(if old.is_empty() { "(empty)" } else { old }, 24));
    line.append(&column(if new.is_empty() { "—" } else { new }, 24));
    line.append(&column(changes, 17));
    line
}

fn track_names(album: &Release) -> gtk::StringList {
    let names = gtk::StringList::new(&["(none)"]);
    for track in &album.tracks {
        names.append(&track_name(track));
    }
    names
}

fn file_header(page: &gtk::Box) {
    let headers = row();
    headers.add_css_class("heading");
    headers.append(&column("File", 32));
    headers.append(&column("Length", 7));
    headers.append(&column("Track and length", 43));
    page.append(&headers);
}

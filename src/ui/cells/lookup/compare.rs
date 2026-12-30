//! Match files to tracks, then choose the values to take for all matched files.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Weak,
};

use media_organizer::{
    folder::{
        lookup::{Preview, Row},
        pictures::Front,
    },
    musicbrainz::{Release, Track, match_tracks},
    tr, tr_count, tr_in,
};

use super::{
    Cell, Edition, Field, Rc, RefCell, Rows, Window, column, cover::Cover, horizontal, label,
    narrow, row, scroll, value, vertical,
};
use gtk::{glib, prelude::*};

/// The widths of the columns with the files, their lengths, which can have a warning sign after them,
/// and the tracks. The first and the last one also get the space that is left.
const FILE: i32 = 24;
const LENGTH: i32 = 8;
const TRACKS: i32 = 56;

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
    names: gtk::SizeGroup,
    all: gtk::CheckButton,
    lines: RefCell<BTreeMap<Field, TagLine>>,
    cover: Option<Rc<Cover>>,
    front: RefCell<Option<Front>>,
    picture: TagLine,
    image: gtk::Image,
    summary: gtk::Label,
    apply: gtk::Button,
    revision: Cell<u64>,
}

fn time(ms: Option<u64>) -> String {
    ms.map_or_default(|n| format!("{}:{:02}", n / 60000, n / 1000 % 60))
}

/// The number and the title of a track.
fn track_name(track: &Track) -> String {
    let mut name = format!("{}-{}", track.disc, track.position);
    if !track.number.is_empty() && track.number != track.position.to_string() {
        name = format!("{name} ({})", track.number);
    }
    let title = track
        .tags
        .get(&Field::Title)
        .map_or_default(|v| v.join("; "));
    format!("{name}  {title}")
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
            page.append(&label(tr!(
                "MusicBrainz returned fewer tracks than listed. Check each match."
            )));
        }
        let files = gtk::ListBox::new();
        files.set_show_separators(true);
        let mut picks = Vec::new();
        let mut warnings = Vec::new();
        let names = track_names(album);
        let files_to_match = owner.selection.files.iter().map(|file| file.song.clone());
        let matches = match_tracks(&files_to_match.collect::<Vec<_>>(), &album.tracks);
        header(&page, owner.rows.heading());
        for file in &owner.selection.files {
            let line = row();
            line.append(&column(&file.name, FILE));
            let length = narrow(&time(file.song.length), LENGTH);
            line.append(&length);
            warnings.push(length);
            let pick = track_list(&names);
            line.append(&pick);
            picks.push(pick);
            files.append(&line);
        }
        page.append(&scroll(&files));
        let actions = horizontal();
        let unused = column("", 20);
        actions.append(&unused);
        page.append(&actions);
        page.append(&label(owner.rows.take()));
        let names = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        let cover = owner.cover(&album.edition.id);
        let (picture, image) = TagLine::front(&names);
        picture.row.set_visible(cover.is_some());
        let (tags, all) = tag_list(&page, &names, (&picture.row, owner.rows.before()));
        let overwrite = gtk::CheckButton::with_label(tr!("Overwrite existing values"));
        overwrite.set_active(owner.choices.borrow().overwrite);
        page.append(&overwrite);
        let footer = horizontal();
        let summary = column("", 24);
        footer.append(&summary);
        // Translators: Go back to the page before this one.
        let back = gtk::Button::with_label(tr_in!("page", "Back"));
        let cancel = gtk::Button::with_label(tr!("Cancel"));
        let apply = gtk::Button::with_label(tr!("Apply"));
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
            names,
            all,
            cover,
            picture,
            image,
            front: RefCell::default(),
            lines: RefCell::default(),
            summary,
            apply,
            revision: Cell::default(),
        });
        this.order_button(&actions, owner.rows.in_order());
        this.connect_buttons(owner, &back, &cancel, &overwrite);
        this.files.select_row(this.files.row_at_index(0).as_ref());
        this.connect();
        this.update();
        this
    }

    fn connect_buttons(
        self: &Rc<Self>,
        owner: &Rc<Window>,
        back: &gtk::Button,
        cancel: &gtk::Button,
        overwrite: &gtk::CheckButton,
    ) {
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
            #[weak(rename_to=this)]
            self,
            #[weak]
            owner,
            move |button| {
                owner.choices.borrow_mut().overwrite = button.is_active();
                this.refresh();
            }
        ));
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
        self.connect_tag(&self.all, None);
        self.connect_tag(&self.picture.button, Some(Field::Pictures));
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
                    owner
                        .cells
                        .report_bulk(|grid| Ok(owner.rows.changed(preview.apply(grid))));
                }
                owner.close();
            }
        ));
    }

    fn order_button(self: &Rc<Self>, actions: &gtk::Box, title: &str) {
        let discs: BTreeSet<_> = self.album.tracks.iter().map(|t| t.disc).collect();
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
                let choice =
                    disc.map_or_else(|| tr!("All discs").into(), |disc| tr!("Disc {disc}", disc));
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
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let mut tracks = self
            .album
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| disc.is_none_or(|d| t.disc == d));
        let mut matches = self.matches.borrow_mut();
        if let Rows::Songs(numbers) = &owner.rows {
            // MusicBrainz also lists what is hidden before the first song, and tracks with files.
            for (index, number) in matches.iter_mut().zip(numbers) {
                let mut tracks = tracks.clone();
                *index = tracks
                    .find(|(_, t)| t.position == usize::from(*number))
                    .map(|(i, _)| i);
            }
        } else {
            for index in &mut *matches {
                *index = tracks.next().map(|(i, _)| i);
            }
        }
        drop(matches);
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
                .set_tooltip_text(warn.then_some(tr!("Lengths differ by more than ten seconds")));
        }
        self.updating.set(false);
        let missing: Vec<_> = self
            .album
            .tracks
            .iter()
            .zip(used)
            .filter(|(_, used)| !*used)
            .map(|(track, _)| match track.length {
                Some(_) => format!("{} ({})", track_name(track), time(track.length)),
                None => track_name(track),
            })
            .collect();
        let text = if missing.is_empty() {
            tr!("All tracks matched").into()
        } else {
            // Translators: {tracks} lists the tracks of a release that match no file.
            tr!("Not used: {tracks}", tracks = missing.join(", "))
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
            self.front.borrow().as_ref(),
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
        let changed = self.revision.replace(owner.cells.revision()) != owner.cells.revision();
        let facts = self.update_cover(&owner, changed);
        let mut preview = self.preview(&owner);
        let front = preview.rows.remove(&Field::Pictures);
        let message = if self.matches.borrow().iter().all(Option::is_none) {
            owner.rows.unmatched()
        } else {
            owner.rows.changes(preview.cells(), preview.files)
        };
        self.summary.set_text(&message);
        self.summary.set_tooltip_text(Some(&message));
        self.apply.set_sensitive(preview.cells() > 0);
        // A different match can change the set of tags. Otherwise keep the focused
        // check button and the scroll position while updating the comparison.
        let mut lines = self.lines.borrow_mut();
        if lines.keys().ne(preview.rows.keys()) {
            while let Some(child) = self.tags.first_child() {
                self.tags.remove(&child);
            }
            lines.clear();
            for &field in preview.rows.keys() {
                let line = TagLine::new(field.display_name(), &self.names);
                self.connect_tag(&line.button, Some(field));
                self.tags.append(&line.row);
                lines.insert(field, line);
            }
        }
        self.updating.set(true);
        let choices = owner.choices.borrow();
        let mut active = 0;
        for (field, values) in preview.rows {
            let take = choices.take.contains(&field);
            active += usize::from(take);
            lines[&field].update(take, &values, &owner.rows);
        }
        let total = lines.len() + usize::from(front.is_some());
        if let Some(mut row) = front {
            let take = choices.take.contains(&Field::Pictures);
            active += usize::from(take);
            row.new = facts;
            self.picture.update(take, &row, &owner.rows);
        }
        self.all.set_sensitive(total > 0);
        self.all.set_active(active > 0 && active == total);
        self.all.set_inconsistent(active > 0 && active < total);
        self.updating.set(false);
    }

    fn update_cover(&self, owner: &Window, changed: bool) -> String {
        let Some(cover) = &self.cover else {
            return String::new();
        };
        let result = cover.result.get();
        let ready = result.is_some_and(Result::is_ok);
        self.picture.button.set_sensitive(ready);
        self.image.set_visible(ready);
        match result {
            Some(Ok(loaded)) => {
                if changed || self.front.borrow().is_none() {
                    self.front.replace(Some(loaded.plan(&owner.cells.grid())));
                    self.image.set_paintable(Some(loaded.preview.texture()));
                }
                return loaded.facts();
            }
            Some(Err(message)) => self.picture.show("—", message, "—"),
            None => self.picture.show("—", tr!("Loading cover"), "—"),
        }
        String::new()
    }

    fn connect_tag(self: &Rc<Self>, button: &gtk::CheckButton, field: Option<Field>) {
        button.connect_toggled(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |button| {
                if this.updating.get() {
                    return;
                }
                let Some(owner) = this.owner.upgrade() else {
                    return;
                };
                let set = |tag| {
                    if button.is_active() {
                        owner.choices.borrow_mut().take.insert(tag);
                    } else {
                        owner.choices.borrow_mut().take.remove(&tag);
                    }
                };
                if let Some(tag) = field {
                    set(tag);
                } else {
                    if this
                        .cover
                        .as_ref()
                        .is_some_and(|c| c.result.get().is_none_or(Result::is_ok))
                    {
                        set(Field::Pictures);
                    }
                    for &tag in this.lines.borrow().keys() {
                        set(tag);
                    }
                }
                owner.remember();
                this.refresh();
            }
        ));
    }
}

fn tag_list(
    page: &gtk::Box,
    names: &gtk::SizeGroup,
    (picture, before): (&gtk::Box, &str),
) -> (gtk::Box, gtk::CheckButton) {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = TagLine::new(tr_in!("heading", "Tag"), names);
    // Translators: The heading above how many files a tag changes in.
    let changes = tr_in!("heading", "Changes");
    header.show(before, tr!("From the release"), changes);
    header.row.add_css_class("heading");
    list.append(&header.row);
    list.append(picture);
    let tags = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list.append(&tags);
    page.append(&scroll(&list));
    (tags, header.button)
}

struct TagLine {
    row: gtk::Box,
    button: gtk::CheckButton,
    old: gtk::Label,
    new: gtk::Label,
    changes: gtk::Label,
}

impl TagLine {
    fn new(title: &str, names: &gtk::SizeGroup) -> Self {
        let row = row();
        row.set_margin_top(0);
        row.set_margin_bottom(1);
        let button = gtk::CheckButton::with_label(title);
        button.set_size_request(178, -1);
        names.add_widget(&button);
        row.append(&button);
        let old = column("", 24);
        let new = column("", 24);
        // Give the extra width to the values so that an entire ID fits on each side.
        let changes = column("", 18);
        changes.set_hexpand(false);
        row.append(&old);
        row.append(&new);
        row.append(&changes);
        Self {
            row,
            button,
            old,
            new,
            changes,
        }
    }

    fn front(names: &gtk::SizeGroup) -> (Self, gtk::Image) {
        let line = Self::new(tr!("Front cover"), names);
        let image = gtk::Image::builder()
            .pixel_size(crate::ui::picture::Preview::SIDE)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        // Keep the text columns aligned and the following rows still while the cover loads.
        let group = horizontal();
        group.set_size_request(line.new.width_request(), crate::ui::picture::Preview::SIDE);
        line.new.set_width_request(1);
        line.row.remove(&line.new);
        group.append(&image);
        group.append(&line.new);
        line.row.insert_child_after(&group, Some(&line.old));
        (line, image)
    }

    fn update(&self, take: bool, values: &Row, rows: &Rows) {
        self.button.set_active(take);
        let mut changes = if !take {
            "—".into()
        } else if values.changes == 0 {
            // Translators: The value of the tag stays as it is.
            tr!("(kept)").into()
        } else {
            rows.count(values.changes)
        };
        if values.library > 0 {
            changes = tr_count!(
                // Translators: {changes} is a text such as “3 files”. {library} is how many of them
                // get the value only in the library. There is little space.
                "{changes} · {library} library only",
                "{changes} · {library} library only",
                library = values.library,
                changes
            );
        }
        self.show(&values.old, &values.new, &changes);
    }

    fn show(&self, old: &str, new: &str, changes: &str) {
        let old = if old.is_empty() { tr!("(empty)") } else { old };
        let new = if new.is_empty() { "—" } else { new };
        for (label, text) in [(&self.old, old), (&self.new, new), (&self.changes, changes)] {
            label.set_text(text);
            label.set_tooltip_text(Some(text));
        }
    }
}

fn track_names(album: &Release) -> gtk::StringList {
    // Translators: No track of the release belongs to this file.
    let names = gtk::StringList::new(&[tr!("(none)")]);
    for track in &album.tracks {
        names.append(&format!("{}    {}", track_name(track), time(track.length)));
    }
    names
}

/// The tracks to choose from for a file. The list is as wide as those in the other rows, whatever is
/// chosen in it.
fn track_list(names: &gtk::StringList) -> gtk::DropDown {
    let pick = gtk::DropDown::builder()
        .model(names)
        .expression(gtk::StringObject::this_expression("string"))
        .enable_search(true)
        .search_match_mode(gtk::StringFilterMatchMode::Substring)
        .hexpand(true)
        .width_request(8 * TRACKS)
        .build();
    // The list that opens has all of the texts, and the sign beside the chosen one.
    pick.set_list_factory(pick.factory().as_ref());
    let chosen = gtk::SignalListItemFactory::new();
    chosen.connect_setup(|_, item| {
        let text = column("", 0);
        // The length is at the end.
        text.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&text));
        }
    });
    chosen.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>();
        let shown = item.and_then(|item| item.child().and_downcast::<gtk::Label>());
        let name = item.and_then(|item| item.item().and_downcast::<gtk::StringObject>());
        if let Some((label, name)) = shown.zip(name) {
            label.set_text(&name.string());
            label.set_tooltip_text(Some(&name.string()));
        }
    });
    pick.set_factory(Some(&chosen));
    pick
}

fn header(page: &gtk::Box, what: &str) {
    let headers = row();
    // The rows below it are in a frame and have a margin of their own.
    headers.set_margin_start(9);
    headers.set_margin_end(9);
    headers.add_css_class("heading");
    headers.append(&column(what, FILE));
    headers.append(&narrow(tr_in!("heading", "Length"), LENGTH));
    headers.append(&column(tr!("Track and length"), TRACKS));
    page.append(&headers);
}

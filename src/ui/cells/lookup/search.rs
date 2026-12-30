//! Search form, paged release list and cancellable background work.

use std::{sync::mpsc, time::Duration};

use super::{
    Answer, Arc, AtomicBool, Edition, Field, Ordering, Rc, RefCell, Request, Selection, Window,
    horizontal, label, row, scroll, value, vertical,
};
use gtk::{glib, prelude::*};
use media_organizer::{tr, tr_count, tr_in};

pub(super) struct Search {
    pub page: gtk::Box,
    pub album: gtk::Entry,
    artist: gtk::Entry,
    code: gtk::Entry,
    submit: gtk::Button,
    lengths: gtk::Button,
    pub results: gtk::ListBox,
    columns: Columns,
    rows: RefCell<Vec<Edition>>,
    more: RefCell<Option<Request>>,
    status: gtk::Label,
    next: gtk::Button,
    website: gtk::Button,
    stop: gtk::Button,
    cancel: gtk::Button,
}

/// What there is to see of each release, at most how many characters wide, and whether it also gets
/// the space that is left.
const COLUMNS: [(Field, i32, bool); 9] = [
    (Field::Album, 40, true),
    (Field::AlbumArtist, 30, true),
    (Field::ReleaseDate, 10, false),
    (Field::ReleaseCountry, 12, false),
    (Field::Label, 24, true),
    (Field::TrackTotal, 18, false),
    (Field::CatalogNumber, 14, false),
    (Field::Barcode, 14, false),
    (Field::ReleaseType, 14, false),
];

/// How wide the note about a release is at most.
const NOTE: i32 = 16;

/// Give each column the same width in all rows. This is as much as its texts need, as long as there
/// is enough space.
struct Columns([gtk::SizeGroup; COLUMNS.len() + 1]);

impl Columns {
    fn new() -> Self {
        Self(std::array::from_fn(|_| {
            gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal)
        }))
    }

    fn add(&self, line: &gtk::Box, column: usize, text: &str, width: i32, expand: bool) {
        let cell = label(text);
        cell.set_ellipsize(gtk::pango::EllipsizeMode::End);
        cell.set_max_width_chars(width);
        cell.set_hexpand(expand);
        cell.set_tooltip_text(Some(text));
        self.0[column].add_widget(&cell);
        line.append(&cell);
    }
}

fn release_row(columns: &Columns, edition: Option<&Edition>) -> gtk::Box {
    let line = row();
    for (index, (field, width, expand)) in COLUMNS.into_iter().enumerate() {
        let text = match edition {
            None => match field {
                Field::AlbumArtist => Field::Artist.display_name(),
                Field::ReleaseDate => tr_in!("release column", "Date"),
                Field::ReleaseCountry => tr_in!("release column", "Country"),
                // Translators: The kind of a release, such as an album or a single.
                Field::ReleaseType => tr_in!("release column", "Type"),
                // Translators: The catalog number of a release. There is little space.
                Field::CatalogNumber => tr_in!("release column", "Catalog"),
                // Translators: How many tracks a release has.
                Field::TrackTotal => tr_in!("release column", "Tracks"),
                _ => field.display_name(),
            }
            .to_owned(),
            Some(e) if field == Field::TrackTotal => {
                let media = e
                    .media
                    .iter()
                    .map(|(format, n)| format!("{n} {format}"))
                    .collect::<Vec<_>>();
                if media.is_empty() {
                    e.count.to_string()
                } else {
                    media.join(" + ")
                }
            }
            Some(e) => value(e, field),
        };
        columns.add(&line, index, &text, width, expand);
    }
    // Translators: A short text of MusicBrainz about a release, such as “deluxe edition”.
    let note = edition.map_or_else(|| tr_in!("heading", "Note"), |e| &e.note);
    columns.add(&line, COLUMNS.len(), note, NOTE, false);
    if edition.is_none() {
        line.add_css_class("heading");
        // The rows below it have a margin of their own.
        line.set_margin_start(8);
        line.set_margin_end(8);
    }
    line
}

fn input(line: &gtk::Box, title: &str, text: &str) -> gtk::Entry {
    let entry = gtk::Entry::builder().text(text).hexpand(true).build();
    let name = label(title);
    name.set_mnemonic_widget(Some(&entry));
    line.append(&name);
    line.append(&entry);
    entry
}

impl Search {
    pub fn new(selection: &Selection) -> Self {
        let page = vertical();
        let top = horizontal();
        let album = input(&top, Field::Album.display_name(), &selection.album);
        let artist = input(&top, Field::Artist.display_name(), &selection.artist);
        let line = horizontal();
        let code = input(
            &line,
            // Translators: What to enter there. The link is that of a release at MusicBrainz.
            tr!("Barcode, catalog number or release link"),
            &selection.id,
        );
        let actions = horizontal();
        let search = gtk::Button::with_label(tr_in!("button", "Search"));
        let lengths = gtk::Button::with_label(tr!("Search by Track Lengths"));
        lengths.set_tooltip_text(Some(tr!("Use one complete disc, in track order")));
        let stop = gtk::Button::with_label(tr!("Stop"));
        stop.set_visible(false);
        actions.append(&search);
        actions.append(&lengths);
        actions.append(&stop);
        page.append(&top);
        page.append(&line);
        page.append(&actions);
        let table = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let columns = Columns::new();
        table.append(&release_row(&columns, None));
        let results = gtk::ListBox::new();
        results.set_activate_on_single_click(false);
        results.set_show_separators(true);
        table.append(&results);
        page.append(&scroll(&table));
        let status = label(tr!(
            "Search sends the terms above to MusicBrainz. Search by Track Lengths sends only \
             lengths."
        ));
        status.set_wrap(true);
        page.append(&status);
        let footer = horizontal();
        let source = label(tr!(
            "Tags from MusicBrainz · Covers from the Cover Art Archive"
        ));
        source.set_hexpand(true);
        footer.append(&source);
        let website = gtk::Button::with_label(tr!("Open Website"));
        let cancel = gtk::Button::with_label(tr!("Cancel"));
        // Translators: Go on to the next page of the window.
        let next = gtk::Button::with_label(tr_in!("page", "Next"));
        next.add_css_class("suggested-action");
        website.set_sensitive(false);
        next.set_sensitive(false);
        footer.append(&website);
        footer.append(&cancel);
        footer.append(&next);
        page.append(&footer);
        Self {
            page,
            album,
            artist,
            code,
            submit: search,
            lengths,
            stop,
            results,
            columns,
            rows: RefCell::default(),
            more: RefCell::default(),
            status,
            next,
            website,
            cancel,
        }
    }

    fn selected(&self) -> Option<usize> {
        usize::try_from(self.results.selected_row()?.index()).ok()
    }

    fn busy(&self, busy: bool) {
        self.stop.set_visible(busy);
        self.results.set_sensitive(!busy);
        self.submit.set_sensitive(!busy);
        self.lengths.set_sensitive(!busy);
        for entry in [&self.album, &self.artist, &self.code] {
            entry.set_sensitive(!busy);
        }
        let selected = self.selected();
        self.website
            .set_sensitive(!busy && selected.is_some_and(|i| i < self.rows.borrow().len()));
        self.next.set_sensitive(!busy && selected.is_some());
    }

    fn display(&self, editions: &[Edition], more: Option<Request>, append: bool, files: usize) {
        let first = if append { self.rows.borrow().len() } else { 0 };
        while let Some(row) = self.results.first_child() {
            self.results.remove(&row);
        }
        let mut rows = self.rows.take();
        rows.truncate(first);
        rows.extend_from_slice(editions);
        rows.sort_by_key(|e| (std::cmp::Reverse(e.score), e.count != files));
        for edition in &rows {
            self.results
                .append(&release_row(&self.columns, Some(edition)));
        }
        if more.is_some() {
            self.results.append(&label(tr!("More results")));
        }
        self.more.replace(more);
        let message = if rows.is_empty() {
            tr!("No releases found. Try another search.").into()
        } else {
            tr_count!(
                "{releases} release",
                "{releases} releases",
                releases = rows.len()
            )
        };
        self.rows.replace(rows);
        self.status.set_text(&message);
        if let Some(row) = i32::try_from(first)
            .ok()
            .and_then(|i| self.results.row_at_index(i))
        {
            self.results.select_row(Some(&row));
            row.grab_focus();
        }
        self.busy(false);
    }
}

impl Window {
    pub(super) fn connect(self: &Rc<Self>) {
        let form = &self.search;
        for entry in [&form.album, &form.artist, &form.code] {
            entry.connect_activate(glib::clone!(
                #[weak(rename_to=this)]
                self,
                move |_| this.search.submit.emit_clicked()
            ));
        }
        form.submit.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_| {
                let form = &this.search;
                match Request::search(&form.album.text(), &form.artist.text(), &form.code.text()) {
                    Ok(request) => this.start(request, false),
                    Err(message) => form.status.set_text(&message),
                }
            }
        ));
        form.lengths.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_| {
                let lengths = this.selection.files.iter().map(|f| f.song.length);
                if let Some(request) = Request::disc(lengths) {
                    this.start(request, false);
                } else {
                    this.search.status.set_text(tr!(
                        "Select one complete CD with known track lengths in file order."
                    ));
                }
            }
        ));
        form.results.connect_row_selected(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_, _| {
                this.search.busy(this.pending.borrow().is_some());
            }
        ));
        form.results.connect_row_activated(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_, _| this.next()
        ));
        form.next.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_| this.next()
        ));
        form.cancel.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_| this.close()
        ));
        form.stop.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_| {
                this.stop();
                this.search.busy(false);
                this.search.status.set_text(tr!("Search stopped."));
            }
        ));
        form.website.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            move |_| {
                if let Some(i) = this.search.selected()
                    && let Some(edition) = this.search.rows.borrow().get(i)
                {
                    let url = edition.website();
                    let status = this.search.status.clone();
                    glib::spawn_future_local(async move {
                        let opened = crate::ui::file_manager::browse(&status, &url).await;
                        if let Err(reason) = opened {
                            status.set_text(&reason);
                        }
                    });
                }
            }
        ));
    }

    fn next(self: &Rc<Self>) {
        let form = &self.search;
        let Some(i) = form.selected() else { return };
        if let Some(edition) = form.rows.borrow().get(i) {
            if let Ok(request) = Request::release(&edition.id) {
                self.start(request, false);
            }
        } else if let Some(request) = form.more.borrow().clone() {
            self.start(request, true);
        }
    }

    fn start(self: &Rc<Self>, request: Request, append: bool) {
        if self.pending.borrow().is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.pending.replace(Some(stop.clone()));
        self.search.busy(true);
        self.search.status.set_text(tr!("Waiting for MusicBrainz"));
        let (send, recv) = mpsc::channel();
        let client = self.client.clone();
        let cancel = stop.clone();
        std::thread::spawn(move || {
            let answer = client.get(&request, &cancel, || {
                let _ = send.send(None);
            });
            let _ = send.send(Some(answer));
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if stop.load(Ordering::Relaxed) {
                return glib::ControlFlow::Break;
            }
            let result = match recv.try_recv() {
                Ok(None) => {
                    this.search.status.set_text(tr!(
                        "MusicBrainz is busy. Trying again for up to 30 seconds."
                    ));
                    return glib::ControlFlow::Continue;
                }
                Ok(Some(answer)) => answer,
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(tr!("The search stopped unexpectedly.").to_owned())
                }
            };
            this.pending.take();
            this.search.busy(false);
            match result {
                Err(error) => this.search.status.set_text(&error),
                Ok(answer) => match answer.as_ref() {
                    Answer::Page(rows, more) => {
                        this.search
                            .display(rows, more.clone(), append, this.selection.files.len());
                    }
                    Answer::Release(album) => {
                        this.search
                            .status
                            .set_text(tr!("Choose a release or search again."));
                        this.show_release(album);
                    }
                },
            }
            glib::ControlFlow::Break
        });
    }
}

//! The tags of the songs on a CD before they are files. They are those of the files that stand for the
//! songs, as a tag editor has them, so that what the editors do with tags works here too.

use std::{cell::RefCell, collections::BTreeMap, path::PathBuf, sync::Arc};

use gtk::glib;
use media_organizer::{
    convert::Disc,
    folder::{Column, Records, names::Options},
    grid::{CellId, Grid, RecordId},
    tags::{self, Custom, Field, Fields, Kept, KeptValue, Metadata, SEPARATOR, pictures::Edit},
};

use super::{super::TagSettings, Texts};
use crate::ui::cells::{Cells, lookup};

pub(super) struct Tags {
    cells: Cells,
    /// The number of each song, by its row.
    numbers: Vec<u8>,
    /// The songs that have the artist of the album, since that was first typed. While it is typed, it
    /// can be that of others for a moment.
    alike: RefCell<Option<Vec<RecordId>>>,
}

/// What the new files get.
#[derive(Default)]
pub(super) struct Chosen {
    pub(super) texts: BTreeMap<u8, Kept>,
    pub(super) pictures: BTreeMap<u8, Arc<Edit>>,
}

/// The definitions for the files that stand for songs. These have a place for every tag, as what the
/// settings say about FLAC files is not about them. The new files follow the settings.
pub(super) fn definitions(custom: &Custom) -> Custom {
    let mut all = Custom::default();
    for field in Field::ALL {
        all.set_hidden(field, custom.hidden(field));
    }
    all
}

/// Read the files that stand for the songs of a disc.
pub(super) fn read(disc: &Disc, custom: &Custom) -> Vec<Result<Metadata, tags::Error>> {
    let files = disc.songs().map(|song| disc.stand_in(song.number));
    files.map(|file| tags::read(&file, custom)).collect()
}

impl Tags {
    /// Start with what the disc says about its songs, given what was [read](read) of the files.
    pub(super) fn new(
        disc: &Disc,
        songs: Vec<Result<Metadata, tags::Error>>,
        custom: Custom,
        settings: TagSettings,
    ) -> Self {
        let numbers: Vec<_> = disc.songs().map(|song| song.number).collect();
        let files = numbers.iter().map(|number| disc.stand_in(*number));
        let names = files.filter_map(|file| file.file_name().map(PathBuf::from));
        let mut records = Records::new(disc.folder().to_owned(), names.collect(), custom);
        for (row, song) in (0..).zip(songs) {
            records.set(RecordId(row), song);
        }
        let cells = Cells::default();
        // What a CD says is often cut off or in capitals, and nobody has chosen it.
        cells.set_name_options(Options {
            overwrite: true,
            ..settings.names
        });
        cells.set_settings_path(settings.file);
        cells.set_split_rules(settings.splitting);
        cells.set_value_rules(settings.values);
        cells.replace(Grid::new(Box::new(records)));
        let this = Self {
            cells,
            numbers,
            alike: RefCell::default(),
        };
        for (row, number) in (0..).zip(&this.numbers) {
            for (field, values) in disc.texts(*number) {
                this.set(&[RecordId(row)], field, &values.join(SEPARATOR));
            }
        }
        this.complete_artists();
        // A look-up is for the selected files.
        this.cells.grid_mut().select_all();
        this
    }

    /// Have commands say in a label what they did.
    pub(super) fn set_status(&self, label: &gtk::Label) {
        self.cells.set_status(label);
    }

    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) -> glib::SignalHandlerId {
        self.cells.connect_changed(changed)
    }

    pub(super) fn look_up(&self, window: &gtk::Window) {
        self.alike.take();
        lookup::open(
            &self.cells,
            window,
            lookup::Rows::Songs(self.numbers.clone()),
        );
    }

    fn rows(&self) -> impl Iterator<Item = RecordId> {
        (0..).zip(&self.numbers).map(|(row, _)| RecordId(row))
    }

    fn cell(grid: &Grid, record: RecordId, tag: Field) -> Option<CellId> {
        let field = grid
            .source::<Records>()?
            .columns()
            .field(Column::Tag(tag))?;
        Some(CellId { record, field })
    }

    fn text(&self, record: RecordId, tag: Field) -> String {
        let grid = self.cells.grid();
        let cell = Self::cell(&grid, record, tag);
        cell.map_or_default(|cell| grid.value(cell).into_owned())
    }

    fn set(&self, rows: &[RecordId], tag: Field, text: &str) {
        let mut grid = self.cells.grid_mut();
        let cells = rows.iter().filter_map(|row| Self::cell(&grid, *row, tag));
        let cells: Vec<_> = cells.collect();
        grid.spread(&cells, text);
    }

    /// The text that all songs have in common, or nothing if there are several.
    fn common(&self, tag: Field) -> Option<String> {
        let mut texts = self.rows().map(|row| self.text(row, tag));
        let first = texts.next().unwrap_or_default();
        texts.all(|text| text == first).then_some(first)
    }

    /// The album and its artist.
    pub(super) fn texts(&self) -> Texts {
        [Field::Album, Field::AlbumArtist].map(|tag| self.common(tag))
    }

    pub(super) fn set_album(&self, album: &str) {
        self.set(&self.rows().collect::<Vec<_>>(), Field::Album, album);
    }

    /// Name the artist of the album, who is also that of the songs of which no other one is known.
    pub(super) fn set_artist(&self, artist: &str) {
        let is_alike = |row: &RecordId| {
            let artist = self.text(*row, Field::Artist);
            artist.is_empty() || artist == self.text(*row, Field::AlbumArtist)
        };
        let mut alike = self.alike.borrow_mut();
        let alike = alike.get_or_insert_with(|| self.rows().filter(is_alike).collect());
        self.set(alike, Field::Artist, artist);
        self.set(&self.rows().collect::<Vec<_>>(), Field::AlbumArtist, artist);
    }

    /// A CD can name only the artist of the album or only those of the songs.
    fn complete_artists(&self) {
        for row in self.rows() {
            if self.text(row, Field::Artist).is_empty() {
                let artist = self.text(row, Field::AlbumArtist);
                self.set(&[row], Field::Artist, &artist);
            }
        }
        if let Some(artist) = self.common(Field::Artist)
            && self.common(Field::AlbumArtist).as_deref() == Some("")
        {
            self.set(
                &self.rows().collect::<Vec<_>>(),
                Field::AlbumArtist,
                &artist,
            );
        }
    }

    /// The tags and pictures as they are now.
    pub(super) fn chosen(&self) -> Chosen {
        let mut chosen = Chosen::default();
        let grid = self.cells.grid();
        let Some(records) = grid.source::<Records>() else {
            return chosen;
        };
        for (record, edits) in records.file_edits(grid.changes()) {
            let number = self.numbers[record.0 as usize];
            chosen.texts.insert(number, kept(edits.tags));
            if let Some(edit) = edits.pictures {
                chosen.pictures.insert(number, edit);
            }
        }
        chosen
    }
}

/// Texts that are not in a file yet.
fn kept(texts: Fields) -> Kept {
    let texts = texts.into_iter().filter(|(_, values)| !values.is_empty());
    let texts = texts.map(|(field, values)| {
        let value = KeptValue {
            values,
            in_file: Vec::new(),
        };
        (field, value)
    });
    texts.collect()
}

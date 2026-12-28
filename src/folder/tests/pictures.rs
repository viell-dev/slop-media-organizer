//! The pictures of several files at once. All pictures are made up.

use super::{
    super::pictures::{Chosen, Fate, Found, Outcome, Pictures, Source, read},
    *,
};
use crate::tags::{
    SaveChange, Use,
    pictures::{Kind, Picture},
    save::Change,
};

const FRONT: Kind = Kind::FRONT;

fn back() -> Kind {
    let mut kinds = Kind::all();
    kinds.find(|kind| kind.title() == "Cover (back)").unwrap()
}

/// A picture that differs by its number.
fn picture(number: u8) -> Picture {
    Picture::with(&[b"\xff\xd8\xff\xe0picture".as_slice(), &[number; 40]].concat()).unwrap()
}

/// A folder with copies of the sound files for tests, by the endings of these names.
struct Songs {
    dir: tempfile::TempDir,
    names: Vec<&'static str>,
    custom: Custom,
}

impl Songs {
    fn new(names: &[&'static str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for name in names {
            let ending = name.rsplit_once('.').unwrap().1;
            let sound = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone");
            fs::copy(sound.with_extension(ending), dir.path().join(name)).unwrap();
        }
        Self {
            dir,
            names: names.to_vec(),
            custom: Custom::default(),
        }
    }

    /// Have the settings use a kind of metadata like this.
    fn choose(&mut self, format: Format, location: Location, usage: Use) {
        let mut rules = self.custom.rules().clone();
        rules.choose(format, location, usage);
        self.custom.set_rules(rules);
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The files as they are now.
    fn grid(&self) -> Grid {
        let root = self.dir.path().to_owned();
        let mut records = Records::new(root, paths(&self.names), self.custom.clone());
        for (record, name) in (0..).zip(&self.names) {
            let data = tags::read(&self.path(name), &self.custom);
            records.set(RecordId(record), data);
        }
        Grid::new(Box::new(records))
    }

    /// The pictures in a file, with what kind of metadata has each.
    fn stored(&self, name: &str) -> Vec<(Location, String)> {
        let mut found = Vec::new();
        tags::each_picture(&self.path(name), |location, picture, bytes| {
            let number = bytes.last().unwrap();
            found.push((location, format!("{} {number}", picture.kind.title())));
        })
        .unwrap();
        found
    }
}

fn all(grid: &Grid) -> Vec<RecordId> {
    (0..grid.rows()).map(RecordId).collect()
}

fn found(grid: &Grid, chosen: &Chosen) -> Vec<Result<Found, &'static str>> {
    let records = grid.source::<Records>().unwrap();
    let files = chosen.files.iter();
    let found = files.map(|&file| read(&records.path(file), |_, _| {}));
    let found: Vec<_> = found.collect();
    let mut pictures = found.iter().flatten().flatten();
    let kept = pictures.any(|(_, picture)| picture.bytes().is_some());
    assert!(!kept, "a thousand files can have large ones");
    found
}

/// The pictures of all files.
fn open(grid: &Grid) -> Pictures {
    let chosen = Chosen::new(grid, &all(grid)).unwrap();
    let found = found(grid, &chosen);
    Pictures::new(grid, chosen, found)
}

/// Save all edits.
fn save(grid: &Grid) -> Vec<Result<(), String>> {
    let records = grid.source::<Records>().unwrap();
    let edits = records.file_edits(grid.changes()).into_iter();
    let saved = edits.map(|(record, edits)| {
        let plan = records.plan_all(record, &edits).file.unwrap()?;
        let change = Change::new(records.metadata(record).unwrap(), plan);
        let saved = change.save(&records.path(record));
        saved.map(|_| ()).map_err(|error| error.to_string())
    });
    saved.collect()
}

fn save_all(grid: &Grid) {
    for saved in save(grid) {
        saved.unwrap();
    }
}

fn shown(pictures: &Pictures, outcome: &Outcome) -> Vec<(String, Fate, usize)> {
    let rows = pictures.rows(outcome);
    rows.map(|row| (row.picture.kind.title(), row.fate, row.files.len()))
        .collect()
}

/// What the column shows for each file.
fn labels(grid: &Grid) -> Vec<String> {
    let field = field(Column::Tag(Field::Pictures));
    let cells = all(grid).into_iter();
    cells
        .map(|record| grid.value(CellId { record, field }).into_owned())
        .collect()
}

/// Give all files one front cover and a back cover, and save that.
fn with_covers(songs: &Songs, front: u8, back_cover: u8) {
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(front));
    let second = pictures.add(&picture(back_cover));
    pictures.describe(second, back(), "");
    pictures.apply(&mut grid);
    save_all(&grid);
}

#[test]
fn a_new_cover_takes_the_place_of_the_old_ones() {
    let songs = Songs::new(&["a.mp3", "b.flac", "c.m4a", "d.wv", "e.wma"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    assert_eq!(labels(&grid)[..2], ["Cover (front) (+1)"; 2]);
    let mut pictures = open(&grid);
    let stays = |kind: &str| (kind.to_owned(), Fate::Stays, 5);
    let outcome = pictures.outcome(&grid);
    // The pictures of the MP4 file count as those with the same bytes.
    let before = [stays("Cover (front)"), stays("Cover (back)")];
    assert_eq!(shown(&pictures, &outcome), before);
    assert!(!outcome.changes());
    assert_eq!(pictures.replaces(), None);

    let row = pictures.add(&picture(3));
    assert_eq!(pictures.replaces(), Some(true));
    let outcome = pictures.outcome(&grid);
    let mut after = vec![stays("Cover (front)")];
    after.push(("Cover (front)".into(), Fate::Replaced, 5));
    after.push(stays("Cover (back)"));
    assert_eq!(shown(&pictures, &outcome), after);

    // It gives the old ones back if it is something else.
    pictures.describe(row, Kind::OTHER, "Label of the tape");
    let outcome = pictures.outcome(&grid);
    let fates = shown(&pictures, &outcome).into_iter();
    assert!(
        fates
            .clone()
            .all(|(_, fate, files)| fate == Fate::Stays && files == 5)
    );
    let note = "1 MP4 file gets only the picture, without its type and description.";
    assert_eq!(pictures.notes(&outcome), [note]);
    pictures.describe(row, FRONT, "");
    assert_eq!(pictures.notes(&pictures.outcome(&grid)), [""; 0]);

    assert_eq!(pictures.apply(&mut grid), 5);
    assert_eq!(grid.pending_edits(), 5);
    // The pictures of all changed, but not what the cells say about them.
    assert_eq!(labels(&grid)[..2], ["Cover (front) (+1)"; 2]);
    let expected = |location, name: &str| -> Vec<_> {
        let kinds = match name {
            "c.m4a" => ["Other", "Other"],
            _ => ["Cover (front)", "Cover (back)"],
        };
        let texts = [format!("{} 3", kinds[0]), format!("{} 2", kinds[1])];
        texts.map(|text| (location, text)).to_vec()
    };
    save_all(&grid);
    for (name, location) in [
        ("a.mp3", Location::Id3),
        ("b.flac", Location::Vorbis),
        ("c.m4a", Location::Mp4),
        ("d.wv", Location::Ape),
        ("e.wma", Location::Asf),
    ] {
        let mut stored = songs.stored(name);
        if location == Location::Ape {
            // It is in the order of its keys.
            stored.sort_by_key(|(_, text)| text.contains("back"));
        }
        assert_eq!(stored, expected(location, name), "{name}");
    }
}

#[test]
fn a_new_cover_can_come_beside_the_old_ones() {
    let songs = Songs::new(&["a.mp3", "b.m4a"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(3));
    pictures.set_replaces(false);
    pictures.apply(&mut grid);
    save_all(&grid);
    let texts = |name| -> Vec<_> {
        let stored = songs.stored(name).into_iter();
        stored.map(|(_, text)| text).collect()
    };
    // Players show the first one.
    let covers = ["Cover (front) 1", "Cover (front) 3", "Cover (back) 2"];
    assert_eq!(texts("a.mp3"), covers);
    assert_eq!(texts("b.m4a"), ["Other 1", "Other 3", "Other 2"]);
}

#[test]
fn files_that_have_the_new_cover_get_no_edit() {
    let songs = Songs::new(&["a.mp3", "b.flac", "c.m4a"]);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(1));
    let edits = pictures.apply(&mut grid);
    assert_eq!(edits, 3);
    // Applying the same again changes nothing.
    assert_eq!(pictures.apply(&mut grid), 0);
    save_all(&grid);
    let grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(1));
    let outcome = pictures.outcome(&grid);
    assert!(!outcome.changes());
    let front = |fate| ("Cover (front)".to_owned(), fate, 3);
    let both = [front(Fate::Stays), front(Fate::Replaced)];
    assert_eq!(shown(&pictures, &outcome), both);
}

#[test]
fn an_edit_can_go_on_and_be_undone() {
    let songs = Songs::new(&["a.mp3", "b.flac"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.remove(0);
    let outcome = pictures.outcome(&grid);
    assert_eq!(shown(&pictures, &outcome).len(), 1);
    assert_eq!(pictures.apply(&mut grid), 2);
    assert_eq!(labels(&grid), ["Cover (back)"; 2]);

    // The dialog starts with what the last edit left.
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    assert_eq!(
        shown(&pictures, &outcome),
        [("Cover (back)".to_owned(), Fate::Stays, 2)]
    );
    pictures.replace(0, &picture(4));
    pictures.describe(0, back(), " Tray ");
    assert_eq!(pictures.apply(&mut grid), 2);
    assert_eq!(labels(&grid), ["Tray"; 2]);
    let new = Source::of_cell(&grid, RecordId(0)).unwrap();
    assert!(matches!(&new, Source::New(_)));
    assert_eq!(new.read().unwrap().last(), Some(&4));

    grid.undo();
    assert_eq!(labels(&grid), ["Cover (back)"; 2]);
    let stored = Source::of_cell(&grid, RecordId(0)).unwrap();
    assert_eq!(stored.path(), Some(&*songs.path("a.mp3")));
    assert_eq!(stored.read().unwrap().last(), Some(&2));
    grid.undo();
    assert_eq!(labels(&grid), ["Cover (front) (+1)"; 2]);
    assert_eq!(grid.pending_edits(), 0);
    let first = Source::of_cell(&grid, RecordId(0)).unwrap();
    assert_eq!(first.read().unwrap().last(), Some(&1));
    grid.redo();
    grid.redo();
    assert_eq!(labels(&grid), ["Tray"; 2]);
    save_all(&grid);
    let grid = songs.grid();
    assert_eq!(labels(&grid), ["Tray"; 2]);
    assert_eq!(
        songs.stored("a.mp3"),
        [(Location::Id3, "Cover (back) 4".to_owned())]
    );
}

#[test]
fn an_edit_that_leads_back_is_none() {
    let songs = Songs::new(&["a.mp3"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.describe(0, back(), "");
    pictures.describe(1, FRONT, "");
    pictures.apply(&mut grid);
    assert_eq!(grid.pending_edits(), 1);
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    let rows: Vec<_> = pictures
        .rows(&outcome)
        .map(|row| (row.row, row.picture.kind))
        .collect();
    for (row, kind) in rows {
        let other = if kind == FRONT { back() } else { FRONT };
        pictures.describe(row, other, "");
    }
    assert!(pictures.outcome(&grid).changes());
    pictures.apply(&mut grid);
    assert_eq!(grid.pending_edits(), 0);
}

#[test]
fn a_change_goes_to_each_tag_that_has_the_picture() {
    let mut songs = Songs::new(&["a.mp3"]);
    songs.choose(Format::Mp3, Location::Ape, Use::Write);
    with_covers(&songs, 1, 2);
    let both = |front: u8, back: u8| {
        let texts = [
            format!("Cover (front) {front}"),
            format!("Cover (back) {back}"),
        ];
        let of = |location| texts.clone().map(|text| (location, text));
        [of(Location::Id3), of(Location::Ape)].concat()
    };
    assert_eq!(songs.stored("a.mp3"), both(1, 2));

    // By default, a save only updates an APE tag.
    songs.custom = Custom::default();
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    assert_eq!(shown(&pictures, &outcome).len(), 2);
    pictures.replace(1, &picture(4));
    pictures.add(&picture(3));
    let other = pictures.add(&picture(5));
    assert_eq!(pictures.apply(&mut grid), 1);
    save_all(&grid);
    let mut expected = both(3, 4);
    // Nothing takes its place in the APE tag, so that one does not get it.
    expected.insert(2, (Location::Id3, "Other 5".into()));
    assert_eq!(songs.stored("a.mp3"), expected);

    // Without the new cover, the APE tag keeps its own.
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.set_replaces(false);
    let row = pictures.add(&picture(6));
    assert_eq!(row, other);
    pictures.apply(&mut grid);
    save_all(&grid);
    expected.insert(1, (Location::Id3, "Cover (front) 6".into()));
    assert_eq!(songs.stored("a.mp3"), expected);
}

#[test]
fn the_settings_can_lock_a_picture() {
    let mut songs = Songs::new(&["a.mp3", "b.flac"]);
    songs.choose(Format::Mp3, Location::Ape, Use::Write);
    with_covers(&songs, 1, 2);
    songs.choose(Format::Mp3, Location::Ape, Use::Take);
    songs.choose(Format::Mp3, Location::Id3, Use::Ignore);
    let grid = songs.grid();
    let mut pictures = open(&grid);
    for row in 0..2 {
        pictures.remove(row);
    }
    pictures.add(&picture(3));
    let outcome = pictures.outcome(&grid);
    let rows = shown(&pictures, &outcome);
    assert_eq!(rows[0], ("Cover (front)".to_owned(), Fate::Stays, 1));
    let (_, fate, files) = rows[1];
    assert!(matches!(fate, Fate::Locked(_)) && files == 1);
    let note = "1 file does not get the new picture, as the settings let no save write it there.";
    assert_eq!(pictures.notes(&outcome), [note]);

    // Only one of the pictures.
    let mut songs = Songs::new(&["a.wv"]);
    with_covers(&songs, 1, 2);
    let keys = songs.custom.keys(Field::Pictures).cloned();
    let keys = keys.map(|key| {
        let is_back = key.name == "Cover Art (Back)";
        if is_back { key.with(Use::Ignore) } else { key }
    });
    let keys = keys.collect();
    songs.custom.choose(Field::Pictures, Some(keys));
    let grid = songs.grid();
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    let fates: Vec<_> = pictures.rows(&outcome).map(|row| row.fate).collect();
    assert_eq!(fates[0], Fate::Stays);
    assert_eq!(fates[1], Fate::Locked("The settings leave it alone"));
    pictures.describe(0, back(), "");
    let refusal = pictures.outcome(&grid).refusal();
    let expected = "The settings let no save write pictures of this type to such files.";
    assert_eq!(refusal.as_deref(), Some(expected));
}

#[test]
fn a_refused_list_says_why() {
    let songs = Songs::new(&["a.wv", "b.wv", "c.mp3"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.set_replaces(false);
    pictures.add(&picture(3));
    let outcome = pictures.outcome(&grid);
    let reason = "An APE tag can only have one picture of each type. This is about 2 of the files.";
    assert_eq!(outcome.refusal().as_deref(), Some(reason));
    // The dialog does not offer it, but it would only leave these out.
    assert_eq!(pictures.apply(&mut grid), 1);
}

#[test]
fn files_without_a_place_for_pictures_are_left_out() {
    let songs = Songs::new(&["a.mka", "b.mp3", "c.webm", "d.flac", "e.flac"]);
    let mut grid = songs.grid();
    let refused = Chosen::new(&grid, &[RecordId(0)]).unwrap_err();
    assert_eq!(
        refused,
        "The app cannot write pictures to Matroska audio files"
    );
    let chosen = Chosen::new(&grid, &all(&grid)).unwrap();
    assert_eq!(chosen.files, [1, 3, 4].map(RecordId));
    // Another program breaks one of them.
    let file = fs::File::options().append(true).open(songs.path("e.flac"));
    file.unwrap().set_len(20).unwrap();
    let found = found(&grid, &chosen);
    let mut pictures = Pictures::new(&grid, chosen, found);
    assert_eq!(pictures.files().len(), 2);
    pictures.add(&picture(1));
    let notes = pictures.notes(&pictures.outcome(&grid));
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes.contains(&"1 file is left out: the pictures cannot be read.".to_owned()));
    assert_eq!(pictures.apply(&mut grid), 2);
    assert!(Chosen::new(&grid, &[]).is_err());
}

#[test]
fn a_failed_save_keeps_the_edit() {
    let songs = Songs::new(&["a.mp3", "b.mp3"]);
    with_covers(&songs, 1, 2);
    let mut pictures = open(&songs.grid());
    pictures.remove(0);
    // Another program changes nothing but a picture, before the tags are read again.
    let path = songs.path("a.mp3");
    let mut bytes = fs::read(&path).unwrap();
    let picture = bytes.windows(40).position(|bytes| bytes == [1; 40]);
    bytes[picture.unwrap()] = 9;
    fs::write(&path, bytes).unwrap();
    let mut grid = songs.grid();
    pictures.apply(&mut grid);
    let saved = save(&grid);
    assert!(
        saved[0]
            .as_ref()
            .unwrap_err()
            .contains("changed the pictures"),
        "{saved:?}"
    );
    assert_eq!(saved[1], Ok(()));
    grid.mark_saved(RecordId(1));
    assert_eq!(grid.pending_edits(), 1);

    let chosen = Chosen::new(&grid, &[RecordId(0)]).unwrap();
    let found = found(&grid, &chosen);
    let mut pictures = Pictures::new(&grid, chosen, found);
    let outcome = pictures.outcome(&grid);
    assert_eq!(shown(&pictures, &outcome).len(), 2);
    let note =
        "Another program has changed the pictures of 1 file, so your earlier edit is gone there.";
    assert_eq!(pictures.notes(&outcome), [note]);
    pictures.remove(0);
    pictures.apply(&mut grid);
    save_all(&grid);
    assert_eq!(
        songs.stored("a.mp3"),
        [(Location::Id3, "Cover (back) 2".to_owned())]
    );
}

#[test]
fn the_info_lists_the_pictures() {
    let songs = Songs::new(&["a.mp3", "b.flac"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(3));
    pictures.apply(&mut grid);
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    assert_eq!(records.preview_count(grid.unseen_changes()), 2);
    let changed = records.previews(grid.unseen_changes());
    assert!(changed.iter().all(|file| file.preview.hidden.is_empty()));
    let fields = changed[0].preview.other.iter();
    let fields = fields.filter_map(|change| match change {
        SaveChange::Field {
            key, before, after, ..
        } => Some((key.as_str(), before, after)),
        _ => None,
    });
    let fields: Vec<_> = fields.collect();
    let about = vec!["Cover (front), JPEG, 51 bytes".to_owned()];
    assert!(fields.contains(&("APIC", &about, &about)), "{fields:?}");
}

#[test]
fn a_thousand_files_are_quick() {
    let mut songs = Songs::new(&["a.mp3"]);
    with_covers(&songs, 1, 2);
    let name = songs.names[0];
    songs.names = vec![name; 1000];
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let row = pictures.add(&picture(3));
    let start = std::time::Instant::now();
    for text in ["S", "Sl", "Sle", "Slee", "Sleev"] {
        pictures.describe(row, FRONT, text);
        assert!(pictures.outcome(&grid).changes());
    }
    // One for each letter that the user types. The app itself is about ten times as quick.
    let each = start.elapsed() / 5;
    assert!(each < Duration::from_millis(500), "{each:?}");
    assert_eq!(pictures.apply(&mut grid), 1000);
}

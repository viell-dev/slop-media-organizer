//! The pictures of several files at once. All pictures are made up.

use super::{
    super::pictures::{Chosen, Fate, Found, Front, Outcome, Pictures, Source, Summary, read},
    *,
};
use crate::tags::{
    SaveChange, Use,
    pictures::{Kind, Picture},
    save::Change,
};

const FRONT: Kind = Kind::FRONT;
const NO_TYPE: &str =
    "1 MP4 file does not get the type and the description, as pictures have none there.";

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

    let row = pictures.add(&picture(3));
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
    assert_eq!(pictures.notes(&outcome), [NO_TYPE]);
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
fn a_new_cover_that_an_mp4_file_has_further_back_goes_first() {
    let songs = Songs::new(&["a.m4a"]);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    for number in 1..=4 {
        pictures.add(&picture(number));
    }
    pictures.apply(&mut grid);
    save_all(&grid);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let row = pictures.add(&picture(3));
    pictures.set_replaces(false);
    assert!(!pictures.outcome(&grid).changes(), "it has that already");
    pictures.set_replaces(true);
    pictures.describe(row, back(), "");
    assert!(!pictures.outcome(&grid).changes());
    pictures.describe(row, FRONT, "");
    pictures.apply(&mut grid);
    save_all(&grid);
    let expected = [3, 2, 4].map(|number| (Location::Mp4, format!("Other {number}")));
    assert_eq!(songs.stored("a.m4a"), expected);
}

#[test]
fn no_file_gets_a_picture_twice() {
    let songs = Songs::new(&["a.mp3", "b.flac", "c.m4a"]);
    let covers = |numbers: [u8; 2]| {
        let mut grid = songs.grid();
        let mut pictures = open(&grid);
        pictures.remove(0);
        for number in numbers {
            let row = pictures.add(&picture(number));
            pictures.describe(row, FRONT, "");
        }
        pictures.apply(&mut grid);
        save_all(&grid);
    };
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(9));
    pictures.apply(&mut grid);
    save_all(&grid);
    // One is replaced with the other, which can come before or after it.
    for (row, number) in [(0, 2), (1, 1)] {
        covers([1, 2]);
        let mut grid = songs.grid();
        let mut pictures = open(&grid);
        assert_eq!(pictures.rows(&pictures.outcome(&grid)).count(), 2);
        pictures.replace(row, &picture(number));
        assert_eq!(pictures.apply(&mut grid), 3);
        save_all(&grid);
        for (name, location, kind) in [
            ("a.mp3", Location::Id3, "Cover (front)"),
            ("b.flac", Location::Vorbis, "Cover (front)"),
            ("c.m4a", Location::Mp4, "Other"),
        ] {
            let expected = [(location, format!("{kind} {number}"))];
            assert_eq!(songs.stored(name), expected, "{name}");
        }
    }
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
fn a_form_shows_the_first_picture() {
    let songs = Songs::new(&["a.mp3", "b.webm"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    let shown = |grid: &Grid| {
        let summary = Summary::new(grid, RecordId(0));
        assert_eq!(summary.refusal, None);
        let first = summary
            .first
            .map(|first| (first.source.read().unwrap(), first));
        let number = first.as_ref().map(|(bytes, _)| *bytes.last().unwrap());
        (summary.text, number, first.map(|(_, first)| first))
    };
    let (text, number, stored) = shown(&grid);
    assert_eq!((&*text, number), ("Cover (front) (+1)", Some(1)));
    assert_eq!(shown(&grid).2, stored);

    let mut pictures = open(&grid);
    pictures.remove(0);
    pictures.apply(&mut grid);
    let (text, number, edited) = shown(&grid);
    assert_eq!((&*text, number), ("Cover (back)", Some(2)));
    assert_ne!(edited, stored);
    let mut pictures = open(&grid);
    pictures.remove(0);
    pictures.apply(&mut grid);
    assert_eq!(shown(&grid), (String::new(), None, None));

    // Another program puts another picture in the same place.
    with_covers(&songs, 3, 2);
    let (text, number, changed) = shown(&songs.grid());
    assert_eq!((&*text, number), ("Cover (front) (+1)", Some(3)));
    assert_ne!(changed, stored);

    let summary = Summary::new(&grid, RecordId(1));
    let reason = "The WebM guidelines do not support attachments. You can only remove pictures from WebM files";
    assert_eq!((&*summary.text, &summary.first), ("", &None));
    assert_eq!(summary.refusal.as_deref(), Some(reason));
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

/// A tag on **Read and remove** hands its pictures over, as they are after an edit.
#[test]
fn pictures_can_be_edited_before_they_move() {
    let mut songs = Songs::new(&["a.mp3", "b.mp3"]);
    songs.choose(Format::Mp3, Location::Ape, Use::Write);
    songs.choose(Format::Mp3, Location::Id3, Use::Ignore);
    with_covers(&songs, 1, 2);
    songs.choose(Format::Mp3, Location::Ape, Use::Take);
    songs.choose(Format::Mp3, Location::Id3, Use::Write);
    let of = |location, pictures: &[&str]| -> Vec<_> {
        let pictures = pictures.iter();
        pictures
            .map(|text| (location, (*text).to_owned()))
            .collect()
    };
    let old = of(Location::Ape, &["Cover (front) 1", "Cover (back) 2"]);
    let mut before = songs.stored("a.mp3");
    before.sort_by_key(|(_, text)| text.contains("back"));
    assert_eq!(before, old);

    // They are a reason to save the files without an edit.
    let mut grid = songs.grid();
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    assert_eq!(records.others(), all(&grid));
    assert_eq!(records.issues(), []);
    let changed = records.previews(grid.unseen_changes());
    assert_eq!(changed[0].preview.pictures.len(), 3);

    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    let stays = |kind: &str| (kind.to_owned(), Fate::Stays, 2);
    let both = [stays("Cover (front)"), stays("Cover (back)")];
    assert_eq!(shown(&pictures, &outcome), both);
    pictures.add(&picture(3));
    let outcome = pictures.outcome(&grid);
    let fates: Vec<_> = pictures.rows(&outcome).map(|row| row.fate).collect();
    assert_eq!(fates, [Fate::Stays, Fate::Replaced, Fate::Stays]);
    assert_eq!(pictures.notes(&outcome), [""; 0]);
    assert_eq!(pictures.apply(&mut grid), 2);
    assert_eq!(labels(&grid), ["Cover (front) (+1)"; 2]);
    let new = picture(3).bytes().unwrap().clone();
    let first = Source::of_cell(&grid, RecordId(0));
    assert_eq!(
        first,
        Some(Source::New(new)),
        "the label is about the new one"
    );
    save_all(&grid);
    let new = of(Location::Id3, &["Cover (front) 3", "Cover (back) 2"]);
    for name in ["a.mp3", "b.mp3"] {
        assert_eq!(songs.stored(name), new);
    }
}

/// A picture without another place keeps its tag, and the issues say so also without an edit.
#[test]
fn a_picture_that_cannot_move_is_an_issue() {
    let mut songs = Songs::new(&["a.mp3", "b.mp3"]);
    songs.choose(Format::Mp3, Location::Ape, Use::Write);
    songs.choose(Format::Mp3, Location::Id3, Use::Ignore);
    with_covers(&songs, 1, 2);
    // The ID3v2 tag of the first file has another front cover, and the same picture on the back.
    songs.names = vec!["a.mp3"];
    songs.choose(Format::Mp3, Location::Ape, Use::Ignore);
    songs.choose(Format::Mp3, Location::Id3, Use::Write);
    with_covers(&songs, 3, 2);
    songs.names = vec!["a.mp3", "b.mp3"];
    songs.choose(Format::Mp3, Location::Ape, Use::Take);

    let mut grid = songs.grid();
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    assert_eq!(records.others(), [RecordId(1)]);
    let expected = "Save leaves values: The file has another picture of this type in its other \
                    tag. All of the APEv2 tag stays";
    let issues = records.issues();
    let [(issue, RecordId(0))] = &issues[..] else {
        panic!("{issues:?}");
    };
    assert_eq!(issue.detail().as_deref(), Some("Pictures: Cover (front)"));
    let said = format!("{}: {}", issue.title(), issue.reason());
    assert_eq!(said.replace(": a.mp3", ""), expected);

    // Without the other one, nothing is in its way.
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    let rows = pictures.rows(&outcome);
    let mut own = rows.filter(|row| row.files == [RecordId(0)]);
    let other = own.next().unwrap();
    assert_eq!(other.picture.digest(), picture(3).digest());
    let row = other.row;
    drop(own);
    pictures.remove(row);
    pictures.apply(&mut grid);
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    assert_eq!(records.issues(), []);
    save_all(&grid);
    let expected = ["Cover (front) 1", "Cover (back) 2"];
    let expected = expected.map(|text| (Location::Id3, text.to_owned()));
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

/// A picture can change in some files and stay in others.
#[test]
fn the_dialog_says_which_files_keep_what_they_have() {
    let mut songs = Songs::new(&["a.mp3", "b.flac"]);
    with_covers(&songs, 1, 2);
    songs.choose(Format::Mp3, Location::Id3, Use::Ignore);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let stays = |kind: &str, files| (kind.to_owned(), Fate::Stays, files);
    let outcome = pictures.outcome(&grid);
    let both = [stays("Cover (front)", 2), stays("Cover (back)", 2)];
    assert_eq!(shown(&pictures, &outcome), both);
    assert_eq!(pictures.notes(&outcome), [""; 0]);
    pictures.replace(0, &picture(3));
    let outcome = pictures.outcome(&grid);
    let one = [stays("Cover (front)", 1), stays("Cover (back)", 2)];
    assert_eq!(shown(&pictures, &outcome), one);
    let note = "1 file keeps the picture as it was, as the settings let no save change it there.";
    assert_eq!(pictures.notes(&outcome), [note]);
    assert_eq!(pictures.apply(&mut grid), 1);

    // An MP4 file has no place for a type or a description.
    let songs = Songs::new(&["a.mp3", "b.m4a"]);
    with_covers(&songs, 1, 2);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.replace(1, &picture(4));
    assert_eq!(pictures.notes(&pictures.outcome(&grid)), [""; 0]);
    pictures.describe(0, Kind::OTHER, "Disc");
    assert_eq!(pictures.notes(&pictures.outcome(&grid)), [NO_TYPE]);
    assert_eq!(pictures.apply(&mut grid), 2);
    save_all(&grid);
    let expected = [1, 4].map(|number| (Location::Mp4, format!("Other {number}")));
    assert_eq!(songs.stored("b.m4a"), expected);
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
    let songs = Songs::new(&["a.webm", "b.mp3", "c.webm", "d.flac", "e.flac"]);
    let mut grid = songs.grid();
    let refused = Chosen::new(&grid, &[RecordId(0)]).unwrap_err();
    assert_eq!(
        refused,
        "The WebM guidelines do not support attachments. You can only remove pictures from WebM files"
    );
    let chosen = Chosen::new(&grid, &all(&grid)).unwrap();
    assert_eq!(chosen.files, [1, 3, 4].map(RecordId));
    // Another program breaks one of them.
    let file = fs::File::options().write(true).open(songs.path("e.flac"));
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
    let about = vec!["Cover (front), JPEG, 51 bytes".to_owned()];
    for (file, expected) in changed.iter().zip(["APIC", "METADATA_BLOCK_PICTURE"]) {
        let [
            SaveChange::Field {
                key, before, after, ..
            },
        ] = &file.preview.pictures[..]
        else {
            panic!("{:?}", file.preview.pictures);
        };
        assert_eq!((key.as_str(), before, after), (expected, &about, &about));
        assert_eq!(file.preview.other, [], "it is no other change");
    }

    // The tag goes with its last picture.
    let mut pictures = open(&grid);
    for row in 0..2 {
        pictures.remove(row);
    }
    pictures.apply(&mut grid);
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    let changed = records.previews(grid.unseen_changes());
    let [preview, _] = [0, 1].map(|file: usize| &changed[file].preview);
    assert_eq!(preview.pictures.len(), 1);
    let is_picture = |change: &SaveChange| format!("{change:?}").contains("APIC");
    assert!(!preview.other.iter().any(is_picture), "{:?}", preview.other);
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
    // One for each letter that the user types. The app itself is about ten times as quick.
    let letters = ["S", "Sl", "Sle", "Slee", "Sleev"].map(|text| {
        let start = std::time::Instant::now();
        pictures.describe(row, FRONT, text);
        assert!(pictures.outcome(&grid).changes());
        start.elapsed()
    });
    // A busy computer can take a second, and reading the files again takes longer than this.
    let quickest = letters.into_iter().min().unwrap();
    assert!(quickest < Duration::from_secs(2), "{letters:?}");
    assert_eq!(pictures.apply(&mut grid), 1000);
}

#[test]
fn matroska_covers_in_a_mixed_selection_keep_their_own_numbers() {
    let songs = Songs::new(&["a.mka", "b.mka", "c.webm", "d.mp3"]);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(1));
    let second = pictures.add(&picture(2));
    pictures.describe(second, back(), "Tray");
    let outcome = pictures.outcome(&grid);
    assert!(
        pictures
            .notes(&outcome)
            .iter()
            .any(|note| note.contains("WebM"))
    );
    assert_eq!(pictures.apply(&mut grid), 3);
    grid.undo();
    assert_eq!(grid.pending_edits(), 0);
    grid.redo();
    save_all(&grid);
    assert_eq!(songs.stored("c.webm"), []);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    let rows: Vec<_> = pictures.rows(&outcome).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].files.len(), 3);
    let back = rows[1].row;
    pictures.replace(back, &picture(3));
    pictures.add(&picture(4));
    assert_eq!(pictures.apply(&mut grid), 3);
    save_all(&grid);
    for name in ["a.mka", "b.mka"] {
        let at = Location::MatroskaAudio;
        assert_eq!(
            songs.stored(name),
            [
                (at, "Cover (front) 4".to_owned()),
                (at, "Cover (back) 3".to_owned())
            ]
        );
    }
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.remove(0);
    pictures.remove(1);
    assert_eq!(pictures.apply(&mut grid), 3);
    save_all(&grid);
    assert_eq!(songs.stored("a.mka"), []);
}

#[test]
fn the_header_decides_which_pictures_can_only_be_removed() {
    let songs = Songs::new(&["a.mka", "b.mka"]);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.add(&picture(1));
    pictures.apply(&mut grid);
    save_all(&grid);

    // Keep the extension. An audio-only WebM file has the same format as Matroska audio.
    let path = songs.path("a.mka");
    let mut bytes = fs::read(&path).unwrap();
    let start = bytes
        .windows(8)
        .position(|name| name == b"matroska")
        .unwrap();
    bytes[start..start + 8].copy_from_slice(b"webm\0\0\0\0");
    fs::write(&path, &bytes).unwrap();

    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    assert_eq!(pictures.rows(&outcome).count(), 2);
    assert!(pictures.rows(&outcome).any(|row| row.remove_only));
    pictures.add(&picture(2));
    assert_eq!(pictures.apply(&mut grid), 1);
    save_all(&grid);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    let remove = pictures
        .rows(&outcome)
        .find(|row| row.remove_only)
        .unwrap()
        .row;
    pictures.remove(remove);
    assert_eq!(pictures.apply(&mut grid), 1);
    save_all(&grid);
    assert_eq!(songs.stored("a.mka"), []);
    assert_eq!(
        songs.stored("b.mka"),
        [(Location::MatroskaAudio, "Cover (front) 2".to_owned())]
    );
}

#[test]
fn lookup_adds_the_front_to_matched_files_in_the_same_undo_step() {
    use crate::{
        folder::lookup::{Choices, Preview, Selection},
        musicbrainz::{Edition, Release, Track},
    };
    let songs = Songs::new(&["a.flac", "b.mp3", "c.m4a", "d.flac"]);
    let mut grid = songs.grid();
    let chosen = Chosen::new(&grid, &[RecordId(0), RecordId(2)]).unwrap();
    let before = found(&grid, &chosen);
    let mut pictures = Pictures::new(&grid, chosen, before);
    pictures.add(&picture(1));
    let second = pictures.add(&picture(2));
    pictures.describe(second, back(), "");
    pictures.apply(&mut grid);
    save_all(&grid);

    let mut grid = songs.grid();
    grid.select_all();
    let selection = Selection::new(&grid);
    let album = Release {
        edition: Edition::default(),
        tracks: vec![Track::default(); 4],
        incomplete: false,
    };
    let compare = |grid: &Grid, number, overwrite| {
        let chosen = Chosen::new(grid, &all(grid)).unwrap();
        let before = found(grid, &chosen);
        let front = Front::new(grid, chosen, before, &picture(number));
        let choices = Choices {
            take: [Field::Pictures].into(),
            overwrite,
        };
        Preview::new(
            grid,
            &selection,
            &album,
            &[Some(0), Some(1), Some(2), None],
            0,
            &choices,
            Some(&front),
        )
    };
    let add = compare(&grid, 3, false);
    assert_eq!((add.files, add.cells()), (1, 1));
    assert_eq!(add.rows[&Field::Pictures].changes, 1);
    assert_eq!(add.apply(&mut grid), 1);
    assert_eq!(songs.stored("b.mp3"), []);
    assert_eq!(compare(&grid, 4, false).cells(), 0);
    assert_eq!(compare(&grid, 1, true).cells(), 1);
    assert_eq!(compare(&grid, 3, true).cells(), 2);
    grid.undo();
    assert_eq!(grid.pending_edits(), 0);
    assert_eq!(compare(&grid, 3, true).apply(&mut grid), 3);
    assert_eq!(grid.pending_edits(), 3);
    save_all(&grid);
    for name in ["a.flac", "c.m4a"] {
        let stored = songs.stored(name);
        assert!(stored[0].1.ends_with(" 3"));
        assert!(stored[1].1.ends_with(" 2"));
    }
    assert!(songs.stored("b.mp3")[0].1.ends_with(" 3"));
    assert_eq!(songs.stored("d.flac"), []);
}

/// Give a file a front cover as Windows leaves it, with this description.
fn damage(path: &Path, number: u8, description: &str) {
    use lofty::{
        TextEncoding,
        config::WriteOptions,
        id3::v2::{AttachedPictureFrame, Frame, Id3v2Tag},
        picture::{MimeType, Picture as Stored, PictureType},
        tag::TagExt,
    };
    let picture = picture(number);
    let bytes = [description.as_bytes(), b"\0", picture.bytes().unwrap()].concat();
    let picture = Stored::unchecked(bytes)
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::Jpeg);
    let frame = AttachedPictureFrame::new(TextEncoding::Latin1, picture.build());
    let mut tag = Id3v2Tag::new();
    tag.insert(Frame::Picture(frame));
    tag.save_to_path(path, WriteOptions::new()).unwrap();
}

/// The first two files have the same cover, which Windows has damaged in one of them.
fn damaged_songs() -> Songs {
    let songs = Songs::new(&["a.mp3", "b.mp3", "c.mp3", "d.flac"]);
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let row = pictures.add(&picture(1));
    pictures.describe(row, FRONT, "Tray");
    pictures.apply(&mut grid);
    save_all(&grid);
    damage(&songs.path("a.mp3"), 1, "Tray");
    damage(&songs.path("c.mp3"), 2, "");
    songs
}

#[test]
fn damaged_pictures_are_repaired_in_all_files_at_once() {
    let songs = damaged_songs();
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let rows = |pictures: &Pictures, outcome: &Outcome| -> Vec<_> {
        let rows = pictures.rows(outcome);
        rows.map(|row| (row.picture.name(), row.files.len(), row.damaged))
            .collect()
    };
    let [tray, plain] = ["Cover (front) “Tray”", "Cover (front)"].map(ToOwned::to_owned);
    let outcome = pictures.outcome(&grid);
    let before = [(tray.clone(), 3, 1), (plain.clone(), 1, 1)];
    assert_eq!(rows(&pictures, &outcome), before);
    assert!(!outcome.changes() && outcome.can_repair());
    let says = |pictures: &Pictures, outcome: &Outcome| pictures.damage(outcome).unwrap();
    let text = "Windows has damaged pictures in 2 files. Most programs do not show them.";
    assert_eq!(says(&pictures, &outcome), text);

    pictures.repair();
    let outcome = pictures.outcome(&grid);
    let repaired = [(tray, 3, 0), (plain, 1, 0)];
    assert_eq!(rows(&pictures, &outcome), repaired);
    assert!(outcome.changes() && !outcome.can_repair());
    let text =
        "Windows has damaged pictures in 2 files. After you save, no damaged picture is left.";
    assert_eq!(says(&pictures, &outcome), text);
    assert_eq!(pictures.apply(&mut grid), 2);
    assert_eq!(
        says(&open(&grid), &outcome),
        text,
        "also when it opens again"
    );
    let records = grid.source::<Records>().unwrap();
    records.review(grid.changes());
    let changed = records.previews(grid.unseen_changes());
    let [SaveChange::Field { before, after, .. }] = &changed[0].preview.pictures[..] else {
        panic!("{:?}", changed[0].preview.pictures);
    };
    let about = "Cover (front) “Tray”, JPEG, 51 bytes";
    assert_eq!(before, &[format!("{about}, damaged by Windows")]);
    assert_eq!(after, &[about]);
    grid.undo();
    assert_eq!(grid.pending_edits(), 0);
    grid.redo();
    save_all(&grid);
    let grid = songs.grid();
    let pictures = open(&grid);
    let outcome = pictures.outcome(&grid);
    assert_eq!(rows(&pictures, &outcome), repaired);
    assert_eq!(pictures.damage(&outcome), None);
    assert_eq!(labels(&grid), ["Tray", "Tray", "Cover (front)", "Tray"]);
}

/// What a form shows does not need another look at the file after the repair.
#[test]
fn a_form_says_that_a_picture_is_damaged() {
    let songs = damaged_songs();
    let mut grid = songs.grid();
    let look = |grid: &Grid| {
        let first = Summary::new(grid, RecordId(0)).first.unwrap();
        first.source.look().unwrap()
    };
    let bytes = picture(1).bytes().unwrap().clone();
    assert_eq!(look(&grid), (bytes.clone(), true));
    let mut pictures = open(&grid);
    pictures.repair();
    pictures.apply(&mut grid);
    assert_eq!(look(&grid), (bytes.clone(), false));
    grid.undo();
    // Another edit leaves it as it is.
    let mut pictures = open(&grid);
    let row = pictures.add(&picture(3));
    pictures.describe(row, back(), "");
    pictures.apply(&mut grid);
    assert_eq!(look(&grid), (bytes, true));
}

#[test]
fn the_same_cover_again_repairs_a_damaged_one() {
    type Change = fn(&mut Pictures);
    let changes: [(Change, &str, u8, usize); 2] = [
        (|pictures| pictures.replace(0, &picture(1)), "a.mp3", 1, 1),
        (|pictures| _ = pictures.add(&picture(2)), "c.mp3", 2, 4),
    ];
    for (change, name, number, files) in changes {
        let songs = damaged_songs();
        let mut grid = songs.grid();
        let mut pictures = open(&grid);
        change(&mut pictures);
        assert_eq!(pictures.apply(&mut grid), files);
        save_all(&grid);
        let mut found = Vec::new();
        tags::each_picture(&songs.path(name), |_, picture, _| found.push(picture)).unwrap();
        assert_eq!(found.len(), 1);
        assert!(!found[0].is_damaged());
        assert_eq!(found[0].digest(), picture(number).digest());
    }
}

/// A cover from Look Up Tags only takes the place of different ones.
#[test]
fn a_lookup_repairs_the_same_cover_and_keeps_the_others() {
    let songs = Songs::new(&["a.mp3"]);
    damage(&songs.path("a.mp3"), 1, "Original");
    let mut grid = songs.grid();
    let mut pictures = open(&grid);
    let alternate = pictures.add(&picture(2));
    pictures.describe(alternate, FRONT, "Alternate");
    pictures.set_replaces(false);
    pictures.apply(&mut grid);
    save_all(&grid);
    let stored = || {
        let mut found = Vec::new();
        tags::each_picture(&songs.path("a.mp3"), |_, picture, _| {
            found.push((picture.name(), picture.is_damaged()));
        })
        .unwrap();
        found
    };
    let [original, alternate] = ["Original", "Alternate"].map(|of| format!("Cover (front) “{of}”"));
    let before = [(original.clone(), true), (alternate.clone(), false)];
    assert_eq!(stored(), before);

    for (number, after) in [
        // It is there already, so there is nothing to do.
        (2, before.to_vec()),
        (1, vec![(original, false), (alternate, false)]),
        (3, vec![("Cover (front)".to_owned(), false)]),
    ] {
        let mut grid = songs.grid();
        let chosen = Chosen::new(&grid, &all(&grid)).unwrap();
        let found = found(&grid, &chosen);
        let front = Front::new(&grid, chosen, found, &picture(number));
        assert_eq!(front.old.len(), 1, "it has a cover already");
        let edits = front.edits.into_iter().collect();
        assert_eq!(
            Pictures::apply_edits(&mut grid, edits),
            usize::from(number != 2)
        );
        save_all(&grid);
        assert_eq!(stored(), after);
    }
}

#[test]
fn a_form_counts_the_files_that_stay_damaged() {
    let mut songs = damaged_songs();
    let grid = songs.grid();
    let mut pictures = open(&grid);
    pictures.describe(0, back(), "Tray");
    let outcome = pictures.outcome(&grid);
    let text = "Windows has damaged pictures in 1 file. Most programs do not show them.";
    assert_eq!(pictures.damage(&outcome).as_deref(), Some(text));

    for (usage, text) in [
        (
            Use::Ignore,
            "Windows has damaged pictures in 2 files. The settings let no save change them.",
        ),
        (
            Use::Remove,
            "Windows has damaged pictures in 2 files. After you save, no damaged picture is left.",
        ),
    ] {
        songs.choose(Format::Mp3, Location::Id3, usage);
        let grid = songs.grid();
        let mut pictures = open(&grid);
        pictures.repair();
        let outcome = pictures.outcome(&grid);
        assert!(!outcome.changes() && !outcome.can_repair());
        assert_eq!(pictures.damage(&outcome).as_deref(), Some(text));
    }
}

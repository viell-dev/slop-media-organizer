//! The songs within a recording, as entries of their own.

use std::{slice, time::Duration};

use super::*;
use crate::{
    folder::{Columns, Computed, ComputedId},
    grid::Grid,
    library::{self, Change, ListState, Playlist, Rules, Song, Songs, SortOrder, Step},
    player,
    rename::{Part, Value, Written},
    subtracks::{Beside, KeptSong},
    tags::KeptValue,
};

const FILE: FileId = FileId(7);

/// A recording of 20 minutes with these tags and a sheet beside it.
fn recording(fields: &[(Field, &str)], sheet: &str) -> Rc<Entry> {
    let fields = fields.iter();
    let fields = fields.map(|(field, value)| (*field, vec![(*value).to_owned()]));
    let mut content = readable(fields.collect());
    let info = content.info_mut().unwrap();
    info.duration_ms = 20 * 60_000;
    info.sheet = Some(Box::new(Beside::planned(sheet)));
    Rc::new(Entry {
        id: FILE,
        root: RootId(1),
        path: "Live/Harbor Sessions.flac".into(),
        stamp: Some(STAMP),
        content,
        kept: Kept::default(),
        presence: Presence::Found,
        within: None,
    })
}

const SHEET: &str = r#"PERFORMER "Various Artists"
TITLE "Another title"
REM DATE 2019
FILE "x.wav" WAVE
TRACK 01 AUDIO
TITLE "Tidewater"
PERFORMER "Nora Vale"
INDEX 01 00:00:00
TRACK 02 AUDIO
TITLE "Slow Signal"
REM GENRE Ambient
INDEX 01 05:12:36
TRACK 03 AUDIO
PERFORMER "Nora Vale"
INDEX 01 15:00:00
"#;

/// The tags of the recording itself.
const TAGS: [(Field, &str); 8] = [
    (Field::Title, "Harbor Sessions"),
    (Field::Artist, "Harbor Band"),
    (Field::ArtistSort, "Band, Harbor"),
    (Field::Album, "Harbor Sessions"),
    (Field::Genre, "Folk"),
    (Field::TrackNumber, "4"),
    (Field::Rating, "5"),
    (Field::ReplayGainTrackGain, "-3.00 dB"),
];

fn value(entry: &Entry, field: Field) -> String {
    entry.values(field, &Custom::default()).join("; ")
}

fn numbers(rows: &[Rc<Entry>]) -> Vec<Option<u32>> {
    rows.iter().map(|row| row.number()).collect()
}

#[test]
fn a_song_has_its_own_values_and_those_of_its_file() {
    let file = recording(&TAGS, SHEET);
    let songs = file.songs(&Custom::default());
    let [first, second, third] = &songs[..] else {
        panic!("there are {} songs", songs.len());
    };
    assert_eq!(value(first, Field::Title), "Tidewater");
    assert_eq!(value(first, Field::Artist), "Nora Vale");
    assert_eq!(value(first, Field::ArtistSort), "", "that of another name");
    assert_eq!(value(second, Field::Artist), "Harbor Band");
    assert_eq!(value(second, Field::ArtistSort), "Band, Harbor");
    // The tags of the file come before what the sheet has for all songs.
    assert_eq!(value(first, Field::Album), "Harbor Sessions");
    assert_eq!(value(first, Field::ReleaseDate), "2019");
    assert_eq!(value(&file, Field::ReleaseDate), "");
    assert_eq!(
        [first, second].map(|song| value(song, Field::Genre)),
        ["Folk", "Ambient"]
    );
    // These are about the recording as a whole.
    assert_eq!(value(third, Field::Title), "");
    assert_eq!(value(third, Field::TrackNumber), "3");
    assert_eq!(value(third, Field::Rating), "");
    assert_eq!(value(third, Field::ReplayGainTrackGain), "");
    let custom = Custom::default();
    let gain = third.values_of_file(Field::ReplayGainTrackGain, &custom);
    assert_eq!(gain, ["-3.00 dB"]);

    let inherits = [Field::Album, Field::Artist, Field::Title].map(|field| first.inherits(field));
    assert_eq!(inherits, [true, false, false]);
    assert!(!file.inherits(Field::Album));
    assert!(
        first.songs(&Custom::default()).is_empty(),
        "there are no songs in a song"
    );

    let part = |song: &Entry| song.within.as_ref().unwrap().song.part;
    let start = Duration::from_secs(5 * 60 + 12) + Duration::from_millis(480);
    let end = Some(Duration::from_mins(15));
    assert_eq!(part(second), player::Part { start, end });
    let length = Duration::from_secs(9 * 60 + 47) + Duration::from_millis(520);
    assert_eq!(second.length(), Some(length));
    assert_eq!(part(third).end, None);
    assert_eq!(third.length(), Some(Duration::from_mins(5)));
    assert_eq!(file.length(), Some(Duration::from_mins(20)));
}

#[test]
fn without_an_artist_a_song_has_that_of_the_sheet() {
    let songs = recording(&[], SHEET).songs(&Custom::default());
    let artists = [0, 1, 2].map(|song| value(&songs[song], Field::Artist));
    assert_eq!(artists, ["Nora Vale", "Various Artists", "Nora Vale"]);
    assert_eq!(value(&songs[0], Field::AlbumArtist), "Various Artists");
}

#[test]
fn a_song_has_what_only_the_library_has_for_it() {
    let mut file = Entry::clone(&recording(&TAGS, SHEET));
    let kept = |field, values: &[&str], in_file: &[&str]| {
        let texts = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
        let (values, in_file) = (texts(values), texts(in_file));
        (field, KeptValue { values, in_file })
    };
    let song = |title: &str, start, end, kept: &[(Field, KeptValue)]| KeptSong {
        part: player::Part {
            start: Duration::from_secs(start),
            end: Some(Duration::from_secs(end)),
        },
        title: title.into(),
        kept: kept.iter().cloned().collect(),
    };
    file.kept.set_songs(vec![
        song("Gone", 700, 800, &[kept(Field::Mood, &["Lost"], &[])]),
        song(
            "Slow Signal",
            312,
            900,
            &[
                kept(Field::Mood, &["Calm"], &[]),
                kept(Field::Genre, &["Drone"], &["Ambient"]),
                kept(Field::Album, &[], &[]),
            ],
        ),
        song(
            "Tidewater",
            0,
            312,
            &[kept(Field::Artist, &["Nora"], &["Another one"])],
        ),
        song("Nothing", 0, 1, &[]),
    ]);
    let order = file.kept.songs().iter().map(|song| song.title.as_str());
    assert_eq!(
        order.collect::<Vec<_>>(),
        ["Tidewater", "Slow Signal", "Gone"]
    );
    let songs = file.songs(&Custom::default());
    assert_eq!(value(&songs[1], Field::Mood), "Calm");
    assert_eq!(value(&songs[1], Field::Genre), "Drone");
    // It has none, although the file has one.
    assert_eq!(value(&songs[1], Field::Album), "");
    assert!(!songs[1].inherits(Field::Album));
    // Another program has changed the sheet since.
    assert_eq!(value(&songs[0], Field::Artist), "Nora Vale");
    assert_eq!(value(&songs[0], Field::Mood), "");
    assert_eq!(value(&file, Field::Mood), "");
}

#[test]
fn a_song_has_what_only_the_library_has_for_its_file() {
    let mut file = Entry::clone(&recording(&TAGS, SHEET));
    let kept = KeptValue {
        values: vec!["Entered".into()],
        in_file: vec!["Folk".into()],
    };
    file.kept = [(Field::Genre, kept)].into_iter().collect();
    let songs = file.songs(&Custom::default());
    assert_eq!(value(&songs[0], Field::Genre), "Entered");
    assert_eq!(value(&songs[1], Field::Genre), "Ambient");
}

#[test]
fn a_song_is_found_again_after_another_program_changed_the_sheet() {
    let file = recording(&TAGS, SHEET);
    let songs: Vec<_> = file
        .songs(&Custom::default())
        .into_iter()
        .map(Rc::new)
        .collect();
    let after = |sheet: &str| {
        let file = recording(&TAGS, sheet);
        let now = songs
            .iter()
            .map(|song| song.in_file(&file, &Custom::default()));
        now.map(|song| (song.number().unwrap(), value(&song, Field::Title)))
            .collect::<Vec<_>>()
    };
    let titled = |songs: [(u32, &str); 3]| songs.map(|(number, title)| (number, title.to_owned()));
    let known = titled([(1, "Tidewater"), (2, "Slow Signal"), (3, "")]);
    assert_eq!(after(SHEET), known);
    // Starts can be stored in other steps.
    let rounded = SHEET.replace("05:12:36", "05:13:00");
    assert_eq!(after(&rounded), known);
    // A title that was corrected, and one that has another place.
    let renamed = SHEET.replace("Slow Signal", "Slow Signals");
    assert_eq!(after(&renamed)[1], (2, "Slow Signals".to_owned()));
    let later = SHEET.replace("05:12:36", "07:00:00");
    assert_eq!(after(&later), known);
    // The introduction has the number and the start of the song that it was a part of.
    let (start, songs) = SHEET.split_once("TRACK 01 AUDIO\n").unwrap();
    let songs = songs.replacen("00:00:00", "01:30:00", 1);
    let with_intro = format!(
        "{start}TRACK 00 AUDIO\nTITLE \"Intro\"\nINDEX 01 00:00:00\nTRACK 01 AUDIO\n{songs}"
    );
    assert_eq!(
        after(&with_intro),
        titled([(2, "Tidewater"), (3, "Slow Signal"), (4, "")])
    );
    // One that is gone stays as it was.
    let (start, rest) = SHEET.split_once("TRACK 02 AUDIO\n").unwrap();
    let (_, end) = rest.split_once("TRACK 03").unwrap();
    let without = format!("{start}TRACK 03{end}");
    assert_eq!(
        after(&without),
        titled([(1, "Tidewater"), (2, "Slow Signal"), (2, "")])
    );
    // Without a title or an end that is known, nothing says which of them is meant.
    let twice = SHEET
        .replace("Slow Signal", "Tidewater")
        .replace("05:12:36", "06:00:00");
    assert_eq!(after(&twice)[1], (2, "Slow Signal".to_owned()));
}

#[test]
fn a_missing_playlist_song_keeps_its_interval_until_it_returns() {
    for sheet in [
        SHEET.to_owned(),
        SHEET.replace("TRACK 03 AUDIO", "TRACK 03 AUDIO\nTITLE \"Slow Signal\""),
    ] {
        let file = recording(&TAGS, &sheet);
        let middle = Rc::new(file.songs(&Custom::default()).remove(1));
        let (first, rest) = sheet.split_once("TRACK 02 AUDIO").unwrap();
        let (_, last) = rest.split_once("TRACK 03").unwrap();
        let fewer = recording(&TAGS, &format!("{first}TRACK 03{last}"));
        let mut song = Rc::clone(&middle);
        for _ in 0..2 {
            song = song.in_file(&fewer, &Custom::default());
            assert_eq!(song.listed(), middle.listed());
        }

        let back = song.in_file(&file, &Custom::default());
        assert_eq!(back.listed(), middle.listed());
        if sheet == SHEET {
            let later = recording(&TAGS, &sheet.replace("05:12:36", "06:00:00"));
            let back = song.in_file(&later, &Custom::default());
            assert_eq!(back.listed(), later.songs(&Custom::default())[1].listed());
        }
    }
}

#[test]
fn songs_have_numbers_beside_that_of_their_file() {
    for file in [FileId(-1), FileId(0), FileId(1), FileId(1 << 38)] {
        let songs = [1, 2, u32::from(u16::MAX)].map(|number| file.song(number));
        assert_eq!(songs.map(FileId::file), [file; 3]);
        assert_eq!(file.file(), file);
        assert!(file < songs[0] && songs[0] < songs[1]);
        assert_eq!(songs[0].song(2), songs[1]);
    }
}

struct Files {
    files: Vec<Rc<Entry>>,
    songs: Songs,
}

impl Files {
    fn new(files: Vec<Rc<Entry>>) -> Self {
        let mut songs = Songs::default();
        for file in &files {
            songs.learn(file);
        }
        Self { files, songs }
    }

    /// The rules of a list with this artist, or of a folder with everything in it.
    fn rules<'a>(&'a self, artist: Option<&'a str>) -> Rules<'a> {
        let is_by = |entry: &Entry, name| value(entry, Field::Artist) == name;
        Rules {
            in_scope: Box::new(move |entry| artist.is_none_or(|artist| is_by(entry, artist))),
            found: Box::new(|_| true),
            songs: &self.songs,
            below: artist.is_none(),
            limit: 10,
        }
    }
}

#[test]
fn a_sheet_with_songs_after_the_end_is_noted() {
    let mut all = Files::new(vec![recording(&TAGS, SHEET)]);
    let id = all.files[0].id;
    assert_eq!(all.songs.mismatch(id), None);
    let late = SHEET.to_owned() + "TRACK 04 AUDIO\nINDEX 01 99:00:00\n";
    all.songs.learn(&recording(&TAGS, &late));
    let mismatch = all.songs.mismatch(id).unwrap();
    assert!(mismatch.reason.starts_with("The CUE sheet beside it has"));
    all.songs.learn(&all.files[0]);
    assert_eq!(all.songs.mismatch(id), None);
}

#[test]
fn songs_are_below_their_file_in_a_folder_and_by_themselves_elsewhere() {
    let single = |id| {
        let mut entry = Entry::clone(&recording(&[(Field::Artist, "Nora Vale")], ""));
        entry.id = FileId(id);
        Rc::new(entry)
    };
    let all = Files::new(vec![single(1), recording(&TAGS, SHEET)]);
    let mut list = ListState::default();
    let rows = list.list(&all.files, all.rules(None));
    assert_eq!(numbers(&rows), [None, None, Some(1), Some(2), Some(3)]);
    assert_eq!(list.in_scope, 2, "songs do not count as files");

    let rows = list.list(&all.files, all.rules(Some("Nora Vale")));
    assert_eq!(numbers(&rows), [None, Some(1), Some(3)]);
    assert_eq!(list.in_scope, 3);
    // A file is only there where none of its songs is.
    let rows = list.list(&all.files, all.rules(Some("Harbor Band")));
    assert_eq!(numbers(&rows), [Some(2)]);
    let mut tags = TAGS;
    tags[1].1 = "Somebody";
    let own = SHEET.replace("TITLE \"Slow Signal\"", "PERFORMER \"Milo Reyes\"");
    let all = Files::new(vec![recording(&tags, &own)]);
    let rows = list.list(&all.files, all.rules(Some("Somebody")));
    assert_eq!(numbers(&rows), [None]);

    // The search for the files of a scope looks at the songs too.
    let artist = Condition::Value(Field::Artist, Some("Milo Reyes".into()));
    let scope = Scope::Tagged(vec![artist]);
    let mut order = SortOrder::default();
    let holds = scope.filter(&[], &all.files, &all.songs, &mut order);
    let rows: Vec<_> = all
        .songs
        .among(&all.files)
        .filter(|row| holds(row))
        .cloned()
        .collect();
    assert_eq!(numbers(&rows), [Some(2)]);
}

#[test]
fn a_list_follows_the_songs_of_a_file() {
    let mut unread = Entry::clone(&recording(&TAGS, SHEET));
    unread.content = Content::Unread;
    let unread = Rc::new(unread);
    let read = recording(&TAGS, SHEET);
    let files = |rows: &[Rc<Entry>]| {
        let root = Root {
            id: RootId(1),
            library: MY_LIBRARY,
            path: "/music".into(),
        };
        crate::library::Files::new(&[root], rows.iter().cloned(), Custom::default())
    };
    let change = |old: &Rc<Entry>, new: &Rc<Entry>| {
        let songs = |file: &Entry| {
            file.songs(&Custom::default())
                .into_iter()
                .map(Rc::new)
                .collect()
        };
        Change {
            old: Rc::clone(old),
            new: Rc::clone(new),
            old_songs: songs(old),
            new_songs: songs(new),
        }
    };
    let added = |step| match step {
        Step::Add(rows) => numbers(&rows),
        step => panic!("{step:?}"),
    };

    // In a folder, they come below the file that is there already.
    let before = Files::new(vec![Rc::clone(&unread)]);
    let mut list = ListState::default();
    let shown = files(&list.list(&before.files, before.rules(None)));
    let step = list.follow(
        &[change(&unread, &read)],
        Vec::new(),
        before.rules(None),
        &shown,
    );
    assert_eq!(added(step), [Some(1), Some(2), Some(3)]);
    assert_eq!(list.in_scope, 1);

    let nora = Some("Nora Vale");
    let shown = files(&list.list(&before.files, before.rules(nora)));
    let step = list.follow(
        &[change(&unread, &read)],
        Vec::new(),
        before.rules(nora),
        &shown,
    );
    assert_eq!(added(step), [Some(1), Some(3)]);
    assert_eq!(list.in_scope, 2);

    // One that is gone from the sheet has no row to stay in.
    let after = Files::new(vec![Rc::clone(&read)]);
    let shown = files(&list.list(&after.files, after.rules(None)));
    let (two, _) = SHEET.split_once("TRACK 03").unwrap();
    let fewer = change(&read, &recording(&TAGS, two));
    let step = list.follow(
        slice::from_ref(&fewer),
        Vec::new(),
        after.rules(None),
        &shown,
    );
    assert_eq!(step, Step::Again);
    let step = list.recount(&after.files, after.rules(None), &shown);
    assert_eq!(added(step), []);
    assert_eq!(list.in_scope, 1);
}

#[test]
fn a_playlist_needs_saving_when_the_number_or_either_border_changes() {
    let song = |entry| Song {
        folder: Path::new("/music").into(),
        entry,
    };
    let mut playlist = Playlist::new(Custom::default());
    let middle = recording(&TAGS, SHEET).songs(&Custom::default()).remove(1);
    playlist.add([song(Rc::new(middle))]);
    let mut changed = |sheet: &str| {
        let file = song(recording(&TAGS, sheet));
        let revision = playlist.revision();
        playlist.update(&[(file.path(), file)], &Custom::default());
        playlist.revision() != revision
    };
    let renamed = SHEET.replace("Slow Signal", "Signal");
    assert!(!changed(&renamed));
    let later = renamed.replace("05:12:36", "06:00:00");
    assert!(changed(&later), "start");
    let longer = later.replace("15:00:00", "16:00:00");
    assert!(changed(&longer), "end");
    let extra = longer
        .replace(
            "TRACK 02 AUDIO",
            "TRACK 02 AUDIO\nINDEX 01 03:00:00\nTRACK 03 AUDIO",
        )
        .replace("TRACK 03 AUDIO\nPERFORMER", "TRACK 04 AUDIO\nPERFORMER");
    assert!(changed(&extra), "number");
    assert!(!changed(&extra));
    assert_eq!(playlist.song(RecordId(0)).entry.number(), Some(3));
}

#[test]
fn a_playlist_keeps_songs_while_their_file_changes() {
    let song = |entry: &Rc<Entry>| Song {
        folder: Path::new("/music").into(),
        entry: Rc::clone(entry),
    };
    let file = recording(&TAGS, SHEET);
    let songs: Vec<_> = file
        .songs(&Custom::default())
        .into_iter()
        .map(Rc::new)
        .collect();
    let mut playlist = Playlist::new(Custom::default());
    playlist.add([&songs[2], &file, &songs[0]].map(song));
    assert_eq!(
        playlist.duration_ms(),
        (5 * 60 + 20 * 60 + 5 * 60 + 12) * 1000 + 480
    );
    let titles = |playlist: &Playlist| {
        let songs = (0..3).map(|record| playlist.song(RecordId(record)));
        songs
            .map(|song| song.title(playlist.custom()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        titles(&playlist),
        ["Subtrack 3", "Harbor Sessions", "Tidewater"]
    );
    assert!(playlist.contains_song(&song(&songs[0])));
    assert!(!playlist.contains_song(&song(&songs[1])));

    let playable = song(&songs[0]).playable(playlist.custom());
    assert_eq!(
        playable.part,
        songs[0].within.as_ref().map(|within| within.song.part)
    );
    assert_eq!(
        playable.length,
        Some(Duration::from_mins(20)),
        "of the whole file"
    );
    assert!(playable.levels.track.is_some(), "of the whole file");

    let sheet = SHEET.replace("Tidewater", "High Water");
    let (sheet, _) = sheet.split_once("TRACK 03").unwrap();
    let mut moved = Entry::clone(&recording(&TAGS, sheet));
    moved.path = "Live/Sessions.flac".into();
    let moved = song(&Rc::new(moved));
    playlist.update(
        &[("/music/Live/Harbor Sessions.flac".into(), moved.clone())],
        &Custom::default(),
    );
    // It has no third one now, but that part of the recording is still there.
    assert_eq!(
        titles(&playlist),
        ["Subtrack 3", "Harbor Sessions", "High Water"]
    );
    let third = playlist.song(RecordId(0));
    assert_eq!(
        (third.path(), third.entry.length()),
        (moved.path(), songs[2].length())
    );
}

#[test]
fn a_computed_column_has_the_own_values_of_a_song_and_outlasts_other_changes() {
    let version = |text: &str| Written {
        before: " (".to_owned(),
        after: ")".to_owned(),
        ..Written::new(Value::Tag(Field::from_key(text).unwrap()))
    };
    let column = |id, name: &str, parts| Computed {
        id: ComputedId(id),
        name: name.to_owned(),
        parts,
    };
    let title = || Part::value(Value::Tag(Field::Title));
    let genre: Rc<[_]> = [
        column(4, "With genre", vec![title(), version("genre").into()]),
        column(9, "Only a text", vec![Part::text("Listen")]),
    ]
    .into();
    let file = recording(&TAGS, SHEET);
    let entries = [Rc::clone(&file)].into_iter();
    let entries = entries.chain(file.songs(&Custom::default()).into_iter().map(Rc::new));
    let root = Root {
        id: RootId(1),
        library: MY_LIBRARY,
        path: "/music".into(),
    };
    let columns = Columns::default().with_computed(Rc::clone(&genre));
    let mut files = library::Files::with_songs_below(&[root], entries, columns);
    let field = |files: &dyn Source, key| {
        let mut fields = (0..files.fields()).map(FieldId);
        fields.find(|field| files.field_key(*field).unwrap() == key)
    };
    let texts = |files: &dyn Source, key| {
        let field = field(files, key).unwrap();
        let records = (0..files.records()).map(RecordId);
        let texts = records.map(|record| files.text(record, field).into_owned());
        texts.collect::<Vec<_>>()
    };
    let with_genre = [
        "Harbor Sessions (Folk)",
        "Tidewater (Folk)",
        "Slow Signal (Ambient)",
        // It has no title. What the list shows for that is no value.
        "(Folk)",
    ];
    assert_eq!(texts(&files, "computed-4"), with_genre);
    assert_eq!(texts(&files, "computed-9"), ["Listen"; 4]);
    let computed = field(&files, "computed-4").unwrap();
    assert_eq!(files.title(computed), "With genre");
    assert_eq!(files.formula(computed).unwrap(), "{Title} ({Genre})");
    assert_eq!(files.formula(FieldId(0)), None);
    assert!(!files.shown_by_default(computed));
    let folder = field(&files, "folder").unwrap();
    assert!(files.subdued(RecordId(1), folder) && !files.subdued(RecordId(1), computed));

    // A new tag comes before them, and a removed one is not taken for another.
    let id = CustomId(1);
    let custom: Custom = [CustomTag::named(id, "Occasion")].into_iter().collect();
    let moved = files.set_custom(&custom);
    assert_eq!(moved[computed.0], Some(FieldId(computed.0 + 1)));
    assert_eq!(texts(&files, "computed-4"), with_genre);
    let mut other = column(
        4,
        "By occasion",
        vec![Part::value(Value::Tag(Field::Custom(id)))],
    );
    let moved = files.set_computed(&[other.clone()].into());
    let now = field(&files, "computed-4");
    assert_eq!(moved[computed.0 + 1..], [now, None], "one is gone");
    assert_eq!(files.formula(now.unwrap()).unwrap(), "{Occasion}");
    files.set_custom(&Custom::default());
    let now = field(&files, "computed-4").unwrap();
    assert_eq!(files.formula(now).unwrap(), "{Removed tag}");
    assert_eq!(texts(&files, "computed-4"), [""; 4]);

    // A playlist has them too, also after it was made again without some of its songs.
    other.parts = vec![title()];
    let columns = Columns::default().with_computed([other].into());
    let mut playlist = Playlist::new(columns);
    playlist.add((0..4).map(|record| files.song(RecordId(record))));
    let mut grid = Grid::with_row_selection(Box::new(playlist));
    let titles = |grid: &Grid| texts(grid.source::<Playlist>().unwrap(), "computed-4");
    assert_eq!(
        titles(&grid),
        ["Harbor Sessions", "Tidewater", "Slow Signal", ""]
    );
    grid.select_records([RecordId(0), RecordId(3)], None);
    let grid = Playlist::without_selected(&grid).unwrap();
    assert_eq!(titles(&grid), ["Tidewater", "Slow Signal"]);
}

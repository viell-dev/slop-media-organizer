//! The people of songs in the editor, with one list for all of their tags.

use super::{
    splits::{edits, songs, songs_with},
    *,
};
use crate::{
    folder::credits::{Credits, Person, Row},
    tags::{CustomId, CustomTag, NativeKey, Use},
};

const fn record(song: u32) -> RecordId {
    RecordId(song)
}

fn credits<const N: usize>(grid: &Grid, songs: [u32; N]) -> Credits {
    Credits::new(grid, &songs.map(record)).unwrap()
}

/// Someone as `Composer: Nora Vale` or `Performer: Nora Vale, guitar`.
fn person(credits: &Credits, text: &str) -> Person {
    let (role, name) = text.split_once(": ").unwrap();
    let (name, instrument) = name.split_once(", ").unwrap_or((name, ""));
    let mut roles = credits.roles();
    Person {
        role: roles.find(|known| known.name == role).unwrap().tag,
        name: name.into(),
        instrument: instrument.into(),
    }
}

#[track_caller]
fn assert_people(credits: &Credits, expected: &[&str]) {
    let expected: Vec<_> = expected.iter().map(|text| person(credits, text)).collect();
    assert_eq!(credits.people(), expected);
}

/// The rows as they are when the dialog opens.
fn rows(credits: &Credits) -> Vec<Row> {
    let rows = credits.people().iter().cloned().enumerate();
    rows.map(|(was, person)| Row {
        was: Some(was),
        person,
    })
    .collect()
}

fn new(credits: &Credits, text: &str) -> Row {
    Row {
        was: None,
        person: person(credits, text),
    }
}

/// What the unsaved edits write to a tag of a song.
fn written(grid: &Grid, song: u32, tag: Field) -> Option<Vec<String>> {
    let edits = grid.source::<Records>().unwrap().edits(grid.changes());
    edits.get(&record(song))?.get(&tag).cloned()
}

#[test]
fn a_song_has_one_list_for_all_its_people() {
    let mut grid = songs([&[
        (Field::Producer, &["Ida Holm"]),
        (
            Field::Performer,
            &["Nora Vale (guitar)", "Nora Vale (lead vocals)", "Tom Reed"],
        ),
        (Field::Composer, &["Nora Vale", "Ann (Junior)"]),
        (Field::Artist, &["Salt"]),
        (Field::Engineer, &["Kim"]),
    ]]);
    let credits = credits(&grid, [0]);
    assert_people(
        &credits,
        &[
            "Composer: Nora Vale",
            "Composer: Ann (Junior)",
            "Performer: Nora Vale, guitar",
            "Performer: Nora Vale, lead vocals",
            "Performer: Tom Reed",
            "Producer: Ida Holm",
            "Engineer: Kim",
        ],
    );
    assert_eq!((credits.songs(), credits.with_others()), (1, 0));
    let unchanged = rows(&credits);
    assert_eq!(credits.apply(&mut grid, &unchanged, &[]), 0);
    assert_eq!(grid.pending_edits(), 0);

    let mut rows = unchanged;
    rows.swap(0, 1);
    rows[3].person.instrument = "organ".into();
    rows[4].person.instrument = "drums".into();
    // Someone with another role leaves the list of the former one.
    rows[5].person.role = Field::Mixer;
    rows.remove(6);
    rows.push(new(&credits, "Lyricist: Kim"));
    assert_eq!(credits.apply(&mut grid, &rows, &[]), 6);
    let expected = Fields::from(
        [
            (Field::Composer, &["Ann (Junior)", "Nora Vale"][..]),
            (Field::Lyricist, &["Kim"]),
            (
                Field::Performer,
                &[
                    "Nora Vale (guitar)",
                    "Nora Vale (organ)",
                    "Tom Reed (drums)",
                ],
            ),
            (Field::Producer, &[]),
            (Field::Engineer, &[]),
            (Field::Mixer, &["Ida Holm"]),
        ]
        .map(|(tag, names)| (tag, names.iter().map(|&name| name.to_owned()).collect())),
    );
    assert_eq!(edits(&grid), expected);
    assert_eq!(grid.undo(), 6, "it is one step");
    assert!(edits(&grid).is_empty());
}

/// What the songs share changes in all of them, and everyone else stays.
#[test]
fn several_songs_share_a_list() {
    let mut grid = songs([
        &[
            (Field::Producer, &["Ida Holm"]),
            (Field::Performer, &["Tess (piano)", "Tom Reed (drums)"]),
        ],
        &[
            (Field::Producer, &["Matt", "Ida Holm"]),
            (Field::Performer, &["Tom Reed (drums)", "Nia (bass)"]),
        ],
        &[
            (Field::Producer, &["Ida Holm"]),
            (Field::Performer, &["Tom Reed (drums)"]),
        ],
    ]);
    let credits = credits(&grid, [0, 1, 2]);
    assert_people(
        &credits,
        &["Performer: Tom Reed, drums", "Producer: Ida Holm"],
    );
    assert_eq!((credits.songs(), credits.with_others()), (3, 2));
    let mut rows = rows(&credits);
    rows[0].person.instrument = "congas".into();
    rows.push(new(&credits, "Engineer: Kim"));
    rows.push(new(&credits, "Producer: Matt"));
    assert_eq!(credits.apply(&mut grid, &rows, &[]), 8);
    for (song, performers, producers) in [
        (
            0,
            &["Tess (piano)", "Tom Reed (congas)"][..],
            Some(&["Ida Holm", "Matt"][..]),
        ),
        // Matt is there already.
        (1, &["Tom Reed (congas)", "Nia (bass)"], None),
        (2, &["Tom Reed (congas)"], Some(&["Ida Holm", "Matt"])),
    ] {
        assert_eq!(written(&grid, song, Field::Performer).unwrap(), performers);
        assert_eq!(written(&grid, song, Field::Engineer).unwrap(), ["Kim"]);
        assert_eq!(
            written(&grid, song, Field::Producer).as_deref(),
            producers
                .map(|names| names
                    .iter()
                    .map(|&name| name.to_owned())
                    .collect::<Vec<_>>())
                .as_deref(),
        );
    }
    assert_eq!(grid.undo(), 8);
}

/// A tag that is the same in other songs gets what the song gets there, and the others do not.
#[test]
fn other_cells_can_get_the_people_of_a_song() {
    let mut grid = songs([
        &[(Field::Producer, &["Ida Holm"])],
        &[(Field::Producer, &["Matt"]), (Field::Composer, &["Tess"])],
    ]);
    let credits = credits(&grid, [0]);
    let mut rows = rows(&credits);
    rows.push(new(&credits, "Producer: Kim"));
    rows.push(new(&credits, "Composer: Kim"));
    let alike = [0, 1].map(|song| CellId {
        record: record(song),
        ..first(Column::Tag(Field::Producer))
    });
    assert_eq!(credits.apply(&mut grid, &rows, &alike), 3);
    for song in [0, 1] {
        let producers = written(&grid, song, Field::Producer).unwrap();
        assert_eq!(producers, ["Ida Holm", "Kim"]);
    }
    assert_eq!(written(&grid, 0, Field::Composer).unwrap(), ["Kim"]);
    assert_eq!(written(&grid, 1, Field::Composer), None);
}

/// Older files have all people of a tag in one text. Each one has a row, and what nobody changes is
/// no edit.
#[test]
fn one_text_can_have_several_people() {
    let tags: &[(Field, &[&str])] = &[
        (Field::Composer, &["Nora Vale; Tom Reed"]),
        (Field::Performer, &["Tess (piano; organ); Nia"]),
        (Field::Lyricist, &["Vale/Reed"]),
    ];
    let mut grid = songs_with(TagKind::Id3v23, [tags]);
    let credits = credits(&grid, [0]);
    assert_people(
        &credits,
        &[
            "Composer: Nora Vale",
            "Composer: Tom Reed",
            "Lyricist: Vale/Reed",
            "Performer: Tess, piano; organ",
            "Performer: Nia",
        ],
    );
    let mut rows = rows(&credits);
    assert_eq!(credits.apply(&mut grid, &rows, &[]), 0);
    rows[0].person.name = "Ann".into();
    assert_eq!(credits.apply(&mut grid, &rows, &[]), 1);
    assert_eq!(edits(&grid)[&Field::Composer], ["Ann; Tom Reed"]);

    // The next time, the list of the user says who is there.
    let again = Credits::new(&grid, &[record(0)]).unwrap();
    assert_eq!(again.people()[0].name, "Ann");
    assert_eq!(again.people().len(), 5);
}

/// Another role needs a custom tag, whose field in ID3 says that it is one.
#[test]
fn custom_tags_can_be_roles_and_hidden_ones_are_not() {
    let mut custom = Custom::default();
    let tags = [
        ("Executive producer", "TIPL:executive producer", Use::Write),
        ("Band", "TMCL", Use::Write),
        ("Studio", "TXXX:STUDIO", Use::Write),
        ("Ignored", "TIPL:runner", Use::Ignore),
    ];
    for (id, (name, key, usage)) in (1..).map(CustomId).zip(tags) {
        let mut tag = CustomTag::named(id, name);
        tag.keys = vec![NativeKey::new(Location::Id3, key).with(usage)];
        custom.insert(tag);
    }
    custom.set_hidden(Field::Remixer, true);
    let mut records = Records::new(PathBuf::new(), paths(&["a.mp3", "b.flac", "c.mp3"]), custom);
    let tagged = |kind| tagged(kind, Fields::new());
    records.set(record(0), Ok(tagged(TagKind::Id3v24)));
    records.set(record(1), Ok(tagged(TagKind::Vorbis)));
    let grid = Grid::new(Box::new(records));
    let reason = Credits::new(&grid, &[record(2)]).unwrap_err();
    assert_eq!(reason, "The tags are not read yet, or cannot be read");
    let credits = credits(&grid, [0, 1, 2]);
    assert_eq!(credits.songs(), 2);
    let roles = credits.roles();
    let roles: Vec<_> = roles
        .map(|role| (role.name.as_str(), role.has_instrument))
        .collect();
    assert_eq!(
        roles,
        [
            ("Composer", false),
            ("Lyricist", false),
            ("Writer", false),
            ("Arranger", false),
            ("Conductor", false),
            ("Ensemble", false),
            ("Performer", true),
            ("Producer", false),
            ("Engineer", false),
            ("Mixer", false),
            ("DJ mixer", false),
            ("Executive producer", false),
            ("Band", true),
        ]
    );
    let own = Field::Custom(CustomId(1));
    assert_eq!(credits.without(own), 1, "the FLAC file has no field for it");
    assert_eq!(credits.without(Field::Composer), 0);
}

/// The musicians and the other roles come back from an MP3 file as they were.
#[test]
fn credits_survive_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.mp3");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    for version in [tags::Id3Version::V3, tags::Id3Version::V4] {
        fs::copy(&fixture, &path).unwrap();
        let mut custom = Custom::default();
        let mut rules = custom.rules().clone();
        rules.id3 = version;
        custom.set_rules(rules);
        let open = || {
            let mut records = Records::new(PathBuf::new(), vec![path.clone()], custom.clone());
            records.set(record(0), tags::read(&path, &custom));
            Grid::new(Box::new(records))
        };
        let mut grid = open();
        let empty = credits(&grid, [0]);
        assert_people(&empty, &[]);
        let people = [
            "Composer: Nora Vale",
            "Composer: Tom Reed",
            "Performer: Nora Vale, guitar",
            "Performer: Tom Reed (Junior)",
            "Producer: Ida Holm",
            "Producer: Kim",
        ];
        let rows = people.map(|text| new(&empty, text));
        assert_eq!(empty.apply(&mut grid, &rows, &[]), 3);
        tags::write(&path, &edits(&grid), &custom).unwrap();
        let after = credits(&open(), [0]);
        // The parentheses of a name alone are read as an instrument, which gives the same text.
        let read = people.map(|text| match text {
            "Performer: Tom Reed (Junior)" => "Performer: Tom Reed, Junior",
            _ => text,
        });
        assert_people(&after, &read);
    }
}

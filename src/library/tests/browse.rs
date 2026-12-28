//! Browsing files by their tags.

use std::slice;

use super::*;
use crate::tags::KeptValue;

const ROOT: RootId = RootId(1);
const ELSEWHERE: RootId = RootId(2);

fn file(id: i64, root: RootId, fields: &[(Field, &[&str])]) -> Rc<Entry> {
    let fields = fields.iter().map(|(field, values)| {
        let values = values.iter().map(|value| (*value).to_owned());
        (*field, values.collect())
    });
    Rc::new(Entry {
        id: FileId(id),
        root,
        path: format!("{id}.flac").into(),
        stamp: None,
        content: readable(fields.collect()),
        kept: Kept::default(),
        presence: Presence::Found,
        within: None,
    })
}

fn with_content(id: i64, content: Content) -> Rc<Entry> {
    let mut entry = Entry::clone(&file(id, ROOT, &[]));
    entry.content = content;
    Rc::new(entry)
}

/// Files whose tags are not known, which are nowhere but in the list of all files.
fn unknown() -> [Rc<Entry>; 2] {
    let unreadable = Content::Unreadable {
        reason: "".into(),
        error: "".into(),
    };
    [
        with_content(101, Content::Unread),
        with_content(102, unreadable),
    ]
}

fn value(field: Field, value: &str) -> Condition {
    Condition::Value(field, Some(value.to_owned()))
}

fn letter(field: Field, letter: char) -> Condition {
    Condition::Initial(field, Initial::Letter(letter))
}

/// The choices of one list.
fn choices(
    entries: &[Rc<Entry>],
    above: &[Condition],
    level: Level,
    chosen: Option<&Condition>,
    order: &mut SortOrder,
) -> Vec<Choice> {
    let request = Request {
        above,
        level,
        chosen,
    };
    let mut lists = super::choices(entries.iter(), &[request], order);
    lists.pop().expect("one list for one request")
}

/// What a level has to choose from, by name. Empty groups are left out.
fn names(entries: &[Rc<Entry>], above: &[Condition], level: Level) -> Vec<String> {
    let found = choices(entries, above, level, None, &mut SortOrder::default());
    let found = found.into_iter().filter(|choice| !choice.empty);
    found
        .map(|choice| match choice.condition {
            Condition::Initial(_, initial) => initial.to_string(),
            Condition::Value(_, value) => value.unwrap_or("-".into()),
            Condition::Decade(_, decade) => format!("{decade}s"),
            Condition::Year(_, year) => year.map_or("-".into(), |year| year.to_string()),
            Condition::HalfStars(_, halves) => format!("{halves} halves"),
        })
        .collect()
}

/// The files that meet the conditions.
fn files(entries: &[Rc<Entry>], conditions: &[Condition]) -> Vec<i64> {
    let scope = Scope::Tagged(conditions.to_vec());
    let mut order = SortOrder::default();
    let listed = scope.filter(&[], entries, &Songs::default(), &mut order);
    let files = entries.iter().filter(|entry| listed(entry));
    files.map(|entry| entry.id.0).collect()
}

#[test]
fn values_lead_to_the_files_that_have_them() {
    use Field::{Album, Artist};

    let mut gone = Entry::clone(&file(4, ROOT, &[(Artist, &["Band 9"]), (Album, &["Last"])]));
    gone.presence = Presence::Missing;
    let mut entries = vec![
        file(
            1,
            ROOT,
            &[(Artist, &["Band 10", "anna"]), (Album, &["One"])],
        ),
        file(2, ROOT, &[(Artist, &["Band 10"]), (Album, &["Two"])]),
        file(3, ROOT, &[(Artist, &["Anna"])]),
        Rc::new(gone),
        file(5, ROOT, &[(Album, &["One"])]),
        file(6, ELSEWHERE, &[(Artist, &["Elsewhere"])]),
        file(7, ROOT, &[(Artist, &[""]), (Album, &["One"])]),
    ];
    entries.extend(unknown());
    let (artists, albums) = (Level::Value(Artist), Level::Value(Album));
    assert_eq!(
        names(&entries, &[], artists),
        ["Anna", "anna", "Band 9", "Band 10", "Elsewhere", "-"],
        "spellings stay apart, and files without a value come last"
    );
    assert_eq!(names(&entries, &[], albums), ["Last", "One", "Two", "-"]);
    let band = value(Artist, "Band 10");
    let below = |above: Condition| names(&entries, &[above], albums);
    assert_eq!(below(band.clone()), ["One", "Two"]);
    assert_eq!(below(value(Artist, "Anna")), ["-"]);
    assert_eq!(below(Condition::Value(Artist, None)), ["One"]);
    assert_eq!(below(value(Artist, "Nobody")), [""; 0]);

    assert_eq!(files(&entries, &[]), [1, 2, 3, 4, 5, 6, 7, 101, 102]);
    assert_eq!(files(&entries, std::slice::from_ref(&band)), [1, 2]);
    assert_eq!(files(&entries, &[band, value(Album, "One")]), [1]);
    assert_eq!(files(&entries, &[value(Artist, "anna")]), [1]);
    assert_eq!(
        files(&entries, &[Condition::Value(Artist, None)]),
        [5, 7],
        "an empty value is none"
    );
    let unnamed = [value(Artist, "Anna"), Condition::Value(Album, None)];
    assert_eq!(files(&entries, &unnamed), [3]);
}

/// Names are in the group of their first character, which is that of their sort order if a file
/// gives one, and each is in one group only.
#[test]
fn names_are_grouped_and_ordered_by_their_sort_order() {
    use Field::{Artist, ArtistSort};

    let sorted = |id, artists: &[&str], sorts: &[&str]| {
        file(id, ROOT, &[(Artist, artists), (ArtistSort, sorts)])
    };
    let mut entries = vec![
        sorted(1, &["The Beatles"], &["Beatles, The"]),
        // Most files leave the sort order out, and one has another.
        sorted(2, &["The Beatles"], &[]),
        sorted(3, &["The Beatles"], &[]),
        sorted(4, &["The Beatles"], &["Beatles, The"]),
        sorted(5, &["The Beatles"], &["The Beatles"]),
        sorted(6, &["Björk", "Zed"], &["Björk", "Aardvark"]),
        sorted(7, &["Bjork", "Anna"], &["Only one"]),
        sorted(8, &["\u{201c}Weird Al\u{201d} Yankovic"], &[]),
        sorted(9, &[" ænima"], &[]),
        sorted(10, &["50 Cent"], &[]),
        sorted(11, &["５０ Cent"], &[]),
        sorted(12, &["Кино"], &[]),
        sorted(13, &["Bz"], &[]),
        sorted(14, &[], &["Nobody"]),
        // Files agree on neither, so the first in order decides.
        sorted(15, &["Tied"], &["Yes"]),
        sorted(16, &["Tied"], &["Xylo"]),
    ];
    entries.extend(unknown());
    let groups = Level::Initial(Artist);
    assert_eq!(
        names(&entries, &[], groups),
        ["0-9", "A", "B", "X", "Other", "-"]
    );
    let all = choices(&entries, &[], groups, None, &mut SortOrder::default());
    assert_eq!(all.len(), 29, "every group shows, and the files without");
    assert_eq!(
        choices(&[], &[], groups, None, &mut SortOrder::default()).len(),
        28
    );

    let within = |group| {
        let above = [Condition::Initial(Artist, group)];
        (
            names(&entries, &above, Level::Value(Artist)),
            files(&entries, &above),
        )
    };
    let (artists, listed) = within(Initial::Letter('B'));
    assert_eq!(
        artists,
        ["The Beatles", "Bjork", "Björk", "Bz"],
        "by sort order, with accents making no difference"
    );
    assert_eq!(listed, [1, 2, 3, 4, 5, 6, 7, 13]);
    let (artists, listed) = within(Initial::Letter('A'));
    assert_eq!(
        artists,
        ["Zed", " ænima", "Anna"],
        "as if without the space"
    );
    assert_eq!(listed, [6, 7, 9]);
    assert_eq!(within(Initial::Digit).0, ["50 Cent", "５０ Cent"]);
    let (artists, _) = within(Initial::Other);
    assert_eq!(artists, ["\u{201c}Weird Al\u{201d} Yankovic", "Кино"]);
    assert_eq!(within(Initial::Letter('X')).0, ["Tied"]);
    assert_eq!(within(Initial::Letter('T')), (Vec::new(), Vec::new()));

    // The name decides, also when its group has become another.
    let moved = [letter(Artist, 'T'), value(Artist, "The Beatles")];
    assert_eq!(files(&entries, &moved), [1, 2, 3, 4, 5]);
}

/// A song is under each name in the split of its artist, as long as that is the artist.
#[test]
fn a_split_lists_a_song_under_each_name() {
    use Field::{Album, Artist, ArtistSort, ArtistSortSplit, ArtistSplit};

    let text = "Nora Vale feat. The Reeds";
    let split = "␟Nora Vale␟ feat. ␟The Reeds␟";
    let sort = "Vale, Nora feat. Reeds, The";
    let sort_split = "␟Vale, Nora␟ feat. ␟Reeds, The␟";
    let song = |id, artist: &[&str], more: &[(Field, &[&str])]| {
        file(
            id,
            ROOT,
            &[&[(Artist, artist), (Album, &["One"])], more].concat(),
        )
    };
    let sorted = [
        (ArtistSplit, &[split][..]),
        (ArtistSort, &[sort]),
        (ArtistSortSplit, &[sort_split]),
    ];
    let mut entries = vec![
        song(1, &[text], &sorted),
        song(2, &["The Reeds"], &[]),
        // Another program has changed this one since, and that one has no split.
        song(3, &["Nora Vale & The Reeds"], &[(ArtistSplit, &[split])]),
        song(4, &[text], &[]),
        // Nothing says which part of the sort order is whose.
        song(
            5,
            &["Kim & Lou"],
            &[(ArtistSplit, &["␟Kim␟ & ␟Lou␟"]), (ArtistSort, &["Xy"])],
        ),
    ];
    let artists = Level::Value(Artist);
    assert_eq!(
        names(&entries, &[], artists),
        [
            "Kim",
            "Lou",
            "Nora Vale & The Reeds",
            text,
            "The Reeds",
            "Nora Vale"
        ],
        "by the sort order of each"
    );
    let within = |letter| names(&entries, &[self::letter(Artist, letter)], artists);
    assert_eq!(within('R'), ["The Reeds"]);
    assert_eq!(within('V'), ["Nora Vale"]);
    assert_eq!(files(&entries, &[value(Artist, "The Reeds")]), [1, 2]);
    assert_eq!(files(&entries, &[value(Artist, "Nora Vale")]), [1]);
    assert_eq!(files(&entries, &[value(Artist, text)]), [4]);
    let albums = names(&entries, &[value(Artist, "The Reeds")], Level::Value(Album));
    assert_eq!(albums, ["One"]);
    let custom = Custom::default();
    assert_eq!(
        entries[0].values(Artist, &custom),
        [text],
        "lists show the text"
    );

    // The library can have the split of a file that has no place for it.
    let mut kept = Entry::clone(&song(6, &["A & B"], &[]));
    let value = KeptValue {
        values: vec!["␟A␟ & ␟B␟".into()],
        in_file: Vec::new(),
    };
    kept.kept = [(ArtistSplit, value)].into_iter().collect();
    entries.push(Rc::new(kept));
    assert_eq!(names(&entries, &[letter(Artist, 'B')], artists), ["B"]);
}

#[test]
fn albums_go_by_their_own_sort_order_under_an_artist() {
    use Field::{Album, AlbumSort, Artist};

    let album = |id, album: &str, sort: &str| {
        file(
            id,
            ROOT,
            &[(Artist, &["Anna"]), (Album, &[album]), (AlbumSort, &[sort])],
        )
    };
    let entries = [
        album(1, "Second", "Anna 2"),
        album(2, "The First", "Anna 1"),
        album(3, "Aaa", ""),
    ];
    let above = [letter(Artist, 'A'), value(Artist, "Anna")];
    let albums = names(&entries, &above, Level::Value(Album));
    assert_eq!(albums, ["Aaa", "The First", "Second"]);
}

/// The release date says what year a file is of, if it starts with one.
#[test]
fn years_are_grouped_by_decade() {
    use Field::{Album, ReleaseDate};

    let dated = |id, dates: &[&str]| {
        let album: &[&str] = &["Album"];
        file(id, ROOT, &[(ReleaseDate, dates), (Album, album)])
    };
    let mut entries = vec![
        dated(1, &["2009-09-09"]),
        dated(2, &["1969-09-26"]),
        dated(3, &["19700101"]),
        dated(4, &["1960"]),
        dated(5, &["26.09.1969", "1971"]),
        dated(6, &["12345"]),
        dated(7, &["0000"]),
        dated(8, &[]),
    ];
    entries.extend(unknown());
    let decades = names(&entries, &[], Level::Decade(Field::ReleaseDate));
    assert_eq!(decades, ["1960s", "1970s", "2000s", "-"]);
    let sixties = [Condition::Decade(Field::ReleaseDate, 1960)];
    assert_eq!(
        names(&entries, &sixties, Level::Year(Field::ReleaseDate)),
        ["1960", "1969"]
    );
    assert_eq!(files(&entries, &sixties), [2, 4]);
    let year = [
        Condition::Decade(Field::ReleaseDate, 1960),
        Condition::Year(Field::ReleaseDate, Some(1969)),
    ];
    assert_eq!(files(&entries, &year), [2]);
    assert_eq!(names(&entries, &year, Level::Value(Album)), ["Album"]);
    assert_eq!(
        files(&entries, &[Condition::Year(Field::ReleaseDate, None)]),
        [6, 7, 8]
    );
}

/// The recording date alone says when a file was recorded, whatever its other dates are.
#[test]
fn years_of_recording_are_apart_from_those_of_release() {
    use Field::{RecordingDate, ReleaseDate};

    let mut entries = vec![
        file(
            1,
            ROOT,
            &[(RecordingDate, &["1969-02-22"]), (ReleaseDate, &["1970"])],
        ),
        file(
            2,
            ROOT,
            &[(RecordingDate, &["1971"]), (ReleaseDate, &["1969"])],
        ),
        file(3, ROOT, &[(ReleaseDate, &["1969"])]),
    ];
    entries.extend(unknown());
    let decades = names(&entries, &[], Level::Decade(RecordingDate));
    assert_eq!(decades, ["1960s", "1970s", "-"]);
    let sixties = Condition::Decade(RecordingDate, 1960);
    assert_eq!(files(&entries, slice::from_ref(&sixties)), [1]);
    let year = [sixties, Condition::Year(RecordingDate, Some(1969))];
    assert_eq!(files(&entries, &year), [1]);
    assert_eq!(
        files(&entries, &[Condition::Year(RecordingDate, None)]),
        [3]
    );
    let released = [Condition::Year(ReleaseDate, Some(1969))];
    assert_eq!(files(&entries, &released), [2, 3]);
}

/// A file is under each of its types, which are the same in any letter case. Below a type, only
/// the groups with an album are there, and the chosen one.
#[test]
fn release_types_lead_to_the_albums_of_each() {
    use Field::{Album, ReleaseType};

    let mut entries = vec![
        file(
            1,
            ROOT,
            &[(ReleaseType, &["album", "live"]), (Album, &["Paper"])],
        ),
        file(2, ROOT, &[(ReleaseType, &["Album"]), (Album, &["Relay"])]),
        file(3, ROOT, &[(ReleaseType, &["ep"])]),
        file(4, ROOT, &[(Album, &["Paper"])]),
        // Several of them can be in one value.
        file(9, ROOT, &[(ReleaseType, &["demo; EP"])]),
    ];
    entries.extend(unknown());
    let types = names(&entries, &[], Level::Value(ReleaseType));
    assert_eq!(types, ["Album", "Demo", "EP", "Live", "-"]);
    let kind = |name| [value(ReleaseType, name)];
    assert_eq!(files(&entries, &kind("Album")), [1, 2]);
    assert_eq!(files(&entries, &kind("Live")), [1]);
    assert_eq!(files(&entries, &kind("EP")), [3, 9]);
    assert_eq!(files(&entries, &kind("Demo")), [9]);
    assert_eq!(files(&entries, &[Condition::Value(ReleaseType, None)]), [4]);

    let mut order = SortOrder::default();
    let mut groups = |kind: &str, chosen: Option<&Condition>| -> Vec<_> {
        let above = [value(ReleaseType, kind)];
        let level = Level::Initial(Album);
        let found = choices(&entries, &above, level, chosen, &mut order);
        let found = found.into_iter();
        found
            .map(|choice| (choice.condition, choice.empty))
            .collect()
    };
    let (p, r) = (letter(Album, 'P'), letter(Album, 'R'));
    assert_eq!(
        groups("Album", None),
        [(p.clone(), false), (r.clone(), false)]
    );
    assert_eq!(groups("Live", Some(&r)), [(p.clone(), false), (r, true)]);
    assert_eq!(groups("EP", None), [(Condition::Value(Album, None), false)]);
    let albums = [value(ReleaseType, "Live"), p];
    assert_eq!(names(&entries, &albums, Level::Value(Album)), ["Paper"]);
}

/// A chosen row keeps its place when its files have gone.
#[test]
fn lists_found_together_are_the_same_as_alone() {
    let entries = [
        file(
            1,
            ROOT,
            &[
                (Field::Artist, &["Anna", "Bob"]),
                (Field::ReleaseDate, &["1999"]),
            ],
        ),
        file(
            2,
            ROOT,
            &[(Field::Artist, &["Carl"]), (Field::Album, &["One"])],
        ),
        file(
            3,
            ROOT,
            &[(Field::Album, &["Two"]), (Field::ReleaseDate, &["2001"])],
        ),
        file(
            4,
            ROOT,
            &[(Field::Artist, &["Bob"]), (Field::Album, &["Two"])],
        ),
    ];
    let entries: Vec<_> = entries.into_iter().chain(unknown()).collect();
    let (artist, album) = (Level::Value(Field::Artist), Level::Value(Field::Album));
    let chosen = value(Field::Artist, "Cleo");
    let above = [
        (vec![], Level::Initial(Field::Artist), None),
        (vec![letter(Field::Artist, 'A')], artist, None),
        (vec![letter(Field::Artist, 'B')], artist, None),
        (vec![letter(Field::Artist, 'C')], artist, Some(&chosen)),
        (vec![value(Field::Artist, "Bob")], album, None),
        (vec![Condition::Value(Field::Artist, None)], album, None),
        (vec![], Level::Decade(Field::ReleaseDate), None),
        (
            vec![Condition::Decade(Field::ReleaseDate, 1990)],
            Level::Year(Field::ReleaseDate),
            None,
        ),
        (vec![Condition::Year(Field::ReleaseDate, None)], album, None),
    ];
    let requests: Vec<_> = above
        .iter()
        .map(|(above, level, chosen)| Request {
            above,
            level: *level,
            chosen: *chosen,
        })
        .collect();
    let together = super::choices(entries.iter(), &requests, &mut SortOrder::default());
    assert_eq!(together.len(), requests.len());
    for (request, found) in requests.iter().zip(together) {
        let Request {
            above,
            level,
            chosen,
        } = *request;
        assert!(found.iter().any(|choice| !choice.empty), "{request:?}");
        let alone = choices(&entries, above, level, chosen, &mut SortOrder::default());
        assert_eq!(found, alone, "{request:?}");
    }
}

#[test]
fn a_chosen_value_stays_without_files() {
    let entries = ["Anna", "Carl"].map(|name| file(1, ROOT, &[(Field::Genre, &[name])]));
    let level = Level::Value(Field::Genre);
    for (chosen, place) in [
        (value(Field::Genre, "Bob"), 1),
        (Condition::Value(Field::Genre, None), 2),
    ] {
        let mut order = SortOrder::default();
        let found = choices(&entries, &[], level, Some(&chosen), &mut order);
        assert_eq!(found.len(), 3);
        let kept = Choice {
            condition: chosen,
            empty: true,
        };
        assert_eq!(found[place], kept);
        assert_eq!(found.iter().filter(|choice| choice.empty).count(), 1);
    }
    let chosen = value(Field::Genre, "Anna");
    let found = choices(
        &entries,
        &[],
        level,
        Some(&chosen),
        &mut SortOrder::default(),
    );
    assert_eq!(found.len(), 2);
}

#[test]
fn rows_have_the_values_of_the_chosen_keys() {
    use Field::{Artist, ArtistSort, ReleaseDate};

    let stored = [
        (Artist, &["Björk"][..]),
        (ArtistSort, &["Xyz"]),
        (ReleaseDate, &["1993"]),
    ];
    let entries = [file(1, ROOT, &stored)];
    let mut custom = Custom::default();
    for (field, key) in [(Artist, "ARTISTSORT"), (ArtistSort, "ARTIST")] {
        custom.choose(field, Some(vec![NativeKey::new(Location::Vorbis, key)]));
    }
    custom.choose(
        ReleaseDate,
        Some(vec![NativeKey::new(Location::Vorbis, "YEAR")]),
    );
    let groups = |custom: &Custom| {
        let mut order = SortOrder::new(custom.clone());
        let mut named = |level| {
            let found = choices(&entries, &[], level, None, &mut order).into_iter();
            let found = found.filter(|choice| !choice.empty);
            found.map(|choice| choice.condition).collect::<Vec<_>>()
        };
        [
            named(Level::Initial(Artist)),
            named(Level::Value(Artist)),
            named(Level::Decade(Field::ReleaseDate)),
        ]
    };
    assert_eq!(
        groups(&Custom::default()),
        [
            vec![letter(Artist, 'X')],
            vec![value(Artist, "Björk")],
            vec![Condition::Decade(Field::ReleaseDate, 1990)],
        ]
    );
    assert_eq!(
        groups(&custom),
        [
            vec![letter(Artist, 'B')],
            vec![value(Artist, "Xyz")],
            vec![Condition::Year(Field::ReleaseDate, None)],
        ]
    );
}

#[test]
fn a_barred_artist_is_listed_by_each_name_before_the_first_save() {
    let artist = Field::Artist;
    let mut content = readable(Fields::from([(artist, vec!["A & B".into()])]));
    if let Some(info) = content.info_mut() {
        info.tags = with(&info.tags, "H2_MULTIPLE_ARTISTS", "|A|&|B|");
    }
    let entries = [with_content(1, content)];
    assert_eq!(names(&entries, &[], Level::Value(artist)), ["A", "B"]);
    assert_eq!(files(&entries, &[value(artist, "B")]), [1]);
}

/// Only full marks are in the highest group, and a song that has less than half a star or is not
/// rated is in none.
#[test]
fn ratings_are_in_groups_of_half_stars() {
    use Field::Rating;

    let rated = |(id, rating): (i64, &str)| {
        let values = [rating];
        let fields = [(Rating, &values[..])];
        file(id, ROOT, if rating.is_empty() { &[] } else { &fields })
    };
    // As they are in the files, from 0 to 1.
    let ratings = [
        "1", "0.998", "0.9", "0.746", "0.1", "0.098", "0", "", "Five",
    ];
    let mut entries: Vec<_> = (1..).zip(ratings).map(rated).collect();
    entries.extend(unknown());
    let level = Level::HalfStars(Rating);
    assert_eq!(
        names(&entries, &[], level),
        ["10 halves", "9 halves", "7 halves", "1 halves"]
    );
    let all = choices(&[], &[], level, None, &mut SortOrder::default());
    let all: Vec<_> = all.into_iter().map(|choice| choice.condition).collect();
    let expected = (1..=10)
        .rev()
        .map(|halves| Condition::HalfStars(Rating, halves));
    assert_eq!(all, expected.collect::<Vec<_>>(), "every group shows");
    for (halves, listed) in [(10, &[1][..]), (9, &[2, 3]), (8, &[]), (7, &[4]), (1, &[5])] {
        assert_eq!(
            files(&entries, &[Condition::HalfStars(Rating, halves)]),
            listed
        );
    }
}

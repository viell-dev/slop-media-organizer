//! The values that only the index has for a file.

mod songs;

use super::{definitions::define, *};
use crate::{
    tags::{Container, Kept, KeptChanges, KeptValue},
    translation::{self, Language},
};

const NONE: &[FileId] = &[];

/// Change what the index has for a file that an editor opened as the index knows it.
fn keep_all(store: &mut Store, file: FileId, changes: &KeptChanges) {
    let entries = store.entries().unwrap();
    let entry = entries.iter().find(|entry| entry.id == file).unwrap();
    let roots = store.roots().unwrap();
    let root = roots.iter().find(|root| root.id == entry.root).unwrap();
    let known = edited(
        file,
        &root.path.join(&entry.path),
        &[entry.stamp.unwrap().into()],
    );
    store.stage_kept(&known, changes).unwrap().commit().unwrap();
}

fn keep(store: &mut Store, file: FileId, field: Field, value: &str, in_file: &str) {
    let values = |text: &str| {
        let text = Some(text).filter(|text| !text.is_empty());
        text.map(str::to_owned).into_iter().collect()
    };
    let value = KeptValue {
        values: values(value),
        in_file: values(in_file),
    };
    let changes = KeptChanges::from([(field, Some(value))]);
    keep_all(store, file, &changes);
}

fn refuses(store: &mut Store, file: &Edited, changes: &KeptChanges) -> bool {
    matches!(store.stage_kept(file, changes), Err(Error::UnknownFile))
}

/// A library folder with these copies of a fixture, and its files by name.
fn indexed(folder: &Path, files: &[&str]) -> (Store, Vec<Entry>) {
    for file in files {
        fixture("tone.flac", &folder.join(file));
    }
    let mut store = Store::open_in_memory().unwrap();
    store.add_root(MY_LIBRARY, folder).unwrap();
    run_refresh(&mut store);
    let entries = store.entries().unwrap();
    (store, entries)
}

#[test]
fn kept_values_belong_to_a_file_and_count_while_it_has_no_others() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let date = |text: &str| Fields::from([(Field::ReleaseDate, vec![text.to_owned()])]);
    let custom = Custom::default();
    let path = music.join("a.flac");
    fixture("tone.flac", &path);
    fixture("tone.flac", &music.join("b.flac"));
    tags::write(&path, &date("2004"), &custom).unwrap();
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap().id;
    run_refresh(&mut store);
    let [a, b] = [0, 1].map(|index| store.entries().unwrap()[index].id);

    keep(&mut store, a, Field::ReleaseDate, "2004-06", "2004");
    keep(&mut store, a, Field::AlbumArtist, "Me", "");
    keep(&mut store, a, Field::AlbumArtist, "You", "");
    // The other values of a field follow in their order.
    let several = KeptValue {
        values: ["B", "A"].map(str::to_owned).to_vec(),
        in_file: Vec::new(),
    };
    let several = KeptChanges::from([(Field::Genre, Some(several))]);
    keep_all(&mut store, b, &several);
    let none = KeptChanges::from([(Field::Genre, None)]);
    // Nothing changes should the file not be saved.
    let other = music.join("b.flac");
    let other = edited(b, &other, &[version(&other)]);
    drop(store.stage_kept(&other, &none).unwrap());
    drop(store);

    let mut store = Store::open(&db).unwrap();
    let shown = |store: &Store| -> Vec<_> {
        let entries = store.entries().unwrap().into_iter();
        let fields = [Field::ReleaseDate, Field::AlbumArtist, Field::Genre];
        entries
            .map(|entry| {
                let text = |field| entry.values(field, &custom).join("; ");
                (fields.map(text), entry.kept_names(&custom))
            })
            .collect()
    };
    let names = |names: &str| names.to_owned();
    let texts = |texts: [&str; 3]| texts.map(str::to_owned);
    assert_eq!(
        shown(&store),
        [
            (
                texts(["2004-06", "You", ""]),
                names("Album artist; Release date")
            ),
            (texts(["", "", "B; A"]), names("Genre")),
        ]
    );
    let entries = store.entries().unwrap();
    assert_eq!(
        store.kept(&[b, a]).unwrap(),
        [(b, entries[1].kept.clone()), (a, entries[0].kept.clone())]
    );

    // Another program's value counts, and the rest stays.
    tags::write(&path, &date("2005"), &custom).unwrap();
    run_refresh(&mut store);
    assert_eq!(
        shown(&store)[0],
        (texts(["2005", "You", ""]), names("Album artist"))
    );

    // Values that do not count now are lost with a folder too.
    assert_eq!(store.kept_in(root).unwrap(), [a, b]);
    keep_all(&mut store, b, &none);
    assert_eq!(store.kept(&[b]).unwrap(), [(b, Kept::default())]);
    let replaced = KeptChanges::from([(Field::AlbumArtist, None)]);
    keep_all(&mut store, a, &replaced);
    assert_eq!(shown(&store)[0].1, "");
    assert_eq!(store.kept_in(root).unwrap(), [a]);

    // The folder stays if the user does not know of all that is lost with it.
    assert!(!store.remove_root(root, &[b]).unwrap());
    assert_eq!(store.kept_count(Field::ReleaseDate).unwrap(), 1);
    // Nothing is kept for a file that the index no longer has.
    assert!(store.remove_root(root, &[a, b]).unwrap());
    assert_eq!(store.kept_count(Field::ReleaseDate).unwrap(), 0);
    assert!(refuses(&mut store, &other, &several));
    store.stage_kept(&other, &none).unwrap().commit().unwrap();
}

/// Between two refreshes, the index can have a file under the name of another one. An editor then
/// shows what is in the latter.
#[test]
fn an_editor_changes_nothing_for_a_file_that_another_one_has_replaced() {
    let dir = tempdir().unwrap();
    let (mut store, entries) = indexed(dir.path(), &["a.flac", "b.flac"]);
    let [a, b] = [0, 1].map(|index| entries[index].id);
    keep(&mut store, a, Field::Genre, "Mine", "");
    let [first, second] = ["a.flac", "b.flac"].map(|name| dir.path().join(name));
    // Copies of one file can have the same time, and would count as the same one here.
    let other = fs::File::options().write(true).open(&second).unwrap();
    other.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    drop(other);
    run_refresh(&mut store);
    let held = dir.path().join("held");
    for (from, to) in [(&first, &held), (&second, &first), (&held, &second)] {
        fs::rename(from, to).unwrap();
    }

    // The editor saves the file, which gets another inode number.
    let opened = version(&first);
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    tags::write(&first, &title, &Custom::default()).unwrap();
    let file = edited(a, &first, &[opened, version(&first)]);
    let none = KeptChanges::from([(Field::Genre, None)]);
    assert!(refuses(&mut store, &file, &none));
    let mut events = Vec::new();
    let mut emit = |event| {
        events.push(event);
        true
    };
    let stop = AtomicBool::new(false);
    reread(&mut store, &[file], threads(), &stop, &mut emit).unwrap();
    let [Event::Kept(_), Event::Replaced(folders)] = &events[..] else {
        panic!("expected a folder to refresh, got {events:?}");
    };
    let what = Refresh {
        folders: Some(folders.clone()),
        ..Refresh::default()
    };
    refresh_as(&mut store, &what);
    let custom = Custom::default();
    let genre = |store: &Store, name: &str| {
        let entries = store.entries().unwrap();
        let mut entries = entries.iter();
        let entry = entries.find(|entry| entry.path == Path::new(name)).unwrap();
        (entry.id, entry.values(Field::Genre, &custom).join("; "))
    };
    assert_eq!(genre(&store, "b.flac"), (a, "Mine".to_owned()));

    // Once the index has seen where they are, the editor still has it under the other name.
    let file = edited(a, &first, &[version(&second)]);
    assert!(refuses(&mut store, &file, &none));
    assert_ne!(genre(&store, "a.flac").0, b, "it was moved and changed");
}

/// Linux makes up the inode numbers of some network shares, and can give a file another one while it
/// is open in an editor.
#[test]
fn an_editor_knows_a_file_that_got_another_number() {
    let dir = tempdir().unwrap();
    let (mut store, entries) = indexed(dir.path(), &["a.flac"]);
    let (file, path) = (entries[0].id, dir.path().join("a.flac"));
    let genre = |value: &str| {
        let value = KeptValue {
            values: vec![value.to_owned()],
            in_file: Vec::new(),
        };
        KeptChanges::from([(Field::Genre, Some(value))])
    };
    let mut opened = version(&path);
    opened.file_id.1 ^= 1;
    let known = edited(file, &path, &[opened]);
    let staged = store.stage_kept(&known, &genre("Mine")).unwrap();
    staged.commit().unwrap();

    // It gets one more with the save, and once more before it is read again.
    let title = Fields::from([(Field::Title, vec!["New".to_owned()])]);
    tags::write(&path, &title, &Custom::default()).unwrap();
    let mut saved = version(&path);
    saved.file_id.1 ^= 1;
    let known = edited(file, &path, &[opened, saved]);
    let staged = store.stage_kept(&known, &genre("Yours")).unwrap();
    staged.commit().unwrap();
    let mut events = Vec::new();
    let stop = AtomicBool::new(false);
    reread(&mut store, &[known], threads(), &stop, |event| {
        events.push(event);
        true
    })
    .unwrap();
    let [Event::Kept(kept), Event::Read(read)] = &events[..] else {
        panic!("expected the file to be read, got {events:?}");
    };
    assert_eq!([kept.len(), read.len()], [1, 1]);
    let entry = store.entries().unwrap().remove(0);
    let custom = Custom::default();
    let texts = [Field::Title, Field::Genre].map(|field| entry.values(field, &custom));
    assert_eq!(texts, [["New"], ["Yours"]]);

    // One of another size or time is another file.
    for change in [
        |version: &mut Version| version.size += 1,
        |version: &mut Version| version.modified.0 += 3,
    ] {
        let mut other = version(&path);
        other.file_id.1 ^= 1;
        change(&mut other);
        let other = edited(file, &path, &[other]);
        assert!(refuses(&mut store, &other, &genre("Theirs")));
    }
}

#[test]
fn the_values_of_a_custom_tag_go_with_it() {
    let dir = tempdir().unwrap();
    let (mut store, entries) = indexed(dir.path(), &["a.flac"]);
    let [notes, mood] = ["Notes", "Rack"].map(|name| Field::Custom(define(&mut store, name).id));
    for field in [notes, mood] {
        keep(&mut store, entries[0].id, field, "Mine", "");
    }
    let custom = store.custom_tags().unwrap();
    let mut left = custom.clone();
    let Field::Custom(id) = notes else {
        unreachable!();
    };
    left.remove(id);
    store.set_custom_tags(&custom, &left).unwrap();
    assert_eq!(
        [notes, mood].map(|field| store.kept_count(field).unwrap()),
        [0, 1]
    );
    assert_eq!(store.entries().unwrap()[0].kept_names(&left), "Rack");
}

#[test]
fn missing_files_with_kept_values_are_spared() {
    let dir = tempdir().unwrap();
    let names = ["a.flac", "b.flac", "c.flac", "d.flac"];
    let (mut store, entries) = indexed(dir.path(), &names);
    let [a, b, c, d] = [0, 1, 2, 3].map(|index| entries[index].id);
    keep(&mut store, b, Field::Genre, "Mine", "");
    keep(&mut store, c, Field::Genre, "Mine", "");
    for name in &names[..3] {
        fs::remove_file(dir.path().join(name)).unwrap();
    }
    let what = Refresh {
        remove_missing: true,
        ..Refresh::default()
    };
    for (forgotten_first, spared) in [(&[a][..], [b, c]), (NONE, [b, c])] {
        let events = refresh_as(&mut store, &what);
        let spares = events.iter().filter_map(|event| match event {
            Event::Spared(files) => Some(files.as_slice()),
            _ => None,
        });
        assert_eq!(spares.collect::<Vec<_>>(), [spared]);
        let forgets = events.iter().find_map(|event| match event {
            Event::Forgotten(files) => Some(files.as_slice()),
            _ => None,
        });
        assert_eq!(forgets, Some(forgotten_first));
    }
    let left = store.entries().unwrap();
    let left = left.iter().map(|entry| (entry.id, entry.presence));
    assert_eq!(
        left.collect::<Vec<_>>(),
        [
            (b, Presence::Missing),
            (c, Presence::Missing),
            (d, Presence::Found),
        ]
    );
    // One of them returns before the user agrees to forget them, and nobody can look for the other
    // one.
    fixture("tone.flac", &dir.path().join("c.flac"));
    run_refresh(&mut store);
    let away = Update::Presence(b, Presence::Unreachable);
    store.apply(&[away]).unwrap();
    assert_eq!(store.forget(&[b, c, d]).unwrap(), [b]);
    let left = store.entries().unwrap();
    assert_eq!(
        left.iter().map(|entry| entry.id).collect::<Vec<_>>(),
        [c, d]
    );
    assert_eq!(left[0].values(Field::Genre, &Custom::default()), ["Mine"]);
}

/// Other settings can show a value that was not read before. No other program has put it there, so
/// that the one in the library still counts.
#[test]
fn kept_values_stay_when_the_definitions_change() {
    let dir = tempdir().unwrap();
    let names = ["a.flac", "b.flac"];
    let title = |text: &str| Fields::from([(Field::Title, vec![text.to_owned()])]);
    let (mut store, entries) = indexed(dir.path(), &names);
    for name in names {
        let path = dir.path().join(name);
        tags::write(&path, &title("Old"), &Custom::default()).unwrap();
    }
    run_refresh(&mut store);
    let usual = store.custom_tags().unwrap();
    let mut ignored = usual.clone();
    let mut rules = ignored.rules().clone();
    rules.choose(Format::Flac, Location::Vorbis, Use::Ignore);
    ignored.set_rules(rules);
    store.set_custom_tags(&usual, &ignored).unwrap();
    let [a, b] = [0, 1].map(|index| entries[index].id);
    keep(&mut store, a, Field::Title, "Mine", "");
    // Another program has changed this one, so that the file counts.
    keep(&mut store, b, Field::Genre, "Mine", "Other");

    let shown = |store: &Store, custom: &Custom| {
        let entries = store.entries().unwrap();
        let shown = entries.iter().map(|entry| {
            let values = |field| entry.values(field, custom).join("; ");
            (values(Field::Title), values(Field::Genre))
        });
        shown.collect::<Vec<_>>()
    };
    let row = |title: &str, genre: &str| (title.to_owned(), genre.to_owned());
    assert_eq!(shown(&store, &ignored), [row("Mine", ""), row("", "Mine")]);
    store.set_custom_tags(&ignored, &usual).unwrap();
    assert_eq!(shown(&store, &usual), [row("Mine", ""), row("Old", "Mine")]);
    let kept = store.kept(&[a]).unwrap().remove(0).1;
    let path = dir.path().join("a.flac");
    let data = tags::read(&path, &usual).unwrap();
    let plan = tags::plan(&data, &Fields::new(), Some(&kept)).unwrap();
    assert_eq!(plan.library, KeptChanges::from([(Field::Title, None)]));
    assert_eq!(
        plan.tags()
            .unwrap()
            .get(Location::Vorbis)
            .unwrap()
            .1
            .get("TITLE"),
        ["Mine"]
    );
}

#[test]
fn choices_and_library_values_follow_converted_fields_on_upgrade() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let file = store.insert_files(root.id, &["song.opus".into()]).unwrap()[0];
    let track = Field::ReplayGainTrackGain;
    let album = Field::ReplayGainAlbumGain;
    let mut content = readable(Fields::from([(track, vec!["1.00 dB".into()])]));
    if let Some(info) = content.info_mut() {
        info.tags = with(&info.tags, "R128_ALBUM_GAIN", "256");
        info.tags = with(&info.tags, "RELEASE_TYPE", "13");
        info.tags = with(&info.tags, "RELEASE_TYPE", "2");
    }
    store
        .apply(&[Update::Read {
            id: file,
            stamp: STAMP,
            content: &content,
        }])
        .unwrap();
    drop(store);
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 5);
    conn.execute_batch(
        "INSERT INTO tag_fields VALUES ('r128-track-gain',0,'vorbis','R128_TRACK_GAIN','update');
    INSERT INTO tag_order VALUES (1,'r128-track-gain');
    INSERT INTO tag_fields VALUES ('artist-names',0,'vorbis','H2_MULTIPLE_ARTISTS','ignore');
    INSERT INTO tag_fields VALUES ('release-type',0,'id3','TXXX:ReleaseType','write');
    INSERT INTO tag_fields VALUES ('release-type',1,'vorbis','RELEASE_TYPE','ignore');
    INSERT INTO kept VALUES
    (1,'medium',0,0,'CD'), (1,'release-type',0,0,'single'),
    (1,'r128-track-gain',0,0,'-1536'), (1,'replay-gain-track-gain',0,0,'2.00 dB'),
    (1,'replay-gain-track-gain',1,0,'1.00 dB'), (1,'r128-album-gain',1,0,'256');",
    )
    .unwrap();
    drop(conn);
    for _ in 0..2 {
        let store = Store::open(&db).unwrap();
        let custom = store.custom_tags().unwrap();
        let entries = store.entries().unwrap();
        let entry = &entries[0];
        assert_eq!(entry.values(track, &custom), ["2.00 dB", "-1.00 dB"]);
        assert_eq!(entry.values(album, &custom), [""; 0]);
        assert_eq!(entry.values(Field::Medium, &custom), ["CD"]);
        assert_eq!(entry.values(Field::ReleaseType, &custom), ["single"]);
        assert!(
            custom
                .keys(Field::ReleaseType)
                .any(|key| key.name == "TXXX:ReleaseType" && key.usage == Use::Read)
        );
        assert!(
            custom
                .keys(Field::ArtistSplit)
                .any(|key| key.name == "H2_MULTIPLE_ARTISTS"
                    && key.location == Location::Vorbis
                    && key.usage == Use::Ignore)
        );
        // The list was empty.
        let names = || custom.keys(Field::ArtistNames);
        let usual = Custom::default().keys(Field::ArtistNames).count();
        assert_eq!(names().count(), usual);
        assert!(names().all(|key| key.default || key.usage == Use::Ignore));
        assert!(names().all(|key| key.default == key.location.defaults_for_old_lists()));
        assert!(
            custom
                .keys(track)
                .any(|key| key.name == "R128_TRACK_GAIN" && key.usage == Use::Update)
        );
    }
}

/// The number of Helium in `RELEASE_TYPE` is for three tags. The list of one could lack the field.
#[test]
fn a_value_of_the_library_stays_where_an_earlier_list_lacked_the_shared_field() {
    use Field::{Medium, ReleaseType};
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let names = ["a live album.flac".into(), "from the web.flac".into()];
    let files = store.insert_files(root.id, &names).unwrap();
    for (id, number) in files.into_iter().zip(["7", "13"]) {
        let mut content = readable(Fields::new());
        if let Some(info) = content.info_mut() {
            info.tags = with(&info.tags, "RELEASE_TYPE", number);
        }
        let stamp = STAMP;
        let content = &content;
        store.apply(&[Update::Read { id, stamp, content }]).unwrap();
    }
    drop(store);
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 7);
    let old = "INSERT INTO tag_fields VALUES ('release-type',0,'id3','TXXX:RELEASETYPE','update');
        INSERT INTO kept VALUES (1,'release-type',0,0,'studio');";
    conn.execute_batch(old).unwrap();
    drop(conn);
    for _ in 0..2 {
        let store = Store::open(&db).unwrap();
        let custom = store.custom_tags().unwrap();
        let entries = store.entries().unwrap();
        assert_eq!(entries[0].values(ReleaseType, &custom), ["studio"]);
        assert_eq!(entries[1].values(ReleaseType, &custom), [""; 0]);
        assert_eq!(entries[1].values(Medium, &custom), ["Digital Media"]);
        let info = entries[0].content.info().unwrap();
        assert_eq!(info.in_file(&custom).values(ReleaseType), [""; 0]);
    }
}

fn upgraded_choices(sql: &str) -> Custom {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    drop(Store::open(&db).unwrap());
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 5);
    conn.execute_batch(sql).unwrap();
    drop(conn);
    Store::open(&db).unwrap().custom_tags().unwrap()
}

#[test]
fn upgrade_extends_chosen_lists_with_new_fields() {
    use Field::{ArtistSplit, Medium, ReleaseStatus, ReplayGainAlbumGain, ReplayGainTrackGain};
    let custom = upgraded_choices(
        "INSERT INTO tag_fields VALUES
        ('replay-gain-track-gain',0,'vorbis','REPLAYGAIN_TRACK_GAIN','ignore'),
        ('replay-gain-album-gain',0,'vorbis','REPLAYGAIN_ALBUM_GAIN','read'),
        ('artist-split',0,'vorbis','MO_ARTIST','update'),
        ('release-type',0,'vorbis','RELEASE_TYPE','take'),
        ('release-status',0,'vorbis','RELEASESTATUS','update'),
        ('medium',0,'vorbis','MEDIA','update'),
        ('title',0,'id3','TXXX:H2_MULTIPLE_ARTISTS','ignore');",
    );
    for (field, name, usage) in [
        (ReplayGainTrackGain, "REPLAYGAIN_TRACK_GAIN", Use::Ignore),
        (ReplayGainTrackGain, "R128_TRACK_GAIN", Use::Update),
        (ReplayGainAlbumGain, "R128_ALBUM_GAIN", Use::Update),
        (ArtistSplit, "MO_ARTIST", Use::Update),
        (ArtistSplit, "H2_MULTIPLE_ARTISTS", Use::Read),
        (Medium, "RELEASE_TYPE", Use::Take),
        (ReleaseStatus, "RELEASE_TYPE", Use::Take),
    ] {
        let mut keys = custom
            .keys(field)
            .filter(|key| key.location == Location::Vorbis && key.name == name);
        assert_eq!(
            keys.next().map(|key| key.usage),
            Some(usage),
            "{field:?} {name}"
        );
        assert!(keys.next().is_none());
    }
    assert!(
        custom
            .keys(ArtistSplit)
            .all(|key| key.name != "TXXX:H2_MULTIPLE_ARTISTS")
    );
    assert!(
        custom
            .keys(Field::Title)
            .any(|key| key.name == "TXXX:H2_MULTIPLE_ARTISTS")
    );
}

#[test]
fn upgrade_replaces_the_old_release_number_default_in_chosen_lists() {
    let custom = upgraded_choices(
        "INSERT INTO tag_fields VALUES
        ('release-type',0,'vorbis','RELEASETYPE','update'),
        ('release-type',1,'vorbis','RELEASE_TYPE','ignore'),
        ('release-type',2,'id3','TXXX:ReleaseType','remove');",
    );
    for field in [Field::ReleaseType, Field::ReleaseStatus, Field::Medium] {
        let usage = |location, name| {
            let mut keys = custom.keys(field);
            keys.find(|key| key.location == location && key.name == name)
                .map(|key| key.usage)
        };
        let number = usage(Location::Vorbis, "RELEASE_TYPE");
        assert_eq!(number, Some(Use::Read), "{field:?}");
        assert_eq!(usage(Location::Id3, "TXXX:ReleaseType"), Some(Use::Remove));
    }
}

#[test]
fn cleanup_after_upgrade_keeps_the_newly_mapped_items() {
    let mut custom = upgraded_choices(
        "INSERT INTO tag_fields VALUES
        ('replay-gain-track-gain',0,'vorbis','REPLAYGAIN_TRACK_GAIN','ignore'),
        ('artist-split',0,'vorbis','MO_ARTIST','write'),
        ('release-type',0,'vorbis','RELEASE_TYPE','ignore'),
        ('medium',0,'vorbis','MEDIA','write');",
    );
    let mut rules = custom.rules().clone();
    rules.remove_unmapped = true;
    custom.set_rules(rules);
    let dir = tempdir().unwrap();
    let path = dir.path().join("song.flac");
    fixture("tone.flac", &path);
    let mut data = tags::read(&path, &Custom::default()).unwrap();
    let items = [
        ("ARTIST", "A & B"),
        ("H2_MULTIPLE_ARTISTS", "|A|&|B|"),
        ("RELEASE_TYPE", "13"),
        ("R128_TRACK_GAIN", "256"),
    ];
    data.tags = [(TagKind::Vorbis, items.into_iter().collect())]
        .into_iter()
        .collect();
    data.set_custom(&custom);
    let plan = tags::plan(&data, &Fields::new(), None).unwrap();
    let (_, after) = plan.tags().unwrap().get(Location::Vorbis).unwrap();
    for (name, value) in items {
        assert_eq!(after.get(name), [value], "{name}");
    }
    assert_eq!(after.get("MO_ARTIST"), ["␟A␟ & ␟B␟"]);
    assert_eq!(after.get("MEDIA"), ["Digital Media"]);
}

#[test]
fn upgrade_rereads_once_and_preserves_choices_for_whole_frames() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let path = music.join("song.mp3");
    fixture("tone.mp3", &path);
    let audio = fs::read(&path).unwrap();
    let tag = b"ID3\x04\0\0\0\0\0\x0ePCNT\0\0\0\x04\0\0\0\0\0\x08";
    fs::write(&path, [tag.as_slice(), &audio[20..]].concat()).unwrap();
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    run_refresh(&mut store);
    let id = store.entries().unwrap()[0].id;
    keep(&mut store, id, Field::PlayCount, "47", "");
    drop(store);
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 5);
    conn.execute_batch(
        "UPDATE items SET value = '(data)' WHERE key = 'PCNT';
    INSERT INTO tag_fields VALUES
    ('private-frames',0,'id3','PRIV','remove'),
    ('unique-file-ids',0,'id3','UFID','remove'),
    ('rating',0,'id3','POPM','ignore'),
    ('relative-volume',0,'id3','RVA2','remove');",
    )
    .unwrap();
    drop(conn);
    let mut store = Store::open(&db).unwrap();
    let custom = store.custom_tags().unwrap();
    for (field, key, usage) in [
        (Field::PrivateFrames, "PRIV", Use::Remove),
        (Field::UniqueFileIds, "UFID", Use::Remove),
        (Field::Rating, "POPM", Use::Ignore),
        (Field::RelativeVolume, "RVA2", Use::Remove),
        (Field::RelativeVolume, "RVA2:track", Use::Remove),
        (
            Field::MbRecordingId,
            "UFID:http://musicbrainz.org",
            Use::Remove,
        ),
    ] {
        assert_eq!(
            custom.keys(field).find(|k| k.name == key).map(|k| k.usage),
            Some(usage),
            "{key}"
        );
    }
    assert_listing(&run_refresh(&mut store), root.id, 1);
    assert_listing(&run_refresh(&mut store), root.id, 0);
    let entries = store.entries().unwrap();
    assert_eq!(entries[0].id, id);
    assert_eq!(
        entries[0]
            .content
            .info()
            .unwrap()
            .in_file(&custom)
            .values(Field::PlayCount),
        ["8"]
    );
    assert_eq!(entries[0].values(Field::PlayCount, &custom), ["47"]);
}

#[test]
fn repeated_links_are_read_once_more_without_taking_over_custom_tags() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let path = music.join("links.mp3");
    fixture("tone.mp3", &path);
    fixture("tone.mp3", &music.join("other.mp3"));
    let urls = ["https://example.org/a", "https://example.org/b"];
    let links = urls.map(str::to_owned).to_vec();
    let edits = Fields::from([
        (Field::PurchaseInfo, links.clone()),
        (Field::Website, links.clone()),
        (Field::LabelWebsite, vec!["https://example.org".into()]),
        (Field::ReleaseSeries, vec!["Blue hills".into()]),
    ]);
    tags::write(&path, &edits, &Custom::default()).unwrap();
    // The old index already has this link, even though no tag showed it then.
    let mut mapping = Custom::default();
    mapping.choose(
        Field::License,
        Some(vec![NativeKey::new(Location::Id3, "WCOP")]),
    );
    let license = Fields::from([(Field::License, vec![urls[0].to_owned()])]);
    tags::write(&music.join("other.mp3"), &license, &mapping).unwrap();
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, &music).unwrap();
    assert_listing(&run_refresh(&mut store), root.id, 2);
    drop(store);

    // The old reader saw the last URL only. The user had already named two of the fields.
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 18);
    conn.execute_batch(
        "DELETE FROM items WHERE key IN ('WCOM','WOAR') AND value = 'https://example.org/a';
         INSERT INTO custom_tags (id, name) VALUES (1, 'Purchase information'), (2, 'Label website');
         INSERT INTO tag_fields VALUES ('custom-1', 0, 'id3', 'WCOM', 'write');
         INSERT INTO tag_fields VALUES ('custom-2', 0, 'id3', 'WPUB', 'write');
         INSERT INTO kept (file, field, in_file, position, value)
             SELECT file, 'custom-1', 1, 0, value FROM items WHERE key = 'WCOM';
         INSERT INTO kept (file, field, in_file, position, value)
             SELECT file, 'custom-1', 0, 0, 'My link' FROM items WHERE key = 'WCOM';",
    ).unwrap();
    drop(conn);
    let mut store = Store::open(&db).unwrap();
    let custom = store.custom_tags().unwrap();
    let purchase = Field::Custom(CustomId(1));
    let label = Field::Custom(CustomId(2));
    assert_eq!(custom.english_name(purchase), "Purchase information");
    assert_eq!(
        custom.display_name(purchase),
        "Purchase information (custom tag)"
    );
    let before = store.entries().unwrap();
    assert_eq!(before[0].values(purchase, &custom), ["My link"]);
    assert_eq!(before[1].values(Field::License, &custom), [urls[0]]);
    assert_eq!(
        before[0].values(Field::ReleaseSeries, &custom),
        ["Blue hills"]
    );
    assert_listing(&run_refresh(&mut store), root.id, 1);
    assert_listing(&run_refresh(&mut store), root.id, 0);
    let entry = &store.entries().unwrap()[0];
    let file = entry.content.info().unwrap().in_file(&custom);
    assert_eq!(file.values(purchase), urls);
    assert_eq!(file.values(Field::Website), urls);
    assert_eq!(file.values(label), ["https://example.org"]);
    assert_eq!(file.values(Field::PurchaseInfo), [] as [&str; 0]);
    assert_eq!(file.values(Field::LabelWebsite), [] as [&str; 0]);
    assert_eq!(entry.values(purchase, &custom), ["My link"]);
}

/// What the library kept for the date of a file counts for the release date, unless the file has
/// another one or the library had one for the release date too. It also counts for a file that has
/// lost its date since.
#[test]
fn library_dates_move_to_the_release_date_on_upgrade() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let names = ["a", "b", "c", "d", "e", "f", "g"].map(|name| format!("{name}.mp3").into());
    let files = store.insert_files(root.id, &names).unwrap();
    let items = [
        &[("TDRC", "2004")][..],
        &[("TDRC", "2004"), ("TDRL", "1997")],
        &[("TDRC", "2004"), ("TDRL", "2004")],
        &[],
        &[("TDRC", "2005")],
        &[],
        &[("TDRC", "2004/06")],
    ];
    for (&id, items) in files.iter().zip(items) {
        let mut content = readable(Fields::new());
        if let Some(info) = content.info_mut() {
            info.format = Format::Mp3;
            let items = items.iter().copied().collect();
            info.tags = Tags::from_iter([(TagKind::Id3v23, items)]);
        }
        let read = Update::Read {
            id,
            stamp: STAMP,
            content: &content,
        };
        store.apply(&[read]).unwrap();
    }
    drop(store);
    let conn = Connection::open(&db).unwrap();
    let [plain, other, both, part, newer, removed, slash] =
        [0, 1, 2, 3, 4, 5, 6].map(|index| files[index].0);
    go_back(&conn, 6);
    conn.execute_batch(&format!(
        "INSERT INTO kept VALUES
         ({plain},'date',0,0,'2004-06'), ({plain},'date',1,0,'2004'),
         ({other},'date',0,0,'2004-06'), ({other},'date',1,0,'2004'),
         ({both},'date',0,0,'2004-06'), ({both},'date',1,0,'2004'),
         ({both},'release-date',0,0,'2004-07'), ({both},'release-date',1,0,'2004'),
         ({part},'date',0,0,'XXXX-05'),
         ({newer},'date',0,0,'2004-06'), ({newer},'date',1,0,'2004'),
         ({removed},'date',0,0,'2004-06'), ({removed},'date',1,0,'2004'),
         ({slash},'date',0,0,'2004-06-05'), ({slash},'date',1,0,'2004/06');"
    ))
    .unwrap();
    for _ in 0..2 {
        let store = Store::open(&db).unwrap();
        let custom = store.custom_tags().unwrap();
        let entries = store.entries().unwrap();
        let dates = entries
            .iter()
            .map(|entry| entry.values(Field::ReleaseDate, &custom).concat());
        assert_eq!(
            dates.collect::<Vec<_>>(),
            [
                "2004-06",
                "1997",
                "2004-07",
                "XXXX-05",
                "2005",
                "2004-06",
                "2004-06-05"
            ]
        );
        assert_eq!(store.kept_count(Field::ReleaseDate).unwrap(), 5);
        let left = "SELECT COUNT(*) FROM kept WHERE field = 'date'";
        assert_eq!(conn.query_row(left, [], |row| row.get(0)), Ok(0_i64));
    }
}

/// The library had ratings as their text on any scale. They are stars now, and what the file has
/// does not look like a change. One that another program has replaced meanwhile does not come back.
#[test]
fn library_ratings_become_stars_on_upgrade() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let names = ["a", "b", "c", "d", "e", "f", "g"].map(|name| format!("{name}.mp3").into());
    let files = store.insert_files(root.id, &names).unwrap();
    let in_files = [
        (None, None),
        (Some("0.4"), None),
        (Some("0.4"), None),
        (None, None),
        (Some("0.8"), None),
        (Some("0.4"), Some("80")),
        (None, None),
    ];
    for (&id, (id3, ape)) in files.iter().zip(in_files) {
        let mut content = readable(Fields::new());
        if let Some(info) = content.info_mut() {
            info.format = Format::Mp3;
            let id3 = id3.map(|rating| ("TXXX:FMPS_Rating", rating));
            let ape = ape.map(|rating| ("Rating", rating));
            info.tags = Tags::from_iter([
                (TagKind::Id3v23, id3.into_iter().collect()),
                (TagKind::Ape, ape.into_iter().collect()),
            ]);
        }
        let read = Update::Read {
            id,
            stamp: STAMP,
            content: &content,
        };
        store.apply(&[read]).unwrap();
    }
    drop(store);
    let conn = Connection::open(&db).unwrap();
    let [none, percent, cleared, text, replaced, both, removed] =
        [0, 1, 2, 3, 4, 5, 6].map(|index| files[index].0);
    go_back(&conn, 6);
    conn.execute_batch(&format!(
        "INSERT INTO kept VALUES
         ({none},'rating',0,0,'4'),
         ({percent},'rating',0,0,'70'), ({percent},'rating',1,0,'0.4'),
         ({cleared},'rating',1,0,'0.4'),
         ({text},'rating',0,0,'good'),
         ({replaced},'rating',0,0,'3'), ({replaced},'rating',1,0,'0.4'),
         ({both},'rating',0,0,'70'), ({both},'rating',1,0,'0.4'),
         ({removed},'rating',0,0,'70'), ({removed},'rating',1,0,'0.4');"
    ))
    .unwrap();
    for _ in 0..2 {
        let store = Store::open(&db).unwrap();
        let custom = store.custom_tags().unwrap();
        let entries = store.entries().unwrap();
        let ratings = entries
            .iter()
            .map(|entry| entry.values(Field::Rating, &custom).concat());
        assert_eq!(
            ratings.collect::<Vec<_>>(),
            ["4", "3.5", "", "good", "4", "3.5", "3.5"]
        );
    }
    // Earlier builds did not read every date in an ID3 tag.
    let up_to_date = "SELECT count(*) FROM files WHERE NOT outdated";
    assert_eq!(conn.query_row(up_to_date, [], |row| row.get(0)), Ok(0));
}

#[test]
fn only_matroska_and_webm_files_need_another_scan_for_attached_pictures() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let paths = ["a.mka", "b.mkv", "c.webm", "d.webm", "e.mp4"].map(PathBuf::from);
    let ids = store.insert_files(root.id, &paths).unwrap();
    let formats = [
        Format::MatroskaAudio,
        Format::Video(Container::Matroska),
        Format::Video(Container::WebM),
        Format::MatroskaAudio,
        Format::Video(Container::Mp4),
    ];
    let refresh = |store: &mut Store| {
        for (&id, format) in ids.iter().zip(formats) {
            let mut content = readable(Fields::new());
            content.info_mut().unwrap().format = format;
            store
                .apply(&[Update::Read {
                    id,
                    stamp: STAMP,
                    content: &content,
                }])
                .unwrap();
        }
    };
    refresh(&mut store);
    keep(&mut store, ids[0], Field::Title, "My song", "");
    drop(store);
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 19);
    let outdated = || {
        let mut files = conn
            .prepare("SELECT id FROM files WHERE outdated ORDER BY id")
            .unwrap();
        let rows = files.query_map([], |row| Ok(FileId(row.get(0)?))).unwrap();
        rows.collect::<rusqlite::Result<Vec<_>>>().unwrap()
    };
    let mut store = Store::open(&db).unwrap();
    assert_eq!(outdated(), ids[..4]);
    refresh(&mut store);
    drop(store);
    let store = Store::open(&db).unwrap();
    assert_eq!(outdated(), []);
    let custom = store.custom_tags().unwrap();
    let entries = store.entries().unwrap();
    let song = entries.iter().find(|entry| entry.id == ids[0]).unwrap();
    assert_eq!(song.values(Field::Title, &custom).concat(), "My song");
}

/// The first refresh that knows the tags of Matroska and Windows Media files reads them again.
/// What it finds does not replace what the user entered meanwhile.
#[test]
fn files_whose_tags_were_not_known_are_read_again() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut store = Store::open(&db).unwrap();
    let root = store.add_root(MY_LIBRARY, dir.path()).unwrap();
    let paths = [
        "a.mkv", "b.webm", "c.wmv", "d.mp4", "e.flac", "f.mov", "g.avi",
    ]
    .map(PathBuf::from);
    let files = store.insert_files(root.id, &paths).unwrap();
    let formats = [
        Format::Video(Container::Matroska),
        Format::Video(Container::WebM),
        Format::Video(Container::Asf),
        Format::Video(Container::Mp4),
        Format::Flac,
        Format::Video(Container::QuickTime),
        Format::Video(Container::Avi),
    ];
    for (&id, format) in files.iter().zip(formats) {
        let mut content = readable(Fields::new());
        if let Some(info) = content.info_mut() {
            info.format = format;
        }
        let read = Update::Read {
            id,
            stamp: STAMP,
            content: &content,
        };
        store.apply(&[read]).unwrap();
    }
    keep(&mut store, files[0], Field::Title, "Entered", "");
    keep(&mut store, files[2], Field::Title, "My video", "");
    drop(store);
    let conn = Connection::open(&db).unwrap();
    go_back(&conn, 10);
    let mut store = Store::open(&db).unwrap();
    let outdated = || {
        let paths = "SELECT CAST(path AS TEXT) FROM files WHERE outdated ORDER BY path";
        let mut paths = conn.prepare(paths).unwrap();
        let paths = paths.query_map([], |row| row.get::<_, String>(0)).unwrap();
        paths.collect::<rusqlite::Result<Vec<_>>>().unwrap()
    };
    assert_eq!(outdated(), ["a.mkv", "b.webm", "c.wmv", "f.mov", "g.avi"]);

    for (&id, format) in files.iter().zip(&formats[..3]) {
        let mut content = readable(Fields::new());
        if let Some(info) = content.info_mut() {
            info.format = *format;
            let (kind, items) = if *format == Format::Video(Container::Asf) {
                (
                    TagKind::Asf,
                    [("Title", "In the file"), ("Author", "Somebody")],
                )
            } else {
                (
                    TagKind::MatroskaVideo,
                    [("INFO:TITLE", "In the file"), ("50:ARTIST", "Somebody")],
                )
            };
            info.tags = [(kind, items.into_iter().collect())].into_iter().collect();
        }
        let read = Update::Read {
            id,
            stamp: STAMP,
            content: &content,
        };
        store.apply(&[read]).unwrap();
    }
    assert_eq!(outdated(), ["f.mov", "g.avi"]);
    let custom = store.custom_tags().unwrap();
    let entries = store.entries().unwrap();
    let shown = entries[..3].iter().map(|entry| {
        let fields = [Field::Title, Field::Artist];
        fields.map(|field| entry.values(field, &custom).concat())
    });
    let expected = [
        ["Entered", "Somebody"],
        ["In the file", "Somebody"],
        ["My video", "Somebody"],
    ];
    assert_eq!(shown.collect::<Vec<_>>(), expected);
}

#[test]
fn the_first_library_can_go_without_a_name() {
    let dir = tempdir().unwrap();
    let (mut store, _) = indexed(dir.path(), &[]);
    let first = store.libraries().unwrap()[0].id;
    let name = |store: &Store| store.libraries().unwrap()[0].name.clone();
    let mut unnamed = translation::everywhere("My Library");
    if Language::named("sv").is_some() {
        assert!(unnamed.contains(&"Mitt bibliotek".to_owned()));
    }
    unnamed.extend([String::new(), "  ".to_owned()]);
    for empty in unnamed {
        store.name_library(Some(first), " my library ").unwrap();
        assert_eq!(name(&store), "my library", "a name of the user stays");
        let renamed = store.name_library(Some(first), &empty).unwrap();
        assert_eq!((renamed.id, &*renamed.name), (first, "My Library"));
        assert_eq!(name(&store), "My Library");
    }

    // Another library can have that name while the first one does not go by it.
    store.name_library(Some(first), "Music").unwrap();
    let second = store.name_library(None, "My Library").unwrap().id;
    assert!(matches!(
        store.name_library(Some(first), ""),
        Err(Error::InvalidName)
    ));
    assert!(matches!(
        store.name_library(Some(second), ""),
        Err(Error::InvalidName)
    ));
}

#[test]
fn moving_an_offline_folder_keeps_its_files_and_only_confirmed_losses_are_allowed() {
    let dir = tempdir().unwrap();
    let (mut store, entries) = indexed(dir.path(), &["a.flac", "b.flac"]);
    let root = entries[0].root;
    let [a, b] = [entries[0].id, entries[1].id];
    keep(&mut store, a, Field::AlbumArtist, "Only here", "");
    fs::remove_file(dir.path().join("a.flac")).unwrap();
    for name in [" ", " my LIBRARY "] {
        assert!(matches!(
            store.name_library(None, name),
            Err(Error::InvalidName)
        ));
    }
    let id = store.name_library(None, " Books ").unwrap().id;
    assert_eq!(store.libraries().unwrap()[1].name, "Books");
    assert!(store.name_library(Some(id), "My Library").is_err());
    let renamed = store.name_library(Some(id), "Spoken").unwrap();
    assert_eq!(renamed.id, id);
    store.move_root(root, id).unwrap();
    assert_eq!(store.roots().unwrap()[0].library, id);
    assert_eq!(store.kept_in(root).unwrap(), [a]);
    assert_eq!(store.entries().unwrap()[0].id, a);
    let empty = std::collections::HashSet::new();
    assert!(matches!(
        store.remove_library(id, &empty, &[a]),
        Err(Error::FoldersChanged)
    ));
    let roots = std::collections::HashSet::from([root]);
    keep(&mut store, b, Field::Title, "Later", "");
    assert!(!store.remove_library(id, &roots, &[a]).unwrap());
    assert_eq!(store.kept_in(root).unwrap(), [a, b]);
    assert!(store.remove_library(id, &roots, &[a, b]).unwrap());
    assert!(dir.path().join("b.flac").is_file());
    assert!(matches!(
        store.remove_library(MY_LIBRARY, &empty, NONE),
        Err(Error::FirstLibrary)
    ));
}

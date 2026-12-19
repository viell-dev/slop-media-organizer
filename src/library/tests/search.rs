//! Searching files by words.

use super::*;

const ROOT: RootId = RootId(1);

fn roots() -> Vec<Root> {
    vec![Root {
        id: ROOT,
        library: MY_LIBRARY,
        path: "/data/Samling".into(),
    }]
}

fn file(id: i64, path: &str, fields: &[(Field, &str)]) -> Rc<Entry> {
    let values = fields
        .iter()
        .map(|(field, value)| (*field, vec![(*value).to_owned()]));
    Rc::new(Entry {
        id: FileId(id),
        root: ROOT,
        path: path.into(),
        stamp: None,
        content: readable(values.collect()),
        kept: Kept::default(),
        presence: Presence::Found,
    })
}

/// The file name, the folder and the standard fields.
fn everything() -> Targets {
    Targets {
        file_name: true,
        folder: true,
        fields: Field::ALL.into(),
    }
}

/// Whether a search for `text` in `targets` finds `entry`.
fn finds_in(targets: &Targets, text: &str, entry: &Rc<Entry>) -> bool {
    let (query, roots) = (Query::new(text), roots());
    let mut texts = Texts::default();
    texts.filter(&query, targets, &roots, &Custom::default())(entry)
}

/// Whether a search for `text` everywhere finds `entry`.
fn finds(text: &str, entry: &Rc<Entry>) -> bool {
    finds_in(&everything(), text, entry)
}

#[test]
fn every_word_is_found_anywhere_in_names_folders_and_fields() {
    let entry = file(
        1,
        "Live/01 Opening.flac",
        &[
            (Field::Title, "Night Train"),
            (Field::Artist, "Nina"),
            (Field::Label, "Blue Horn"),
        ],
    );
    for text in [
        "",
        "  ",
        "night",
        "TRAIN nina",
        "ight rai",
        "live",
        "samling",
        "opening.flac",
        "horn 01",
    ] {
        assert!(finds(text, &entry), "{text:?}");
    }
    for text in ["night bus", "/data", "opening night trainee", "nina999"] {
        assert!(!finds(text, &entry), "{text:?}");
    }
    // Files without known tags are found by their names.
    let unread = Rc::new(Entry {
        content: Content::Unread,
        ..Entry::clone(&entry)
    });
    assert!(finds("opening", &unread));
    assert!(!finds("nina", &unread));
}

#[test]
fn a_search_looks_only_at_its_targets() {
    let entry = file(
        1,
        "Live/01 Opening.flac",
        &[
            (Field::Title, "Night Train"),
            (Field::Artist, "Nina"),
            (Field::Genre, "Jazz"),
        ],
    );
    let fields = |fields: &[Field]| Targets {
        fields: fields.iter().copied().collect(),
        ..Targets::default()
    };
    let file_name = Targets {
        file_name: true,
        ..Targets::default()
    };
    let folder = Targets {
        folder: true,
        ..Targets::default()
    };
    for (targets, found, not_found) in [
        (file_name, "opening 01", "live"),
        (folder, "samling live", "opening"),
        (fields(&[Field::Title, Field::Artist]), "train nina", "jazz"),
        (fields(&[Field::Genre]), "jazz", "nina"),
        (Targets::default(), "", "jazz"),
    ] {
        assert!(
            finds_in(&targets, found, &entry),
            "{found:?} in {targets:?}"
        );
        assert!(
            !finds_in(&targets, not_found, &entry),
            "{not_found:?} in {targets:?}"
        );
    }
}

#[test]
fn case_accents_and_typography_make_no_difference() {
    for (text, value) in [
        ("bjork", "Björk"),
        ("björk", "Bjork"),
        ("BJO\u{308}RK", "björk"),
        ("royksopp", "Röyksopp"),
        ("royksopp", "Røyksopp"),
        ("sinead", "SINÉAD"),
        ("aether", "Æther"),
        ("strasse", "Straße"),
        ("don't", "Don’t"),
        ("\"heroes\"", "“Heroes”"),
        ("a-b", "A\u{2013}B"),
        ("abc 12", "ＡＢＣ １２"),
        ("έλα", "ΕΛΑ"),
        ("ΛΟΓΟΣ", "λόγος"),
        ("ёлка", "Елка"),
    ] {
        assert!(
            finds(text, &file(1, "x", &[(Field::Title, value)])),
            "{text} in {value}"
        );
    }
    // Voicing marks make other words in Japanese.
    let kana = file(1, "x", &[(Field::Title, "かき")]);
    assert!(finds("かき", &kana));
    assert!(!finds("がき", &kana));
}

#[test]
fn texts_follow_replaced_entries_targets_and_custom_tags() {
    let roots = roots();
    let query = Query::new("needle");
    let mut texts = Texts::default();
    let none = Custom::default();
    let targets = everything();
    let before = file(1, "a", &[(Field::Title, "hay")]);
    let after = file(1, "a", &[(Field::Title, "Needle")]);
    assert!(!texts.filter(&query, &targets, &roots, &none)(&before));
    assert!(texts.filter(&query, &targets, &roots, &none)(&after));
    let file_name = Targets {
        file_name: true,
        ..Targets::default()
    };
    assert!(!texts.filter(&query, &file_name, &roots, &none)(&after));
    assert!(!texts.filter(&query, &targets, &roots, &none)(&before));

    // A value under a key that only a custom tag shows.
    let Content::Readable(mut info) = before.content.clone() else {
        unreachable!("the file has tags");
    };
    info.items = info.items.with("MYTAG", "Needle");
    let entry = Rc::new(Entry {
        content: Content::Readable(info),
        ..Entry::clone(&before)
    });
    assert!(!texts.filter(&query, &targets, &roots, &none)(&entry));
    let dir = tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("library.sqlite3")).unwrap();
    super::definitions::define(&mut store, "MyTag");
    let custom = store.custom_tags().unwrap();
    assert!(
        !texts.filter(&query, &targets, &roots, &custom)(&entry),
        "a custom tag is a target of its own"
    );
    let tag = Field::Custom(custom.at(0).unwrap().id);
    let mut targets = targets;
    targets.fields.insert(tag);
    assert!(texts.filter(&query, &targets, &roots, &custom)(&entry));
    assert!(!texts.filter(&query, &targets, &roots, &none)(&entry));
}

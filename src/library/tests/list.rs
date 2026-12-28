//! Which files a list shows, also while they change.

use std::slice;

use super::*;
use crate::library::{Change, Files, ListState, Rules, Scope, Songs, SortOrder, Step, folders};

const LIMIT: usize = 3;

/// A file that is in the scope by the first letter of its name, and found by the second.
fn file(id: i64, name: &str) -> Rc<Entry> {
    Rc::new(Entry {
        id: FileId(id),
        root: RootId(1),
        path: name.into(),
        stamp: None,
        content: Content::Unread,
        kept: Kept::default(),
        presence: Presence::Found,
        within: None,
    })
}

fn rules() -> Rules<'static> {
    let letter = |entry: &Entry, place, letter| {
        let name = entry.path.to_str().unwrap();
        name.as_bytes()[place] == letter
    };
    Rules {
        in_scope: Box::new(move |entry| letter(entry, 0, b's')),
        found: Box::new(move |entry| letter(entry, 1, b'f')),
        songs: Box::leak(Box::default()),
        below: false,
        limit: LIMIT,
    }
}

fn files(entries: &[Rc<Entry>]) -> Files {
    let root = Root {
        id: RootId(1),
        library: MY_LIBRARY,
        path: "/music".into(),
    };
    Files::new(&[root], entries.iter().cloned(), Custom::default())
}

fn change(id: i64, old: &str, new: &str) -> Change {
    Change {
        old: file(id, old),
        new: file(id, new),
        old_songs: Vec::new(),
        new_songs: Vec::new(),
    }
}

/// The numbers of files in the scope and of those that are too many to show.
fn counts(list: &ListState) -> (usize, Option<usize>) {
    (list.in_scope, list.hidden)
}

#[test]
fn a_list_has_the_files_of_its_scope_that_are_found() {
    let entries = [file(1, "sf"), file(2, "s-"), file(3, "-f"), file(4, "sf")];
    let mut list = ListState::default();
    let shown = list.list(&entries, rules());
    assert_eq!(shown, [file(1, "sf"), file(4, "sf")]);
    assert_eq!(counts(&list), (3, None));
}

#[test]
fn files_enter_a_list_at_once_and_leave_it_with_the_next_one() {
    let entries = [file(1, "sf"), file(2, "--"), file(3, "s-")];
    let mut list = ListState::default();
    let shown = files(&list.list(&entries, rules()));
    assert_eq!(counts(&list), (2, None));

    let added = vec![file(4, "sf"), file(5, "s-"), file(6, "-f")];
    let changed = [change(1, "sf", "-f"), change(3, "s-", "sf")];
    let step = list.follow(&changed, added, rules(), &shown);
    assert_eq!(step, Step::Add(vec![file(4, "sf"), file(3, "sf")]));
    assert_eq!(
        counts(&list),
        (4, None),
        "the two there were, with the one that left, and two new ones"
    );

    // One that is not listed leaves the scope, and another enters it without being found.
    let changed = [change(5, "s-", "--"), change(2, "--", "s-")];
    let step = list.follow(&changed, Vec::new(), rules(), &shown);
    assert_eq!(step, Step::Add(Vec::new()));
    assert_eq!(counts(&list), (4, None));
}

#[test]
fn a_list_that_gets_too_long_is_made_again() {
    let entries = [file(1, "sf"), file(2, "sf"), file(3, "sf")];
    let mut list = ListState::default();
    let shown = files(&list.list(&entries, rules()));
    assert_eq!(shown.records(), 3);
    let step = list.follow(&[], vec![file(4, "sf")], rules(), &shown);
    assert_eq!(step, Step::Again);

    let entries: Vec<_> = entries.into_iter().chain([file(4, "sf")]).collect();
    assert_eq!(list.list(&entries, rules()), []);
    assert_eq!(counts(&list), (4, Some(4)));
    let empty = files(&[]);

    // It counts the files it would have, until they are few enough.
    let step = list.follow(
        &[change(1, "sf", "s-")],
        vec![file(5, "sf")],
        rules(),
        &empty,
    );
    assert_eq!(step, Step::StayEmpty);
    assert_eq!(counts(&list), (5, Some(4)));
    let step = list.follow(&[change(2, "sf", "--")], Vec::new(), rules(), &empty);
    assert_eq!(step, Step::Again);
    assert_eq!(counts(&list), (4, Some(3)));
}

#[test]
fn a_scope_is_counted_again_when_its_files_do_not_change() {
    let shown = files(&[file(1, "sf"), file(2, "sf")]);
    // The second has left the group, and the third has entered it.
    let entries = [file(1, "sf"), file(2, "-f"), file(3, "sf"), file(4, "s-")];
    let mut list = ListState::default();
    let step = list.recount(&entries, rules(), &shown);
    assert_eq!(step, Step::Add(vec![file(3, "sf")]));
    assert_eq!(counts(&list), (4, None));

    let more = entries.iter().cloned().chain([file(5, "sf")]);
    let step = list.recount(&more.collect::<Vec<_>>(), rules(), &shown);
    assert_eq!(step, Step::Again, "four do not fit");
    list.hidden = Some(4);
    assert_eq!(list.recount(&entries, rules(), &shown), Step::Again);
}

#[test]
fn discs_belong_to_the_folder_that_they_go_by() {
    let paths = [
        "VIDEO_TS/VIDEO_TS.IFO",
        "Live/Tour/BDMV/index.bdmv",
        "Live/Flat/VIDEO_TS.IFO",
        "Live/Song.flac",
        "Live/Camera/BDMV/STREAM/00001.MTS",
    ];
    let entries: Vec<_> = (1..).zip(paths).map(|(id, path)| file(id, path)).collect();
    let root = Root {
        id: RootId(1),
        library: MY_LIBRARY,
        path: "/music/Concert".into(),
    };
    let tree = folders(slice::from_ref(&root), entries.iter().map(Rc::as_ref));
    let mut names = Vec::new();
    let mut pending = tree;
    while let Some(folder) = pending.pop() {
        names.push(slashes(&folder.path));
        pending.extend(folder.children);
    }
    names.sort_unstable();
    let camera = ["Live/Camera", "Live/Camera/BDMV", "Live/Camera/BDMV/STREAM"];
    let expected = ["", "Live"].into_iter().chain(camera);
    assert_eq!(
        names,
        expected
            .chain(["Live/Flat", "Live/Tour"])
            .collect::<Vec<_>>()
    );

    let listed = |path: &str| -> Vec<i64> {
        let scope = Scope::Folder {
            root: RootId(1),
            path: path.into(),
            subfolders: false,
            unavailable: false,
        };
        let mut order = SortOrder::default();
        let holds = scope.filter(
            slice::from_ref(&root),
            &entries,
            &Songs::default(),
            &mut order,
        );
        let listed = entries.iter().filter(|entry| holds(entry));
        listed.map(|entry| entry.id.0).collect()
    };
    assert_eq!(listed(""), [1]);
    assert_eq!(listed("Live"), [4]);
    assert_eq!(listed("Live/Tour"), [2]);
    assert_eq!(listed("Live/Flat"), [3]);

    let files = Files::new(&[root], entries.iter().cloned(), Custom::default());
    let title = COLUMNS
        .iter()
        .position(|column| *column == Column::Tag(Field::Title));
    let title = FieldId(title.unwrap());
    let names = (0..5).map(|row| files.stand_in(RecordId(row), title).unwrap());
    let expected = ["Concert", "Tour", "Flat", "Song.flac", "00001.MTS"];
    assert_eq!(names.collect::<Vec<_>>(), expected);
}

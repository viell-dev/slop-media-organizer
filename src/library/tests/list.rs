//! Which files a list shows while they change.

use super::*;
use crate::library::{Change, Files, ListState, Rules, Step};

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

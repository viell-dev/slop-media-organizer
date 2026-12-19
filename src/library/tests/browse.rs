//! Browsing files by the values of their fields.

use super::*;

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
        presence: Presence::Found,
    })
}

#[test]
fn values_lead_to_the_files_that_have_them() {
    let root = |id, library, path: &str| Root {
        id,
        library,
        path: path.into(),
    };
    let roots = [
        root(ROOT, MY_LIBRARY, "/music"),
        root(ELSEWHERE, LibraryId(2), "/other"),
    ];
    let entry = |id, content| {
        let mut entry = Entry::clone(&file(id, ROOT, &[]));
        entry.content = content;
        Rc::new(entry)
    };
    let mut gone = Entry::clone(&file(
        4,
        ROOT,
        &[(Field::Artist, &["Band 9"]), (Field::Album, &["Last"])],
    ));
    gone.presence = Presence::Missing;
    let entries = [
        file(
            1,
            ROOT,
            &[
                (Field::Artist, &["Band 10", "anna"]),
                (Field::Album, &["One"]),
            ],
        ),
        file(
            2,
            ROOT,
            &[(Field::Artist, &["Band 10"]), (Field::Album, &["Two"])],
        ),
        file(3, ROOT, &[(Field::Artist, &["Anna"])]),
        Rc::new(gone),
        file(5, ROOT, &[(Field::Album, &["One"])]),
        file(6, ELSEWHERE, &[(Field::Artist, &["Elsewhere"])]),
        // What these have is not known.
        entry(7, Content::Unread),
        entry(
            8,
            Content::Unreadable {
                reason: "".into(),
                error: "".into(),
            },
        ),
        file(9, ROOT, &[(Field::Artist, &[""]), (Field::Album, &["One"])]),
    ];
    let scope = |values: &[(Field, Option<&str>)]| Scope::Values {
        library: MY_LIBRARY,
        values: values
            .iter()
            .map(|(field, value)| (*field, value.map(str::to_owned)))
            .collect(),
    };
    let values = |above: &[(Field, Option<&str>)], field| {
        let found = values(&entries, &roots, &scope(above), field);
        let found = found.into_iter().map(|value| value.unwrap_or("-".into()));
        found.collect::<Vec<_>>()
    };
    let (artist, album) = (
        |name| (Field::Artist, Some(name)),
        |name| (Field::Album, Some(name)),
    );
    assert_eq!(
        values(&[], Field::Artist),
        ["Anna", "anna", "Band 9", "Band 10", "-"],
        "spellings stay apart, and files without a value come last"
    );
    assert_eq!(values(&[], Field::Album), ["Last", "One", "Two", "-"]);
    assert_eq!(values(&[artist("Band 10")], Field::Album), ["One", "Two"]);
    assert_eq!(values(&[artist("Anna")], Field::Album), ["-"]);
    assert_eq!(values(&[(Field::Artist, None)], Field::Album), ["One"]);
    assert_eq!(values(&[artist("Elsewhere")], Field::Album), [""; 0]);

    let files = |values: &[(Field, Option<&str>)]| {
        let scope = scope(values);
        let listed = scope.filter(&roots);
        let files = entries.iter().filter(|entry| listed(entry));
        files.map(|entry| entry.id.0).collect::<Vec<_>>()
    };
    assert_eq!(files(&[]), [1, 2, 3, 4, 5, 7, 8, 9], "the whole library");
    assert_eq!(files(&[artist("Band 10")]), [1, 2]);
    assert_eq!(files(&[artist("Band 10"), album("One")]), [1]);
    assert_eq!(files(&[artist("anna")]), [1]);
    assert_eq!(
        files(&[(Field::Artist, None)]),
        [5, 9],
        "an empty value is none"
    );
    assert_eq!(files(&[artist("Anna"), (Field::Album, None)]), [3]);
    assert_eq!(files(&[artist("Elsewhere")]), [0; 0]);
}

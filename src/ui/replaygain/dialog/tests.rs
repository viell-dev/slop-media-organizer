use super::*;

/// The albums that these files are of, by their names. A file without one is of none.
fn albums(names: &[&str]) -> Albums {
    let mut albums = Albums::default();
    for name in names {
        match Album::of(|_| (*name).to_owned(), Path::new("a.flac")) {
            Some(album) => {
                albums.known.insert(album);
            }
            None => albums.without += 1,
        }
    }
    albums
}

#[test]
fn the_dialog_says_what_it_is_going_to_do() {
    let mixed = || albums(&["One", "One", "Two", ""]);
    for (calculation, albums, expected) in [
        (
            Calculation::TracksAndAlbums,
            mixed(),
            "4 files, and saves the gain and the peak of each track and of 2 albums in the files.",
        ),
        (
            Calculation::Tracks,
            mixed(),
            "4 files, and saves the gain and the peak of each track in the files.",
        ),
        (
            Calculation::Albums,
            mixed(),
            "3 files, and saves the gain and the peak of 2 albums in the files.",
        ),
        (
            Calculation::Albums,
            Albums {
                unread: true,
                ..mixed()
            },
            "4 files, and saves the gain and the peak of their albums in the files.",
        ),
        (
            Calculation::TracksAndAlbums,
            albums(&["", "", "", ""]),
            "4 files, and saves the gain and the peak of each track in the files.",
        ),
    ] {
        let question = question(calculation, 4, &albums);
        let expected = format!("This measures {expected} Values that they");
        assert!(question.starts_with(&expected), "{question}");
    }
    let none = albums(&["", ""]);
    let question = question(Calculation::Albums, 2, &none);
    assert_eq!(question, "None of the selected files has an album.");
    assert!(!none.any());

    let left_out = "1 file has no album, and will be left out.";
    assert!(remarks(Calculation::Albums, &mixed()).contains(left_out));
    assert!(!remarks(Calculation::Tracks, &mixed()).contains("album"));
}

#[test]
fn the_dialog_says_how_it_went() {
    for (result, expected) in [
        ((3, 4, 0, false), "3 of 4 files have their new values."),
        ((0, 1, 0, true), "Stopped. 0 of 1 file has its new values."),
        (
            (2, 2, 1, false),
            "2 of 2 files have their new values. 1 file has no album.",
        ),
        ((0, 0, 2, false), "2 files have no album."),
    ] {
        let (done, total, left_out, stopped) = result;
        assert_eq!(outcome(done, total, left_out, stopped), expected);
    }
}

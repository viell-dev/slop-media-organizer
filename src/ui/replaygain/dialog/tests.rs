use super::*;

const MIXED: Found = Found {
    files: 4,
    songs: 0,
    albums: 2,
    without_album: 1,
    unread: 0,
    library: 0,
};

#[test]
fn the_dialog_says_what_it_is_going_to_do() {
    let alone = Found {
        albums: 0,
        without_album: 4,
        ..MIXED
    };
    for (calculation, found, expected) in [
        (
            Calculation::TracksAndAlbums,
            MIXED,
            "each track and of 2 albums",
        ),
        (Calculation::TracksAndAlbums, alone, "each track"),
        (Calculation::Tracks, MIXED, "each track"),
        (Calculation::Albums, MIXED, "2 albums"),
    ] {
        let question = question(calculation, found);
        let expected = format!(
            "This measures 4 files, and saves the gain and the peak of {expected} in the files. \
             Values that they"
        );
        assert!(question.starts_with(&expected), "{question}");
    }

    let none = Found {
        without_album: 2,
        ..Found::default()
    };
    let unread = Found { unread: 1, ..none };
    for (calculation, found, expected) in [
        (Calculation::Albums, none, "has an album"),
        (Calculation::Albums, unread, "can be measured"),
        (Calculation::Tracks, unread, "can be measured"),
    ] {
        let expected = format!("None of the selected files {expected}.");
        assert_eq!(question(calculation, found), expected);
        assert!(!remarks(calculation, found).contains("save"));
    }
}

#[test]
fn the_dialog_says_what_there_is_to_know() {
    let left_out = "1 file has no album, and will be left out.";
    let tracks = "1 file has no album, and will only get track values.";
    assert!(remarks(Calculation::Albums, MIXED).contains(left_out));
    assert!(remarks(Calculation::TracksAndAlbums, MIXED).contains(tracks));
    assert!(!remarks(Calculation::Tracks, MIXED).contains("album"));

    let found = Found {
        unread: 2,
        library: 1,
        ..MIXED
    };
    let unread = "2 files could not be read, and will be left out.";
    let library = "1 file has no place for some of these values. Only the library will have them.";
    let expected = format!("{unread}\n\n{library}\n\nLike any save");
    assert!(remarks(Calculation::Tracks, found).starts_with(&expected));
    let known = "An album gets no new values if the library knows that it has such a file.";
    let expected = format!("{unread} {known} Otherwise only its other files count.\n\n");
    assert!(remarks(Calculation::Albums, found).contains(&expected));
}

#[test]
fn the_dialog_says_how_it_went() {
    let result = |files, partly, without_album| Calculated {
        files,
        partly,
        without_album,
        ..Calculated::default()
    };
    for (calculation, files, result, stopped, expected) in [
        (
            Calculation::TracksAndAlbums,
            4,
            result(3, 1, 2),
            false,
            "3 of 4 files have all their new values. 1 file has only some of them.",
        ),
        (
            Calculation::Tracks,
            1,
            result(0, 0, 0),
            true,
            "Stopped. 0 of 1 file has all its new values.",
        ),
        (
            Calculation::Albums,
            3,
            result(2, 0, 1),
            false,
            "2 of 2 files have all their new values. 1 file has no album.",
        ),
        (
            Calculation::Albums,
            2,
            result(0, 0, 2),
            false,
            "2 files have no album.",
        ),
    ] {
        assert_eq!(
            outcome(calculation, files, result, stopped, false),
            expected
        );
    }
}

//! The wording of buttons and menu items. It is read from the source, as no test opens every menu
//! and every window.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// The files of the interface, without those that only have tests.
fn sources() -> Vec<PathBuf> {
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui")];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        let paths = fs::read_dir(folder).unwrap();
        let paths = paths.map(|entry| entry.unwrap().path());
        for path in paths.filter(|path| path.file_stem().is_none_or(|name| name != "tests")) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    files
}

/// Whether a text says that something is going on, such as **Music · Looking for files**.
fn is_going_on(text: &str) -> bool {
    let start = text
        .rsplit(" · ")
        .next()
        .and_then(|last| last.split(' ').next());
    start.is_some_and(|word| word.ends_with("ing"))
}

/// An ellipsis is for what goes on and for what is cut off. A command has none, also if it opens a
/// window that asks for more.
#[test]
fn no_command_ends_in_an_ellipsis() {
    let mut commands = Vec::new();
    for path in sources() {
        let source = fs::read_to_string(&path).unwrap();
        for (number, line) in (1..).zip(source.lines()) {
            // The tooltip of a long text ends in a line for the rest.
            let is_cut = line.contains(".chain([");
            let ends = ["…\"", "...\""]
                .iter()
                .flat_map(|end| line.match_indices(end));
            let texts = ends.filter_map(|(end, _)| line[..end].rsplit('"').next());
            for text in texts.filter(|text| !is_cut && !is_going_on(text)) {
                commands.push(format!("{}:{number}: {text}", path.display()));
            }
        }
    }
    assert!(commands.is_empty(), "{commands:#?}");
}

//! GTK frontend for the media organizer.

// Windows would open a console along with the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(test)]
#[expect(dead_code, reason = "the tests of the library use the rest")]
mod testing;
mod ui;
#[cfg(windows)]
mod windows;

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use slop_media_organizer::{PROGRAM, VERSION, paths};
use ui::{MAX_ROWS, Start};

fn usage() -> String {
    format!(
        "Usage: {PROGRAM} [FOLDER]
       {PROGRAM} --version

Opens the music library. With FOLDER, shows that folder, adding it to the library first if no
library folder contains it. If the library is open already, its window shows the folder.

Environment:
  GRID_ROWS=N  Show N synthetic rows instead, from 0 to 1000000, to try out the grid."
    )
}

fn main() -> ExitCode {
    #[cfg(windows)]
    windows::prepare();
    let start = match start(std::env::args_os().skip(1), std::env::var("GRID_ROWS")) {
        Ok(Request::Window(start)) => start,
        Ok(Request::Help) => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        // An update asks a new version for this before it takes its place.
        Ok(Request::Version) => {
            println!("{PROGRAM} {VERSION}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}\n\n{}", usage());
            return ExitCode::FAILURE;
        }
    };

    ExitCode::from(ui::run(start))
}

/// What the command line asks for.
enum Request {
    Window(Start),
    Help,
    Version,
}

/// Work out what to do from the command-line arguments and `GRID_ROWS`.
fn start(
    mut args: impl Iterator<Item = OsString>,
    rows: Result<String, std::env::VarError>,
) -> Result<Request, String> {
    let folder = args.next();
    if let Some(extra) = args.next() {
        return Err(format!("Unexpected argument {}", extra.display()));
    }
    if folder
        .as_ref()
        .is_some_and(|folder| folder == "--help" || folder == "-h")
    {
        return Ok(Request::Help);
    }
    if folder.as_ref().is_some_and(|folder| folder == "--version") {
        return Ok(Request::Version);
    }
    if folder
        .as_ref()
        .is_some_and(|folder| folder.as_encoded_bytes().starts_with(b"-"))
    {
        return Err(format!(
            "Unknown option {}",
            folder.unwrap_or_default().display()
        ));
    }
    let rows = match rows {
        Ok(value) => {
            let Ok(rows @ 0..=MAX_ROWS) = value.parse::<u32>() else {
                return Err(format!("GRID_ROWS must be an integer from 0 to {MAX_ROWS}"));
            };
            Some(rows)
        }
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(format!("Could not read GRID_ROWS ({error})")),
    };
    match (folder, rows) {
        (Some(_), Some(_)) => Err("GRID_ROWS cannot be combined with a folder".to_owned()),
        (None, Some(rows)) => Ok(Request::Window(Start::Synthetic(rows))),
        (Some(folder), None) => paths::absolute(&PathBuf::from(folder))
            .map(|folder| Request::Window(Start::Folder(folder)))
            .map_err(|error| format!("Could not resolve the folder ({error})")),
        (None, None) => Ok(Request::Window(Start::Empty)),
    }
}

#[cfg(test)]
mod tests {
    use std::env::VarError;

    use super::*;

    fn parse(args: &[&str], rows: Option<&str>) -> Result<Request, String> {
        start(
            args.iter().map(OsString::from),
            rows.map(str::to_owned).ok_or(VarError::NotPresent),
        )
    }

    #[test]
    fn arguments_choose_what_the_window_shows() {
        assert!(matches!(
            parse(&[], None),
            Ok(Request::Window(Start::Empty))
        ));
        assert!(matches!(parse(&["--help"], None), Ok(Request::Help)));
        assert!(matches!(
            parse(&[], Some("12")),
            Ok(Request::Window(Start::Synthetic(12)))
        ));
        assert!(matches!(parse(&["--version"], None), Ok(Request::Version)));
        let Ok(Request::Window(Start::Folder(folder))) = parse(&["music"], None) else {
            panic!("a folder argument opens the folder");
        };
        assert!(folder.is_absolute() && folder.ends_with("music"));

        assert!(parse(&["a", "b"], None).is_err());
        assert!(parse(&["--verbose"], None).is_err());
        assert!(parse(&[], Some("1000001")).is_err());
        assert!(parse(&["music"], Some("12")).is_err());
    }
}

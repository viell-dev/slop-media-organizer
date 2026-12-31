//! GTK frontend for the media organizer.

// Windows would open a console along with the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(test)]
#[expect(dead_code, reason = "the tests of the library use the rest")]
mod testing;
mod ui;
#[cfg(windows)]
mod windows;

use std::{ffi::OsString, path::Path, process::ExitCode};

use media_organizer::{PROGRAM, VERSION, paths};
use ui::{MAX_ROWS, Start};

fn usage() -> String {
    format!(
        "Usage: {PROGRAM} [FOLDER | FILE...]
       {PROGRAM} --version

Opens the library. With FOLDER, shows that folder, adding it to the library first if no
library folder contains it. Each FILE is a song or a video. They play, and do not become a
part of the library. If the app is open already, its window does this.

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
    args: impl Iterator<Item = OsString>,
    rows: Result<String, std::env::VarError>,
) -> Result<Request, String> {
    let given: Vec<_> = args.collect();
    let is_option = |arg: &&OsString| arg.as_encoded_bytes().starts_with(b"-");
    match given.iter().find(is_option) {
        Some(option) if option == "--help" || option == "-h" => return Ok(Request::Help),
        Some(option) if option == "--version" => return Ok(Request::Version),
        Some(option) => return Err(format!("Unknown option {}", option.display())),
        None => {}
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
    if let Some(rows) = rows {
        return if given.is_empty() {
            Ok(Request::Window(Start::Synthetic(rows)))
        } else {
            Err("GRID_ROWS cannot be combined with files or a folder".to_owned())
        };
    }
    // The window says what it does not open. Explorer starts the app without a console.
    let given = given.iter().map(|path| paths::absolute(Path::new(path)));
    given
        .collect::<Result<_, _>>()
        .map(|given| Request::Window(Start::Library(given)))
        .map_err(|error| format!("Could not resolve a path ({error})"))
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
        let library = |args: &[&str]| match parse(args, None) {
            Ok(Request::Window(Start::Library(given))) => given,
            _ => panic!("{args:?} open the library"),
        };
        assert_eq!(library(&[]).len(), 0);
        assert!(matches!(parse(&["--help"], None), Ok(Request::Help)));
        assert!(matches!(
            parse(&[], Some("12")),
            Ok(Request::Window(Start::Synthetic(12)))
        ));
        assert!(matches!(parse(&["--version"], None), Ok(Request::Version)));
        let given = library(&["music", "more"]);
        assert!(given.iter().all(|path| path.is_absolute()));
        assert!(given[0].ends_with("music") && given[1].ends_with("more"));

        assert!(parse(&["--verbose"], None).is_err());
        assert!(parse(&["music", "--verbose"], None).is_err());
        assert!(parse(&[], Some("1000001")).is_err());
        assert!(parse(&["music"], Some("12")).is_err());
    }
}

//! GTK frontend for the media organizer.

mod ui;

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use gtk::prelude::*;
use ui::{MAX_ROWS, Start};

const USAGE: &str = "Usage: slop-media-organizer [FOLDER]

Opens the music library. With FOLDER, shows that folder, adding it to the library first if no
library folder contains it.

Environment:
  GRID_ROWS=N  Show N synthetic rows instead, from 0 to 1000000, to try out the grid.";

fn main() -> ExitCode {
    let start = match start(std::env::args_os().skip(1), std::env::var("GRID_ROWS")) {
        Ok(Some(start)) => start,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };

    let app = gtk::Application::builder()
        .application_id("io.github.viell_dev.SlopMediaOrganizer")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| ui::window(app, start.clone()).present());
    // The arguments are parsed above, so GTK only sees the program name.
    ExitCode::from(app.run_with_args(&["slop-media-organizer"]))
}

/// Work out what to show from the command-line arguments and `GRID_ROWS`, or `None` for help.
fn start(
    mut args: impl Iterator<Item = OsString>,
    rows: Result<String, std::env::VarError>,
) -> Result<Option<Start>, String> {
    let folder = args.next();
    if let Some(extra) = args.next() {
        return Err(format!("Unexpected argument {}", extra.display()));
    }
    if folder
        .as_ref()
        .is_some_and(|folder| folder == "--help" || folder == "-h")
    {
        return Ok(None);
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
        (None, Some(rows)) => Ok(Some(Start::Synthetic(rows))),
        (Some(folder), None) => std::path::absolute(PathBuf::from(folder))
            .map(|folder| Some(Start::Folder(folder)))
            .map_err(|error| format!("Could not resolve the folder ({error})")),
        (None, None) => Ok(Some(Start::Empty)),
    }
}

#[cfg(test)]
mod tests {
    use std::env::VarError;

    use super::*;

    fn parse(args: &[&str], rows: Option<&str>) -> Result<Option<Start>, String> {
        start(
            args.iter().map(OsString::from),
            rows.map(str::to_owned).ok_or(VarError::NotPresent),
        )
    }

    #[test]
    fn arguments_choose_what_the_window_shows() {
        assert!(matches!(parse(&[], None), Ok(Some(Start::Empty))));
        assert!(matches!(parse(&["--help"], None), Ok(None)));
        assert!(matches!(
            parse(&[], Some("12")),
            Ok(Some(Start::Synthetic(12)))
        ));
        let Ok(Some(Start::Folder(folder))) = parse(&["music"], None) else {
            panic!("a folder argument opens the folder");
        };
        assert!(folder.is_absolute() && folder.ends_with("music"));

        assert!(parse(&["a", "b"], None).is_err());
        assert!(parse(&["--verbose"], None).is_err());
        assert!(parse(&[], Some("1000001")).is_err());
        assert!(parse(&["music"], Some("12")).is_err());
    }
}

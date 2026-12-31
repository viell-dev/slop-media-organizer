//! The **Convert Files** window, which makes copies of the selected files in another format, and the
//! **Rip Songs** window, which makes files of the songs on a music CD.

mod advanced;
mod common;
mod places;
mod rip;
mod running;
mod table;
mod widgets;
mod window;

use std::{path::PathBuf, sync::Arc, time::Duration};

use gtk::{gio, prelude::*};
use media_organizer::{
    convert::{self, Disc, Search},
    folder::{names::Options, splitting, values},
    library::RenamedFiles,
    rename::Song,
    tr,
};

pub(super) use self::{rip::open as open_rip, window::open};

#[cfg(test)]
pub(super) use self::advanced::tests::the_usual_settings_come_first;

/// What **Convert Files** is opened with.
pub(super) struct Opening {
    /// The selected files and songs within files.
    pub(super) songs: Vec<Song>,
    /// Where it gets the settings from.
    pub(super) settings: GetSettings,
    /// Opens the page of the settings about the programs over a window, and calls back once other
    /// settings are in use.
    pub(super) change: Change,
    /// The file with the choices of the advanced view.
    pub(super) choices: PathBuf,
    /// Takes the new files.
    pub(super) made: Box<dyn Fn(RenamedFiles)>,
}

/// What **Rip Songs** is opened with.
pub(super) struct RipOpening {
    /// The numbers of the selected songs, or `None` for all songs of the disc.
    pub(super) songs: Option<Vec<u8>>,
    /// The library folders with their names.
    pub(super) libraries: Vec<(PathBuf, String)>,
    /// Looks at the disc, which can take the drive a while.
    pub(super) disc: Arc<dyn Fn() -> Result<Disc, String> + Send + Sync>,
    pub(super) settings: GetSettings,
    /// How the look-up of tags works.
    pub(super) tags: Box<dyn Fn() -> TagSettings>,
    pub(super) change: Change,
    /// The file with the choices of the advanced view and those of the last time.
    pub(super) choices: PathBuf,
    /// The file with the templates for names.
    pub(super) templates: PathBuf,
    /// Takes the new files.
    pub(super) made: Box<dyn Fn(RenamedFiles)>,
}

pub(super) type GetSettings = Box<dyn Fn() -> Settings>;
pub(super) type Change = Box<dyn Fn(&gtk::Window, Box<dyn Fn()>)>;

/// The settings that a conversion depends on.
#[derive(Default)]
pub(super) struct Settings {
    pub(super) files: convert::Settings,
    /// The program that the user has chosen.
    pub(super) program: Option<PathBuf>,
    /// The folder for programs.
    pub(super) programs: PathBuf,
}

/// The settings that the tag editors have for texts from elsewhere.
#[derive(Default)]
pub(super) struct TagSettings {
    pub(super) names: Options,
    pub(super) splitting: splitting::Rules,
    pub(super) values: values::Rules,
    /// The file that keeps which tags to take.
    pub(super) file: PathBuf,
}

/// How long nothing is typed before a window shows what the text comes to.
const PAUSE: Duration = Duration::from_millis(400);

/// Why no file can be made, with the programs that are there but do not work.
fn no_program(search: &Search) -> String {
    let broken = search.broken.iter();
    let broken = broken.map(|one| format!("\n\n{}: {}.", one.path.display(), one.reason));
    let text = tr!(
        "The app converts files with the program FFmpeg, which was not found. Install it, or click \
         the gear above to say where it is."
    );
    broken.fold(text.to_owned(), |all, one| all + &one)
}

/// Ask for the folder for new files.
async fn choose_folder(window: Option<&gtk::Window>, current: Option<PathBuf>) -> Option<PathBuf> {
    let dialog = gtk::FileDialog::builder()
        .title(tr!("Choose a Folder for the New Files"))
        .modal(true)
        .build();
    if let Some(folder) = current {
        dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
    }
    dialog.select_folder_future(window).await.ok()?.path()
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

//! The entry of the app in the application menu. An AppImage does not get one by itself.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use gtk::glib::{self, FileError, KeyFile, KeyFileFlags};

use crate::{APP_ID, environment, issues::access_reason, tr, update};

const GROUP: &str = "Desktop Entry";

/// Only an entry that the app has made has this key, which other programs pass over.
const MADE: &str = "X-MediaOrganizer-AppImage";

/// The types of files that the desktop offers the app for.
const TYPES: &str = "MimeType";

/// What the tarball installs, which finds the program by its name.
const ENTRY: &str = include_str!("../packaging/io.github.viell_dev.MediaOrganizer.desktop");
const ICON: &[u8] = include_bytes!("../packaging/io.github.viell_dev.MediaOrganizer.svg");

/// The entry that the user can have for the AppImage that runs. It is named after the ID of the app,
/// as desktops find the icon of a window by that. So there is only one, whichever copy it opens.
#[derive(Clone, Debug)]
pub struct MenuEntry {
    app: PathBuf,
    /// Whether the AppImage has to unpack itself, as the system cannot mount it.
    unpacks: bool,
    entry: PathBuf,
    icon: PathBuf,
}

/// What the entry of the app opens.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Opens {
    /// There is no entry.
    Nothing,
    /// The copy that runs, by an entry that the app has made.
    This,
    /// This program. It is another copy, or someone else has made the entry.
    Other(String),
}

impl MenuEntry {
    /// The one for the AppImage that this process runs from, if it does.
    #[must_use]
    pub fn running() -> Option<Self> {
        let app = update::appimage()?;
        let unpacks = env::var_os("APPIMAGE_EXTRACT_AND_RUN").is_some();
        Some(Self::new(app, unpacks, &glib::user_data_dir()))
    }

    /// The one for the AppImage `app`, which `unpacks` itself if the system cannot mount it, with
    /// the folder that has the menu entries and the icons.
    #[must_use]
    pub fn new(app: PathBuf, unpacks: bool, data: &Path) -> Self {
        Self {
            app,
            unpacks,
            entry: data.join(format!("applications/{APP_ID}.desktop")),
            icon: data.join(format!("icons/hicolor/scalable/apps/{APP_ID}.svg")),
        }
    }

    /// The AppImage.
    #[must_use]
    pub fn app(&self) -> &Path {
        &self.app
    }

    /// What it opens now.
    #[must_use]
    pub fn opens(&self) -> Opens {
        let file = KeyFile::new();
        let read = file.load_from_file(&self.entry, KeyFileFlags::NONE);
        if read.is_err_and(|error| error.matches(FileError::Noent)) {
            return Opens::Nothing;
        }
        match program(&file) {
            Some(program)
                if Path::new(&program) == self.app
                    && file.has_key(GROUP, MADE).is_ok_and(|made| made) =>
            {
                Opens::This
            }
            program => Opens::Other(program.unwrap_or_else(|| self.entry.display().to_string())),
        }
    }

    /// Have an entry that opens this copy, in the place of any other. Or delete it, but no other.
    /// Then `store` the settings. If that fails, what was there before is back.
    ///
    /// # Errors
    /// Returns what could not be written, deleted or stored, and why.
    pub fn set_with(
        &self,
        wanted: bool,
        store: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let before = [&self.icon, &self.entry].map(|path| (path, fs::read(path).ok()));
        self.set(wanted).and_then(|()| store()).inspect_err(|_| {
            for (path, content) in before {
                // The user is told what failed first.
                let _ = match content {
                    Some(content) => write(path, &content),
                    None => delete(path),
                };
            }
        })
    }

    /// Give an entry that an older version of this copy has made the types of files that the app plays,
    /// and leave everything else in it as it is, as the user can have changed it.
    ///
    /// # Errors
    /// Returns what could not be written, and why.
    pub fn renew(&self) -> Result<(), String> {
        let file = KeyFile::new();
        let all = KeyFileFlags::KEEP_COMMENTS | KeyFileFlags::KEEP_TRANSLATIONS;
        let read = file.load_from_file(&self.entry, all);
        let has_types = file.has_key(GROUP, TYPES).unwrap_or_default();
        if read.is_err() || has_types || self.opens() != Opens::This {
            return Ok(());
        }
        file.set_value(GROUP, TYPES, types());
        let command = file.value(GROUP, "Exec").unwrap_or_default();
        let takes_files = ["%f", "%F", "%u", "%U"].map(|files| command.contains(files));
        if !takes_files.contains(&true) {
            file.set_value(GROUP, "Exec", &format!("{command} %F"));
        }
        let written = write(&self.entry, file.to_data().as_bytes());
        self.list_types();
        written
    }

    fn set(&self, wanted: bool) -> Result<(), String> {
        let changed = self.change(wanted);
        self.list_types();
        changed
    }

    /// Have the desktop know the types of files. Some only look for them in a list that this program
    /// makes. Others do without it, so it can be missing.
    fn list_types(&self) {
        if let Some(folder) = self.entry.parent() {
            let mut list = environment::command("update-desktop-database".as_ref());
            let _ = list.arg(folder).output();
        }
    }

    fn change(&self, wanted: bool) -> Result<(), String> {
        if wanted {
            let app = self.app.to_str().filter(|app| !app.contains(['%', '=']));
            let Some(app) = app else {
                return Err(tr!(
                    // Translators: {path} is the path to the AppImage. Keep the signs % and =.
                    "{path}: Desktops cannot open a program with “%”, “=” or text that is not \
                     Unicode in its path. Rename it, or move it to another folder",
                    path = self.app.display()
                ));
            };
            // The icon is there before a desktop looks for it.
            write(&self.icon, ICON)?;
            write(&self.entry, entry(ENTRY, app, self.unpacks).as_bytes())
        } else if self.opens() == Opens::This {
            delete(&self.entry)?;
            delete(&self.icon)
        } else {
            Ok(())
        }
    }
}

/// The types of files in the tarball's entry.
fn types() -> &'static str {
    let mut lines = ENTRY.lines().filter_map(|line| line.split_once('='));
    let types = lines.find_map(|(key, types)| (key == TYPES).then_some(types));
    types.expect("the entry of the tarball has them")
}

/// The text of the tarball's entry, changed to open this program.
fn entry(tarball: &str, program: &str, unpacks: bool) -> glib::GString {
    let file = KeyFile::new();
    // The app can be in another language than the desktop, or get another one later.
    file.load_from_data(tarball, KeyFileFlags::KEEP_TRANSLATIONS)
        .expect("the entry of the tarball is valid");
    // Desktops do not show the entry while the file is not there.
    file.set_string(GROUP, "TryExec", program);
    let option = if unpacks {
        " --appimage-extract-and-run"
    } else {
        ""
    };
    file.set_string(GROUP, "Exec", &(command(program) + option + " %F"));
    file.set_boolean(GROUP, MADE, true);
    file.to_data()
}

/// A program as the command of an entry, as the Desktop Entry Specification has it.
fn command(program: &str) -> String {
    let mut command = String::from("\"");
    for character in program.chars() {
        if ['"', '`', '$', '\\'].contains(&character) {
            command.push('\\');
        }
        command.push(character);
    }
    command + "\""
}

/// The program that an entry opens, if that can be read.
fn program(file: &KeyFile) -> Option<String> {
    let command = file.string(GROUP, "Exec").ok()?;
    let command = glib::shell_parse_argv(command).ok()?;
    Some(command.first()?.to_str()?.to_owned())
}

fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    let made = path.parent().map_or(Ok(()), fs::create_dir_all);
    made.map_err(|error| access_reason(&error))
        .and_then(|()| glib::file_set_contents(path, content).map_err(|error| error.to_string()))
        .map_err(|reason| {
            tr!(
                "Could not write {file}: {reason}",
                file = path.display(),
                reason
            )
        })
}

fn delete(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(tr!(
            "Could not delete {file}: {reason}",
            file = path.display(),
            reason = access_reason(&error)
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_opens_programs_with_any_name() {
        // As if all languages were signed off.
        let tarball = ENTRY.replace("\n#Comment[", "\nComment[");
        for path in [
            "/home/ada/Applications/Media_Organizer-x86_64.AppImage",
            "/mnt/a \"b\" 'c' $HOME `d` \\e\\\\f.AppImage",
            "/mnt/Mīdia – 音楽;x#1&2|3/\ttab and\nline",
        ] {
            let file = KeyFile::new();
            file.load_from_data(
                &entry(&tarball, path, true),
                KeyFileFlags::KEEP_TRANSLATIONS,
            )
            .unwrap();
            assert_eq!(program(&file).as_deref(), Some(path));
            assert_eq!(file.string(GROUP, "TryExec").unwrap(), path);
            assert_eq!(file.string(GROUP, "Icon").unwrap(), APP_ID);
            assert!(file.string(GROUP, "Exec").unwrap().ends_with(" %F"));
            assert!(file.has_key(GROUP, TYPES).unwrap());
            let comment = file.locale_string(GROUP, "Comment", Some("sv")).unwrap();
            assert!(comment.starts_with("Spela upp "), "{comment}");
        }
    }

    #[test]
    fn an_entry_only_goes_with_its_own_copy() {
        let dir = tempfile::tempdir().unwrap();
        let entry = |app: &str| MenuEntry::new(dir.path().join(app), false, dir.path());
        let (one, other) = (entry("one.AppImage"), entry("another one"));
        assert_eq!(one.opens(), Opens::Nothing);
        one.set(false).unwrap();
        one.set(true).unwrap();
        assert_eq!(one.opens(), Opens::This);
        assert_eq!(fs::read(&one.icon).unwrap(), ICON);
        let opens = |entry: &MenuEntry| Opens::Other(entry.app.display().to_string());
        assert_eq!(other.opens(), opens(&one));
        other.set(false).unwrap();
        assert_eq!(one.opens(), Opens::This);
        other.set(true).unwrap();
        assert_eq!(one.opens(), opens(&other));
        other.set(false).unwrap();
        assert_eq!(one.opens(), Opens::Nothing);
        assert!(!one.icon.exists());

        fs::write(&one.entry, ENTRY).unwrap();
        assert_eq!(one.opens(), Opens::Other("media-organizer".into()));
        // The user can have made one with more in it.
        let own = KeyFile::new();
        let program = command(one.app.to_str().unwrap());
        own.set_string(GROUP, "Exec", &(program + " /music"));
        own.save_to_file(&one.entry).unwrap();
        assert_eq!(one.opens(), opens(&one));
        one.set(false).unwrap();
        assert!(one.entry.exists());
        fs::write(&one.entry, "no entry").unwrap();
        assert_eq!(
            one.opens(),
            Opens::Other(one.entry.display().to_string()),
            "it is not lost without a word"
        );
    }

    #[test]
    fn an_older_entry_gets_the_types_of_files() {
        let dir = tempfile::tempdir().unwrap();
        let entry = |app: &str| MenuEntry::new(dir.path().join(app), false, dir.path());
        let (one, other) = (entry("one.AppImage"), entry("another one"));
        one.renew().unwrap();
        assert_eq!(one.opens(), Opens::Nothing);
        one.set(true).unwrap();
        let new = fs::read_to_string(&one.entry).unwrap();
        let (types, rest): (Vec<_>, Vec<_>) = new.lines().partition(|line| line.starts_with(TYPES));
        // The user can have changed something in it.
        let own = "Name=Music\nName[sv]=Musik\n# Beside the player";
        let rest = rest.join("\n").replace("Name=Media Organizer", own);
        let rest = rest.replace("Categories=AudioVideo;", "Categories=") + "\n";
        let old = rest.replace(" %F", "");
        fs::write(&one.entry, &old).unwrap();
        fs::write(&one.icon, "another icon").unwrap();
        other.renew().unwrap();
        assert_eq!(fs::read_to_string(&one.entry).unwrap(), old);
        for _ in 0..2 {
            one.renew().unwrap();
            let renewed = fs::read_to_string(&one.entry).unwrap();
            assert_eq!(renewed, format!("{rest}{}\n", types[0]));
        }
        assert_eq!(fs::read(&one.icon).unwrap(), b"another icon");
    }

    #[test]
    fn an_entry_only_changes_together_with_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let entry = |app: &str| MenuEntry::new(dir.path().join(app), false, dir.path());
        let (one, other) = (entry("one.AppImage"), entry("another one"));
        let refuse = || Err("The disk is full".to_owned());
        assert_eq!(one.set_with(true, refuse), refuse());
        assert_eq!(one.opens(), Opens::Nothing);
        assert!(!one.icon.exists());

        other.set_with(true, || Ok(())).unwrap();
        fs::write(&other.icon, "another icon").unwrap();
        let content = || [&other.entry, &other.icon].map(|path| fs::read(path).unwrap());
        let before = content();
        assert_eq!(one.set_with(true, refuse), refuse());
        assert_eq!(content(), before);
        assert_eq!(other.set_with(false, refuse), refuse());
        assert_eq!(content(), before);
    }

    #[test]
    fn what_does_not_work_has_a_reason() {
        let dir = tempfile::tempdir().unwrap();
        let entry = MenuEntry::new("/100% new/app".into(), false, dir.path());
        assert!(entry.set(true).unwrap_err().starts_with("/100% new/app: "));
        fs::write(dir.path().join("icons"), "a file").unwrap();
        let entry = MenuEntry::new("/app".into(), false, dir.path());
        let error = entry.set(true).unwrap_err();
        assert!(error.starts_with("Could not write "), "{error}");
        assert_eq!(entry.opens(), Opens::Nothing);
    }
}

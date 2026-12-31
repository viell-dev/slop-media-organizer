//! Files that keep settings between runs of the program.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use gtk::glib;
use media_organizer::{held::patiently, tr};

/// The files that were there and could not be read. The app has its defaults instead of what is in
/// them, which must not take the place of that.
static UNREAD: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// The settings in the file at `path`, none if it cannot be read.
pub(super) fn read(path: &Path) -> glib::KeyFile {
    let file = glib::KeyFile::new();
    let _ = read_into(&file, path);
    file
}

/// Read the settings in the file at `path`, as far as it has any. If it is there and cannot be read, it
/// is not changed any more until the app starts again. A folder in its place has no settings to lose.
pub(super) fn read_into(file: &glib::KeyFile, path: &Path) -> Result<(), glib::Error> {
    let result = load(file, path);
    if let Err(error) = &result
        && error
            .kind()
            .is_some_and(|kind: glib::FileError| kind != glib::FileError::Noent)
        && !path.is_dir()
    {
        let mut unread = UNREAD.lock().unwrap_or_else(PoisonError::into_inner);
        unread.insert(path.to_owned());
    }
    result
}

fn load(file: &glib::KeyFile, path: &Path) -> Result<(), glib::Error> {
    let open = || File::open(path);
    // While it is open here, no other program can keep it. Several parts of the app read the same file,
    // and only the first one waits.
    let _open = if is_unread(path) {
        open()
    } else {
        patiently(open)
    };
    file.load_from_file(path, glib::KeyFileFlags::NONE)
}

fn is_unread(path: &Path) -> bool {
    let unread = UNREAD.lock().unwrap_or_else(PoisonError::into_inner);
    unread.contains(path)
}

/// The list of texts under a key.
pub(super) fn texts(file: &glib::KeyFile, group: &str, key: &str) -> Option<Vec<String>> {
    let texts = file.string_list(group, key).ok()?;
    Some(texts.iter().map(ToString::to_string).collect())
}

/// Set the list of texts under a key. Any text is kept as it is.
pub(super) fn set_texts<'a>(
    file: &glib::KeyFile,
    group: &str,
    key: &str,
    texts: impl Iterator<Item = &'a str>,
) {
    let list: String = texts.map(|text| escaped(text) + ";").collect();
    file.set_value(group, key, &list);
}

/// A text as it is written in a list.
fn escaped(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            ';' => escaped.push_str("\\;"),
            ' ' => escaped.push_str("\\s"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Change some of the settings in the file at `path`. The others stay.
///
/// A file that cannot be read now, or [could not be](read_into) earlier, is left alone, as its settings
/// would be lost. One with a line that is none of a settings file is only read up to there. It is
/// replaced, as no change could be kept otherwise, and a copy stays beside it.
pub(super) fn change(path: &Path, change: impl FnOnce(&glib::KeyFile)) -> Result<(), String> {
    let file = current(path)?;
    change(&file);
    store(path, &file)
}

/// Replace all settings in the file at `path`, unless [`change`] would leave it alone.
pub(super) fn save(path: &Path, file: &glib::KeyFile) -> Result<(), String> {
    current(path)?;
    store(path, file)
}

/// The settings in the file at `path` before a change.
fn current(path: &Path) -> Result<glib::KeyFile, String> {
    if is_unread(path) {
        return Err(tr!(
            // Translators: In “Could not save column settings ({error})” and other messages.
            "the app could not read the file before, so it stays as it is until you start the app \
             again"
        )
        .to_owned());
    }
    let file = glib::KeyFile::new();
    if let Err(error) = load(&file, path) {
        match error.kind() {
            Some(glib::FileError::Noent) => {}
            Some(_) => return Err(error.to_string()),
            None => {
                let copy = path.with_added_extension("damaged");
                fs::copy(path, copy).map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(file)
}

fn store(path: &Path, file: &glib::KeyFile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    write(path, file.to_data().as_bytes())
}

/// Replace the content of a file in one step, or make the file.
#[cfg(not(windows))]
pub(super) fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    glib::file_set_contents(path, content).map_err(|error| error.to_string())
}

/// Replace the content of a file in one step, or make the file. `GLib` can delete the file here
/// before it puts the new one in its place, which can fail.
#[cfg(windows)]
pub(super) fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    use std::io::{self, Write};

    use tempfile::Builder;

    let replace = || {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        // Unlike other temporary files, this does not get an attribute that says so, as it is to
        // stay.
        let mut file = Builder::new().make_in(folder, |path| fs::File::create_new(path))?;
        file.write_all(content)?;
        file.as_file().sync_all()?;
        let mut copy = file.into_temp_path();
        fs::rename(&copy, path)?;
        copy.disable_cleanup(true);
        Ok(())
    };
    replace().map_err(|error: io::Error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Locked, symlink};

    /// Several parts of the app read the same file at the start.
    #[cfg(windows)]
    #[test]
    fn only_the_first_read_waits_for_another_program() {
        use std::time::{Duration, Instant};

        use windows::Win32::Storage::FileSystem::FILE_SHARE_NONE;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("some.ini");
        fs::write(&path, "[Group]\none=mine\n").unwrap();
        let has_it = || read(&path).string("Group", "one").is_ok();
        let kept = crate::testing::keep(&path, FILE_SHARE_NONE);
        assert!(!has_it());
        let start = Instant::now();
        assert!(!has_it());
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(kept);
        assert!(has_it());
        save(&path, &glib::KeyFile::new()).unwrap_err();
        assert!(has_it());
    }

    /// Some programs that keep folders the same do not copy temporary files.
    #[cfg(windows)]
    #[test]
    fn settings_are_no_temporary_file() {
        use std::os::windows::fs::MetadataExt;

        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_TEMPORARY;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("some.ini");
        for content in ["one", "two"] {
            write(&path, content.as_bytes()).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
            let attributes = fs::metadata(&path).unwrap().file_attributes();
            assert_eq!(attributes & FILE_ATTRIBUTE_TEMPORARY.0, 0);
        }
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_change_keeps_the_other_settings_or_fails() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config/some.ini");
        let set = |path: &Path, key| change(path, |file| file.set_string("Group", key, "x"));
        set(&path, "one").unwrap();
        set(&path, "two").unwrap();
        assert_eq!(read(&path).keys("Group").unwrap().len(), 2);

        // A link to itself exists and cannot be read, whoever tries.
        let unreadable = directory.path().join("loop.ini");
        symlink(&unreadable, &unreadable).unwrap();
        set(&unreadable, "one").unwrap_err();
        assert!(unreadable.is_symlink());

        // The app has the defaults instead of these settings from now on.
        let kept = "[Group]\none=mine\n";
        let path = directory.path().join("kept.ini");
        fs::write(&path, kept).unwrap();
        let locked = Locked::new(&path);
        // Root can read it anyway.
        if locked.holds() {
            assert!(read(&path).keys("Group").is_err());
            drop(locked);
            set(&path, "one").unwrap_err();
            save(&path, &glib::KeyFile::new()).unwrap_err();
            assert_eq!(fs::read_to_string(&path).unwrap(), kept);
        }

        let path = directory.path().join("folder.ini");
        fs::create_dir(&path).unwrap();
        assert!(read(&path).keys("Group").is_err());
        set(&path, "one").unwrap_err();
        fs::remove_dir(&path).unwrap();
        set(&path, "one").unwrap();

        let path = directory.path().join("config/some.ini");
        let damaged = "[Group]\none=x\nnot a setting\ntwo=x\n";
        fs::write(&path, damaged).unwrap();
        set(&path, "three").unwrap();
        let keys = read(&path).keys("Group").unwrap();
        assert_eq!(keys.iter().collect::<Vec<_>>(), ["one", "three"]);
        let copy = directory.path().join("config/some.ini.damaged");
        assert_eq!(fs::read_to_string(copy).unwrap(), damaged);
    }
}

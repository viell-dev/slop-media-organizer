//! Files that keep settings between runs of the program.

use std::{fs, path::Path};

use gtk::glib;

/// The settings in the file at `path`, none if it cannot be read.
pub(super) fn read(path: &Path) -> glib::KeyFile {
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(path, glib::KeyFileFlags::NONE);
    file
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
/// A file that cannot be read now is left alone, as its settings would be lost. One with a line
/// that is none of a settings file is only read up to there. It is replaced, as no change could
/// be kept otherwise, and a copy stays beside it.
pub(super) fn change(path: &Path, change: impl FnOnce(&glib::KeyFile)) -> Result<(), String> {
    let file = glib::KeyFile::new();
    if let Err(error) = file.load_from_file(path, glib::KeyFileFlags::NONE) {
        match error.kind() {
            Some(glib::FileError::Noent) => {}
            Some(_) => return Err(error.to_string()),
            None => {
                let copy = path.with_added_extension("damaged");
                fs::copy(path, copy).map_err(|error| error.to_string())?;
            }
        }
    }
    change(&file);
    save(path, &file)
}

pub(super) fn save(path: &Path, file: &glib::KeyFile) -> Result<(), String> {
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
    use crate::testing::symlink;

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

        let damaged = "[Group]\none=x\nnot a setting\ntwo=x\n";
        fs::write(&path, damaged).unwrap();
        set(&path, "three").unwrap();
        let keys = read(&path).keys("Group").unwrap();
        assert_eq!(keys.iter().collect::<Vec<_>>(), ["one", "three"]);
        let copy = directory.path().join("config/some.ini.damaged");
        assert_eq!(fs::read_to_string(copy).unwrap(), damaged);
    }
}

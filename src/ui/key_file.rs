//! Files that keep settings between runs of the program.

use std::{fs, path::Path};

use gtk::glib;

/// The settings in the file at `path`, none if it cannot be read.
pub(super) fn read(path: &Path) -> glib::KeyFile {
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(path, glib::KeyFileFlags::NONE);
    file
}

/// Change some of the settings in the file at `path`. The others stay.
///
/// A file that cannot be read now is left alone, as its settings would be lost. One that is not a
/// settings file has none and is replaced, as no change could be kept otherwise.
pub(super) fn change(path: &Path, change: impl FnOnce(&glib::KeyFile)) -> Result<(), String> {
    let file = glib::KeyFile::new();
    if let Err(error) = file.load_from_file(path, glib::KeyFileFlags::NONE)
        && let Some(kind) = error.kind::<glib::FileError>()
        && kind != glib::FileError::Noent
    {
        return Err(error.to_string());
    }
    change(&file);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    file.save_to_file(path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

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

        fs::write(&path, "not settings").unwrap();
        set(&path, "three").unwrap();
        assert_eq!(read(&path).keys("Group").unwrap().len(), 1);
    }
}

use std::{thread, time::Duration};

use super::{super::system, *};

/// Try to delete a folder for as long as a program in it can take to end.
fn delete(folder: &Path) -> io::Result<()> {
    let mut tries = 0..100;
    loop {
        match fs::remove_dir_all(folder) {
            Err(_) if folder.exists() && tries.next().is_some() => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) if folder.exists() => return Err(error),
            _ => return Ok(()),
        }
    }
}

#[test]
fn an_update_gets_the_installer_and_starts_it() {
    // This does nothing with the options for an installer, and ends.
    let program = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let program = fs::read(program.join("System32/whoami.exe")).unwrap();
    let server = one("0.1.0-alpha.2", program.clone(), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    Next::Updated(installed.app.clone()).start().unwrap_err();
    let new = installed.install().unwrap();
    assert_eq!(new.version().to_string(), "0.1.0-alpha.2");
    // It is not offered again before a restart.
    assert_eq!(new.look(Channel::Stable).unwrap(), None);

    // Nothing changes or deletes the installer before it is needed.
    let setup = new.place.setup.as_ref().unwrap().path.clone();
    fs::write(&setup, "another one").unwrap_err();
    fs::remove_file(&setup).unwrap_err();
    fs::remove_dir_all(setup.parent().unwrap()).unwrap_err();
    assert_eq!(fs::read(&setup).unwrap(), program);
    new.check().unwrap();
    let new = Next::Updated(new);
    new.start().unwrap();
    drop(new);
    delete(setup.parent().unwrap()).unwrap();
}

#[test]
fn an_update_that_is_not_installed_leaves_nothing_behind() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let new = Installed::new("0.1.0-alpha.1", &server).install().unwrap();
    let folder = new.place.setup.as_ref().unwrap().path.parent().unwrap();
    let folder = folder.to_owned();
    // The next start would find it there.
    let others = folder.parent().unwrap();
    assert!(system::downloads(others).contains(&folder));
    drop(new);
    assert!(!folder.exists());
}

/// An installer would put its version elsewhere, and leave this one as it is.
#[test]
fn a_copy_that_no_installer_has_made_only_hears_of_newer_versions() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    fs::remove_file(installed.folder.path().join(system::LIST)).unwrap();
    let update = installed.app.look(Channel::Stable).unwrap().unwrap();
    assert_eq!(update.version.to_string(), "0.1.0-alpha.2");
    assert_eq!(update.download, None);
    // This is a build from source.
    assert!(App::running().is_none());
}

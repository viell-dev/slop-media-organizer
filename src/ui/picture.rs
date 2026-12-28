//! Open a copy of an embedded picture. The viewer never gets the song or a name taken from a tag.

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
};

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{issues::full, tags};
use tempfile::TempDir;

use super::file_manager;

thread_local! {
    static COPIES: RefCell<Vec<TempDir>> = const { RefCell::new(Vec::new()) };
}

/// The viewer may still need the file long after it has started.
pub(super) fn clear() {
    COPIES.with_borrow_mut(Vec::clear);
}

pub(super) async fn open(window: gtk::Window, path: PathBuf) {
    let source = path.clone();
    let result = gio::spawn_blocking(move || copy(&source))
        .await
        .expect("reading a picture does not panic");
    let result = match result {
        Ok((directory, file)) => {
            let opened = file_manager::view(&window, &file).await;
            if opened.is_ok() {
                COPIES.with_borrow_mut(|copies| copies.push(directory));
            }
            opened
        }
        Err(reason) => Err(reason),
    };
    if let Err(reason) = result {
        gtk::AlertDialog::builder()
            .modal(true)
            .message("Could not open the picture")
            .detail(format!("{}: {reason}", full(&path)))
            .build()
            .show(Some(&window));
    }
}

fn copy(path: &Path) -> Result<(TempDir, PathBuf), String> {
    let data = tags::first_picture(path)
        .map_err(|error| error.to_string())?
        .ok_or("The picture is missing or damaged.")?;
    write(glib::Bytes::from_owned(data))
}

/// Only give the desktop a decodable image. Keep JPEG, TIFF and PNG as they are, and export other
/// pictures in a format that also has a viewer on Windows.
fn write(data: glib::Bytes) -> Result<(TempDir, PathBuf), String> {
    let texture = gdk::Texture::from_bytes(&data)
        .map_err(|_| "The picture is damaged or its format is not supported.")?;
    let (name, bytes) = if data.starts_with(&[0xff, 0xd8, 0xff]) {
        ("picture.jpg", data)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("picture.png", data)
    } else if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        ("picture.tif", data)
    } else {
        ("picture.png", texture.save_to_png_bytes())
    };
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let directory = builder
        .prefix("picture-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let file = directory.path().join(name);
    fs::write(&file, bytes).map_err(|e| e.to_string())?;
    Ok((directory, file))
}

#[test]
fn the_viewer_gets_a_private_copy_until_shutdown() {
    let pixels = glib::Bytes::from_owned(vec![0, 100, 255, 255]);
    let format = gdk::MemoryFormat::R8g8b8a8;
    let png = gdk::MemoryTexture::new(1, 1, format, &pixels, 4).save_to_png_bytes();
    let (directory, path) = write(png.clone()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), png.as_ref());
    assert_eq!(path, directory.path().join("picture.png"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            directory.path().metadata().unwrap().permissions().mode() & 0o077,
            0
        );
    }
    COPIES.with_borrow_mut(|copies| copies.push(directory));
    assert!(path.exists());
    clear();
    assert!(!path.parent().unwrap().exists());
    assert!(write(glib::Bytes::from_static(b"not an image")).is_err());
}

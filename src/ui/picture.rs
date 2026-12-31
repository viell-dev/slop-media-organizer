//! Open a copy of an embedded picture, or show a small one. The viewer never gets the song or a name
//! taken from a tag.

use std::{cell::RefCell, fs, path::PathBuf};

use gtk::{cairo, gdk, gio, glib, prelude::*};
use media_organizer::{
    folder::pictures::Source,
    issues::full,
    tags::pictures::{Picture, has_room},
    tr,
};
use tempfile::TempDir;

use super::file_manager;

thread_local! {
    static COPIES: RefCell<Vec<TempDir>> = const { RefCell::new(Vec::new()) };
}

/// The viewer may still need the file long after it has started.
pub(super) fn clear() {
    COPIES.with_borrow_mut(Vec::clear);
}

/// Show a picture in the image viewer of the desktop.
pub(super) async fn open(window: gtk::Window, source: Source) {
    let path = source.path().map(full);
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
            .message(tr!("Could not open the picture"))
            .detail(path.map_or(reason.clone(), |path| format!("{path}: {reason}")))
            .build()
            .show(Some(&window));
    }
}

/// Unpack a picture. There is none if it is damaged, in an unknown format or far too large.
pub(super) fn unpack(bytes: &glib::Bytes) -> Option<gdk::Texture> {
    has_room(bytes).then(|| gdk::Texture::from_bytes(bytes).ok())?
}

fn copy(source: &Source) -> Result<(TempDir, PathBuf), String> {
    write(glib::Bytes::from_owned(source.read()?))
}

/// Check a new picture and decode its preview off the UI thread.
pub(super) fn added(picture: Result<Picture, String>) -> Result<(Picture, Preview), String> {
    let picture = picture?;
    let preview = picture.bytes().and_then(|bytes| Preview::of(bytes));
    let preview = preview.ok_or(tr!(
        "The picture is damaged or too large, so it cannot be added."
    ))?;
    Ok((picture, preview))
}

/// A picture in the size for a list, with that of the whole one.
#[derive(Clone)]
pub(super) struct Preview {
    texture: gdk::Texture,
    size: (i32, i32),
}

impl Preview {
    /// The width and height that it is shown in.
    pub(super) const SIDE: i32 = 48;

    /// The most pixels on each side, which is enough for a screen that shows two for each one.
    const MOST: i32 = 2 * Self::SIDE;

    /// `None` if the picture is damaged or too large, or its format is not supported.
    pub(super) fn of(bytes: &[u8]) -> Option<Self> {
        let texture = unpack(&glib::Bytes::from(bytes))?;
        let size = (texture.width(), texture.height());
        let texture = if size.0.max(size.1) > Self::MOST {
            smaller(&texture, Self::MOST).ok()?
        } else {
            texture
        };
        Some(Self { texture, size })
    }

    pub(super) fn texture(&self) -> &gdk::Texture {
        &self.texture
    }

    /// The width and height of the whole picture.
    pub(super) fn size(&self) -> (i32, i32) {
        self.size
    }
}

/// A copy with at most so many pixels on each side.
fn smaller(texture: &gdk::Texture, most: i32) -> Result<gdk::Texture, cairo::Error> {
    let (width, height) = (texture.width(), texture.height());
    let stride = cairo::Format::ARgb32
        .stride_for_width(width.unsigned_abs())
        .map_err(|_| cairo::Error::InvalidSize)?;
    let row = stride.unsigned_abs() as usize;
    let mut pixels = vec![0; row * height.unsigned_abs() as usize];
    texture.download(&mut pixels, row);
    let format = cairo::Format::ARgb32;
    let whole = cairo::ImageSurface::create_for_data(pixels, format, width, height, stride)?;
    let longest = width.max(height);
    let [small_width, small_height] = [width, height].map(|side| {
        let side = i64::from(side) * i64::from(most) / i64::from(longest);
        i32::try_from(side).unwrap_or(most).max(1)
    });
    let mut small = cairo::ImageSurface::create(format, small_width, small_height)?;
    let context = cairo::Context::new(&small)?;
    context.scale(
        f64::from(small_width) / f64::from(width),
        f64::from(small_height) / f64::from(height),
    );
    context.set_source_surface(&whole, 0.0, 0.0)?;
    context.paint()?;
    drop(context);
    small.flush();
    let stride = small.stride().unsigned_abs() as usize;
    let data = small.data().map_err(|_| cairo::Error::SurfaceFinished)?;
    let data = glib::Bytes::from(&*data);
    let format = gdk::MemoryFormat::B8g8r8a8Premultiplied;
    let texture = gdk::MemoryTexture::new(small_width, small_height, format, &data, stride);
    Ok(texture.upcast())
}

/// Only give the desktop a decodable image. Keep JPEG, TIFF and PNG as they are, and export other
/// pictures in a format that also has a viewer on Windows.
fn write(data: glib::Bytes) -> Result<(TempDir, PathBuf), String> {
    let texture = unpack(&data).ok_or(tr!(
        "The picture is damaged or too large, or its format is not supported."
    ))?;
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
fn a_preview_has_the_whole_picture() {
    // The left half is red, and the right one blue.
    let row = [[255, 0, 0, 255], [0, 0, 255, 255]].map(|color| [color; 100].concat());
    let pixels = glib::Bytes::from_owned(row.concat().repeat(50));
    let format = gdk::MemoryFormat::R8g8b8a8;
    let png = gdk::MemoryTexture::new(200, 50, format, &pixels, 800).save_to_png_bytes();
    let preview = Preview::of(&png).unwrap();
    assert_eq!(preview.size(), (200, 50));
    let texture = preview.texture();
    assert_eq!((texture.width(), texture.height()), (96, 24));
    let mut pixels = vec![0; 96 * 24 * 4];
    texture.download(&mut pixels, 96 * 4);
    let pixel = |x: usize| &pixels[(12 * 96 + x) * 4..][..4];
    assert_eq!([pixel(2), pixel(93)], [[0, 0, 255, 255], [255, 0, 0, 255]]);
    assert!(Preview::of(&png[..60]).is_none());
}

#[test]
fn a_picture_that_is_far_too_large_is_not_unpacked() {
    // It has 256 colors, all black, and ends before the first run of pixels. The rest is black then.
    let start = b"BM\0\0\0\0\0\0\0\0\x36\x04\0\0\x28\0\0\0";
    let bmp = |side: i32| {
        let side = side.to_le_bytes();
        let rest = [&[1, 0, 8, 0, 1][..], &[0; 23 + 256 * 4], &[0, 1]];
        [start, &side[..], &side, &rest.concat()].concat()
    };
    assert_eq!(
        Preview::of(&bmp(100)).map(|preview| preview.size()),
        Some((100, 100))
    );
    assert!(Preview::of(&bmp(10_001)).is_none());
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

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{image::Image, *};
use crate::{
    folder::scan,
    library::Info,
    tags::{self, Custom, Format},
};

/// Something in `tests/discs/`.
pub(crate) fn disc(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    folder.join("tests/discs").join(name)
}

/// The index of the Blu-ray disc, whose main title has two parts, the second one with an earlier
/// clock.
pub(crate) fn blu_ray() -> PathBuf {
    disc("bluray/BDMV/index.bdmv")
}

/// Write the files of the DVD to this folder, which can also have another name.
pub(crate) fn unpack_dvd(folder: &Path) {
    fs::create_dir_all(folder).unwrap();
    let mut image = Image::open(&disc("dvd.iso")).unwrap().unwrap();
    for item in image.items("VIDEO_TS").unwrap() {
        // The folder itself and the one it is in are among them.
        if item.name.contains('.') {
            let bytes = image::read(&mut image.file, item.extent).unwrap();
            fs::write(folder.join(&item.name), bytes).unwrap();
        }
    }
}

fn found(root: &Path, subfolders: bool) -> Vec<String> {
    let found = scan(root, subfolders).unwrap();
    assert!(found.errors.is_empty(), "{:?}", found.errors);
    let slashes = |path: PathBuf| path.to_str().unwrap().replace('\\', "/");
    found.files.into_iter().map(slashes).collect()
}

#[test]
fn a_disc_is_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |path: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    };
    unpack_dvd(&root.join("Concert/VIDEO_TS"));
    unpack_dvd(&root.join("Flat"));
    write("Concert/Bonus.mp3");
    write("Flat/Bonus.vob");
    write("Flat/VTS_01_10.VOB");
    write("Movie/BDMV/index.bdmv");
    write("Movie/BDMV/STREAM/00001.m2ts");
    write("Movie/BDMV/BACKUP/index.bdmv");
    // Neither of these has an index.
    write("Camera/BDMV/STREAM/00001.MTS");
    write("Copied/VIDEO_TS/VTS_01_1.VOB");
    fs::copy(disc("dvd.iso"), root.join("Image.ISO")).unwrap();
    write("Installer.iso");
    assert_eq!(
        found(root, true),
        [
            "Image.ISO",
            "Camera/BDMV/STREAM/00001.MTS",
            "Concert/Bonus.mp3",
            "Concert/VIDEO_TS/VIDEO_TS.IFO",
            "Copied/VIDEO_TS/VTS_01_1.VOB",
            "Flat/Bonus.vob",
            "Flat/VIDEO_TS.IFO",
            "Flat/VTS_01_10.VOB",
            "Movie/BDMV/index.bdmv",
        ]
    );
    // It is also in the folder that it goes by, and in those with its files.
    assert_eq!(found(root, false), ["Image.ISO"]);
    let index = "VIDEO_TS/VIDEO_TS.IFO";
    assert_eq!(found(&root.join("Concert"), false), ["Bonus.mp3", index]);
    assert_eq!(found(&root.join("Movie/BDMV"), true), ["index.bdmv"]);
    let inner = root.join("Concert/VIDEO_TS");
    assert_eq!(found(&inner, false), ["VIDEO_TS.IFO"]);
}

#[test]
fn a_disc_goes_by_its_folder() {
    for (path, expected) in [
        ("/m/Concert/VIDEO_TS/VIDEO_TS.IFO", "Concert"),
        ("/m/Concert/video_ts/video_ts.ifo", "Concert"),
        ("/m/Concert/VIDEO_TS.IFO", "Concert"),
        ("/m/Movie/BDMV/index.bdmv", "Movie"),
        ("/VIDEO_TS/VIDEO_TS.IFO", "VIDEO_TS.IFO"),
        ("/m/Movie/BDMV/BACKUP/index.bdmv", "index.bdmv"),
        ("/m/Movie/Movie.iso", "Movie.iso"),
        ("/m/Song.flac", "Song.flac"),
    ] {
        assert_eq!(name(Path::new(path)), expected, "{path}");
    }
}

#[cfg(windows)]
#[test]
fn a_dvd_at_the_top_of_a_drive_gets_a_path_that_its_library_finds() {
    // This is never a drive for discs, for which it depends on libdvdcss.
    for (kind, place, device) in [
        (Container::Dvd, r"C:\", r"C:\."),
        (Container::Dvd, r"C:\Concert", r"C:\Concert"),
        (Container::Dvd, r"C:\Concert.iso", r"C:\Concert.iso"),
        (Container::BluRay, r"C:\", r"C:\"),
    ] {
        let place = place.into();
        let disc = Disc { kind, place };
        assert_eq!(disc.device().to_str(), Some(device));
    }
}

#[test]
fn discs_are_read_as_what_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Live, 100% ü #1/VIDEO_TS");
    unpack_dvd(&folder);
    let (dvd, picture) = (Container::Dvd, Some((352, 240)));
    for (path, kind, seconds, resolution) in [
        (disc("dvd.iso"), dvd, 6, picture),
        (folder.join("VIDEO_TS.IFO"), dvd, 6, picture),
        (blu_ray(), Container::BluRay, 8, Some((1280, 720))),
        (disc("bluray.iso"), Container::BluRay, 3, Some((1280, 720))),
    ] {
        assert_eq!(kind_of(&path), Some(kind), "{}", path.display());
        let summary = tags::summary(&path).unwrap();
        assert_eq!(summary.format, Format::Video(kind));
        assert_eq!(summary.properties.duration().as_secs(), seconds);
        assert_eq!(summary.resolution, resolution);
        // The length is only that of the main title.
        assert_eq!(summary.properties.overall_bitrate(), None);
        assert!(summary.size > 200_000, "{}", summary.size);
        // The library learns the same from a file that was saved.
        let data = tags::read(&path, &Custom::default()).unwrap();
        assert_eq!(Info::from(&data).size, summary.size);
    }
    // A damaged index is not taken for something else.
    fs::write(folder.join("VIDEO_TS.IFO"), "none").unwrap();
    for name in ["VTS_01_0.IFO", "VTS_01_0.BUP", "VIDEO_TS.BUP"] {
        fs::write(folder.join(name), "none").unwrap();
    }
    let error = tags::summary(&folder.join("VIDEO_TS.IFO")).err().unwrap();
    assert!(
        error.to_string().contains("disc could not be opened"),
        "{error}"
    );
}

#[test]
fn a_disc_has_the_size_of_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = |folder: &Path| -> u64 {
        let files = fs::read_dir(folder).unwrap();
        files
            .map(|file| file.unwrap().metadata().unwrap().len())
            .sum()
    };
    let [folder, flat] = ["Concert/VIDEO_TS", "Flat"].map(|folder| dir.path().join(folder));
    unpack_dvd(&folder);
    unpack_dvd(&flat);
    let size = bytes(&folder);
    assert_eq!(super::size(&folder.join("VIDEO_TS.IFO"), 1), size);
    // Without a folder of its own, a DVD can be among any other files.
    fs::write(flat.join("Bonus.vob"), [0; 5000]).unwrap();
    fs::write(flat.join("VTS_01_10.VOB"), [0; 5000]).unwrap();
    fs::create_dir(flat.join("More")).unwrap();
    fs::write(flat.join("More/VTS_02_1.VOB"), [0; 5000]).unwrap();
    assert_eq!(super::size(&flat.join("VIDEO_TS.IFO"), 1), size);
    assert_eq!(super::size(&disc("dvd.iso"), 1), 1);
}

#[test]
fn the_parts_of_a_disc_are_known() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for path in [
        "Movie/BDMV/index.bdmv",
        "Movie/BDMV/STREAM/00001.m2ts",
        "Movie/CERTIFICATE/id.bdmv",
        "Movie/Cover.jpg",
        "Movie/Extras/VTS_01_1.VOB",
        "Flat/VIDEO_TS.IFO",
        "Flat/vts_01_1.vob",
        "Flat/VTS_01_10.VOB",
        "Flat/VTS_é.VOB",
        "Camera/BDMV/STREAM/00001.MTS",
        "Camera/CERTIFICATE/id.bdmv",
        "Copied/VIDEO_TS/VTS_01_1.VOB",
        "Odd/BDMV/index.bdmv/Song.mp3",
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    for (path, disc) in [
        ("Movie/BDMV", Some("Movie")),
        ("Movie/BDMV/STREAM/00001.m2ts", Some("Movie")),
        ("Movie/CERTIFICATE/id.bdmv", Some("Movie")),
        ("Movie/Cover.jpg", None),
        ("Movie/Extras/VTS_01_1.VOB", None),
        ("Flat/VIDEO_TS.IFO", Some("Flat")),
        ("Flat/vts_01_1.vob", Some("Flat")),
        ("Flat/VTS_01_10.VOB", None),
        ("Flat/VTS_é.VOB", None),
        ("Flat", None),
        // These have no index.
        ("Camera/BDMV/STREAM/00001.MTS", None),
        ("Camera/CERTIFICATE/id.bdmv", None),
        ("Copied/VIDEO_TS/VTS_01_1.VOB", None),
        ("Odd/BDMV/index.bdmv/Song.mp3", None),
        ("Gone/BDMV/STREAM/00001.m2ts", None),
    ] {
        let disc = disc.map(|disc| root.join(disc));
        assert_eq!(around(&root.join(path)), disc.as_deref(), "{path}");
    }
}

/// A network share can fail for a moment. The folders are links in a circle here, which cannot be
/// read either.
#[cfg(unix)]
#[test]
fn what_cannot_be_looked_at_counts_as_a_part_of_a_disc() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["BDMV", "Extras", "Dvd/VIDEO_TS.IFO"] {
        fs::create_dir_all(root.join(folder).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(root.join(folder), root.join(folder)).unwrap();
    }
    for path in ["BDMV", "BDMV/STREAM/00001.m2ts", "CERTIFICATE/id.bdmv"] {
        assert_eq!(around(&root.join(path)), Some(root), "{path}");
        assert_eq!(index_in(&root.join(path)), None, "{path}");
    }
    let dvd = root.join("Dvd");
    assert_eq!(around(&dvd.join("VTS_01_1.VOB")), Some(&*dvd));
    for path in ["Extras/00001.m2ts", "Cover.jpg", "Dvd/Cover.jpg"] {
        assert_eq!(around(&root.join(path)), None, "{path}");
    }
}

/// Windows and macOS find them all the same.
#[cfg(target_os = "linux")]
#[test]
fn folders_with_other_capitals_are_named_as_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    for (kind, path, reason) in [
        (
            Container::BluRay,
            "a/bdmv/index.bdmv",
            "BDMV and index.bdmv",
        ),
        (
            Container::BluRay,
            "b/BDMV/INDEX.BDMV",
            "BDMV and index.bdmv",
        ),
        (Container::BluRay, "c/BDMV/index.bdmv", "libaacs"),
        (
            Container::Dvd,
            "d/Video_ts/VIDEO_TS.IFO",
            "the names VIDEO_TS",
        ),
        (Container::Dvd, "e/video_ts/video_ts.ifo", "opened"),
        (Container::Dvd, "f/Video_ts.ifo", "opened"),
    ] {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        let disc = Disc::at(&path).unwrap().unwrap();
        assert_eq!(disc.kind, kind);
        let failure = disc.failure(None);
        assert!(failure.contains(reason), "{}: {failure}", path.display());
        let names = failure.contains("capital letters");
        assert_eq!(names, reason.contains(' '), "{}", path.display());
    }
}

/// Only Linux has such paths in the tests.
#[cfg(target_os = "linux")]
#[test]
fn a_disc_whose_path_is_not_text_says_so() {
    use std::os::unix::ffi::OsStrExt;

    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(OsStr::from_bytes(b"Caf\xe9"));
    unpack_dvd(&folder);
    let error = tags::summary(&folder.join("VIDEO_TS.IFO")).err().unwrap();
    assert!(error.to_string().contains(NO_TEXT), "{error}");
    // Such an image has to be opened to tell what it is.
    fs::copy(disc("bluray.iso"), folder.join("disc.iso")).unwrap();
    assert_eq!(
        kind(&folder.join("disc.iso")).unwrap_err().to_string(),
        NO_TEXT
    );
}

fn kind_of(path: &Path) -> Option<Container> {
    kind(path).unwrap()
}

#[test]
fn a_dvd_image_without_udf_points_to_the_unpacked_folder() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Concert.ISO");
    let mut dvd = fs::read(disc("dvd.iso")).unwrap();
    // Leave the ISO 9660 directory and the files intact. Remove the UDF anchors, including
    // the copies at the end of the image, so that the DVD library cannot open it.
    for sector in dvd.chunks_mut(2048) {
        if sector.starts_with(&[2, 0, 2, 0]) {
            sector.fill(0);
        }
    }
    fs::write(&path, &dvd).unwrap();
    let reason = tags::summary(&path).err().unwrap().reason();
    assert!(!reason.contains("no UDF"), "{reason}");

    // Now remove the UDF volume recognition sequence too.
    dvd[18 * 2048..21 * 2048].fill(0);
    fs::write(&path, dvd).unwrap();
    assert_eq!(found(dir.path(), false), ["Concert.ISO"]);
    assert_eq!(kind_of(&path), Some(Container::Dvd));
    let reason = tags::summary(&path).err().unwrap().reason();
    assert!(reason.contains("no UDF"), "{reason}");
    assert!(reason.contains("open the VIDEO_TS folder"), "{reason}");
}

#[test]
fn other_images_are_no_discs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image.iso");
    let dvd = fs::read(disc("dvd.iso")).unwrap();
    let replaced = |from: &[u8], to: &[u8]| {
        let mut image = dvd.clone();
        while let Some(at) = image.windows(from.len()).position(|part| part == from) {
            image[at..at + to.len()].copy_from_slice(to);
        }
        image
    };
    let without_systems = replaced(b"NSR02", b"NONE0");
    for (what, image) in [
        ("nothing", Vec::new()),
        ("too short", dvd[..40_000].to_vec()),
        ("no file system", vec![0; 100_000]),
        ("only noise", dvd[1_000_000..].to_vec()),
    ] {
        fs::write(&path, image).unwrap();
        assert_eq!(kind_of(&path), None, "{what}");
    }
    // The file system of CDs is enough, unless its lists are damaged.
    fs::write(&path, &without_systems).unwrap();
    assert_eq!(kind_of(&path), Some(Container::Dvd));
    let mut damaged = without_systems;
    let folders = damaged.windows(9).enumerate();
    let folders = folders.filter(|(_, name)| name == b"\x08VIDEO_TS");
    let folders: Vec<_> = folders.map(|(at, _)| at).collect();
    assert_ne!(folders.len(), 0);
    for name in folders {
        // The length of the whole item is too short for its name.
        damaged[name - 32] = 34;
    }
    fs::write(&path, damaged).unwrap();
    assert_eq!(kind_of(&path), None);
}

/// Mark packets of the DVD as scrambled, as its copy protection does.
pub(crate) fn protect(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    for sector in bytes.chunks_mut(2048) {
        if sector.starts_with(b"\0\0\x01\xba") && matches!(sector.get(17), Some(0xbd | 0xe0)) {
            sector[20] |= 0x10;
        }
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn protected_dvds_are_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("VIDEO_TS");
    let image = dir.path().join("dvd.iso");
    let flat = dir.path().join("Flat");
    unpack_dvd(&folder);
    unpack_dvd(&flat);
    fs::copy(disc("dvd.iso"), &image).unwrap();
    let discs = [&folder, &flat, &image].map(|path| {
        let index = path.join("VIDEO_TS.IFO");
        let path = if path.is_dir() { &index } else { path };
        Disc::at(path).unwrap().unwrap()
    });
    let needed = || discs.each_ref().map(css::is_needed);
    assert_eq!(needed(), [false; 3]);
    protect(&folder.join("VTS_01_1.VOB"));
    protect(&flat.join("VTS_01_1.VOB"));
    protect(&image);
    assert_eq!(needed(), [true; 3]);
}

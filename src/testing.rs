//! What tests need of the system, in the way that each one has it.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

/// Make an index one of an earlier version, from 5 on.
pub(crate) fn go_back(conn: &rusqlite::Connection, version: i64) {
    if version < 16 {
        conn.execute_batch(
            "DROP VIEW kept_values; DROP TABLE subtrack_kept; DROP TABLE subtracks;",
        )
        .unwrap();
    }
    let columns = [
        (16, ["sheet_size", "sheet_modified_ns", "sheet"].as_slice()),
        (9, &["width", "height"]),
    ];
    let later = columns.iter().filter(|(added, _)| *added > version);
    for column in later.flat_map(|(_, columns)| *columns) {
        let drop = format!("ALTER TABLE files DROP COLUMN {column}");
        conn.execute(&drop, []).unwrap();
    }
    conn.pragma_update(None, "user_version", version).unwrap();
}

/// Have an index list these instruments and names for all MP3 files, as one before version 18 did. It
/// had each instrument on its own, so that it did not know the order of the musicians.
pub(crate) fn separate_musicians(conn: &rusqlite::Connection, musicians: &[(&str, &str)]) {
    conn.execute("DELETE FROM items WHERE key = 'TMCL'", [])
        .unwrap();
    for (position, (instrument, name)) in (0_i64..).zip(musicians) {
        conn.execute(
            "INSERT INTO items (file, metadata, key, position, value)
             SELECT id, 'id3', 'TMCL:' || ?1, ?2, ?3 FROM files WHERE format = 'mp3'",
            rusqlite::params![instrument, position, name],
        )
        .unwrap();
    }
}

/// Make a symbolic link to a file or folder. Windows only lets administrators do this, unless its
/// developer mode is on.
pub(crate) fn symlink(to: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    #[cfg(windows)]
    {
        let (to, link) = (to.as_ref(), link.as_ref());
        if link.parent().unwrap().join(to).is_dir() {
            std::os::windows::fs::symlink_dir(to, link)
        } else {
            std::os::windows::fs::symlink_file(to, link)
        }
    }
    #[cfg(not(windows))]
    std::os::unix::fs::symlink(to, link)
}

/// The path that a file or folder on this computer has on a network share, if it can be used.
/// Windows shares each drive with administrators.
#[cfg(windows)]
pub(crate) fn shared(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let drive = parts.next()?.as_os_str().to_str()?.strip_suffix(':')?;
    let share = PathBuf::from(format!(r"\\localhost\{drive}$\"));
    let rest = parts.as_path().strip_prefix(r"\").ok()?;
    Some(share.join(rest)).filter(|path| path.exists())
}

/// Open a file as another program does that lets others only do what `share` has meanwhile.
#[cfg(windows)]
pub(crate) fn keep(
    path: &Path,
    share: windows::Win32::Storage::FileSystem::FILE_SHARE_MODE,
) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;

    let mut options = fs::File::options();
    options.read(true).share_mode(share.0).open(path).unwrap()
}

/// A path as text with a slash between its names, also on Windows.
pub(crate) fn slashes(path: impl AsRef<Path>) -> String {
    let text = path.as_ref().to_str().unwrap();
    text.replace(std::path::MAIN_SEPARATOR, "/")
}

/// A path that was written with slashes, as the system gives it to the app.
pub(crate) fn native(path: &Path) -> PathBuf {
    path.components().collect()
}

/// A file name of these bytes. Where names have to be text, it has a replacement character for
/// each byte that is none.
pub(crate) fn name(bytes: &[u8]) -> OsString {
    #[cfg(windows)]
    {
        String::from_utf8_lossy(bytes).into_owned().into()
    }
    #[cfg(not(windows))]
    std::os::unix::ffi::OsStringExt::from_vec(bytes.to_vec())
}

/// A file name with something in the middle that is no text.
pub(crate) fn not_text(start: &str, end: &str) -> OsString {
    #[cfg(windows)]
    let middle: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0xd800]);
    #[cfg(not(windows))]
    let middle: OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0xff]);
    [start.as_ref(), middle.as_os_str(), end.as_ref()]
        .into_iter()
        .collect()
}

/// The WAV tone in the two formats for long recordings, with a large size field and one data chunk.
pub(crate) fn long_wav(kind: [u8; 4]) -> Vec<u8> {
    let wav = include_bytes!("../tests/fixtures/tone.wav");
    let audio = &wav[44..];
    let size = audio.len() as u64;
    let samples = if kind == *b"RF64" { size / 2 } else { 0 };
    let mut file = kind.to_vec();
    file.extend(b"\xff\xff\xff\xffWAVEds64\x1c\0\0\0");
    file.extend(
        [size + 72, size, samples]
            .map(u64::to_le_bytes)
            .as_flattened(),
    );
    file.extend([0; 4]);
    file.extend(&wav[12..40]);
    file.extend([0xff; 4]);
    file.extend(audio);
    file
}

/// A DSF file with so many seconds of silence and a tag of 3 MiB, which is as large as one with a
/// large cover. By its size alone, it would be more than 8 seconds longer.
pub(crate) fn dsf_with_large_tag(seconds: u32) -> Vec<u8> {
    const RATE: u32 = 2_822_400;
    const BLOCK: u32 = 4096;
    let samples = u64::from(RATE * seconds);
    // The mean of these bits is zero.
    let sound = vec![0x69; (samples / 8).next_multiple_of(BLOCK.into()) as usize];
    let mut tag = b"ID3\x04\0\0\x01\x40\0\0".to_vec();
    tag.resize(10 + (3 << 20), 0);
    let start = 92 + sound.len() as u64;
    let mut file = b"DSD ".to_vec();
    for size in [28, start + tag.len() as u64, start] {
        file.extend(size.to_le_bytes());
    }
    file.extend(b"fmt \x34\0\0\0\0\0\0\0");
    for number in [1, 0, 1, 1, RATE, 1] {
        file.extend(number.to_le_bytes());
    }
    file.extend(samples.to_le_bytes());
    file.extend([BLOCK, 0].map(u32::to_le_bytes).as_flattened());
    file.extend(b"data");
    file.extend((sound.len() as u64 + 12).to_le_bytes());
    [file, sound, tag].concat()
}

/// Take the unfinished copies beside a file away, so that they cannot get its name.
pub(crate) fn lose_copies(path: &Path) {
    for file in fs::read_dir(path.parent().unwrap()).unwrap() {
        let file = file.unwrap().path();
        let name = file.file_name().unwrap().to_string_lossy();
        if name.starts_with("~media-organizer-") && name.ends_with(".tmp") {
            fs::remove_file(&file).unwrap();
        }
    }
}

/// Have a file or folder be read-only. Of a link on Windows, that is the link itself.
pub(crate) fn set_read_only(path: &Path) -> io::Result<()> {
    let mut permissions = fs::symlink_metadata(path)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions)
}

/// A file or folder that nobody may read, or change, while this exists, except for root.
pub(crate) struct Locked<'a> {
    path: &'a Path,
    #[cfg(not(windows))]
    permissions: fs::Permissions,
}

impl<'a> Locked<'a> {
    pub(crate) fn new(path: &'a Path) -> Self {
        #[cfg(windows)]
        let denied = &["(RD)"];
        #[cfg(not(windows))]
        let denied = 0;
        Self::with(path, denied)
    }

    /// Let nobody change what is in a folder.
    pub(crate) fn unchanged(path: &'a Path) -> Self {
        #[cfg(windows)]
        let denied = &["(WD,AD)"];
        #[cfg(not(windows))]
        let denied = 0o555;
        Self::with(path, denied)
    }

    /// The same, but let nobody delete the files in it either. Windows also asks the file about that.
    pub(crate) fn kept(path: &'a Path) -> Self {
        #[cfg(windows)]
        return Self::with(path, &["(WD,AD,DC)", "(OI)(CI)(IO)(DE)"]);
        #[cfg(not(windows))]
        Self::unchanged(path)
    }

    #[cfg(windows)]
    fn with(path: &'a Path, denied: &[&str]) -> Self {
        for denied in denied {
            icacls(path, "/deny", &format!("*S-1-1-0:{denied}"));
        }
        Self { path }
    }

    #[cfg(not(windows))]
    fn with(path: &'a Path, mode: u32) -> Self {
        let permissions = fs::metadata(path).unwrap().permissions();
        let locked = std::os::unix::fs::PermissionsExt::from_mode(mode);
        fs::set_permissions(path, locked).unwrap();
        Self { path, permissions }
    }

    /// Whether the system really keeps this user from reading it.
    pub(crate) fn holds(&self) -> bool {
        let path = self.path;
        if path.is_dir() {
            fs::read_dir(path).is_err()
        } else {
            fs::File::open(path).is_err()
        }
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        #[cfg(windows)]
        icacls(self.path, "/remove:d", "*S-1-1-0");
        #[cfg(not(windows))]
        fs::set_permissions(self.path, self.permissions.clone()).unwrap();
    }
}

#[cfg(windows)]
fn icacls(path: &Path, option: &str, who: &str) {
    let mut command = std::process::Command::new("icacls");
    let output = command.arg(path).args([option, who]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// Write a WAV file with these samples.
pub(crate) fn write_samples(path: &Path, samples: &[i16]) {
    let size = u32::try_from(samples.len() * 2).unwrap();
    let mut file = Vec::new();
    for (name, number) in [(b"RIFF", 36 + size), (b"WAVE", 0), (b"fmt ", 16)] {
        file.extend(name);
        if name != b"WAVE" {
            file.extend(number.to_le_bytes());
        }
    }
    // PCM with one channel, at 44.1 kHz with 16 bits.
    file.extend([1, 1].map(u16::to_le_bytes).concat());
    file.extend([44_100, 88_200].map(u32::to_le_bytes).concat());
    file.extend([2, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    fs::write(path, file).unwrap();
}

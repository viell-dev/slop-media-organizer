//! Tell an MP4 file with a song from a video, without reading more than the list of its tracks.

use std::{
    fs::File,
    io::{self, BufReader, Read, Seek},
    path::Path,
};

/// The atoms that lead to the kind of a track, from the outermost one.
const PATH: [&[u8; 4]; 4] = [b"moov", b"trak", b"mdia", b"hdlr"];

/// Whether an MP4 file has sound and no video. One without a list of its tracks has neither.
pub(crate) fn has_only_sound(path: &Path) -> io::Result<bool> {
    let file = File::open(path)?;
    let end = file.metadata()?.len();
    let mut kinds = Vec::new();
    collect(&mut BufReader::new(file), end, &PATH, &mut kinds)?;
    Ok(kinds.contains(b"soun") && !kinds.contains(b"vide"))
}

/// Add the kind of each track from here to the `end` of the file or of the atom around it.
fn collect(
    reader: &mut BufReader<File>,
    end: u64,
    path: &[&[u8; 4]],
    kinds: &mut Vec<[u8; 4]>,
) -> io::Result<()> {
    let Some((wanted, inner)) = path.split_first() else {
        // The version, the flags and a number that is always zero come before the kind.
        reader.seek_relative(8)?;
        kinds.push(array(reader)?);
        return Ok(());
    };
    let mut start = reader.stream_position()?;
    while start + 8 <= end {
        let (size, name): ([u8; 4], [u8; 4]) = (array(reader)?, array(reader)?);
        let size = match u32::from_be_bytes(size) {
            0 => end - start,
            1 => u64::from_be_bytes(array(reader)?),
            size => size.into(),
        };
        let next = start.checked_add(size.max(8)).filter(|next| *next <= end);
        let Some(next) = next else {
            // The rest is missing, as in a file that is still being downloaded.
            break;
        };
        if name == **wanted {
            collect(reader, next, inner, kinds)?;
        }
        // Most atoms are small, so the next one is often in the buffer already.
        let ahead = next.checked_signed_diff(reader.stream_position()?);
        reader.seek_relative(ahead.ok_or(io::ErrorKind::InvalidData)?)?;
        start = next;
    }
    Ok(())
}

fn array<const N: usize>(reader: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

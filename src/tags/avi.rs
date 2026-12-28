//! The RIFF INFO fields of AVI files. The app reads them and can take them out, but does not write
//! them: programs do not agree on their encoding, nor on where they can be, and longer ones would
//! move the video, whose index can have absolute positions.

use std::{
    fs::File,
    io::{Seek, SeekFrom},
    ops::Range,
    path::Path,
};

use lofty::{config::ParseOptions, file::FileType, iff::wav::RiffInfoList};

use super::{Result, position::Positioned};

pub(super) const AVI: FileType = FileType::Custom("AVI");

/// The largest list that is read. A broken size must not take the video for fields.
const MOST: u64 = 16 << 20;

/// Where the fields are, without the name of their list.
fn list(file: &File) -> Result<Option<Range<u64>>> {
    let size = file.metadata()?.len();
    // The header of the file comes first. After the video, a large file goes on with other parts.
    let mut start = 12;
    while start + 12 <= size {
        let mut head = [0; 12];
        file.read_exact_at(&mut head, start)?;
        let [.., a, b, c, d] = head[..8] else {
            unreachable!("there are eight bytes")
        };
        let next = start + 8 + u64::from(u32::from_le_bytes([a, b, c, d]));
        if &head[..4] == b"LIST" && &head[8..] == b"INFO" {
            let list = start + 12..next;
            let is_sound = !list.is_empty() && next - start <= MOST && next <= size;
            return Ok(is_sound.then_some(list));
        }
        start = next.next_multiple_of(2);
    }
    Ok(None)
}

/// Read the fields of a file, if it has any that can be read.
pub(super) fn read(mut file: &File, options: ParseOptions) -> Result<Option<RiffInfoList>> {
    let Some(list) = list(file)? else {
        return Ok(None);
    };
    file.seek(SeekFrom::Start(list.start))?;
    // The video can be fine all the same.
    Ok(RiffInfoList::read_from(&mut file, list.end - list.start, options).ok())
}

/// Make the fields of a file padding, so that nothing has to move.
pub(super) fn remove(path: &Path) -> Result<()> {
    let file = File::options().read(true).write(true).open(path)?;
    while let Some(list) = list(&file)? {
        let start = list.start - 4;
        file.write_all_at(
            &vec![0; usize::try_from(list.end - start).unwrap_or(0)],
            start,
        )?;
        file.write_all_at(b"JUNK", start - 8)?;
    }
    Ok(())
}

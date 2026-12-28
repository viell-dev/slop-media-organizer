use super::{InfoValue, RIFFInfoListRef};
use crate::config::{ParsingMode, WriteOptions};
use crate::error::{
	FileEncodingError, FileParseError, SizeMismatchError, TagEncodingError, TooMuchDataError,
};
use crate::iff::chunk::{Chunks32, IFF_CHUNK_HEADER_SIZE};
use crate::iff::error::ChunkParseError;
use crate::iff::wav::error::WavParseError;
use crate::iff::wav::read::verify_wav;
use crate::iff::wav::tag::error::RiffInfoListEncodingError;
use crate::io::{Length, VerifiedFile};
use crate::util::io::FileLike;

use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;

use byteorder::{LittleEndian, WriteBytesExt};

/// The first chunk format is RIFF....WAVE
const FIRST_CHUNK_LEN: u32 = IFF_CHUNK_HEADER_SIZE + 4;

// TODO: Write JUNK chunk for padding
pub(super) fn write_riff_info<'a, F, I>(
	file: VerifiedFile<'_, F>,
	tag: &mut RIFFInfoListRef<'a, I>,
	write_options: WriteOptions,
) -> Result<(), FileEncodingError>
where
	F: FileLike,
	I: Iterator<Item = (&'a str, InfoValue<'a>)>,
{
	let mut file = file.into_inner();
	let original_stream_length = verify_wav(&mut file).map_err(FileParseError::from)?;

	let mut riff_info_bytes = Vec::new();
	create_riff_info(&mut tag.items, &mut riff_info_bytes).map_err(TagEncodingError::from)?;

	let stream_length = u64::from(original_stream_length) + u64::from(IFF_CHUNK_HEADER_SIZE);

	// File is lying about its length
	let Some(chunks_length) = stream_length.checked_sub(u64::from(FIRST_CHUNK_LEN)) else {
		return Err(SizeMismatchError.into());
	};
	if file.len()? < stream_length {
		return Err(SizeMismatchError.into());
	}

	file.seek(SeekFrom::Start(u64::from(FIRST_CHUNK_LEN)))?;

	// Without an existing tag, the new one goes to the end of the stream
	let original_info_list = find_info_list(
		&mut file,
		chunks_length,
		write_options.parse_options.parsing_mode,
	)
	.map_err(FileParseError::from)?
	.unwrap_or(stream_length..stream_length);

	let new_stream_length = u64::from(original_stream_length)
		- (original_info_list.end - original_info_list.start)
		+ riff_info_bytes.len() as u64;
	let Ok(new_stream_length) = u32::try_from(new_stream_length) else {
		return Err(TooMuchDataError.into());
	};

	file.splice(original_info_list, &riff_info_bytes)?;

	file.seek(SeekFrom::Start(4))?;
	file.write_u32::<LittleEndian>(new_stream_length)?;

	Ok(())
}

fn find_info_list<R>(
	data: &mut R,
	file_size: u64,
	parse_mode: ParsingMode,
) -> Result<Option<Range<u64>>, WavParseError>
where
	R: Read + Seek,
{
	let mut info = None;

	let mut chunks = Chunks32::<_, LittleEndian>::new(data, file_size);
	while let Some(mut chunk) = chunks.next(parse_mode)? {
		if &chunk.fourcc != b"LIST" {
			continue;
		}

		let mut list_type = [0; 4];
		chunk
			.read_exact(&mut list_type)
			.map_err(|e| ChunkParseError::from(e).with_fourcc(chunk.fourcc))?;

		if &list_type == b"INFO" {
			log::debug!(
				"Found existing RIFF INFO list, size: {} bytes",
				chunk.size()
			);

			// The reader takes the items of all of them
			if info.is_some() {
				return Err(WavParseError::message(
					"the file has several RIFF INFO lists",
				));
			}

			let start = chunk.start() + u64::from(FIRST_CHUNK_LEN);
			let end = start + u64::from(IFF_CHUNK_HEADER_SIZE) + chunk.size();
			info = Some(start..end);
		}
	}

	Ok(info)
}

pub(super) fn create_riff_info(
	items: &mut dyn Iterator<Item = (&str, InfoValue<'_>)>,
	bytes: &mut Vec<u8>,
) -> Result<(), RiffInfoListEncodingError> {
	let mut items = items.peekable();

	if items.peek().is_none() {
		log::debug!("No items to write, removing RIFF INFO list");
		return Ok(());
	}

	bytes.extend(b"LIST\0\0\0\0INFO");
	for (k, v) in items {
		let (payload, terminate) = match &v {
			InfoValue::Original(bytes) => (*bytes, false),
			InfoValue::Text(text) if text.is_empty() => continue,
			InfoValue::Text(text) => (text.as_bytes(), true),
		};
		let len = payload.len() + usize::from(terminate);
		bytes.extend(k.as_bytes());
		bytes.extend(&(len as u32).to_le_bytes());
		bytes.extend(payload);
		if terminate {
			bytes.push(0);
		}
		if !len.is_multiple_of(2) {
			bytes.push(0);
		}
	}

	let list_size = Vec::len(bytes) - IFF_CHUNK_HEADER_SIZE as usize;
	if list_size > u32::MAX as usize {
		return Err(TooMuchDataError.into());
	}

	log::debug!("Created RIFF INFO list, size: {} bytes", list_size);
	bytes[4..8].copy_from_slice(&(list_size as u32).to_le_bytes());

	Ok(())
}

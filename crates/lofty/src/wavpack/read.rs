use super::WavPackFile;
use super::properties::WavPackProperties;
use crate::config::{ParseOptions, ParsingMode};
use crate::error::{SizeMismatchError, TagParseError};
use crate::id3::v2::read::parse_id3v2;
use crate::id3::{ID3FindResults, find_id3v1, find_id3v2, skip_lyrics3};
use crate::wavpack::error::WavPackParseError;

use std::io::{Read, Seek, SeekFrom};

pub(super) fn read_from<R>(
	reader: &mut R,
	parse_options: ParseOptions,
) -> Result<WavPackFile, WavPackParseError>
where
	R: Read + Seek,
{
	let current_pos = reader.stream_position()?;
	let mut stream_length = reader.seek(SeekFrom::End(0))?;
	reader.seek(SeekFrom::Start(current_pos))?;

	let mut id3v2_tag = None;
	let mut id3v1_tag = None;
	let mut audio_start = 0;

	// ID3v2 tags are unsupported in WavPack files, but still possible
	if let Some(ID3FindResults {
		header,
		content,
		range: _,
	}) =
		find_id3v2(reader, parse_options.read_tags, parse_options).map_err(TagParseError::from)?
	{
		log::warn!("Encountered an ID3v2 tag. This tag cannot be rewritten to the WavPack file!");

		audio_start = u64::from(header.full_tag_size());
		stream_length = stream_length
			.checked_sub(audio_start)
			.ok_or(SizeMismatchError)?;

		if let Some(content) = content {
			let reader = &mut &*content;
			id3v2_tag =
				Some(parse_id3v2(reader, header, parse_options).map_err(TagParseError::from)?);
		}
	}
	let mut ape_tag = None;

	// Many of these tags have a blank year, which is no reason to reject the file.
	if let Some(ID3FindResults {
		header: _,
		content,
		range,
	}) = find_id3v1(reader, parse_options.read_tags, ParsingMode::Relaxed)
		.map_err(TagParseError::from)?
	{
		id3v1_tag = content;
		let Some(new_stream_length) = stream_length.checked_sub(range.end - range.start) else {
			return Err(SizeMismatchError.into());
		};

		stream_length = new_stream_length;
	}
	let end = reader.stream_position()?;
	stream_length = stream_length.saturating_sub(end - skip_lyrics3(reader, parse_options)?);

	// Next, search for an APE tag footer
	//
	// Starts with ['A', 'P', 'E', 'T', 'A', 'G', 'E', 'X']
	// Exactly 32 bytes long
	// Strongly recommended to be at the end of the file
	reader.seek(SeekFrom::Current(-32))?;

	if let (tag, Some(header)) = crate::ape::tag::read::read_ape_tag(reader, true, parse_options)
		.map_err(TagParseError::from)?
	{
		stream_length -= u64::from(header.size);
		ape_tag = tag;
	}

	Ok(WavPackFile {
		id3v1_tag,
		id3v2_tag,
		ape_tag,
		properties: if parse_options.read_properties {
			super::properties::read_properties(
				reader,
				audio_start,
				stream_length,
				parse_options.parsing_mode,
			)?
		} else {
			WavPackProperties::default()
		},
	})
}

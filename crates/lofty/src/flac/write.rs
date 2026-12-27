use super::block::{BLOCK_ID_PADDING, BLOCK_ID_PICTURE, BLOCK_ID_VORBIS_COMMENTS, Block};
use super::read::verify_flac;
use crate::config::WriteOptions;
use crate::error::{FileEncodingError, FileParseError, SizeMismatchError, TagParseError};
use crate::id3::find_id3v2;
use crate::io::VerifiedFile;
use crate::macros::try_vec;
use crate::ogg::tag::VorbisCommentsRef;
use crate::ogg::tag::read::verify_comments;
use crate::picture::{Picture, PictureInformation};
use crate::util::io::{FileLike, Length};

use std::borrow::Cow;
use std::io::{Read, Seek};
use std::iter::Peekable;

use byteorder::{LittleEndian, ReadBytesExt};

pub(crate) fn write_to_inner<'a, F, II, IP>(
	file: VerifiedFile<'_, F>,
	tag: &mut VorbisCommentsRef<'a, II, IP>,
	write_options: WriteOptions,
) -> Result<(), FileEncodingError>
where
	F: FileLike,
	II: Iterator<Item = (&'a str, &'a str)>,
	IP: Iterator<Item = (&'a Picture, PictureInformation)>,
{
	let mut file = file.into_inner();

	file.rewind()?;

	// We don't actually need the ID3v2 tag, but reading it will seek to the end of it if it exists
	find_id3v2(&mut file, false, write_options.parse_options).map_err(TagParseError::from)?;

	let mut stream_info = verify_flac(&mut file).map_err(FileParseError::from)?;

	let mut is_last_block = stream_info.last;
	let mut has_blocks_to_remove = false;
	let mut old_padding = 0;

	stream_info.last = false; // Determined later

	let mut metadata_range = stream_info.start..stream_info.end;
	let mut blocks = vec![stream_info];
	while !is_last_block {
		let mut skip = false;
		let mut block = Block::read(&mut file, |ty| match ty {
			BLOCK_ID_PICTURE => {
				has_blocks_to_remove = true;
				skip = true;
				false
			},
			_ => true,
		})
		.map_err(FileParseError::from)?;

		// Retain the original vendor string
		if block.ty == BLOCK_ID_VORBIS_COMMENTS {
			let reader = &mut &block.content[..];

			let vendor_len = reader.read_u32::<LittleEndian>()?;
			if vendor_len as usize > reader.len() {
				return Err(SizeMismatchError.into());
			}

			let mut vendor_raw = try_vec![0; vendor_len as usize]?;
			reader.read_exact(&mut vendor_raw)?;
			verify_comments(reader).map_err(TagParseError::from)?;

			match String::from_utf8(vendor_raw) {
				Ok(vendor_str) => tag.vendor = Cow::Owned(vendor_str),
				// TODO: Error on strict?
				Err(_) => {
					log::warn!("FLAC vendor string is not valid UTF-8, not re-using");
					tag.vendor = Cow::Borrowed("");
				},
			}

			has_blocks_to_remove = true;
			skip = true;
		}

		// Anything else in a `PADDING` block is not space. Its size can be wrong, so that it has the
		// start of the audio.
		if block.ty == BLOCK_ID_PADDING && block.content.iter().all(|byte| *byte == 0) {
			old_padding += block.content.len() as u64;
			skip = true;
		}

		is_last_block = block.last;
		metadata_range.end = block.end;

		if !skip {
			// Last block determined later
			block.last = false;
			blocks.push(block);
		}
	}

	let mut comments_peek = (&mut tag.items).peekable();
	let mut pictures_peek = (&mut tag.pictures).peekable();

	let has_comments = comments_peek.peek().is_some();
	let has_pictures = pictures_peek.peek().is_some();

	// Attempting to strip an already empty file
	if !has_blocks_to_remove && !has_comments && !has_pictures {
		log::debug!("Nothing to do");
		return Ok(());
	}

	blocks.extend(encode_tag(&tag.vendor, comments_peek, pictures_peek)?);

	let padding = padding_size(
		blocks.iter().map(|block| u64::from(block.len())).sum(),
		metadata_range.end - metadata_range.start,
		write_options
			.preferred_padding
			.map(|size| old_padding.max(size.get().into())),
		file.len()?,
	);
	if let Some(padding) = padding {
		let padding = usize::try_from(padding).map_err(|_| SizeMismatchError)?;

		// `PADDING` always goes last
		blocks.push(Block::new_padding(padding)?);
	}

	if let Some(block) = blocks.last_mut() {
		block.last = true;
	}

	let mut encoded_metadata = Vec::new();
	for block in blocks {
		block.write_to(&mut encoded_metadata)?;
		log::trace!(
			"Wrote a block (ty: {}, size: {})",
			block.ty,
			block.content.len()
		);
	}

	file.splice(metadata_range, &encoded_metadata)?;

	Ok(())
}

/// How large a `PADDING` block has to be after `len` bytes of other blocks, if there is to be one
///
/// If possible, all blocks together are as long as before, so that the audio can stay where it is.
/// Otherwise, there is as much padding as `wanted`. This is also so if the metadata has become so
/// much shorter that the space is worth moving the audio.
fn padding_size(len: u64, old_len: u64, wanted: Option<u64>, file_len: u64) -> Option<u64> {
	const LEAST_TO_FREE: u64 = 64 << 10;
	const MOST_TO_KEEP: u64 = 1 << 20;

	let wanted = wanted?;
	if len == old_len {
		return None;
	}

	let kept = wanted + (file_len / 100).clamp(LEAST_TO_FREE, MOST_TO_KEEP);
	let left = old_len
		.checked_sub(len + Block::BLOCK_HEADER_SIZE as u64)
		.filter(|left| *left <= kept);

	Some(left.unwrap_or(wanted).min(Block::MAX_CONTENT_SIZE.into()))
}

fn encode_tag<'a, II, IP>(
	vendor: &str,
	mut comments_peek: Peekable<&mut II>,
	pictures_peek: Peekable<&mut IP>,
) -> Result<Vec<Block>, FileEncodingError>
where
	II: Iterator<Item = (&'a str, &'a str)>,
	IP: Iterator<Item = (&'a Picture, PictureInformation)>,
{
	let mut metadata_blocks = Vec::new();

	if comments_peek.peek().is_some() {
		metadata_blocks.push(Block::new_comments(vendor, &mut comments_peek)?);
	}

	for (picture, info) in pictures_peek {
		metadata_blocks.push(Block::new_picture(picture, info)?);
	}

	Ok(metadata_blocks)
}

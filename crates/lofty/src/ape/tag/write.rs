use super::ApeTagRef;
use super::item::ApeItemRef;
use crate::ape::ApeTag;
use crate::ape::constants::APE_PREAMBLE;
use crate::ape::tag::error::{ApeTagEncodingError, ApeTagParseError};
use crate::ape::tag::header::{CONTAINS_FOOTER, CONTAINS_HEADER, IS_HEADER, READ_ONLY};
use crate::ape::tag::read;
use crate::config::WriteOptions;
use crate::error::{
	FileEncodingError, FileParseError, SizeMismatchError, TagEncodingError, TagParseError,
	TooMuchDataError,
};
use crate::id3::{find_id3v1, find_id3v2, find_lyrics3};
use crate::io::VerifiedFile;
use crate::tag::item::ItemValueRef;
use crate::util::io::FileLike;

use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::ops::Range;

use byteorder::{LittleEndian, WriteBytesExt};

#[allow(clippy::shadow_unrelated)]
pub(crate) fn write_to<'a, F, I>(
	file: VerifiedFile<'_, F>,
	tag_ref: &mut ApeTagRef<'a, I>,
	write_options: WriteOptions,
) -> Result<(), FileEncodingError>
where
	I: Iterator<Item = ApeItemRef<'a>>,
	F: FileLike,
{
	let mut file = file.into_inner();

	let mut original_tags = find_existing_ape_tags(&mut file, write_options)?;

	// Preserve any metadata marked as read only
	let tag;
	if let Some(read_only) = original_tags.read_only.take() {
		tag = create_ape_tag(
			tag_ref,
			read_only.items.iter().map(Into::into),
			write_options,
		)
		.map_err(TagEncodingError::from)?;
	} else {
		tag = create_ape_tag(tag_ref, std::iter::empty(), write_options)
			.map_err(TagEncodingError::from)?;
	}

	// There is nothing to remove or write
	if original_tags.footer.is_none() && tag.is_empty() {
		return Ok(());
	}

	write_tag(original_tags, tag, &mut file)
}

struct ApeTags {
	read_only: Option<ApeTag>,
	footer: Option<Range<usize>>,
	write_position: u64,
}

fn find_existing_ape_tags<F>(
	file: &mut F,
	write_options: WriteOptions,
) -> Result<ApeTags, FileParseError>
where
	F: FileLike,
{
	// We don't actually need the ID3v2 tag, but reading it will seek to the end of it if it exists
	find_id3v2(file, false, write_options.parse_options).map_err(TagParseError::from)?;

	let mut ape_preamble = [0; 8];
	file.read_exact(&mut ape_preamble)?;

	// We have to check the APE tag for any read only items first
	let mut read_only = None;

	// An APE tag in the beginning of a file is against the spec. It would go on saying what it says
	// now, beside the new one at the end.
	if &ape_preamble == APE_PREAMBLE {
		let error = ApeTagParseError::message("the tag is at the start of the file");
		return Err(TagParseError::from(error).into());
	}

	// Skip over ID3v1 and Lyrics3 tags
	find_id3v1(file, false, write_options.parse_options.parsing_mode)
		.map_err(TagParseError::from)?;
	find_lyrics3(file, false, write_options.parse_options)?;

	// In case there's no ape tag already, this is the spot it belongs
	let ape_position = file.stream_position()?;

	// Now search for an APE tag at the end
	file.seek(SeekFrom::Current(-32))?;

	let mut footer_tag_location = None;

	// Also check this tag for any read only items
	let start = file.stream_position()? as usize + 32;
	if let (Some(mut existing_tag), Some(header)) =
		read::read_ape_tag(file, true, write_options.parse_options).map_err(TagParseError::from)?
	{
		if write_options.respect_read_only {
			existing_tag.items.retain(|i| i.read_only);

			if !existing_tag.items.is_empty() {
				read_only = Some(existing_tag);
			}
		}

		// Since the "start" was really at the end of the tag, this sanity check seems necessary
		let size = header.size;
		let Some(start) = start.checked_sub(size as usize) else {
			return Err(SizeMismatchError.into());
		};

		// Everything in this range is replaced, so it has to be the tag that was read
		file.seek(SeekFrom::Start(start as u64))?;
		let mut existing_tag = Vec::new();
		file.take(u64::from(size)).read_to_end(&mut existing_tag)?;
		verify_tag(&existing_tag).map_err(TagParseError::from)?;

		footer_tag_location = Some(start..start + size as usize);
	}

	Ok(ApeTags {
		read_only,
		footer: footer_tag_location,
		write_position: ape_position,
	})
}

/// Check that a tag is what its footer says: a header if it has one, and the items up to the footer
///
/// The reader goes by the footer alone. It leaves out items that aren't counted and later ones with
/// the same key, and takes audio for a header that isn't there.
fn verify_tag(tag: &[u8]) -> Result<(), ApeTagParseError> {
	fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
		let bytes = bytes.get(at..at + 4)?;
		Some(u32::from_le_bytes(bytes.try_into().ok()?))
	}

	/// The key of the first item, and what follows the item
	fn split_item(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
		let size = u32_at(bytes, 0)? as usize;
		let rest = bytes.get(8..)?;
		let key_len = rest.iter().position(|byte| *byte == 0)?;
		let (key, value) = rest.split_at(key_len);
		Some((key, value.get(1..)?.get(size..)?))
	}

	const VERSION: usize = 8;
	const ITEM_COUNT: usize = 16;
	const FLAGS: usize = 20;

	let damaged = || ApeTagParseError::message("the tag is damaged, writing it would lose data");

	let (mut items, footer) = tag.split_last_chunk::<32>().ok_or_else(damaged)?;
	let flags = u32_at(footer, FLAGS).ok_or_else(damaged)?;
	if u32_at(footer, VERSION) == Some(2000) && flags & CONTAINS_HEADER != 0 {
		let (header, rest) = items.split_first_chunk::<32>().ok_or_else(damaged)?;
		if header[..FLAGS] != footer[..FLAGS] {
			return Err(damaged());
		}
		items = rest;
	}

	let mut keys = Vec::new();
	for _ in 0..u32_at(footer, ITEM_COUNT).ok_or_else(damaged)? {
		let (key, rest) = split_item(items).ok_or_else(damaged)?;
		keys.push(key.to_ascii_lowercase());
		items = rest;
	}
	if !items.is_empty() {
		return Err(damaged());
	}

	let item_count = keys.len();
	keys.sort_unstable();
	keys.dedup();
	if keys.len() != item_count {
		return Err(ApeTagParseError::message(
			"the tag has several items with the same key",
		));
	}

	Ok(())
}

fn write_tag<F>(ape_tags: ApeTags, new_tag: Vec<u8>, file: &mut F) -> Result<(), FileEncodingError>
where
	F: FileLike,
{
	file.rewind()?;

	let mut file_bytes = Vec::new();
	file.read_to_end(&mut file_bytes)?;

	// Write the tag in the appropriate place
	if let Some(range) = ape_tags.footer {
		file_bytes.splice(range, new_tag);
	} else {
		file_bytes.splice(
			ape_tags.write_position as usize..ape_tags.write_position as usize,
			new_tag,
		);
	}

	file.rewind()?;
	file.truncate(0)?;
	file.write_all(&file_bytes)?;

	Ok(())
}

pub(super) fn create_ape_tag<'a, 'b, I, R>(
	tag: &mut ApeTagRef<'a, I>,
	mut read_only: R,
	write_options: WriteOptions,
) -> Result<Vec<u8>, ApeTagEncodingError>
where
	I: Iterator<Item = ApeItemRef<'a>>,
	R: Iterator<Item = ApeItemRef<'b>>,
{
	let items = &mut tag.items;
	let mut peek = items.peekable();

	// Unnecessary to write anything if there's no metadata
	if peek.peek().is_none() {
		return Ok(Vec::<u8>::new());
	}

	if read_only.next().is_some() && write_options.respect_read_only {
		// TODO: Implement retaining read only items
		log::warn!("Retaining read only items is not supported yet");
		drop(read_only);
	}

	let mut tag_write = Cursor::new(Vec::<u8>::new());

	let mut item_count = 0_u32;

	for item in peek {
		let (mut flags, value) = match item.value {
			ItemValueRef::Binary(value) => {
				tag_write.write_u32::<LittleEndian>(value.len() as u32)?;

				(1_u32 << 1, value)
			},
			ItemValueRef::Text(ref value) => {
				tag_write.write_u32::<LittleEndian>(value.len() as u32)?;

				(0_u32, value.as_bytes())
			},
			ItemValueRef::Locator(value) => {
				tag_write.write_u32::<LittleEndian>(value.len() as u32)?;

				(2_u32 << 1, value.as_bytes())
			},
		};

		if item.read_only {
			flags |= 1_u32
		}

		tag_write.write_u32::<LittleEndian>(flags)?;
		tag_write.write_all(item.key.as_bytes())?;
		tag_write.write_u8(0)?;
		tag_write.write_all(value)?;

		item_count += 1;
	}

	let size = tag_write.get_ref().len();

	if size as u64 + 32 > u64::from(u32::MAX) {
		return Err(TooMuchDataError.into());
	}

	let mut footer = [0_u8; 32];
	let mut footer = Cursor::new(&mut footer[..]);

	footer.write_all(APE_PREAMBLE)?;
	// This is the APE tag version
	// Even if we read a v1 tag, we end up adding a header anyway
	footer.write_u32::<LittleEndian>(2000)?;
	// The total size includes the 32 bytes of the footer
	footer.write_u32::<LittleEndian>((size + 32) as u32)?;
	footer.write_u32::<LittleEndian>(item_count)?;
	// Bit 29 unset: this is the footer
	// Bit 30 set: tag contains a footer
	// Bit 31 set: tag contains a header
	let mut footer_flags = CONTAINS_FOOTER | CONTAINS_HEADER;

	if tag.read_only {
		// Bit 0 set: tag is read only
		footer_flags |= READ_ONLY
	}

	footer.write_u32::<LittleEndian>(footer_flags)?;
	// The header/footer must end in 8 bytes of zeros
	footer.write_u64::<LittleEndian>(0)?;

	tag_write.write_all(footer.get_ref())?;

	let mut tag_write = tag_write.into_inner();

	// The header is exactly the same as the footer, except for the flags
	// Just reuse the footer and overwrite the flags
	footer.seek(SeekFrom::Current(-12))?;
	// Bit 29 set: this is the header
	// Bit 30 set: tag contains a footer
	// Bit 31 set: tag contains a header
	let mut header_flags = IS_HEADER | CONTAINS_FOOTER | CONTAINS_HEADER;

	if tag.read_only {
		// Bit 0 set: tag is read only
		header_flags |= READ_ONLY
	}

	footer.write_u32::<LittleEndian>(header_flags)?;

	let header = footer.into_inner();

	tag_write.splice(0..0, header.to_vec());

	Ok(tag_write)
}

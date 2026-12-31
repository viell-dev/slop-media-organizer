use crate::config::WriteOptions;
use crate::error::{
	FileEncodingError, FileParseError, TagEncodingError, TagParseError, TooMuchDataError,
};
use crate::file::FileType;
use crate::io::{Truncate, VerifiedFile};
use crate::macros::try_vec;
use crate::ogg::constants::{OPUSTAGS, VORBIS_COMMENT_HEAD};
use crate::ogg::flac;
use crate::ogg::read::verify_single_stream;
use crate::ogg::tag::VorbisCommentsRef;
use crate::ogg::tag::error::VorbisCommentsEncodingError;
use crate::ogg::tag::read::verify_comments;
use crate::ogg::verify_signature;
use crate::picture::{Picture, PictureInformation};
use crate::util::io::FileLike;
use crate::util::text::utf8_or_legacy;

use std::borrow::Cow;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};

use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use ogg_pager::{
	CONTAINS_FIRST_PAGE_OF_BITSTREAM, MAX_WRITTEN_CONTENT_SIZE, Packets, Page, PageHeader,
};

pub(in crate::ogg) fn write<'a, F, II, IP>(
	file: VerifiedFile<'_, F>,
	tag: &mut VorbisCommentsRef<'a, II, IP>,
	write_options: WriteOptions,
) -> Result<(), FileEncodingError>
where
	F: FileLike,
	II: Iterator<Item = (&'a str, &'a str)>,
	IP: Iterator<Item = (&'a Picture, PictureInformation)>,
{
	// TODO: Would be nice if we didn't have to read just to seek and reread immediately
	let format = file.format();
	let mut file = file.into_inner();

	// Read the first page header to get the stream serial number
	let start = file.stream_position()?;
	let first_page_header = PageHeader::read(&mut file).map_err(FileParseError::from)?;

	let stream_serial = first_page_header.stream_serial;

	file.seek(SeekFrom::Start(start))?;

	let (mut packets, remainder_page) = if format == FileType::OggFlac {
		let (mut packets, _) = flac::headers(&mut file, &first_page_header)?;
		flac::pictures(&mut packets, &mut tag.pictures)?;
		(packets, None)
	} else {
		if format == FileType::Speex {
			verify_single_stream(&mut file)?;
		}
		let count = if format == FileType::Vorbis { 3 } else { 2 };
		Packets::read_count(&mut file, count).map_err(FileParseError::from)?
	};

	let end = file.stream_position()?;
	file.seek(SeekFrom::Start(start))?;
	refuse_damage(&mut file, end, remainder_page.is_some(), format)?;

	let mut remaining_file_content = Vec::new();
	file.read_to_end(&mut remaining_file_content)?;

	let comment_packet = packets
		.get(1)
		.ok_or_else(|| FileParseError::message(None, "missing comment packet"))?;

	let comment_signature = match format {
		FileType::Opus => OPUSTAGS,
		FileType::Vorbis => VORBIS_COMMENT_HEAD,
		FileType::Speex => &[],
		// The block header was checked along with the other FLAC headers.
		FileType::OggFlac => &comment_packet[..4],
		_ => unreachable!("file type verified beforehand"),
	};

	// Retain the file's vendor string
	verify_signature(comment_packet, comment_signature)?;
	let md_reader = &mut &comment_packet[comment_signature.len()..];

	let vendor_len = md_reader.read_u32::<LittleEndian>()?;
	let mut vendor = try_vec![0; vendor_len as usize]?;
	md_reader.read_exact(&mut vendor)?;
	verify_comments(md_reader).map_err(TagParseError::from)?;

	tag.vendor = Cow::Owned(utf8_or_legacy(vendor));

	let add_framing_bit = format == FileType::Vorbis;
	let new_metadata_packet = if format == FileType::OggFlac {
		let bytes = create_metadata_packet(tag, &[], false, write_options.preferred_padding(0))
			.map_err(TagEncodingError::from)?;
		flac::block(comment_packet[0], &bytes)?
	} else {
		create_metadata_packet(tag, comment_signature, add_framing_bit, write_options)
			.map_err(TagEncodingError::from)?
	};

	// Replace the old comment packet
	packets.set(1, new_metadata_packet);

	file.rewind()?;
	file.truncate(0)?;

	let pages_written = packets
		.write_to(
			&mut file,
			stream_serial,
			0,
			CONTAINS_FIRST_PAGE_OF_BITSTREAM,
		)
		.map_err(|e| FileEncodingError::new(format, e.into()))? as u32;

	let mut idx = 0;
	if let Some(mut page) = remainder_page {
		// This page is a new one, so it has no checksum yet
		page.gen_crc();
		write_page(&mut file, page, pages_written + idx)?;
		idx += 1;
	}

	let mut remaining_pages = Cursor::new(&remaining_file_content[..]);
	let mut written = 0;
	while let Ok(page) = Page::read(&mut remaining_pages) {
		// Each link in a chain starts its own numbering. Copy the rest byte for byte.
		if page.header().stream_serial != stream_serial
			|| page.header().header_type_flag() & CONTAINS_FIRST_PAGE_OF_BITSTREAM != 0
		{
			break;
		}
		write_page(&mut file, page, pages_written + idx)?;
		idx += 1;
		written = remaining_pages.position() as usize;
	}

	// Keep what is not a page, such as an ID3v1 tag, or the rest of the stream after a broken page
	file.write_all(&remaining_file_content[written..])?;

	log::trace!("wrote {} pages", pages_written + idx);

	Ok(())
}

/// The header pages up to `end` are written anew, with right checksums. That repairs damaged comments,
/// but must not hide damaged sound on the last page, nor take a page that breaks off for a whole one:
/// players skip that, and find the next page inside of it.
fn refuse_damage<R: Read + Seek>(
	file: &mut R,
	end: u64,
	has_sound: bool,
	format: FileType,
) -> Result<(), FileParseError> {
	while file.stream_position()? < end {
		let mut page = Page::read(file)?;
		let stated = page.header().checksum();
		page.gen_crc();
		if page.header().checksum() == stated {
			continue;
		}

		// The next page can also begin in the last three bytes of this one
		let after = file.stream_position()?;
		let mut bytes = page.as_bytes();
		file.by_ref().take(3).read_to_end(&mut bytes)?;
		file.seek(SeekFrom::Start(after))?;

		let breaks_off = bytes[4..].windows(4).any(|part| part == b"OggS");
		if breaks_off || (has_sound && after == end) {
			return Err(FileParseError::message(
				Some(format),
				"the start of the file is damaged",
			));
		}
	}
	Ok(())
}

fn write_page<W: Write>(writer: &mut W, mut page: Page, seq_number: u32) -> std::io::Result<()> {
	// Players skip a page with a wrong checksum. They have to do so afterwards, so its error stays
	let stated = page.header().checksum();
	page.gen_crc();
	let error = page.header().checksum() ^ stated;

	page.header_mut().sequence_number = seq_number;
	page.gen_crc();
	let checksum = page.header().checksum() ^ error;
	let mut bytes = page.as_bytes();
	bytes[22..26].copy_from_slice(&checksum.to_le_bytes());
	writer.write_all(&bytes)?;

	Ok(())
}

pub(in crate::ogg) fn create_metadata_packet<'a, II, IP>(
	tag: &mut VorbisCommentsRef<'a, II, IP>,
	comment_signature: &[u8],
	add_framing_bit: bool,
	write_options: WriteOptions,
) -> Result<Vec<u8>, VorbisCommentsEncodingError>
where
	II: Iterator<Item = (&'a str, &'a str)>,
	IP: Iterator<Item = (&'a Picture, PictureInformation)>,
{
	let mut new_comment_packet = Cursor::new(Vec::new());

	let vendor_bytes = tag.vendor.as_bytes();
	new_comment_packet.write_all(comment_signature)?;
	new_comment_packet.write_u32::<LittleEndian>(vendor_bytes.len() as u32)?;
	new_comment_packet.write_all(vendor_bytes)?;

	// Zero out the item count for later
	let item_count_pos = new_comment_packet.stream_position()?;
	new_comment_packet.write_u32::<LittleEndian>(0)?;

	let mut count = 0;
	create_comments(&mut new_comment_packet, &mut count, &mut tag.items)?;
	create_pictures(&mut new_comment_packet, &mut count, &mut tag.pictures)?;

	// Seek back and write the item count
	new_comment_packet.seek(SeekFrom::Start(item_count_pos))?;
	new_comment_packet.write_u32::<LittleEndian>(count)?;

	if add_framing_bit {
		// OGG Vorbis makes use of a "framing bit" to
		// separate the header packets
		//
		// https://xiph.org/vorbis/doc/Vorbis_I_spec.html#x1-590004
		new_comment_packet.get_mut().push(1);
	}

	if let Some(preferred_padding) = write_options.preferred_padding {
		let current_len = new_comment_packet.get_ref().len();

		// Always align padding to page boundaries
		let page_boundary = (current_len + preferred_padding.get() as usize)
			.div_ceil(MAX_WRITTEN_CONTENT_SIZE)
			* MAX_WRITTEN_CONTENT_SIZE;

		let padding_size = page_boundary - current_len;
		log::debug!(
			"padding comment packet with {padding_size} bytes \
			 (preferred_padding={preferred_padding})"
		);

		let padding = try_vec![0; padding_size]?;
		new_comment_packet.get_mut().extend(padding);
	}

	Ok(new_comment_packet.into_inner())
}

/// Write the comments, also those with an empty value, which other programs leave in files
pub(crate) fn create_comments(
	packet: &mut impl Write,
	count: &mut u32,
	items: &mut dyn Iterator<Item = (&str, &str)>,
) -> Result<(), VorbisCommentsEncodingError> {
	for (k, v) in items {
		let comment = format!("{k}={v}");
		let comment_bytes = comment.as_bytes();

		let Ok(bytes_len) = u32::try_from(comment_bytes.len()) else {
			return Err(TooMuchDataError.into());
		};

		*count += 1;

		packet.write_u32::<LittleEndian>(bytes_len)?;
		packet.write_all(comment_bytes)?;
	}

	Ok(())
}

fn create_pictures(
	packet: &mut impl Write,
	count: &mut u32,
	pictures: &mut dyn Iterator<Item = (&Picture, PictureInformation)>,
) -> Result<(), VorbisCommentsEncodingError> {
	const PICTURE_KEY: &str = "METADATA_BLOCK_PICTURE=";

	for (pic, info) in pictures {
		let picture = pic.as_flac_bytes(info, true);

		let Ok(bytes_len) = u32::try_from(picture.len() + PICTURE_KEY.len()) else {
			return Err(TooMuchDataError.into());
		};

		*count += 1;

		packet.write_u32::<LittleEndian>(bytes_len)?;
		packet.write_all(PICTURE_KEY.as_bytes())?;
		packet.write_all(&picture)?;
	}

	Ok(())
}

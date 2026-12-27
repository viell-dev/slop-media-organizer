use super::verify_signature;
use crate::config::ParseOptions;
use crate::error::{FileParseError, TagParseError};
use crate::ogg::tag::read::OGGTags;

use std::io::{Read, Seek, SeekFrom};

use ogg_pager::{Packets, PageHeader};

/// Check that the comments follow the first page, and not the first page of another stream
///
/// This is for formats whose comments have no signature that would tell the difference. A file with
/// several streams side by side starts with the first page of each one.
pub(super) fn verify_single_stream<T>(data: &mut T) -> Result<(), FileParseError>
where
	T: Read + Seek,
{
	let start = data.stream_position()?;

	let first = PageHeader::read(data)?;
	data.seek(SeekFrom::Current(first.content_size() as i64))?;
	let second = PageHeader::read(data)?;

	data.seek(SeekFrom::Start(start))?;

	if first.stream_serial != second.stream_serial {
		return Err(FileParseError::message(None, "found more than one stream"));
	}

	Ok(())
}

pub(crate) fn read_from<T>(
	data: &mut T,
	header_sig: &[u8],
	comment_sig: &[u8],
	packets_to_read: isize,
	parse_options: ParseOptions,
) -> Result<OGGTags, FileParseError>
where
	T: Read + Seek,
{
	debug_assert!(packets_to_read >= 2);

	// TODO: Would be nice if we didn't have to read just to seek and reread immediately
	let start = data.stream_position()?;
	let first_page_header = PageHeader::read(data)?;

	data.seek(SeekFrom::Start(start))?;

	if comment_sig.is_empty() {
		verify_single_stream(data)?;
	}

	// Read the header packets
	let (packets, _remainder) = Packets::read_count(data, packets_to_read)?;

	let identification_packet = packets
		.get(0)
		.ok_or_else(|| FileParseError::message(None, "missing identification packet"))?;
	verify_signature(identification_packet, header_sig)?;

	if !parse_options.read_tags {
		return Ok((None, first_page_header, packets));
	}

	let mut metadata_packet = packets
		.get(1)
		.ok_or_else(|| FileParseError::message(None, "missing comment packet"))?;
	verify_signature(metadata_packet, comment_sig)?;

	// Remove the signature from the packet
	metadata_packet = &metadata_packet[comment_sig.len()..];

	let reader = &mut metadata_packet;
	let tag = super::tag::read::read_comments(reader, reader.len() as u64, parse_options)
		.map_err(TagParseError::from)?;

	Ok((Some(tag), first_page_header, packets))
}

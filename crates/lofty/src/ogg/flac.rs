//! FLAC in Ogg (RFC 9639 section 10.1). Each metadata block has a packet of its own.

use super::tag::{VorbisComments, read::read_comments};
use super::{chain, find_last_page};
use crate::config::ParseOptions;
use crate::error::{FileEncodingError, FileParseError, TagParseError, TooMuchDataError};
use crate::file::FileType;
use crate::flac::{FlacProperties, properties::read_properties};
use crate::picture::{Picture, PictureInformation};
use crate::properties::FileProperties;
use crate::util::math::RoundedDivision;
use lofty_attr::LoftyFile;
use ogg_pager::{CONTAINS_FIRST_PAGE_OF_BITSTREAM, Packets, PageHeader};
use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

/// An Ogg stream carrying FLAC audio.
#[derive(LoftyFile)]
#[lofty(read_fn = "Self::read_from")]
pub struct OggFlacFile {
	/// The comments and pictures of the first stream.
	#[lofty(tag_type = "VorbisComments")]
	pub(crate) vorbis_comments_tag: VorbisComments,
	pub(crate) properties: FileProperties,
}

fn invalid() -> FileParseError {
	FileParseError::message(Some(FileType::OggFlac), "invalid Ogg FLAC headers")
}

pub(super) fn identification(packet: &[u8]) -> Result<(FlacProperties, u16), FileParseError> {
	if packet.len() != 51
		|| !packet.starts_with(b"\x7fFLAC\x01\0")
		|| &packet[9..17] != b"fLaC\0\0\0\x22"
	{
		return Err(invalid());
	}
	let count = u16::from_be_bytes([packet[7], packet[8]]);
	let info = read_properties(&mut &packet[17..], 0, 0)?;
	if info.sample_rate() == 0 {
		return Err(invalid());
	}
	Ok((info, count))
}

/// The count can be unknown. In either case stop at the last metadata block, before
/// the first audio page, and check that each block fills its packet exactly.
pub(super) fn headers(
	data: &mut (impl Read + Seek),
	first: &PageHeader,
) -> Result<(Packets, FlacProperties), FileParseError> {
	if first.header_type_flag() != CONTAINS_FIRST_PAGE_OF_BITSTREAM
		|| first.abgp != 0
		|| first.segments() != [51]
	{
		return Err(invalid());
	}
	let (packets, remainder) = Packets::read_until(data, |n, packet| {
		n > 1 && packet.first().is_none_or(|byte| byte & 0x80 != 0)
	})?;
	let (info, count) = identification(packets.get(0).ok_or_else(invalid)?)?;
	if remainder.is_some() || (count != 0 && packets.len() != usize::from(count) + 1) {
		return Err(invalid());
	}
	for (i, packet) in packets.iter().enumerate().skip(1) {
		let Some(&[id, a, b, c]) = packet.first_chunk() else {
			return Err(invalid());
		};
		let kind = id & 0x7f;
		if i == 1 && kind != 4 {
			return Err(FileParseError::message(
				Some(FileType::OggFlac),
				"expected a Vorbis comment after the FLAC stream information",
			));
		}
		if matches!(kind, 0 | 127)
			|| (kind == 4 && i != 1)
			|| u32::from_be_bytes([0, a, b, c]) as usize != packet.len() - 4
		{
			return Err(invalid());
		}
	}
	Ok((packets, info))
}

impl OggFlacFile {
	fn read_from<R: Read + Seek>(
		data: &mut R,
		options: ParseOptions,
	) -> Result<Self, FileParseError> {
		let first = PageHeader::read(data)?;
		data.seek(SeekFrom::Start(first.start))?;
		let (packets, info) = headers(data, &first)?;
		let mut comments = VorbisComments::default();
		if options.read_tags {
			let mut raw = &packets.get(1).ok_or_else(invalid)?[4..];
			let len = raw.len() as u64;
			comments = read_comments(&mut raw, len, options).map_err(TagParseError::from)?;
			// Present the separate picture blocks first, so the writer can put them back.
			let mut pictures = Vec::new();
			let mut headers = Vec::new();
			for block in packets.iter().skip(2).filter(|p| p[0] & 0x7f == 6) {
				if options.read_cover_art {
					pictures.push(
						Picture::from_flac_bytes(&block[4..], false, options.parsing_mode)
							.map_err(|e| FileParseError::new(FileType::OggFlac, e.into()))?,
					);
				} else {
					headers.push(crate::picture::PictureHeader::flac(&block[4..]));
				}
			}
			headers.append(&mut comments.skipped_pictures);
			comments.skipped_pictures = headers;
			pictures.append(&mut comments.pictures);
			comments.pictures = pictures;
		}
		let properties = if options.read_properties {
			properties(data, &first, info)?
		} else {
			FileProperties::default()
		};
		Ok(Self {
			properties,
			vorbis_comments_tag: comments,
		})
	}
}

fn properties(
	data: &mut (impl Read + Seek),
	first: &PageHeader,
	info: FlacProperties,
) -> Result<FileProperties, FileParseError> {
	let start = data.stream_position()?;
	let last = find_last_page(data)?;
	let size = data.seek(SeekFrom::End(0))?;
	if last.end <= start {
		return Err(invalid());
	}
	let mut props: FileProperties = info.into();
	let measured = if last.header().stream_serial == first.stream_serial {
		// FFmpeg leaves the sample count in STREAMINFO at zero.
		let rate = info.sample_rate();
		let samples = last.header().abgp;
		let mut length = props.duration;
		if length.is_zero() && samples > 0 && i64::try_from(samples).is_ok() {
			let ms = (u128::from(samples) * 1000).div_round(u128::from(rate));
			length = Duration::from_millis(u64::try_from(ms).map_err(|_| invalid())?.max(1));
		}
		let bitrate = |bytes| (u128::from(bytes) * 8).div_round(length.as_millis()) as u32;
		(!length.is_zero()).then(|| (length, bitrate(size), bitrate(last.end - start)))
	} else {
		chain::measure(data, FileType::OggFlac, first.start, last.end, size)
	};
	props.duration = measured.map_or(Duration::ZERO, |m| m.0);
	props.overall_bitrate = measured.map(|m| m.1);
	props.audio_bitrate = measured.map(|m| m.2);
	Ok(props)
}

/// Keep the last-block flag and encode the 24-bit length of the new payload.
pub(super) fn block(id: u8, data: &[u8]) -> Result<Vec<u8>, FileEncodingError> {
	if data.len() > 0xff_ffff {
		return Err(TooMuchDataError.into());
	}
	let mut block = (data.len() as u32).to_be_bytes().to_vec();
	block[0] = id;
	block.extend_from_slice(data);
	Ok(block)
}

pub(super) fn pictures<'a>(
	packets: &mut Packets,
	pictures: &mut impl Iterator<Item = (&'a Picture, PictureInformation)>,
) -> Result<(), FileEncodingError> {
	for i in 2..packets.len() {
		let id = packets.get(i).unwrap()[0];
		if id & 0x7f == 6 {
			let bytes = if let Some((picture, info)) = pictures.next() {
				block(id, &picture.as_flac_bytes(info, false))?
			} else {
				// Replace a removed picture with empty padding. The packet count stays valid.
				block((id & 0x80) | 1, &[])?
			};
			packets.set(i, bytes);
		}
	}
	Ok(())
}

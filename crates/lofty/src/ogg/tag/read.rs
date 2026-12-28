use crate::config::{ParseOptions, ParsingMode};
use crate::error::SizeMismatchError;
use crate::ogg::tag::VorbisComments;
use crate::ogg::tag::error::VorbisCommentsParseError;
use crate::picture::error::PictureParseError;
use crate::picture::{MimeType, Picture, PictureHeader, PictureInformation, PictureType};
use crate::tag::Accessor;
use crate::util::text::{decode_legacy, utf8_decode, utf8_or_legacy};

use std::borrow::Cow;
use std::io::Read;

use byteorder::{LittleEndian, ReadBytesExt};
use data_encoding::BASE64;
use ogg_pager::{Packets, PageHeader};

pub type OGGTags = (Option<VorbisComments>, PageHeader, Packets);

pub(crate) fn read_comments<R>(
	data: &mut R,
	mut len: u64,
	parse_options: ParseOptions,
) -> Result<VorbisComments, VorbisCommentsParseError>
where
	R: Read,
{
	use crate::macros::try_vec;

	let parse_mode = parse_options.parsing_mode;

	let vendor_len = data.read_u32::<LittleEndian>()?;
	if u64::from(vendor_len) > len {
		return Err(SizeMismatchError.into());
	}

	let mut vendor_bytes = try_vec![0; vendor_len as usize]?;
	data.read_exact(&mut vendor_bytes)?;

	len -= u64::from(vendor_len);

	// The app must not refuse a file for a text that is not UTF-8, as old programs wrote it.
	let mut legacy_text = str::from_utf8(&vendor_bytes).is_err();
	let vendor = utf8_or_legacy(vendor_bytes);

	let number_of_items = data.read_u32::<LittleEndian>()?;
	if number_of_items > (len >> 2) as u32 {
		return Err(SizeMismatchError.into());
	}

	let mut tag = VorbisComments {
		vendor,
		items: Vec::with_capacity(number_of_items as usize),
		pictures: Vec::new(),
		skipped_pictures: Vec::new(),
		legacy_text: false,
	};
	let mut texts = Vec::with_capacity(number_of_items as usize);

	for _ in 0..number_of_items {
		let comment_len = data.read_u32::<LittleEndian>()?;
		if u64::from(comment_len) > len {
			return Err(SizeMismatchError.into());
		}

		let mut comment_bytes = try_vec![0; comment_len as usize]?;
		data.read_exact(&mut comment_bytes)?;

		len -= u64::from(comment_len);

		// KEY=VALUE
		let mut comment_split = comment_bytes.splitn(2, |b| *b == b'=');

		let Some(key) = comment_split.next() else {
			continue;
		};

		// Make sure there was a separator present, otherwise just move on
		let Some(value) = comment_split.next() else {
			log::warn!("No separator found in field, discarding");
			continue;
		};

		match key {
			k if k.eq_ignore_ascii_case(b"METADATA_BLOCK_PICTURE") => {
				if !parse_options.read_cover_art {
					let prefix = &value[..value.len().min(PictureHeader::LIMIT)];
					let header = BASE64
						.decode(prefix)
						.ok()
						.map_or_else(PictureHeader::default, |bytes| PictureHeader::flac(&bytes));
					tag.skipped_pictures.push(header);
					continue;
				}

				match Picture::from_flac_bytes(value, true, parse_mode) {
					Ok(picture) => tag.pictures.push(picture),
					Err(e) => {
						if parse_mode == ParsingMode::Strict {
							return Err(e.into());
						}

						log::warn!("Failed to decode FLAC picture, discarding field");
						continue;
					},
				}
			},
			k if k.eq_ignore_ascii_case(b"COVERART") => {
				if !parse_options.read_cover_art {
					tag.skipped_pictures.push(PictureHeader::default());
					continue;
				}

				// `COVERART` is an old deprecated image storage format. We have to convert it
				// to a `METADATA_BLOCK_PICTURE` for it to be useful.
				//
				// <https://wiki.xiph.org/VorbisComment#Conversion_to_METADATA_BLOCK_PICTURE>
				log::warn!(
					"Found deprecated `COVERART` field, attempting to convert to \
					 `METADATA_BLOCK_PICTURE`"
				);

				let picture_data = BASE64.decode(value);

				match picture_data {
					Ok(picture_data) => {
						let mime_type = Picture::mimetype_from_bin(&picture_data)
							.unwrap_or_else(|_| MimeType::Unknown(String::from("image/")));

						let picture = Picture {
							pic_type: PictureType::Other,
							mime_type: Some(mime_type),
							description: None,
							data: Cow::from(picture_data),
						};

						tag.pictures.push((picture, PictureInformation::default()))
					},
					Err(e) => {
						if parse_mode == ParsingMode::Strict {
							return Err(PictureParseError::from(e).into());
						}

						log::warn!("Failed to decode FLAC picture, discarding field");
						continue;
					},
				}
			},
			k if valid_vorbis_comments_key(k) => {
				// SAFETY: We just verified that all of the bytes fall within the subset of ASCII
				let key = unsafe { String::from_utf8_unchecked(k.to_vec()) };
				texts.push((key, value.to_vec()));
			},
			_ => {
				if parse_mode == ParsingMode::Strict {
					return Err(VorbisCommentsParseError::message(format!(
						"invalid item key: {}",
						key.escape_ascii()
					)));
				}

				// Otherwise just discard invalid keys...
			},
		}
	}

	let legacy = texts.iter().map(|(_, value)| value.as_slice());
	let legacy: Vec<_> = legacy
		.filter(|value| str::from_utf8(value).is_err())
		.collect();
	legacy_text |= !legacy.is_empty();
	tag.legacy_text = legacy_text;
	let mut legacy = decode_legacy(&legacy).collect::<Vec<_>>().into_iter();
	for (key, value) in texts {
		let value = utf8_decode(value).unwrap_or_else(|_| legacy.next().unwrap_or_default());
		push_text(&mut tag, key, value, parse_options);
	}

	Ok(tag)
}

/// Add a field, whose number can be equal to current/total
fn push_text(tag: &mut VorbisComments, key: String, value: String, parse_options: ParseOptions) {
	let is_track = key.eq_ignore_ascii_case("TRACKNUMBER");
	if !is_track && !key.eq_ignore_ascii_case("DISCNUMBER") {
		tag.items.push((key, value));
		return;
	}

	let key = key.to_ascii_uppercase();
	if !parse_options.implicit_conversions {
		tag.items.push((key, value));
		return;
	}

	let mut parts = value.splitn(2, '/').map(|part| part.parse::<u32>().ok());
	let current = parts.next().flatten();
	let total = parts.next().flatten();
	if let Some(n) = total {
		if is_track {
			tag.set_track_total(n);
		} else {
			tag.set_disk_total(n);
		}
	}
	match current {
		Some(n) if is_track => tag.set_track(n),
		Some(n) => tag.set_disk(n),
		// Probably some other format, like a vinyl track number (A1, B1, etc.).
		// Just leave it up to the caller to deal with.
		None => tag.items.push((key, value)),
	}
}

/// Check that a save can write all that follows the vendor string of a tag
///
/// The reader leaves out fields without a `=`, and what follows the last one that is counted.
pub(crate) fn verify_comments(comments: &[u8]) -> Result<(), VorbisCommentsParseError> {
	fn fields(mut rest: &[u8]) -> Option<&[u8]> {
		for _ in 0..rest.read_u32::<LittleEndian>().ok()? {
			let length = rest.read_u32::<LittleEndian>().ok()?;
			let (field, after) = rest.split_at_checked(length as usize)?;
			if !field.contains(&b'=') {
				return None;
			}
			rest = after;
		}
		Some(rest)
	}

	// The framing bit of Vorbis, and padding.
	let is_space = |rest: &[u8]| {
		rest.strip_prefix(&[1])
			.unwrap_or(rest)
			.iter()
			.all(|b| *b == 0)
	};
	if fields(comments).is_some_and(is_space) {
		Ok(())
	} else {
		Err(VorbisCommentsParseError::message(
			"the comments are damaged, writing them would lose data",
		))
	}
}

pub(super) fn valid_vorbis_comments_key(key: &[u8]) -> bool {
	// The valid range is 0x20..=0x7D not including 0x3D
	key.iter().all(|c| (b' '..=b'}').contains(c) && *c != b'=')
}

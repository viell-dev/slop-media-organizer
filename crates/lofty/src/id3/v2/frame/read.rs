use super::Frame;
use super::header::parse::{parse_header, parse_v2_header};
use crate::config::{ParseOptions, ParsingMode};
use crate::id3::v2::error::FrameParseError;
use crate::id3::v2::frame::content::{invalid_encoding, parse_content};
use crate::id3::v2::header::Id3v2Version;
use crate::id3::v2::tag::ATTACHED_PICTURE_ID;
use crate::id3::v2::util::synchsafe::{SynchsafeInteger, UnsynchronizedStream};
use crate::id3::v2::{BinaryFrame, FrameFlags, FrameHeader, FrameId, Id3v2TagFlags};
use crate::macros::try_vec;
use crate::picture::PictureHeader;
use crate::util::text::TextEncoding;

use std::borrow::Cow;
use std::io::Read;

use byteorder::{BigEndian, ReadBytesExt};

pub(crate) enum ParsedFrame<'a> {
	Next(Frame<'a>),
	Skip,
	/// A picture that was not read, as [`ParseOptions::read_cover_art`] is off or the frame is
	/// too short
	Picture(PictureHeader),
	Eof,
}

impl ParsedFrame<'_> {
	/// What a frame with this ID is when it is skipped
	fn skipped(id: &FrameId<'_>) -> Self {
		if *id == ATTACHED_PICTURE_ID {
			Self::Picture(PictureHeader::default())
		} else {
			Self::Skip
		}
	}
}

impl ParsedFrame<'static> {
	/// Read the next frame of a tag, or of the chapter or table of contents that it is in
	///
	/// In a chapter, this skips compressed frames and further chapters. They do not belong there, and a
	/// tag could have more levels of them than there is room for on the stack.
	pub(crate) fn read<R>(
		reader: &mut R,
		version: Id3v2Version,
		tag_flags: Id3v2TagFlags,
		parse_options: ParseOptions,
		in_chapter: bool,
	) -> Result<Self, FrameParseError>
	where
		R: Read + ?Sized,
	{
		let mut size = 0u32;

		// The header will be upgraded to ID3v2.4 past this point, so they can all be treated the same
		let parse_header_result = match version {
			Id3v2Version::V2 => parse_v2_header(reader, &mut size),
			Id3v2Version::V3 => parse_header(reader, &mut size, false, parse_options),
			Id3v2Version::V4 => parse_header(reader, &mut size, true, parse_options),
		};
		let (id, mut flags) = match parse_header_result {
			Ok(None) => {
				// Stop reading
				return Ok(Self::Eof);
			},
			Ok(Some(some)) => some,
			Err(err) => {
				match parse_options.parsing_mode {
					ParsingMode::Strict => return Err(err),
					ParsingMode::BestAttempt | ParsingMode::Relaxed => {
						log::warn!("Failed to read frame header, skipping: {}", err);

						// Skip this frame and continue reading
						skip_frame(None, reader, size)?;
						return Ok(Self::Skip);
					},
				}
			},
		};

		// See parse_id3v2().
		if tag_flags.unsynchronisation && version > Id3v2Version::V3 {
			flags.unsynchronisation = true;
		}

		if in_chapter && (flags.compression || matches!(id.as_str(), "CHAP" | "CTOC")) {
			log::warn!("Skipping a `{id}` frame in a chapter");

			let skipped = Self::skipped(&id);
			skip_frame(Some(id), reader, size)?;
			return Ok(skipped);
		}

		if !parse_options.read_cover_art && id == ATTACHED_PICTURE_ID {
			let mut frame = reader.take(u64::from(size));
			let mut header = PictureHeader::default();
			// The usual APIC parser understands all three versions and their text encodings.
			// A damaged or compressed picture should not prevent reading the rest of the tag.
			if !flags.compression && flags.encryption.is_none() {
				let limit = size.min(PictureHeader::LIMIT as u32);
				let mut prefix = frame.by_ref().take(u64::from(limit));
				if let Ok(Self::Next(Frame::Picture(pic))) = Self::read_content(
					&mut prefix,
					limit,
					id.clone(),
					flags,
					version,
					parse_options,
				) {
					header = PictureHeader {
						kind: pic.picture.pic_type(),
						description: pic.picture.description().unwrap_or_default().to_owned(),
					};
				}
			}
			skip_frame(Some(id), &mut frame, size)?;
			return Ok(Self::Picture(header));
		}

		if size == 0 {
			if parse_options.parsing_mode == ParsingMode::Strict {
				return Err(FrameParseError::undersized(id));
			}

			log::debug!("Encountered a zero length frame, skipping");

			let skipped = Self::skipped(&id);
			skip_frame(Some(id), reader, size)?;
			return Ok(skipped);
		}

		// Restrict the reader to the frame, so that the next one can be found after an error
		let mut reader = reader.take(u64::from(size));
		let skipped = Self::skipped(&id);
		let result = Self::read_content(&mut reader, size, id, flags, version, parse_options);
		match result {
			Err(err) if parse_options.parsing_mode == ParsingMode::Relaxed => {
				log::warn!("Failed to read frame content, skipping: {}", err);

				skip_frame(None, &mut reader, size)?;
				Ok(skipped)
			},
			Ok(Self::Skip | Self::Picture(_)) => {
				skip_frame(None, &mut reader, size)?;
				result
			},
			_ => result,
		}
	}

	/// Read what follows the header of a frame with this size
	fn read_content<R: Read>(
		reader: &mut R,
		mut size: u32,
		id: FrameId<'static>,
		mut flags: FrameFlags,
		version: Id3v2Version,
		parse_options: ParseOptions,
	) -> Result<Self, FrameParseError> {
		// Get the encryption method symbol
		if let Some(enc) = flags.encryption.as_mut() {
			log::trace!("Reading encryption method symbol");

			if size < 1 {
				return Err(FrameParseError::undersized(id));
			}

			match reader.read_u8() {
				Ok(sym) => *enc = sym,
				Err(e) => {
					return Err(FrameParseError::io(Some(id), e));
				},
			}

			size -= 1;
		}

		// Get the group identifier
		if let Some(group) = flags.grouping_identity.as_mut() {
			log::trace!("Reading group identifier");

			if size < 1 {
				return Err(FrameParseError::undersized(id));
			}

			match reader.read_u8() {
				Ok(sym) => *group = sym,
				Err(e) => {
					return Err(FrameParseError::io(Some(id), e));
				},
			}

			size -= 1;
		}

		// Get the real data length
		if flags.data_length_indicator.is_some() || flags.compression {
			log::trace!("Reading data length indicator");

			if size < 4 {
				return Err(FrameParseError::undersized(id));
			}

			// For some reason, no one can follow the spec, so while a data length indicator is *written*
			// the flag **isn't always set**
			let len = match reader.read_u32::<BigEndian>() {
				Ok(len) => len.unsynch(),
				Err(e) => {
					return Err(FrameParseError::io(Some(id), e));
				},
			};
			flags.data_length_indicator = Some(len);
			size -= 4;
		}

		// Frames must have at least 1 byte, *after* all of the additional data flags can provide
		if size == 0 {
			return Err(FrameParseError::undersized(id));
		}

		// It seems like the flags are applied in the order:
		//
		// unsynchronization -> compression -> encryption
		//
		// Which all have their own needs, so this gets a little messy...
		match flags {
			// Possible combinations:
			//
			// * unsynchronized + compressed + encrypted
			// * unsynchronized + compressed
			// * unsynchronized + encrypted
			// * unsynchronized
			FrameFlags {
				unsynchronisation: true,
				..
			} => {
				let mut unsynchronized_reader = UnsynchronizedStream::new(reader);

				if flags.compression {
					let Some(content) = handle_compression(&id, unsynchronized_reader, size)?
					else {
						return Ok(Self::skipped(&id));
					};
					let mut compression_reader = content.as_slice();

					if flags.encryption.is_some() {
						return handle_encryption(&mut compression_reader, size, id, flags);
					}

					return parse_frame(
						&mut compression_reader,
						size,
						id,
						flags,
						version,
						parse_options,
					);
				}

				if flags.encryption.is_some() {
					return handle_encryption(&mut unsynchronized_reader, size, id, flags);
				}

				return parse_frame(
					&mut unsynchronized_reader,
					size,
					id,
					flags,
					version,
					parse_options,
				);
			},
			// Possible combinations:
			//
			// * compressed + encrypted
			// * compressed
			FrameFlags {
				compression: true, ..
			} => {
				let Some(content) = handle_compression(&id, reader, size)? else {
					return Ok(Self::skipped(&id));
				};
				let mut compression_reader = content.as_slice();

				if flags.encryption.is_some() {
					return handle_encryption(&mut compression_reader, size, id, flags);
				}

				return parse_frame(
					&mut compression_reader,
					size,
					id,
					flags,
					version,
					parse_options,
				);
			},
			// Possible combinations:
			//
			// * encrypted
			FrameFlags {
				encryption: Some(_),
				..
			} => {
				return handle_encryption(reader, size, id, flags);
			},
			// Everything else that doesn't have special flags
			_ => {
				return parse_frame(reader, size, id, flags, version, parse_options);
			},
		}
	}
}

/// Unpack the content of a compressed frame that has this size, or nothing if it is too large then
///
/// It can have 64 MiB, which leaves room for large pictures. It can also have no more than 32 times its
/// size, as many small frames could otherwise need far more memory than their file has. Texts and
/// pictures stay well below that.
///
/// # Errors
///
/// The content is damaged.
#[cfg(feature = "id3v2_compression_support")]
pub fn decompress<R: Read>(reader: R, size: u32) -> std::io::Result<Option<Vec<u8>>> {
	const MOST: u64 = 64 << 20;
	const MOST_TIMES: u64 = 32;

	let most = MOST.min(u64::from(size) * MOST_TIMES);
	let mut content = Vec::new();
	let mut reader = flate2::read::ZlibDecoder::new(reader);
	reader.by_ref().take(most + 1).read_to_end(&mut content)?;

	// The tag can end before the frame does
	let most = most.min(reader.total_in() * MOST_TIMES);
	Ok((content.len() as u64 <= most).then_some(content))
}

#[cfg(feature = "id3v2_compression_support")]
fn handle_compression<R: Read>(
	id: &FrameId<'static>,
	reader: R,
	size: u32,
) -> Result<Option<Vec<u8>>, FrameParseError> {
	let content = decompress(reader, size).map_err(|e| FrameParseError::io(Some(id.clone()), e))?;
	if content.is_none() {
		log::warn!("Skipping the compressed frame `{id}`, which is too large");
	}
	Ok(content)
}

#[cfg(not(feature = "id3v2_compression_support"))]
fn handle_compression<R>(
	id: &FrameId<'static>,
	_: R,
	_: u32,
) -> Result<Option<Vec<u8>>, FrameParseError> {
	Err(FrameParseError::message(
		Some(id.clone()),
		"encountered a compressed ID3v2 frame, support is disabled",
	))
}

fn handle_encryption<R: Read>(
	reader: &mut R,
	size: u32,
	id: FrameId<'static>,
	flags: FrameFlags,
) -> Result<ParsedFrame<'static>, FrameParseError> {
	if flags.data_length_indicator.is_none() {
		return Err(FrameParseError::missing_data_length_indicator(id));
	}

	let mut content = try_vec![0; size as usize]?;
	if let Err(e) = reader.read_exact(&mut content) {
		return Err(FrameParseError::io(Some(id), e));
	}

	let encrypted_frame = Frame::Binary(BinaryFrame {
		header: FrameHeader::new(id, flags),
		data: Cow::Owned(content),
	});

	// Nothing further we can do with encrypted frames
	Ok(ParsedFrame::Next(encrypted_frame))
}

fn parse_frame<R: Read>(
	reader: &mut R,
	size: u32,
	id: FrameId<'static>,
	flags: FrameFlags,
	version: Id3v2Version,
	parse_options: ParseOptions,
) -> Result<ParsedFrame<'static>, FrameParseError> {
	let skipped = ParsedFrame::skipped(&id);

	// Read a text without a valid encoding as Latin-1
	let mut start = Vec::with_capacity(2);
	if let Err(e) = reader.by_ref().take(1).read_to_end(&mut start) {
		return Err(FrameParseError::io(Some(id), e));
	}
	if parse_options.parsing_mode == ParsingMode::Relaxed
		&& let Some(replaced) = invalid_encoding(id.as_str(), &start)
	{
		log::warn!(
			"Frame `{}` has no valid text encoding, assuming Latin-1",
			id
		);
		start.splice(..replaced, [TextEncoding::Latin1 as u8]);
	}
	let reader = &mut start.as_slice().chain(reader);

	match parse_content(reader, id, size, flags, version, parse_options) {
		Some(result) => result.map(ParsedFrame::Next),
		None => {
			skip_frame(None, reader, size)?;
			Ok(skipped)
		},
	}
}

// Note that this is only ever given the full frame size.
//
// In the context of `ParsedFrame::read`, the reader is restricted to the frame content, so this
// is a safe operation, regardless of where we are in parsing the frame.
//
// This assumption *CANNOT* be made in other contexts.
fn skip_frame(
	id: Option<FrameId<'static>>,
	reader: &mut (impl Read + ?Sized),
	size: u32,
) -> Result<(), FrameParseError> {
	log::trace!("Skipping frame of size {}", size);

	let size = u64::from(size);
	let mut reader = reader.take(size);
	let skipped = match std::io::copy(&mut reader, &mut std::io::sink()) {
		Ok(skipped) => skipped,
		Err(e) => return Err(FrameParseError::io(id, e)),
	};
	debug_assert!(skipped <= size);

	Ok(())
}

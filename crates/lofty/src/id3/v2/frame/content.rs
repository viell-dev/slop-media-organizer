use crate::config::{ParseOptions, ParsingMode};
use crate::error::NotEnoughDataError;
use crate::id3::v2::error::FrameParseError;
use crate::id3::v2::header::Id3v2Version;
use crate::id3::v2::items::{
	AttachedPictureFrame, BinaryFrame, ChapterFrame, ChapterTableOfContentsFrame, CommentFrame,
	EventTimingCodesFrame, ExtendedTextFrame, ExtendedUrlFrame, FrameConstraints, KeyValueFrame,
	OwnershipFrame, PopularimeterFrame, PrivateFrame, RelativeVolumeAdjustmentFrame,
	TextInformationFrame, TimestampFrame, UniqueFileIdentifierFrame, UnsynchronizedTextFrame,
	UrlLinkFrame,
};
use crate::id3::v2::{Frame, FrameFlags, FrameId};
use crate::util::text::TextEncoding;

use std::io::Read;

/// Read a timestamp, or the text as it is if a timestamp would not have all of its date and time,
/// such as `2017/10/18`.
fn parse_timestamp<R: Read>(
	reader: &mut R,
	parse_mode: ParsingMode,
	id: FrameId<'static>,
	flags: FrameFlags,
	version: Id3v2Version,
) -> Result<Option<Frame<'static>>, FrameParseError> {
	let mut content = Vec::new();
	if let Err(e) = reader.read_to_end(&mut content) {
		return Err(FrameParseError::new(Some(id), Box::new(e)));
	}

	let timestamp = TimestampFrame::parse(&mut &content[..], parse_mode, id.clone(), flags);
	let text = TextInformationFrame::parse(&mut &content[..], parse_mode, id, flags, version);
	let Ok(Some(text)) = text else {
		return timestamp.map(|frame| frame.map(Frame::Timestamp));
	};

	match timestamp {
		Ok(Some(frame))
			if date_digits(&text.value) == date_digits(&frame.timestamp.to_string()) =>
		{
			Ok(Some(Frame::Timestamp(frame)))
		},
		_ if text.value.trim().is_empty() => Ok(None),
		_ => Ok(Some(Frame::Text(text))),
	}
}

/// The digits from the year to the second, also if one of the parts has no zero or no separator.
fn date_digits(text: &str) -> String {
	text.split(|c: char| !c.is_ascii_digit())
		.filter(|digits| !digits.is_empty())
		.flat_map(|digits| [if digits.len() == 1 { "0" } else { "" }, digits])
		.flat_map(str::chars)
		.take("YYYYMMDDhhmmss".len())
		.collect()
}

pub(super) fn parse_content<R: Read>(
	reader: &mut R,
	id: FrameId<'static>,
	size: u32,
	flags: FrameFlags,
	version: Id3v2Version,
	parse_options: ParseOptions,
) -> Option<Result<Frame<'static>, FrameParseError>> {
	fn verify_size<F: FrameConstraints>(
		id: FrameId<'static>,
		size: u32,
		version: Id3v2Version,
		parse_mode: ParsingMode,
	) -> Option<Result<FrameId<'static>, FrameParseError>> {
		let min = match version {
			Id3v2Version::V2 => F::MIN_CONTENT_SIZE_V2,
			Id3v2Version::V3 => F::MIN_CONTENT_SIZE_V3,
			Id3v2Version::V4 => F::MIN_CONTENT_SIZE_V4,
		};

		if size < min {
			if parse_mode == ParsingMode::Relaxed {
				log::warn!("frame `{}` is too short, skipping", id.as_str());
				return None;
			}

			let mut e = FrameParseError::from(NotEnoughDataError::new(Some(min as usize)));
			e.set_id(id);
			return Some(Err(e));
		}

		Some(Ok(id))
	}

	log::trace!("Parsing frame content for ID: {}", id);

	Some(match id.as_str() {
		// The ID was previously upgraded, but the content remains unchanged, so version is necessary
		"APIC" => {
			verify_size::<AttachedPictureFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|_id| {
					AttachedPictureFrame::parse(reader, parse_options.parsing_mode, flags, version)
						.map(Frame::Picture)
				})
		},
		"TXXX" => {
			verify_size::<ExtendedTextFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|_id| {
					ExtendedTextFrame::parse(reader, parse_options.parsing_mode, flags, version)
				})
				.transpose()?
				.map(Frame::UserText)
		},
		"WXXX" => {
			verify_size::<ExtendedUrlFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|_id| {
					ExtendedUrlFrame::parse(reader, parse_options.parsing_mode, flags, version)
				})
				.transpose()?
				.map(Frame::UserUrl)
		},
		"COMM" => verify_size::<CommentFrame<'_>>(id, size, version, parse_options.parsing_mode)?
			.and_then(|_id| CommentFrame::parse(reader, parse_options.parsing_mode, flags, version))
			.transpose()?
			.map(Frame::Comment),
		"USLT" => verify_size::<UnsynchronizedTextFrame<'_>>(
			id,
			size,
			version,
			parse_options.parsing_mode,
		)?
		.and_then(|_id| {
			UnsynchronizedTextFrame::parse(reader, parse_options.parsing_mode, flags, version)
		})
		.transpose()?
		.map(Frame::UnsynchronizedText),
		"TIPL" | "TMCL" => {
			verify_size::<KeyValueFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|id| {
					KeyValueFrame::parse(reader, parse_options.parsing_mode, id, flags, version)
				})
				.transpose()?
				.map(Frame::KeyValue)
		},
		"UFID" => verify_size::<UniqueFileIdentifierFrame<'_>>(
			id,
			size,
			version,
			parse_options.parsing_mode,
		)?
		.and_then(|_id| UniqueFileIdentifierFrame::parse(reader, parse_options.parsing_mode, flags))
		.transpose()?
		.map(Frame::UniqueFileIdentifier),
		"RVA2" => verify_size::<RelativeVolumeAdjustmentFrame<'_>>(
			id,
			size,
			version,
			parse_options.parsing_mode,
		)?
		.and_then(|_id| {
			RelativeVolumeAdjustmentFrame::parse(reader, parse_options.parsing_mode, flags)
		})
		.transpose()?
		.map(Frame::RelativeVolumeAdjustment),
		"OWNE" => verify_size::<OwnershipFrame<'_>>(id, size, version, parse_options.parsing_mode)?
			.and_then(|_id| OwnershipFrame::parse(reader, parse_options.parsing_mode, flags))
			.transpose()?
			.map(Frame::Ownership),
		"ETCO" => {
			verify_size::<EventTimingCodesFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|_id| EventTimingCodesFrame::parse(reader, flags))
				.transpose()?
				.map(Frame::EventTimingCodes)
		},
		"PRIV" => verify_size::<PrivateFrame<'_>>(id, size, version, parse_options.parsing_mode)?
			.and_then(|_id| PrivateFrame::parse(reader, parse_options.parsing_mode, flags))
			.transpose()?
			.map(Frame::Private),
		"TDEN" | "TDOR" | "TDRC" | "TDRL" | "TDTG" => {
			verify_size::<TimestampFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|id| {
					parse_timestamp(reader, parse_options.parsing_mode, id, flags, version)
				})
				.transpose()?
		},
		i if i.starts_with('T') => {
			verify_size::<TextInformationFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|id| {
					TextInformationFrame::parse(
						reader,
						parse_options.parsing_mode,
						id,
						flags,
						version,
					)
				})
				.transpose()?
				.map(Frame::Text)
		},
		// Apple proprietary frames
		// WFED (Podcast URL), GRP1 (Grouping), MVNM (Movement Name), MVIN (Movement Number)
		"GRP1" | "MVNM" | "MVIN" => {
			verify_size::<TextInformationFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|id| {
					TextInformationFrame::parse(
						reader,
						parse_options.parsing_mode,
						id,
						flags,
						version,
					)
				})
				.transpose()?
				.map(Frame::Text)
		},
		i if i.starts_with('W') => {
			verify_size::<UrlLinkFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|id| UrlLinkFrame::parse(reader, parse_options.parsing_mode, id, flags))
				.transpose()?
				.map(Frame::Url)
		},
		"POPM" => {
			verify_size::<PopularimeterFrame<'_>>(id, size, version, parse_options.parsing_mode)?
				.and_then(|_id| {
					PopularimeterFrame::parse(reader, parse_options.parsing_mode, flags)
						.map(Frame::Popularimeter)
				})
		},
		"CHAP" => verify_size::<ChapterFrame<'_>>(id, size, version, parse_options.parsing_mode)?
			.and_then(|_id| {
				ChapterFrame::parse(reader, parse_options, version, flags).map(Frame::Chapter)
			}),
		"CTOC" => verify_size::<ChapterTableOfContentsFrame<'_>>(
			id,
			size,
			version,
			parse_options.parsing_mode,
		)?
		.and_then(|_id| {
			ChapterTableOfContentsFrame::parse(reader, parse_options, version, flags)
				.map(Frame::TableOfContents)
		}),
		// SYLT, GEOB, and any unknown frames
		_ => BinaryFrame::parse(reader, id, flags).map(Frame::Binary),
	})
}

/// How much of the content of a frame to replace with the encoding byte of Latin-1 to read it, as
/// it has text and does not start with a valid encoding
///
/// Some programs wrote a space in place of the encoding. A letter is the start of a text without
/// an encoding, so none of it is replaced.
///
/// This is `None` if the frame needs no encoding, has a valid one, or cannot be read either way.
pub fn invalid_encoding(id: &str, content: &[u8]) -> Option<usize> {
	let text = id.starts_with('T')
		|| matches!(
			id,
			"APIC" | "COMM" | "GRP1" | "IPLS" | "MVIN" | "MVNM" | "USLT" | "WXXX"
		);
	match content.first()? {
		_ if !text => None,
		// The last two start the byte order mark of UTF-16
		0..=3 | 0xFE | 0xFF => None,
		4..=b' ' => Some(1),
		// The format of a picture is no text to read
		_ if id == "APIC" => None,
		_ => Some(0),
	}
}

pub(in crate::id3::v2) fn verify_encoding(
	encoding: u8,
	version: Id3v2Version,
	parse_mode: ParsingMode,
) -> Result<TextEncoding, FrameParseError> {
	if version == Id3v2Version::V2 && encoding > 1 && parse_mode != ParsingMode::Relaxed {
		return Err(FrameParseError::message(
			None,
			"ID3v2.2 only supports Latin-1 and UTF-16 encodings",
		));
	}

	TextEncoding::try_from(encoding).map_err(Into::into)
}

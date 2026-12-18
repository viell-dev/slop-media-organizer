use super::RiffInfoList;
use crate::config::ParsingMode;
use crate::iff::chunk::{Chunks, valid_fourcc};
use crate::iff::wav::tag::error::RiffInfoListParseError;
use crate::util::text::utf8_decode_str;

use std::io::{Read, Seek};

use byteorder::LittleEndian;
use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};

pub(in crate::iff::wav) fn parse_riff_info<R>(
	chunks: &mut Chunks<&mut R, LittleEndian>,
	tag: &mut RiffInfoList,
	parse_mode: ParsingMode,
) -> Result<(), RiffInfoListParseError>
where
	R: Read + Seek,
{
	while let Some(mut chunk) = chunks.next(parse_mode)? {
		let key_str = utf8_decode_str(&chunk.fourcc)?.to_owned();

		if !valid_fourcc(chunk.fourcc) {
			return Err(RiffInfoListParseError::invalid_fourcc(chunk.fourcc));
		}

		let raw = chunk.content()?;
		let text = match utf8_decode_str(&raw) {
			Ok(text) => text.to_owned(),
			Err(_) => {
				// Guess each item independently: after an edit the same list can
				// contain UTF-8 alongside several different legacy encodings.
				let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
				detector.feed(&raw, true);
				let encoding: &'static encoding_rs::Encoding =
					detector.guess(None, Utf8Detection::Deny);
				encoding
					.decode_without_bom_handling(&raw)
					.0
					.trim_end_matches('\0')
					.to_owned()
			},
		};
		tag.items.push(((key_str, text), Some(raw)));
	}

	Ok(())
}

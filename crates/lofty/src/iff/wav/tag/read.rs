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
	// Items that are not UTF-8 use the legacy encoding of whatever tagger wrote them.
	// Guess it once from all of them: a short item alone carries too little signal.
	// Items written by an edit are UTF-8 and decode as such.
	let mut items = Vec::new();
	let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
	while let Some(mut chunk) = chunks.next(parse_mode)? {
		let key_str = utf8_decode_str(&chunk.fourcc)?.to_owned();

		if !valid_fourcc(chunk.fourcc) {
			return Err(RiffInfoListParseError::invalid_fourcc(chunk.fourcc));
		}

		let raw = chunk.content()?;
		let text = utf8_decode_str(&raw).ok().map(str::to_owned);
		if text.is_none() {
			detector.feed(&raw, false);
			// Keep the end of one item from pairing with the start of the next.
			detector.feed(b"\n", false);
		}
		items.push((key_str, text, raw));
	}

	detector.feed(&[], true);
	let encoding: &'static encoding_rs::Encoding = detector.guess(None, Utf8Detection::Deny);
	for (key, text, raw) in items {
		let text = text.unwrap_or_else(|| {
			encoding
				.decode_without_bom_handling(&raw)
				.0
				.trim_end_matches('\0')
				.to_owned()
		});
		tag.items.push(((key, text), Some(raw)));
	}

	Ok(())
}

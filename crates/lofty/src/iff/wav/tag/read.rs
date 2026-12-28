use super::RiffInfoList;
use crate::config::ParsingMode;
use crate::iff::chunk::{Chunks, valid_fourcc};
use crate::iff::wav::tag::error::RiffInfoListParseError;
use crate::util::text::{decode_legacy, utf8_decode_str};

use std::io::{Read, Seek};

use byteorder::LittleEndian;

pub(in crate::iff::wav) fn parse_riff_info<R>(
	chunks: &mut Chunks<&mut R, LittleEndian>,
	tag: &mut RiffInfoList,
	parse_mode: ParsingMode,
) -> Result<(), RiffInfoListParseError>
where
	R: Read + Seek,
{
	// Items that are not UTF-8 use the legacy encoding of whatever tagger wrote them.
	// Items written by an edit are UTF-8 and decode as such.
	let mut items = Vec::new();
	while let Some(mut chunk) = chunks.next(parse_mode)? {
		let key_str = utf8_decode_str(&chunk.fourcc)?.to_owned();

		if !valid_fourcc(chunk.fourcc) {
			return Err(RiffInfoListParseError::invalid_fourcc(chunk.fourcc));
		}

		let raw = chunk.content()?;
		let text = utf8_decode_str(&raw).ok().map(str::to_owned);
		items.push((key_str, text, raw));
	}

	let legacy = items.iter().filter(|(_, text, _)| text.is_none());
	let legacy: Vec<_> = legacy.map(|(_, _, raw)| raw.as_slice()).collect();
	let mut legacy = decode_legacy(&legacy).collect::<Vec<_>>().into_iter();
	for (key, text, raw) in items {
		let text = text.or_else(|| legacy.next()).unwrap_or_default();
		tag.items.push(((key, text), Some(raw)));
	}

	Ok(())
}

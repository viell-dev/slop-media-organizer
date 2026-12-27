use super::constants::{OPUSHEAD, SPEEXHEADER, VORBIS_IDENT_HEAD};
use crate::file::FileType;
use crate::util::math::RoundedDivision;
use ogg_pager::{
	CONTAINS_FIRST_PAGE_OF_BITSTREAM, CONTAINS_LAST_PAGE_OF_BITSTREAM, Page, PageHeader,
};
use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

/// A chain has a fresh sample clock in each link. Only walk the pages if the first and
/// last serial numbers differ (RFC 3533 section 4). Never report a partial total.
pub(super) fn measure(
	data: &mut (impl Read + Seek),
	format: FileType,
	start: u64,
	end: u64,
	file_length: u64,
) -> Option<(Duration, u32, u32)> {
	data.seek(SeekFrom::Start(start)).ok()?;
	let mut nanos = 0_u128;
	let mut audio_bytes = 0_u64;
	while data.stream_position().ok()? < end {
		let first = Page::read(data).ok()?;
		if first.header().header_type_flag() != CONTAINS_FIRST_PAGE_OF_BITSTREAM
			|| first.header().abgp != 0
		{
			return None;
		}
		// The identification packet has a page of its own. Skip the comment and all
		// other headers, even across pages or on a shared page.
		let id = first.content();
		let (rate, skip, mut headers) = match format {
			FileType::OggFlac => {
				let (info, count) = super::flac::identification(id).ok()?;
				if count == 0 {
					data.seek(SeekFrom::Start(first.header().start)).ok()?;
					super::flac::headers(data, first.header()).ok()?;
				}
				(info.sample_rate(), 0, u32::from(count))
			},
			FileType::Opus if id.starts_with(OPUSHEAD) && id.len() >= 19 => {
				(48000, u16::from_le_bytes([id[10], id[11]]), 1)
			},
			FileType::Speex if id.starts_with(SPEEXHEADER) && id.len() >= 80 => {
				let rate = i32::from_le_bytes(id[36..40].try_into().ok()?);
				let extra = i32::from_le_bytes(id[68..72].try_into().ok()?);
				(u32::try_from(rate).ok()?, 0, 1 + u32::try_from(extra).ok()?)
			},
			FileType::Vorbis if id.starts_with(VORBIS_IDENT_HEAD) && id.len() >= 30 => {
				(u32::from_le_bytes(id[12..16].try_into().ok()?), 0, 2)
			},
			_ => return None,
		};
		let last = loop {
			let page = PageHeader::read(data).ok()?;
			if page.stream_serial != first.header().stream_serial
				|| page.header_type_flag() & CONTAINS_FIRST_PAGE_OF_BITSTREAM != 0
			{
				return None;
			}
			for &size in page.segments() {
				if headers == 0 {
					audio_bytes += u64::from(size);
				} else if size < 255 {
					headers -= 1;
				}
			}
			data.seek_relative(page.content_size() as i64).ok()?;
			if page.header_type_flag() & CONTAINS_LAST_PAGE_OF_BITSTREAM != 0 {
				break page;
			}
		};
		if headers != 0 || last.abgp > i64::MAX as u64 || rate == 0 {
			return None;
		}
		let samples = last.abgp.checked_sub(u64::from(skip))?;
		// Round to milliseconds only once, so short links do not accumulate rounding errors.
		nanos += (u128::from(samples) * 1_000_000_000).div_round(u128::from(rate));
	}
	if data.stream_position().ok()? != end || nanos == 0 {
		return None;
	}
	let duration = Duration::from_millis(nanos.div_round(1_000_000).try_into().ok()?);
	let bitrate = |bytes| u32::try_from((u128::from(bytes) * 8_000_000).div_round(nanos)).ok();
	Some((duration, bitrate(file_length)?, bitrate(audio_bytes)?))
}

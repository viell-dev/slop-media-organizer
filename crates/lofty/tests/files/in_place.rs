//! Tests to verify that a tag is written without the audio, if there is room for it.

use crate::util::temp_file;

use std::io::{Cursor, Read, Result, Seek, SeekFrom, Write};

use lofty::ape::ApeTag;
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::iff::aiff::AiffTextChunks;
use lofty::iff::wav::RiffInfoList;
use lofty::io::{Length, Truncate};
use lofty::ogg::tag::VorbisComments;
use lofty::probe::Probe;
use lofty::tag::{Accessor, TagExt, TagType};

/// A file that knows how much was written to it
#[derive(Default)]
struct Counted {
	content: Cursor<Vec<u8>>,
	written: usize,
}

impl Counted {
	fn new(asset: &str) -> Self {
		let mut file = Self::default();
		temp_file(asset)
			.read_to_end(file.content.get_mut())
			.unwrap();
		file
	}

	/// How much `write` writes
	fn count(&mut self, write: impl FnOnce(&mut Self)) -> usize {
		self.written = 0;
		self.rewind().unwrap();
		write(self);
		self.rewind().unwrap();
		self.written
	}

	fn data(&self) -> &[u8] {
		self.content.get_ref()
	}
}

impl Read for Counted {
	fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
		self.content.read(buf)
	}
}

impl Seek for Counted {
	fn seek(&mut self, pos: SeekFrom) -> Result<u64> {
		self.content.seek(pos)
	}
}

impl Write for Counted {
	fn write(&mut self, buf: &[u8]) -> Result<usize> {
		let written = self.content.write(buf)?;
		self.written += written;
		Ok(written)
	}

	fn flush(&mut self) -> Result<()> {
		self.content.flush()
	}
}

impl Truncate for Counted {
	fn truncate(&mut self, new_len: u64) -> Result<()> {
		self.content.get_mut().truncate(new_len as usize);
		Ok(())
	}
}

impl Length for Counted {
	fn len(&self) -> Result<u64> {
		Ok(self.data().len() as u64)
	}
}

/// The type and the size of each block, and where the audio starts
fn flac_blocks(data: &[u8]) -> (Vec<(u8, usize)>, usize) {
	assert_eq!(&data[..4], b"fLaC");
	let mut blocks = Vec::new();
	let mut start = 4;
	loop {
		let [kind, a, b, c] = *data[start..].first_chunk().unwrap();
		let size = u32::from_be_bytes([0, a, b, c]) as usize;
		blocks.push((kind & 0x7F, size));
		start += 4 + size;
		if kind & 0x80 != 0 {
			return (blocks, start);
		}
	}
}

const PADDING: u8 = 1;

/// A file with a title of this size and this padding
fn flac(title: usize, padding: u32) -> Counted {
	let mut file = Counted::new("tests/files/assets/stream_info_last.flac");
	file.count(|file| write_title(file, title, padding));
	assert_eq!(
		flac_blocks(file.data()).0.last(),
		Some(&(PADDING, padding as usize))
	);
	file
}

fn write_title(file: &mut Counted, title: usize, padding: u32) {
	let mut tag = VorbisComments::new();
	tag.set_title("x".repeat(title));
	tag.save_to(file, WriteOptions::new().preferred_padding(padding))
		.unwrap();
}

/// Write a title, and return the padding and whether the audio has stayed where it was
#[track_caller]
fn rewrite(file: &mut Counted, title: usize) -> (Option<usize>, bool) {
	let (_, start) = flac_blocks(file.data());
	let audio = file.data()[start..].to_vec();
	let written = file.count(|file| write_title(file, title, 100));

	let (blocks, new_start) = flac_blocks(file.data());
	assert!(file.data()[new_start..] == audio, "the audio has changed");
	let stays = start == new_start;
	assert_eq!(written == start - 4, stays, "{written} bytes were written");

	let mut padding = blocks.iter().filter(|(kind, _)| *kind == PADDING);
	let size = padding.next().map(|(_, size)| *size);
	assert_eq!(padding.next(), None);

	let read = FlacFile::read_from(file, ParseOptions::new()).unwrap();
	assert_eq!(
		read.vorbis_comments().unwrap().title().unwrap().len(),
		title
	);
	(size, stays)
}

#[test_log::test]
fn flac_tags_grow_into_the_padding() {
	let mut file = flac(10, 1000);
	assert_eq!(rewrite(&mut file, 500), (Some(510), true));
	assert_eq!(rewrite(&mut file, 5), (Some(1005), true));
	// The smallest block is a header alone. If all space is used, there is none.
	assert_eq!(rewrite(&mut file, 1010), (Some(0), true));
	assert_eq!(rewrite(&mut file, 1014), (None, true));
	assert_eq!(rewrite(&mut file, 1010), (Some(0), true));
}

#[test_log::test]
fn flac_tags_that_outgrow_the_padding_get_new() {
	for title in [1011, 1013, 1015, 5000] {
		assert_eq!(rewrite(&mut flac(10, 1000), title), (Some(1000), false));
	}
	// What is left can be less than is preferred.
	let mut file = flac(10, 1000);
	assert_eq!(rewrite(&mut file, 1000), (Some(10), true));
	assert_eq!(rewrite(&mut file, 1100), (Some(100), false));
}

#[test_log::test]
fn flac_space_is_kept_or_given_back() {
	assert_eq!(rewrite(&mut flac(60_000, 1000), 10), (Some(60_990), true));
	assert_eq!(rewrite(&mut flac(70_000, 1000), 10), (Some(1000), false));
	// The user may have wanted that much.
	assert_eq!(rewrite(&mut flac(10, 100_000), 5), (Some(100_005), true));
}

#[test_log::test]
fn flac_padding_becomes_one_block() {
	let mut file = flac(10, 1000);
	let (blocks, _) = flac_blocks(file.data());
	let first = 4 + 4 + blocks[0].1;
	let more = [&[PADDING, 0, 0, 96][..], &[0; 96]].concat();
	file.content.get_mut().splice(first..first, more);
	assert_eq!(rewrite(&mut file, 10), (Some(1100), true));
}

/// The size of the last block can be wrong, so that it has the start of the audio
#[test_log::test]
fn flac_padding_with_data_is_not_space() {
	let mut file = flac(10, 1000);
	let (_, start) = flac_blocks(file.data());
	let header = start - 1000 - 4;
	let data = file.content.get_mut();
	data[header + 1..header + 4].copy_from_slice(&[0, 3, 234]);
	let rest = data[header + 1..].to_vec();
	assert!(rest[1003..].starts_with(&[0xFF, 0xF8]));

	for title in [500, 5, 5000] {
		file.count(|file| write_title(file, title, 100));
		let (blocks, _) = flac_blocks(file.data());
		assert_eq!(blocks[1], (PADDING, 1002));
		let padding = 4 + 4 + blocks[0].1;
		assert!(file.data()[padding + 1..].starts_with(&rest[..1005]));
		assert!(file.data().ends_with(&rest[1005..]));
	}
}

#[test_log::test]
fn flac_padding_is_left_out_if_none_is_wanted() {
	for (padding, title) in [(1000, 500), (1000, 5), (1000, 5000), (0, 5)] {
		let mut file = flac(10, 1000);
		if padding == 0 {
			assert_eq!(rewrite(&mut file, 1010), (Some(0), true));
		}
		let (_, start) = flac_blocks(file.data());
		let audio = file.data()[start..].to_vec();
		file.count(|file| write_title(file, title, 0));
		let (blocks, start) = flac_blocks(file.data());
		assert!(blocks.iter().all(|(kind, _)| *kind != PADDING));
		assert!(file.data()[start..] == audio);
	}
}

/// An APE tag is at the end of the file, but an ID3v1 tag can follow it
#[test_log::test]
fn ape_tags_are_written_alone() {
	for (asset, id3v1) in [
		("tests/files/assets/minimal/full_test.ape", true),
		("tests/files/assets/minimal/full_test.wv", true),
		("tests/files/assets/minimal/full_test.mp3", true),
		("tests/files/assets/minimal/full_test.ape", false),
		("tests/files/assets/minimal/full_test.wv", false),
		("tests/files/assets/minimal/full_test.mp3", false),
	] {
		let mut file = Counted::new(asset);
		let file_type = Probe::new(&mut file).guess_file_type().unwrap().file_type();
		assert!(matches!(
			file_type,
			Some(FileType::Ape | FileType::WavPack | FileType::Mpeg)
		));

		let data: &mut Vec<u8> = file.content.get_mut();
		let id3v1 = if id3v1 { 128 } else { 0 };
		let end = data.as_slice().len() - 128;
		assert!(data[end..].starts_with(b"TAG"), "{asset}");
		data.truncate(end + id3v1);
		let header = data.windows(8).position(|bytes| bytes == b"APETAGEX");
		let without = [&data[..header.unwrap()], &data[end..]].concat();

		let remove = |file: &mut Counted| {
			let written = file.count(|file| {
				TagType::Ape.remove_from(file, WriteOptions::new()).unwrap();
			});
			assert_eq!(written, id3v1, "{asset}");
			assert!(file.data() == without, "{asset}");
		};
		remove(&mut file);

		let (audio, end) = without.split_at(without.len() - id3v1);
		for title in [10, 1000, 20, 20] {
			let written = file.count(|file| {
				let mut tag = ApeTag::new();
				tag.set_title("x".repeat(title));
				tag.save_to(file, WriteOptions::new()).unwrap();
			});
			// To move what follows, the file is made longer first.
			let tag = file.data().len() - without.len();
			assert!(written <= 2 * tag + id3v1, "{asset}: {written}");
			assert!(file.data().starts_with(audio), "{asset}");
			assert!(file.data().ends_with(end), "{asset}");

			let read = Probe::new(&mut file).guess_file_type().unwrap();
			let read = read.read().unwrap();
			let tag = read.tag(TagType::Ape).unwrap();
			assert_eq!(tag.title().unwrap().len(), title);
		}
		remove(&mut file);
	}
}

/// The bytes of a chunk, with this size in front of the content
fn chunk(name: &str, size: [u8; 4], content: &[u8]) -> Vec<u8> {
	let padding = &[0][..content.len() % 2];
	[name.as_bytes(), &size, content, padding].concat()
}

fn riff_chunk(name: &str, content: &[u8]) -> Vec<u8> {
	chunk(name, (content.len() as u32).to_le_bytes(), content)
}

fn aiff_chunk(name: &str, content: &[u8]) -> Vec<u8> {
	chunk(name, (content.len() as u32).to_be_bytes(), content)
}

/// Audio with an odd number of bytes, so that its chunk gets padding
fn samples() -> Vec<u8> {
	(0..200_001_u32).map(|at| (at ^ (at >> 7)) as u8).collect()
}

fn counted(content: Vec<u8>) -> Counted {
	Counted {
		content: Cursor::new(content),
		written: 0,
	}
}

#[test_log::test]
fn riff_info_is_written_without_the_audio() {
	let format = [1, 0, 1, 0, 64, 31, 0, 0, 64, 31, 0, 0, 1, 0, 8, 0];
	let (format, audio) = (riff_chunk("fmt ", &format), riff_chunk("data", &samples()));
	let info = |title: usize| match title {
		0 => Vec::new(),
		_ => {
			let title = riff_chunk("INAM", &[&*vec![b'x'; title], b"\0"].concat());
			riff_chunk("LIST", &[b"INFO", &*title].concat())
		},
	};
	let save = |file: &mut Counted, title: usize| {
		file.count(|file| {
			let mut tag = RiffInfoList::new();
			if title != 0 {
				tag.set_title("x".repeat(title));
			}
			tag.save_to(file, WriteOptions::new()).unwrap();
		})
	};

	// What follows the end of the chunks stays there.
	for junk in [&b""[..], b"Junk!"] {
		let wav = |chunks: &[&[u8]]| {
			let chunks = [b"WAVE", &*chunks.concat()].concat();
			[&*riff_chunk("RIFF", &chunks), junk].concat()
		};
		let mut file = counted(wav(&[&format, &audio]));
		for title in [10, 1000, 21, 21, 0] {
			let old = file.data().len();
			let written = save(&mut file, title);
			assert!(file.data() == wav(&[&format, &audio, &info(title)]));
			assert!(written < 2 * old.max(file.data().len()) - 2 * audio.len());
		}

		// The new list goes where the old one was.
		let mut file = counted(wav(&[&format, &info(30), &audio]));
		for title in [10, 1000, 21, 21, 100_000, 0] {
			save(&mut file, title);
			assert!(file.data() == wav(&[&format, &info(title), &audio]));
		}
	}
}

#[test_log::test]
fn aiff_text_chunks_are_replaced_in_place() {
	let common = [0, 1, 0, 3, 13, 65, 0, 8, 64, 11, 250, 0, 0, 0, 0, 0, 0, 0];
	let common = aiff_chunk("COMM", &common);
	let audio = aiff_chunk("SSND", &[&[0; 8], &*samples()].concat());
	let aiff = |chunks: &[&[u8]]| {
		let chunks = [b"AIFF", &*chunks.concat()].concat();
		aiff_chunk("FORM", &chunks)
	};
	let text = |name: &str, size: usize| match size {
		0 => Vec::new(),
		_ => aiff_chunk(name, &vec![b'x'; size]),
	};
	let (name, author, note) = (text("NAME", 5), text("AUTH", 6), text("ANNO", 7));

	// The chunks in front of the audio, and those behind it
	for (front, end) in [
		(vec![], vec![]),
		(vec![&name, &author], vec![]),
		(vec![&name, &author], vec![&note, &note]),
		(vec![], vec![&name, &author, &note]),
	] {
		let chunks = |chunks: &[&Vec<u8>]| chunks.iter().copied().flatten().copied().collect();
		let (front, end): (Vec<u8>, Vec<u8>) = (chunks(&front), chunks(&end));
		let is_behind = front.is_empty() && !end.is_empty();
		let mut file = counted(aiff(&[&common, &front, &audio, &end]));
		for title in [10, 1000, 21, 21, 100_000] {
			let mut tag = AiffTextChunks::default();
			tag.set_title("x".repeat(title));
			file.count(|file| tag.save_to(file, WriteOptions::new()).unwrap());
			let new = &*text("NAME", title);
			let (front, end) = if is_behind {
				(&[][..], new)
			} else {
				(new, &[][..])
			};
			assert!(file.data() == aiff(&[&common, front, &audio, end]));
		}
		file.count(|file| {
			let none = AiffTextChunks::default();
			none.save_to(file, WriteOptions::new()).unwrap();
		});
		assert!(file.data() == aiff(&[&common, &audio]));
	}
}

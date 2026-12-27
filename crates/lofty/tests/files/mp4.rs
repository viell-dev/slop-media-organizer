use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::file::FileType;
use lofty::io::FileLike;
use lofty::mp4::{Ilst, Mp4File};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{Tag, TagType};

use std::error::Error;
use std::fs::File;
use std::io::{Cursor, Read, Seek};

#[test_log::test]
fn read() {
	// This file contains an ilst atom
	let file = Probe::open("tests/files/assets/minimal/m4a_codec_aac.m4a")
		.unwrap()
		.options(ParseOptions::new().read_properties(false))
		.read()
		.unwrap();

	assert_eq!(file.file_type(), FileType::Mp4);

	// Verify the ilst tag
	crate::util::verify_artist(&file, TagType::Mp4Ilst, "Foo artist", 1);
}

#[test_log::test]
fn write() {
	let mut tagged_file = crate::util::read("tests/files/assets/minimal/m4a_codec_aac.m4a");

	assert_eq!(tagged_file.file_type(), FileType::Mp4);

	// ilst
	crate::util::set_artist(
		&mut tagged_file,
		TagType::Mp4Ilst,
		"Foo artist",
		"Bar artist",
		1,
	);

	// Now reread the file
	let mut file = tagged_file.into_inner();
	file.rewind().unwrap();

	let mut tagged_file = Probe::new(&mut file)
		.options(ParseOptions::new().read_properties(false))
		.guess_file_type()
		.unwrap()
		.read_bound()
		.unwrap();

	crate::util::set_artist(
		&mut tagged_file,
		TagType::Mp4Ilst,
		"Bar artist",
		"Foo artist",
		1,
	);
}

#[test_log::test]
fn remove() {
	crate::util::remove_tag_test(
		"tests/files/assets/minimal/m4a_codec_aac.m4a",
		TagType::Mp4Ilst,
	);
}

#[test_log::test]
fn read_no_properties() {
	crate::util::no_properties_test("tests/files/assets/minimal/m4a_codec_aac.m4a");
}

#[test_log::test]
fn read_no_tags() {
	crate::util::no_tag_test("tests/files/assets/minimal/m4a_codec_aac.m4a", None);
}

#[test_log::test]
fn extended_atoms() {
	const ARTIST: &str = "Foo artist";

	fn atom_size(file: &mut File, fourcc: &[u8]) -> u64 {
		file.rewind().unwrap();

		let mut file_content = Vec::new();
		file.read_to_end(&mut file_content).unwrap();

		let atom_pos = file_content
			.windows(4)
			.position(|window| window == fourcc)
			.expect("should have mdat");
		let atom_size =
			u32::from_be_bytes(file_content[atom_pos - 4..atom_pos].try_into().unwrap());
		assert_eq!(atom_size, 1, "`{}` should be 64-bit", fourcc.escape_ascii());

		u64::from_be_bytes(
			file_content[atom_pos + 4..atom_pos + 12]
				.try_into()
				.unwrap(),
		)
	}

	// We should be able to:
	//
	// 1. Parse files with extended atom sizes
	// 2. Write them back

	// `mdat` and `moov` both have extended sizes
	let mut f = File::open("tests/files/assets/issue_746_extended_mdat.m4a").unwrap();
	assert_eq!(atom_size(&mut f, b"mdat"), 22508);
	let original_moov_size = atom_size(&mut f, b"moov");
	assert_eq!(original_moov_size, 986);

	let mut tagged_file = crate::util::read("tests/files/assets/issue_746_extended_mdat.m4a");

	let mut ilst = Tag::new(TagType::Mp4Ilst);
	ilst.set_artist(String::from(ARTIST));
	tagged_file.insert_tag(ilst);

	tagged_file
		.save(WriteOptions::new().preferred_padding(0))
		.unwrap();

	let mut f = tagged_file.into_inner();
	let new_moov_size = atom_size(&mut f, b"moov");
	let ilst_size = 8 /* udta.meta.ilst */ + (8 + 16 + ARTIST.len() as u64) /* ©ART */;

	assert_eq!(
		new_moov_size,
		original_moov_size + 8 /* udta */ + 12 /* udta.meta */ + 33 /* udta.meta.hdlr */ + ilst_size /* udta.meta.ilst */
	);

	// Sanity check that the tag is actually readable...

	f.rewind().unwrap();
	let f = Mp4File::read_from(
		&mut f,
		ParseOptions::new().parsing_mode(ParsingMode::Strict),
	)
	.unwrap();
	let ilst = f.ilst().unwrap();

	assert_eq!(ilst.artist().as_deref(), Some(ARTIST));
}

/// An atom with everything that it consists of
fn atom(ident: [u8; 4], data: &[&[u8]]) -> Vec<u8> {
	let data = data.concat();
	let len = u32::try_from(data.len() + 8).unwrap();
	[&len.to_be_bytes()[..], &ident, &data].concat()
}

/// A file type, and a movie with one track whose media are at these positions
fn movie(chunks: &[u32]) -> [Vec<u8>; 2] {
	let mut table = vec![0; 4];
	table.extend(u32::try_from(chunks.len()).unwrap().to_be_bytes());
	table.extend(chunks.iter().flat_map(|chunk| chunk.to_be_bytes()));
	let table = atom(*b"stbl", &[&atom(*b"stco", &[&table])]);
	let track = atom(*b"trak", &[&atom(*b"mdia", &[&atom(*b"minf", &[&table])])]);
	[
		atom(*b"ftyp", &[b"isom\0\0\0\0"]),
		atom(*b"moov", &[&track]),
	]
}

/// The positions of the media that are in the file now
fn chunks(file: &[u8]) -> Vec<u32> {
	let table = file.windows(4).position(|name| name == b"stco").unwrap() + 12;
	let word = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
	let count = word(table - 4) as usize;
	(0..count).map(|chunk| word(table + chunk * 4)).collect()
}

fn titled(title: &str) -> Ilst {
	let mut tag = Ilst::new();
	tag.set_title(title.into());
	tag
}

fn save<F>(file: &mut F, title: &str)
where
	F: FileLike,
{
	file.rewind().unwrap();
	titled(title).save_to(file, WriteOptions::new()).unwrap();
	file.rewind().unwrap();
	let options = ParseOptions::new().read_properties(false);
	let read = Mp4File::read_from(file, options).unwrap();
	assert_eq!(read.ilst().unwrap().title().as_deref(), Some(title));
	file.rewind().unwrap();
}

/// A tag that grows in front of the media moves them, and leaves some room, so that they stay where
/// they are the next times
#[test_log::test]
fn media_only_move_for_the_first_tag() {
	let start = movie(&[0]).concat().len() as u32;
	// The size of the media is left out, which is allowed for the last atom.
	let media = [&[0, 0, 0, 0][..], b"mdat", b"first, second"].concat();
	let content = |file: &[u8]| -> Vec<u8> {
		let chunks = chunks(file);
		let chunk = |index: usize, len| &file[chunks[index] as usize..][..len];
		assert!(file.ends_with(&media));
		[chunk(0, 5), chunk(1, 6)].concat()
	};
	let chunks = [start + 4 + 8, start + 4 + 8 + 7];
	let mut file = Cursor::new([movie(&chunks).concat(), media.clone()].concat());
	assert_eq!(content(file.get_ref()), b"firstsecond");

	let before = file.get_ref().len();
	save(&mut file, "A title");
	let len = file.get_ref().len();
	assert!(len > before + 1024);
	for title in ["A longer title", "B", &"C".repeat(800)] {
		save(&mut file, title);
		assert_eq!(file.get_ref().len(), len);
		assert_eq!(content(file.get_ref()), b"firstsecond");
	}

	// The room of a removed tag is there for the next one.
	file.rewind().unwrap();
	Ilst::new().save_to(&mut file, WriteOptions::new()).unwrap();
	assert_eq!(file.get_ref().len(), len);
	save(&mut file, &"D".repeat(800));
	assert_eq!(file.get_ref().len(), len);
	save(&mut file, &"E".repeat(4000));
	assert!(file.get_ref().len() > len + 3000);
	assert_eq!(content(file.get_ref()), b"firstsecond");
}

/// Media in front of the tag never move, so there is nothing to save room for
#[test_log::test]
fn no_room_behind_the_media() {
	let [kind, movie] = movie(&[24]);
	let mut file = Cursor::new([kind, atom(*b"mdat", &[b"media"]), movie].concat());
	save(&mut file, "A title");
	let len = file.get_ref().len();
	save(&mut file, "A title!");
	assert_eq!(file.get_ref().len(), len + 1);
	assert_eq!(chunks(file.get_ref()), [24]);
	assert_eq!(&file.get_ref()[24..29], b"media");
}

/// The table has 32 bits for each position, which would start over at zero
#[test_log::test]
fn refuse_to_move_media_past_4_gib() {
	let last = u32::MAX - 100;
	let file = [
		movie(&[200, last]).concat(),
		atom(*b"mdat", &[b"the start of 4 GiB"]),
	]
	.concat();
	let mut saved = Cursor::new(file.clone());
	let error = titled("A title").save_to(&mut saved, WriteOptions::new());
	assert!(format!("{:?}", error.unwrap_err().source()).contains("4 GiB"));
	assert_eq!(saved.get_ref(), &file);
}

/// A recording of several hours has a longer list of positions than any item of a tag may be
#[test_log::test]
fn an_index_over_16_mib() {
	let chunks_before = vec![0; 5 << 20];
	let start = movie(&chunks_before).concat().len() as u32;
	let chunks_before = vec![start + 8; 5 << 20];
	let file = [movie(&chunks_before).concat(), atom(*b"mdat", &[b"media"])].concat();
	let mut saved = Cursor::new(file.clone());
	save(&mut saved, "A title");
	let moved = (saved.get_ref().len() - file.len()) as u32;
	assert!(moved > 1024);
	assert_eq!(
		chunks(saved.get_ref()),
		vec![start + 8 + moved; chunks_before.len()]
	);
}

/// `FFmpeg` only looks at the first byte of most of these numbers
#[test_log::test]
fn numbers_keep_their_length() {
	let item = |ident: [u8; 4], number: &[u8]| {
		let value = atom(*b"data", &[&[0, 0, 0, 21], &[0; 4], number]);
		atom(ident, &[&value])
	};
	let items = [
		item(*b"stik", &[9]),
		item(*b"rtng", &[4]),
		item(*b"akID", &[1]),
		item(*b"hdvd", &[2]),
		item(*b"pgap", &[1]),
		item(*b"tmpo", &[0, 120]),
		item(*b"\xa9mvi", &[0, 3]),
		item(*b"tvsn", &[0, 0, 0, 2]),
		item(*b"cnID", &[1, 2, 3, 4]),
	];
	let list = atom(*b"ilst", &[&items.concat()]);
	let meta = atom(*b"meta", &[&[0; 4], &list]);
	let [kind, _] = movie(&[]);
	let movie = atom(*b"moov", &[&atom(*b"udta", &[&meta])]);
	let mut file = Cursor::new([kind, movie].concat());

	let options = ParseOptions::new().read_properties(false);
	let read = Mp4File::read_from(&mut file, options);
	let mut tag = read.unwrap().remove_ilst().unwrap();
	tag.set_title("A title".into());
	file.rewind().unwrap();
	tag.save_to(&mut file, WriteOptions::new()).unwrap();
	for item in items {
		let bytes = file.get_ref();
		assert!(
			bytes.windows(item.len()).any(|bytes| bytes == item),
			"{}",
			item[4..8].escape_ascii()
		);
	}
}

/// The writer does not know what these positions are of
#[test_log::test]
fn refuse_to_move_encrypted_media() {
	let table = atom(*b"stbl", &[&atom(*b"saio", &[&[0; 8]])]);
	let track = atom(*b"trak", &[&atom(*b"mdia", &[&atom(*b"minf", &[&table])])]);
	let file = [
		atom(*b"ftyp", &[b"isom\0\0\0\0"]),
		atom(*b"moov", &[&track]),
		atom(*b"mdat", &[b"media"]),
	]
	.concat();
	let mut saved = Cursor::new(file.clone());
	let error = titled("A title").save_to(&mut saved, WriteOptions::new());
	assert!(format!("{:?}", error.unwrap_err().source()).contains("encrypted"));
	assert_eq!(saved.get_ref(), &file);
}

/// Only the tag is read and written, wherever it is. The file is a sparse one, and Windows would
/// write all of it.
#[cfg(unix)]
#[test_log::test]
fn a_file_over_4_gib() {
	use std::io::{SeekFrom, Write};

	const MEDIA: u64 = 5 << 30;
	let [kind, movie] = movie(&[100]);
	let mut file = tempfile::tempfile().unwrap();
	file.write_all(&kind).unwrap();
	file.write_all(&[0, 0, 0, 1]).unwrap();
	file.write_all(b"mdat").unwrap();
	file.write_all(&MEDIA.to_be_bytes()).unwrap();
	let end = kind.len() as u64 + MEDIA;
	file.seek(SeekFrom::Start(end)).unwrap();
	file.write_all(&movie).unwrap();
	file.rewind().unwrap();
	for title in ["A title", "A longer title", "B"] {
		save(&mut file, title);
		let len = file.metadata().unwrap().len();
		assert!((end + 100..end + 400).contains(&len), "{len}");
		let mut start = vec![0; kind.len() + 16];
		file.read_exact(&mut start).unwrap();
		assert_eq!(start[kind.len() + 8..], MEDIA.to_be_bytes());
	}
}

/// Older players look up a time in an index at the end, which can have positions of 32 bits
#[test_log::test]
fn the_index_of_fragments_moves_with_them() {
	let kind = atom(*b"ftyp", &[b"isom\0\0\0\0"]);
	let movie = atom(*b"moov", &[&atom(*b"mvex", &[])]);
	let start = (kind.len() + movie.len()) as u32;
	let fragment = |position: u32| {
		let base = u64::from(position).to_be_bytes();
		// Flags that say that there is a position, and the number of the track
		let header = atom(*b"tfhd", &[&[0, 0, 0, 1, 0, 0, 0, 1], &base]);
		[
			atom(*b"moof", &[&atom(*b"traf", &[&header])]),
			atom(*b"mdat", &[b"media"]),
		]
		.concat()
	};
	let len = fragment(0).len() as u32;
	let places = [start, start + len];
	let mut table = vec![0, 0, 0, 0, 0, 0, 0, 1];
	// The numbers after each position have 1, 2 and 3 bytes.
	table.extend(0b00_01_10_u32.to_be_bytes());
	table.extend(2_u32.to_be_bytes());
	for place in places {
		table.extend([[0; 4], place.to_be_bytes()].concat());
		table.extend([1, 0, 1, 0, 0, 1]);
	}
	// The end has the size of the index, to find its start from there.
	let size = atom(*b"mfro", &[&[0, 0, 0, 0], &[0, 0, 0, 76]]);
	let end = size.len() + 28;
	let file = [
		kind,
		movie,
		fragment(places[0]),
		fragment(places[1]),
		atom(*b"mfra", &[&atom(*b"tfra", &[&table]), &size]),
	]
	.concat();

	let mut saved = Cursor::new(file.clone());
	save(&mut saved, "A title");
	let bytes = saved.get_ref();
	let difference = bytes.len() - file.len();
	let mut expected = file[start as usize..].to_vec();
	let mut moves = Vec::new();
	for place in places {
		let place = place as usize;
		let base = place + 8 + 8 + 8 + 8;
		moves.push((base + 4, place));
		let entry = file.len() - end + (place - start as usize) / len as usize * 14;
		moves.push((entry + 4, place));
	}
	for (at, place) in moves {
		let at = at - start as usize;
		let place = u32::try_from(place + difference).unwrap();
		expected[at..at + 4].copy_from_slice(&place.to_be_bytes());
	}
	assert_eq!(&bytes[start as usize + difference..], expected);

	// An index that ends too early is not followed into what comes next
	let mut cut = file;
	let count = cut.len() - end - 1;
	cut[count] = 3;
	let mut saved = Cursor::new(cut.clone());
	let error = titled("A title").save_to(&mut saved, WriteOptions::new());
	assert!(error.is_err());
	assert_eq!(saved.get_ref(), &cut);
}

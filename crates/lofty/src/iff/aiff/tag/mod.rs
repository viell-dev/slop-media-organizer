pub(super) mod error;

use crate::config::{ParseOptions, WriteOptions, global_options};
use crate::error::{
	FileEncodingError, FileParseError, TagEncodingError, TagParseError, TooMuchDataError,
};
use crate::iff::aiff::error::AiffParseError;
use crate::iff::aiff::read::parse_comments;
use crate::iff::aiff::tag::error::AiffTextChunksEncodingError;
use crate::iff::chunk::{Chunks32, IFF_CHUNK_HEADER_SIZE};
use crate::io::{Length, VerifiedFile};
use crate::tag::{
	Accessor, CompanionTag, ItemKey, ItemValue, MergeTag, SplitTag, Tag, TagExt, TagItem, TagRef,
	TagRefExt, TagType, TagWriteExt,
};
use crate::util::io::FileLike;

use std::borrow::Cow;
use std::convert::TryFrom;
use std::io::{Seek, SeekFrom, Write};
use std::ops::Range;

use byteorder::{BigEndian, WriteBytesExt};
use lofty_attr::tag;

/// Represents an AIFF `COMT` chunk
///
/// This is preferred over the `ANNO` chunk, for its additional information.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Comment {
	/// The creation time of the comment
	///
	/// The unit is the number of seconds since January 1, 1904.
	pub timestamp: u32,
	/// An optional linking to a marker
	///
	/// This is for storing descriptions of markers as a comment.
	/// An id of 0 means the comment is not linked to a marker,
	/// otherwise it should be the ID of a marker.
	pub marker_id: u16,
	/// The comment itself
	///
	/// The size of the comment is restricted to [`u16::MAX`].
	pub text: String,
}

/// ## Item storage
///
/// `AIFF` has a few chunks for storing basic metadata, all of
/// which can only appear once in a file, except for annotations.
///
/// ## Conversions
///
/// ### To `Tag`
///
/// All fields can be converted losslessly to a [`TagItem`], with the exception of [`Comment`]s.
///
/// * `name` -> [`ItemKey::TrackTitle`]
/// * `author` -> [`ItemKey::TrackArtist`]
/// * `copyright` -> [`ItemKey::CopyrightMessage`]
/// * `annotations` -> [`ItemKey::Comment`]
///
/// ### From `Tag`
///
/// All of the [`ItemKey`]s referenced in the conversion to [`Tag`] will be checked.
///
/// Every item with the key [`ItemKey::Comment`] will be stored as an annotation.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
#[tag(
	description = "`AIFF` text chunks",
	tag_type = AiffText,
	supported_formats(Aiff)
)]
pub struct AiffTextChunks {
	/// The name of the piece
	pub name: Option<String>,
	/// The author of the piece
	pub author: Option<String>,
	/// A copyright notice consisting of the date followed
	/// by the copyright owner
	pub copyright: Option<String>,
	/// Basic comments
	///
	/// The use of these chunks is discouraged by spec, as the `comments`
	/// field is more powerful.
	pub annotations: Option<Vec<String>>,
	/// A more feature-rich comment
	///
	/// These are preferred over `annotations`. See [`Comment`]
	pub comments: Option<Vec<Comment>>,
}

impl Accessor for AiffTextChunks {
	fn artist(&self) -> Option<Cow<'_, str>> {
		self.author.as_deref().map(Cow::Borrowed)
	}
	fn set_artist(&mut self, value: String) {
		self.author = Some(value)
	}
	fn remove_artist(&mut self) {
		self.author = None
	}

	fn title(&self) -> Option<Cow<'_, str>> {
		self.name.as_deref().map(Cow::Borrowed)
	}
	fn set_title(&mut self, value: String) {
		self.name = Some(value)
	}
	fn remove_title(&mut self) {
		self.name = None
	}

	fn comment(&self) -> Option<Cow<'_, str>> {
		if let Some(ref anno) = self.annotations
			&& !anno.is_empty()
		{
			return anno.first().map(String::as_str).map(Cow::Borrowed);
		}

		if let Some(ref comm) = self.comments {
			return comm.first().map(|c| c.text.as_str()).map(Cow::Borrowed);
		}

		None
	}
	fn set_comment(&mut self, value: String) {
		self.annotations = Some(vec![value]);
	}
	fn remove_comment(&mut self) {
		self.annotations = None;
	}
}

impl AiffTextChunks {
	/// Create a new empty `AIFFTextChunks`
	///
	/// # Examples
	///
	/// ```rust
	/// use lofty::iff::aiff::AiffTextChunks;
	/// use lofty::tag::TagExt;
	///
	/// let aiff_tag = AiffTextChunks::new();
	/// assert!(aiff_tag.is_empty());
	/// ```
	pub fn new() -> Self {
		Self::default()
	}

	/// Returns the copyright message
	pub fn copyright(&self) -> Option<&str> {
		self.copyright.as_deref()
	}

	/// Sets the copyright message
	pub fn set_copyright(&mut self, value: String) {
		self.copyright = Some(value)
	}

	/// Removes the copyright message
	pub fn remove_copyright(&mut self) {
		self.copyright = None
	}
}

impl TagExt for AiffTextChunks {
	type RefKey<'a> = &'a ItemKey;

	#[inline]
	fn tag_type(&self) -> TagType {
		TagType::AiffText
	}

	fn len(&self) -> usize {
		usize::from(self.name.is_some())
			+ usize::from(self.author.is_some())
			+ usize::from(self.copyright.is_some())
			+ self.annotations.as_ref().map_or(0, Vec::len)
			+ self.comments.as_ref().map_or(0, Vec::len)
	}

	fn contains<'a>(&'a self, key: Self::RefKey<'a>) -> bool {
		match key {
			ItemKey::TrackTitle => self.name.is_some(),
			ItemKey::TrackArtist => self.author.is_some(),
			ItemKey::CopyrightMessage => self.copyright.is_some(),
			ItemKey::Comment => self.annotations.is_some(),
			_ => false,
		}
	}

	fn is_empty(&self) -> bool {
		matches!(
			self,
			AiffTextChunks {
				name: None,
				author: None,
				copyright: None,
				annotations: None,
				comments: None
			}
		)
	}

	fn dump_to<W: Write>(
		&self,
		writer: &mut W,
		write_options: WriteOptions,
	) -> std::result::Result<(), TagEncodingError> {
		AiffTextChunksRef {
			name: self.name.as_deref(),
			author: self.author.as_deref(),
			copyright: self.copyright.as_deref(),
			annotations: self.annotations.as_deref(),
			comments: self.comments.as_deref(),
		}
		.dump_to(writer, write_options)
	}

	fn clear(&mut self) {
		*self = Self::default();
	}
}

impl TagWriteExt for AiffTextChunks {
	fn save_to<F>(
		&self,
		file: VerifiedFile<'_, F>,
		write_options: WriteOptions,
	) -> std::result::Result<(), FileEncodingError>
	where
		F: FileLike,
	{
		AiffTextChunksRef {
			name: self.name.as_deref(),
			author: self.author.as_deref(),
			copyright: self.copyright.as_deref(),
			annotations: self.annotations.as_deref(),
			comments: self.comments.as_deref(),
		}
		.write_to(file, write_options)
	}
}

#[derive(Debug, Clone, Default)]
pub struct SplitTagRemainder(AiffTextChunks);

impl SplitTag for AiffTextChunks {
	type Remainder = SplitTagRemainder;

	fn split_tag(mut self) -> (Self::Remainder, Tag) {
		let mut tag = Tag::new(TagType::AiffText);

		let push_item = |field: &mut Option<String>, item_key: ItemKey, tag: &mut Tag| {
			if let Some(text) = field.take() {
				tag.items
					.push(TagItem::new(item_key, ItemValue::Text(text)))
			}
		};

		push_item(&mut self.name, ItemKey::TrackTitle, &mut tag);
		push_item(&mut self.author, ItemKey::TrackArtist, &mut tag);
		push_item(&mut self.copyright, ItemKey::CopyrightMessage, &mut tag);

		if let Some(annotations) = self.annotations.take() {
			for anno in annotations {
				tag.items
					.push(TagItem::new(ItemKey::Comment, ItemValue::Text(anno)));
			}
		}

		(SplitTagRemainder(self), tag)
	}
}

impl MergeTag for SplitTagRemainder {
	type Merged = AiffTextChunks;

	fn merge_tag(self, mut tag: Tag) -> Self::Merged {
		let SplitTagRemainder(mut merged) = self;

		merged.name = merged
			.name
			.or_else(|| tag.take_strings(ItemKey::TrackTitle).next());
		merged.author = merged
			.author
			.or_else(|| tag.take_strings(ItemKey::TrackArtist).next());
		merged.copyright = merged
			.copyright
			.or_else(|| tag.take_strings(ItemKey::CopyrightMessage).next());
		merged.annotations = merged.annotations.or_else(|| {
			let annotations = tag.take_strings(ItemKey::Comment).collect::<Vec<_>>();
			if annotations.is_empty() {
				None
			} else {
				Some(annotations)
			}
		});

		merged
	}
}

impl From<AiffTextChunks> for Tag {
	fn from(input: AiffTextChunks) -> Self {
		let (remainder, mut tag) = input.split_tag();

		if unsafe { global_options().preserve_format_specific_items } && !remainder.0.is_empty() {
			tag.companion_tag = Some(CompanionTag::AiffText(remainder.0));
		}

		tag
	}
}

impl From<Tag> for AiffTextChunks {
	fn from(mut input: Tag) -> Self {
		if unsafe { global_options().preserve_format_specific_items }
			&& let Some(companion) = input.companion_tag.take().and_then(CompanionTag::aiff_text)
		{
			return SplitTagRemainder(companion).merge_tag(input);
		}

		SplitTagRemainder::default().merge_tag(input)
	}
}

impl TagRefExt for AiffTextChunks {
	fn as_tag_ref(tag: &Tag) -> impl TagRef {
		AiffTextChunksRef {
			name: tag.get_string(ItemKey::TrackTitle),
			author: tag.get_string(ItemKey::TrackArtist),
			copyright: tag.get_string(ItemKey::CopyrightMessage),
			annotations: Some(tag.get_strings(ItemKey::Comment)),
			comments: tag
				.companion_tag
				.as_ref()
				.and_then(CompanionTag::aiff_text_ref)
				.and_then(|companion| companion.comments.as_deref()),
		}
	}
}

pub(crate) struct AiffTextChunksRef<'a, T, AI>
where
	AI: IntoIterator<Item = T>,
{
	pub name: Option<&'a str>,
	pub author: Option<&'a str>,
	pub copyright: Option<&'a str>,
	pub annotations: Option<AI>,
	pub comments: Option<&'a [Comment]>,
}

impl<T, AI> TagRef for AiffTextChunksRef<'_, T, AI>
where
	T: AsRef<str>,
	AI: IntoIterator<Item = T>,
{
	type EncodingError = AiffTextChunksEncodingError;

	fn write_to<F>(
		&mut self,
		file: VerifiedFile<'_, F>,
		write_options: WriteOptions,
	) -> Result<(), FileEncodingError>
	where
		F: FileLike,
	{
		AiffTextChunksRef::write_to_inner(file, self, write_options)
	}

	fn encode(&mut self, _write_options: WriteOptions) -> Result<Vec<u8>, Self::EncodingError> {
		Self::create_text_chunks(self)
	}
}

impl<T, AI> AiffTextChunksRef<'_, T, AI>
where
	T: AsRef<str>,
	AI: IntoIterator<Item = T>,
{
	fn create_text_chunks(
		tag: &mut AiffTextChunksRef<'_, T, AI>,
	) -> Result<Vec<u8>, AiffTextChunksEncodingError> {
		fn write_chunk(writer: &mut Vec<u8>, key: &str, value: Option<&str>) {
			if let Some(val) = value
				&& let Ok(len) = u32::try_from(val.len())
			{
				writer.extend(key.as_bytes());
				writer.extend(len.to_be_bytes());
				writer.extend(val.as_bytes());

				// AIFF only needs a terminator if the string is on an odd boundary,
				// unlike RIFF, which makes use of both C-strings and even boundaries
				if len % 2 != 0 {
					writer.push(0);
				}
			}
		}

		let mut text_chunks = Vec::new();

		if let Some(comments) = tag.comments.take()
			&& !comments.is_empty()
		{
			let Ok(num_comments) = u16::try_from(comments.len()) else {
				return Err(TooMuchDataError.into());
			};

			text_chunks.extend(b"COMT");
			text_chunks.extend([0; 4]); // Size written at the end
			text_chunks.extend(num_comments.to_be_bytes());

			for comt in comments {
				text_chunks.extend(comt.timestamp.to_be_bytes());
				text_chunks.extend(comt.marker_id.to_be_bytes());

				let comt_len = comt.text.len();

				if comt_len > u16::MAX as usize {
					return Err(TooMuchDataError.into());
				}

				text_chunks.extend((comt_len as u16).to_be_bytes());
				text_chunks.extend(comt.text.as_bytes());

				if comt_len % 2 != 0 {
					text_chunks.push(0);
				}
			}

			let comt_chunk_len = text_chunks.len() - IFF_CHUNK_HEADER_SIZE as usize;
			let Ok(comt_chunk_len) = u32::try_from(comt_chunk_len) else {
				return Err(TooMuchDataError.into());
			};

			text_chunks[4..8].copy_from_slice(&comt_chunk_len.to_be_bytes());

			if comt_chunk_len % 2 != 0 {
				text_chunks.push(0);
			}
		}

		write_chunk(&mut text_chunks, "NAME", tag.name);
		write_chunk(&mut text_chunks, "AUTH", tag.author);
		write_chunk(&mut text_chunks, "(c) ", tag.copyright);

		if let Some(annotations) = tag.annotations.take() {
			for anno in annotations {
				write_chunk(&mut text_chunks, "ANNO", Some(anno.as_ref()));
			}
		}

		log::debug!(
			"Created AIFF text chunks, size: {} bytes",
			text_chunks.len()
		);
		Ok(text_chunks)
	}

	fn write_to_inner<F>(
		file: VerifiedFile<'_, F>,
		tag: &mut AiffTextChunksRef<'_, T, AI>,
		write_options: WriteOptions,
	) -> Result<(), FileEncodingError>
	where
		F: FileLike,
	{
		let mut file = file.into_inner();

		super::read::verify_aiff(&mut file).map_err(FileParseError::from)?;
		let file_len = file.len()?.saturating_sub(FIRST_CHUNK_LEN);

		let text_chunks = Self::create_text_chunks(tag).map_err(TagEncodingError::from)?;

		let ExistingChunks {
			text_chunks: existing_text_chunks,
			comm_end_pos,
		} = find_text_chunks(&mut file, file_len, write_options.parse_options)
			.map_err(FileParseError::from)?;

		let removed: u64 = existing_text_chunks
			.iter()
			.map(|range| range.end - range.start)
			.sum();
		let total_size =
			file.len()? - u64::from(IFF_CHUNK_HEADER_SIZE) - removed + text_chunks.len() as u64;
		let Ok(total_size) = u32::try_from(total_size) else {
			return Err(TooMuchDataError.into());
		};

		// The new chunks go where the first ones were, or behind `COMM`. The others are removed from
		// the end on, so that the ranges in front of them stay right.
		let mut existing_text_chunks = existing_text_chunks.into_iter();
		let first = existing_text_chunks.next();
		for range in existing_text_chunks.rev() {
			file.splice(range, &[])?;
		}
		file.splice(first.unwrap_or(comm_end_pos..comm_end_pos), &text_chunks)?;

		file.seek(SeekFrom::Start(4))?;
		file.write_u32::<BigEndian>(total_size)?;

		Ok(())
	}
}

// FORM....AIFF
const FIRST_CHUNK_LEN: u64 = (IFF_CHUNK_HEADER_SIZE as u64) + 4;

struct ExistingChunks {
	/// These are in the order of the file, and those that touch are one.
	text_chunks: Vec<Range<u64>>,
	comm_end_pos: u64,
}

fn find_text_chunks<F>(
	file: &mut F,
	file_len: u64,
	parse_options: ParseOptions,
) -> Result<ExistingChunks, AiffParseError>
where
	F: FileLike,
{
	let mut text_chunks: Vec<Range<u64>> = Vec::new();
	let mut found = Vec::new();
	let mut comm_end_pos = None;

	let mut chunks = Chunks32::<_, BigEndian>::new(file, file_len);
	while let Some(mut chunk) = chunks.next(parse_options.parsing_mode)? {
		match &chunk.fourcc {
			b"NAME" | b"AUTH" | b"(c) " | b"ANNO" | b"COMT" => {
				// The reader only takes the first one of each, except for annotations
				if chunk.fourcc != *b"ANNO" && found.contains(&chunk.fourcc) {
					return Err(AiffParseError::message(
						"the file has several text chunks of the same kind",
					));
				}
				found.push(chunk.fourcc);

				// Need to add FIRST_CHUNK_LEN since we started the chunk reader at that offset
				let start = chunk.start() + FIRST_CHUNK_LEN;

				// The reader takes as many comments as the chunk says it has
				if chunk.fourcc == *b"COMT" && chunk.size() >= 2 {
					parse_comments(&mut chunk, &mut Vec::new(), parse_options)
						.map_err(TagParseError::from)?;
					// Padding of the last comment
					if chunk.remaining_size() > 1 {
						return Err(AiffParseError::message(
							"the `COMT` chunk has more than its comments",
						));
					}
				}

				// Can't trust the written chunk size, since some encoders don't handle padding
				// correctly, see Chunks::skip(). Since skip detects invalid padding, we just let it
				// do the work and figure out where we are in the file afterwards.
				chunks.skip()?;

				let end = chunks.stream_position() + FIRST_CHUNK_LEN;

				match text_chunks.last_mut() {
					Some(Range { end: last, .. }) if *last == start => *last = end,
					_ => text_chunks.push(start..end),
				}
			},
			b"COMM" => {
				chunks.skip()?;
				comm_end_pos = Some(chunks.stream_position() + FIRST_CHUNK_LEN);
			},
			_ => {},
		}
	}

	let Some(comm_end_pos) = comm_end_pos else {
		return Err(AiffParseError::missing_comm());
	};

	Ok(ExistingChunks {
		text_chunks,
		comm_end_pos,
	})
}

#[cfg(test)]
mod tests {
	use crate::config::{ParseOptions, ParsingMode, WriteOptions};
	use crate::iff::aiff::{AiffTextChunks, Comment};
	use crate::prelude::*;
	use crate::tag::{ItemValue, Tag, TagItem, TagType};

	use std::io::Cursor;

	#[test_log::test]
	fn parse_aiff_text() {
		let expected_tag = AiffTextChunks {
			name: Some(String::from("Foo title")),
			author: Some(String::from("Bar artist")),
			copyright: Some(String::from("Baz copyright")),
			annotations: Some(vec![
				String::from("Qux annotation"),
				String::from("Quux annotation"),
			]),
			comments: Some(vec![
				Comment {
					timestamp: 1024,
					marker_id: 0,
					text: String::from("Quuz comment"),
				},
				Comment {
					timestamp: 2048,
					marker_id: 40,
					text: String::from("Corge comment"),
				},
			]),
		};

		let tag = crate::tag::utils::test_utils::read_path("tests/tags/assets/test.aiff_text");

		let parsed_tag = super::super::read::read_from(
			&mut Cursor::new(tag),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		assert_eq!(expected_tag, parsed_tag);
	}

	#[test_log::test]
	fn aiff_text_re_read() {
		let tag = crate::tag::utils::test_utils::read_path("tests/tags/assets/test.aiff_text");
		let parsed_tag = super::super::read::read_from(
			&mut Cursor::new(tag),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		// Create a fake AIFF signature
		let mut writer = vec![
			b'F', b'O', b'R', b'M', 0, 0, 0, 0xC6, b'A', b'I', b'F', b'F',
		];
		parsed_tag
			.dump_to(&mut writer, WriteOptions::default())
			.unwrap();

		let temp_parsed_tag = super::super::read::read_from(
			&mut Cursor::new(writer),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		assert_eq!(parsed_tag, temp_parsed_tag);
	}

	#[test_log::test]
	fn aiff_text_re_read_odd_sized_comments() {
		// Odd-sized comments are followed by a pad byte, which needs to be skipped
		// before reading the next comment
		let tag = AiffTextChunks {
			comments: Some(vec![
				Comment {
					timestamp: 1024,
					marker_id: 40,
					text: String::from("Corge comment"),
				},
				Comment {
					timestamp: 2048,
					marker_id: 0,
					text: String::from("Waldo comment"),
				},
				Comment {
					timestamp: 4096,
					marker_id: 80,
					text: String::from("Grault comment"),
				},
			]),
			..AiffTextChunks::default()
		};

		// Create a fake AIFF signature
		let mut writer = vec![b'F', b'O', b'R', b'M', 0, 0, 0, 0, b'A', b'I', b'F', b'F'];
		tag.dump_to(&mut writer, WriteOptions::default()).unwrap();

		let parsed_tag = super::super::read::read_from(
			&mut Cursor::new(writer),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		assert_eq!(tag, parsed_tag);
	}

	#[test_log::test]
	fn parse_padded_comt() {
		let aiff = [
			b"FORM\0\0\0\0AIFF".as_slice(),
			b"COMT\0\0\0\x2C\0\x02",
			// Timestamp, marker ID, size, text, and the pad byte not included in the size
			b"\0\0\x04\0\0\0\0\x0DCorge comment\0",
			b"\0\0\x08\0\0\x28\0\x0CQuuz comment",
		]
		.concat();

		let parsed_tag = super::super::read::read_from(
			&mut Cursor::new(aiff),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		assert_eq!(
			parsed_tag.comments,
			Some(vec![
				Comment {
					timestamp: 1024,
					marker_id: 0,
					text: String::from("Corge comment"),
				},
				Comment {
					timestamp: 2048,
					marker_id: 40,
					text: String::from("Quuz comment"),
				},
			])
		);
	}

	#[test_log::test]
	fn parse_unpadded_final_comt() {
		// Some encoders may not pad the final comment, only the chunk
		let aiff = [
			b"FORM\0\0\0\0AIFF".as_slice(),
			b"COMT\0\0\0\x17\0\x01",
			b"\0\0\x04\0\0\0\0\x0DCorge comment",
			b"\0", // Chunk padding
			b"NAME\0\0\0\x09Foo title\0",
		]
		.concat();

		let parsed_tag = super::super::read::read_from(
			&mut Cursor::new(aiff),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		assert_eq!(
			parsed_tag.comments,
			Some(vec![Comment {
				timestamp: 1024,
				marker_id: 0,
				text: String::from("Corge comment"),
			}])
		);
		assert_eq!(parsed_tag.name, Some(String::from("Foo title")));
	}

	#[test_log::test]
	fn parse_comt_with_invalid_padding() {
		let aiff = [
			b"FORM\0\0\0\0AIFF".as_slice(),
			b"COMT\0\0\0\x52\0\x04",
			// Properly padded chunks
			b"\0\0\x04\0\0\0\0\x0BFoo comment\0",
			b"\0\0\x04\0\0\0\0\x0BBar comment\0",
			b"\0\0\x04\0\0\0\0\x0BBaz comment",
			b"\x45", // Garbage padding byte
			b"\0\0\x04\0\0\0\0\x0BQux comment\0",
			b"NAME\0\0\0\x09Foo title\0",
		]
		.concat();

		// By default, we should parse all the comments we can (Foo, Bar, and Baz) and drop anything else
		let parsed_tag = super::super::read::read_from(
			&mut Cursor::new(aiff.clone()),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		assert_eq!(
			parsed_tag.comments,
			Some(vec![
				Comment {
					timestamp: 1024,
					marker_id: 0,
					text: String::from("Foo comment"),
				},
				Comment {
					timestamp: 1024,
					marker_id: 0,
					text: String::from("Bar comment"),
				},
				Comment {
					timestamp: 1024,
					marker_id: 0,
					text: String::from("Baz comment"),
				},
			])
		);
		assert_eq!(parsed_tag.name, Some(String::from("Foo title")));

		// While strict mode should fail
		let res = super::super::read::read_from(
			&mut Cursor::new(aiff),
			ParseOptions::new()
				.read_properties(false)
				.parsing_mode(ParsingMode::Strict),
		);
		assert!(res.is_err());
	}

	#[test_log::test]
	fn aiff_text_to_tag() {
		let tag_bytes =
			crate::tag::utils::test_utils::read_path("tests/tags/assets/test.aiff_text");

		let aiff_text = super::super::read::read_from(
			&mut Cursor::new(tag_bytes),
			ParseOptions::new().read_properties(false),
		)
		.unwrap()
		.text_chunks_tag
		.unwrap();

		let tag: Tag = aiff_text.into();

		assert_eq!(tag.get_string(ItemKey::TrackTitle), Some("Foo title"));
		assert_eq!(tag.get_string(ItemKey::TrackArtist), Some("Bar artist"));
		assert_eq!(
			tag.get_string(ItemKey::CopyrightMessage),
			Some("Baz copyright")
		);

		let mut comments = tag.get_strings(ItemKey::Comment);
		assert_eq!(comments.next(), Some("Qux annotation"));
		assert_eq!(comments.next(), Some("Quux annotation"));
		assert!(comments.next().is_none());
	}

	#[test_log::test]
	fn tag_to_aiff_text() {
		let mut tag = Tag::new(TagType::AiffText);
		tag.insert_text(ItemKey::TrackTitle, String::from("Foo title"));
		tag.insert_text(ItemKey::TrackArtist, String::from("Bar artist"));
		tag.insert_text(ItemKey::CopyrightMessage, String::from("Baz copyright"));
		tag.push_unchecked(TagItem::new(
			ItemKey::Comment,
			ItemValue::Text(String::from("Qux annotation")),
		));
		tag.push_unchecked(TagItem::new(
			ItemKey::Comment,
			ItemValue::Text(String::from("Quux annotation")),
		));

		let aiff_text: AiffTextChunks = tag.into();

		assert_eq!(aiff_text.name, Some(String::from("Foo title")));
		assert_eq!(aiff_text.author, Some(String::from("Bar artist")));
		assert_eq!(aiff_text.copyright, Some(String::from("Baz copyright")));
		assert_eq!(
			aiff_text.annotations,
			Some(vec![
				String::from("Qux annotation"),
				String::from("Quux annotation")
			])
		);
		assert!(aiff_text.comments.is_none());
	}

	#[test_log::test]
	fn aiff_text_special_items_roundtrip() {
		let expected_comments = vec![
			Comment {
				timestamp: 10,
				marker_id: 20,
				text: String::from("foo"),
			},
			Comment {
				timestamp: 30,
				marker_id: 40,
				text: String::from("bar"),
			},
		];

		let aiff_text = AiffTextChunks {
			comments: Some(expected_comments.clone()),
			..AiffTextChunks::default()
		};
		assert_eq!(aiff_text.len(), 2);

		let tag: Tag = aiff_text.into();
		assert_eq!(tag.len(), 0);

		let aiff_text: AiffTextChunks = tag.into();
		assert_eq!(aiff_text.comments, Some(expected_comments));
	}

	#[test_log::test]
	fn zero_sized_text_chunks() {
		let tag_bytes =
			crate::tag::utils::test_utils::read_path("tests/tags/assets/zero.aiff_text");

		let aiff_file = super::super::read::read_from(
			&mut Cursor::new(tag_bytes),
			ParseOptions::new().read_properties(false),
		)
		.unwrap();

		let aiff_text = aiff_file.text_chunks().unwrap();

		assert_eq!(aiff_text.name, Some(String::new()));
		assert_eq!(aiff_text.author, Some(String::new()));
		assert_eq!(aiff_text.annotations, Some(vec![String::new()]));
		assert_eq!(aiff_text.comments, None); // Comments have additional information we need, so we ignore on empty
		assert_eq!(aiff_text.copyright, Some(String::new()));
	}
}

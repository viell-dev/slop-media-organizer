use crate::config::ParsingMode;
use crate::error::{FileEncodingError, SizeMismatchError, TooMuchDataError};
use crate::file::FileType;
use crate::mp4::atom_info::{ATOM_HEADER_LEN, AtomIdent, AtomInfo, IDENTIFIER_LEN};
use crate::mp4::error::{AtomParseError, Mp4ParseError};
use crate::mp4::read::{meta_is_full, skip_atom};
use crate::util::io::FileLike;

use std::cell::{RefCell, RefMut};
use std::io::{Cursor, ErrorKind, Read, Seek, SeekFrom, Write};
use std::ops::Range;

use byteorder::{BigEndian, ReadBytesExt, WriteBytesExt};

/// A wrapper around [`AtomInfo`] that allows us to track all of the children of containers we deem important
#[derive(Debug)]
pub(super) struct ContextualAtom {
	pub(crate) info: AtomInfo,
	pub(crate) children: Vec<ContextualAtom>,
	/// Whether this is a `meta` atom with the positions of other data in the file
	locates_items: bool,
}

const META_ATOM_IDENT: AtomIdent<'_> = AtomIdent::Fourcc(*b"meta");

#[rustfmt::skip]
const IMPORTANT_CONTAINERS: &[[u8; 4]] = &[
	*b"moof",
		*b"traf",
	*b"mfra",
	*b"moov",
		*b"udta",
		*b"trak",
			*b"mdia",
				*b"minf",
					*b"stbl",
];
impl ContextualAtom {
	pub(super) fn read<R>(
		reader: &mut R,
		reader_len: &mut u64,
		parse_mode: ParsingMode,
	) -> Result<Option<ContextualAtom>, AtomParseError>
	where
		R: Read + Seek,
	{
		if *reader_len == 0 {
			return Ok(None);
		}

		let Some(info) = AtomInfo::read(reader, *reader_len, parse_mode)? else {
			return Ok(None);
		};

		match info.ident {
			AtomIdent::Fourcc(ident) if IMPORTANT_CONTAINERS.contains(&ident) => {},
			_ => {
				*reader_len = reader_len.saturating_sub(info.len);

				// Otherwise, we don't care about the atom's contents
				let locates_items = info.ident == META_ATOM_IDENT && locates_items(reader, &info)?;
				skip_atom(reader, info.extended, info.len)?;
				return Ok(Some(ContextualAtom {
					info,
					children: Vec::new(),
					locates_items,
				}));
			},
		}

		let mut len = info.data_len();
		let mut children = Vec::new();

		// See meta_is_full for details
		if info.ident == META_ATOM_IDENT && meta_is_full(reader)? {
			len -= 4;
		}

		while let Some(child) = Self::read(reader, &mut len, parse_mode)? {
			children.push(child);

			// `QuickTime` can end the list with four zeros
			if info.ident == AtomIdent::Fourcc(*b"udta") && len == 4 {
				len = 0;
				reader.seek(SeekFrom::Current(4))?;
			}
		}

		if len != 0 {
			return Err(AtomParseError::message(
				Some(info.ident),
				"unable to read entire container",
			));
		}

		*reader_len = reader_len.saturating_sub(info.len);
		// reader.seek(SeekFrom::Current(*reader_len as i64))?; // Skip any remaining bytes
		Ok(Some(ContextualAtom {
			info,
			children,
			locates_items: false,
		}))
	}

	/// This finds all instances of the `expected` fourcc within the atom's children
	///
	/// If `recurse` is `true`, then this will also search the children's children, and so on.
	pub(super) fn find_all_children(
		&self,
		expected: [u8; 4],
		recurse: bool,
	) -> AtomFindAll<std::slice::Iter<'_, ContextualAtom>> {
		AtomFindAll {
			atoms: self.children.iter(),
			expected_fourcc: expected,
			recurse,
			current_container: None,
		}
	}
}

/// Whether a `meta` atom has an `iloc` atom, which leaves the reader where it was
///
/// That has the positions of items, such as embedded XML documents, which can be anywhere in the file.
fn locates_items<R>(reader: &mut R, info: &AtomInfo) -> Result<bool, AtomParseError>
where
	R: Read + Seek,
{
	let start = reader.stream_position()?;
	let mut len = info.data_len();
	// It is too short to have any
	if len < 2 * ATOM_HEADER_LEN {
		return Ok(false);
	}
	if meta_is_full(reader)? {
		len -= 4;
	}
	let mut found = false;
	while !found && len >= ATOM_HEADER_LEN {
		let Ok(Some(child)) = AtomInfo::read(reader, len, ParsingMode::Relaxed) else {
			break;
		};
		found = child.ident == AtomIdent::Fourcc(*b"iloc");
		len = len.saturating_sub(child.len);
		skip_atom(reader, child.extended, child.len)?;
	}
	reader.seek(SeekFrom::Start(start))?;
	Ok(found)
}

pub(super) struct ContextualAtoms(Vec<ContextualAtom>);

impl ContextualAtoms {
	/// Whether the file has positions of items, which would be wrong if anything moves
	fn locates_items(&self) -> bool {
		fn any(atoms: &[ContextualAtom]) -> bool {
			let mut atoms = atoms.iter();
			atoms.any(|atom| atom.locates_items || any(&atom.children))
		}
		any(&self.0)
	}

	pub(super) fn find_atom(&self, fourcc: [u8; 4]) -> Option<&ContextualAtom> {
		self.0
			.iter()
			.find(|atom| matches!(atom.info.ident, AtomIdent::Fourcc(ident) if ident == fourcc))
	}
}

/// This is a simple wrapper around a [`Cursor`] that allows us to store additional atom information
///
/// Of a file, it only holds the `moov` atom, as the media beside it can be larger than the memory.
///
/// The `atoms` field contains all of the atoms within the file, with containers deemed important (see `IMPORTANT_CONTAINERS`)
/// being parsed recursively. We are then able to use this information to find atoms nested deeply within the file.
///
/// Atoms that are not "important" containers are simply parsed at the top level, with all children being skipped.
pub(super) struct AtomWriter {
	contents: RefCell<Cursor<Vec<u8>>>,
	/// Where the contents are in the file
	range: Range<u64>,
	/// The length of the file
	file_len: u64,
	atoms: ContextualAtoms,
}

impl AtomWriter {
	/// Create a new [`AtomWriter`]
	///
	/// NOTE: This will not parse `content` for atoms. If you need to do that, use [`AtomWriter::new_from_file`]
	pub(super) fn new(content: Vec<u8>, _parse_mode: ParsingMode) -> Self {
		let len = content.len() as u64;
		Self {
			contents: RefCell::new(Cursor::new(content)),
			range: 0..len,
			file_len: len,
			atoms: ContextualAtoms(Vec::new()),
		}
	}

	/// Create a new [`AtomWriter`]
	///
	/// This will parse the atoms of the file, and read its `moov` atom into memory.
	pub(super) fn new_from_file<F>(
		file: &mut F,
		parse_mode: ParsingMode,
	) -> Result<Self, Mp4ParseError>
	where
		F: FileLike,
	{
		let file_len = file.seek(SeekFrom::End(0))?;
		file.rewind()?;

		let mut remaining = file_len;
		let mut atoms = Vec::new();
		while let Some(atom) = ContextualAtom::read(file, &mut remaining, parse_mode)? {
			atoms.push(atom);
		}
		let atoms = ContextualAtoms(atoms);

		let Some(moov) = atoms.find_atom(*b"moov") else {
			return Err(Mp4ParseError::missing_moov());
		};
		let range = moov.info.start..moov.info.start + moov.info.len;

		let moov_len = usize::try_from(moov.info.len).map_err(|_| TooMuchDataError)?;
		// This has the index of all media, which can be larger than any item in a tag may be. The
		// file is at least as large.
		let mut contents = Vec::new();
		contents
			.try_reserve_exact(moov_len)
			.map_err(|_| TooMuchDataError)?;
		contents.resize(moov_len, 0);
		file.seek(SeekFrom::Start(range.start))?;
		file.read_exact(&mut contents)?;

		Ok(Self {
			contents: RefCell::new(Cursor::new(contents)),
			range,
			file_len,
			atoms,
		})
	}

	pub(super) fn atoms(&self) -> &ContextualAtoms {
		&self.atoms
	}

	pub(super) fn into_contents(self) -> Vec<u8> {
		self.contents.into_inner().into_inner()
	}

	/// Start a write operation
	///
	/// All positions in it are those in the file, before the write.
	///
	/// # Panics
	///
	/// This will panic if a write is already active. Any previous handle **must** be dropped.
	pub(super) fn start_write<F, T, E>(&self, f: F) -> Result<T, FileEncodingError>
	where
		F: FnOnce(&mut AtomWriterCompanion<'_>) -> Result<T, E>,
		E: Into<FileEncodingError>,
	{
		let mut companion = AtomWriterCompanion {
			shift_pos: None,
			range: self.range.clone(),
			is_last: self.range.end == self.file_len,
			atoms: self.atoms(),
			contents: self.contents.borrow_mut(),
		};

		match f(&mut companion) {
			Ok(val) => companion.finish().map(|_| val),
			Err(e) => Err(e.into()),
		}
	}

	/// Put the contents in the place of the old ones in the file, and move what follows them.
	///
	/// The file only changes if this can update all positions in it.
	pub(super) fn save_to<F>(self, file: &mut F) -> Result<(), FileEncodingError>
	where
		F: FileLike,
	{
		let positions = self.moved_positions(file)?;
		let Self {
			contents, range, ..
		} = self;
		file.splice(range, &contents.into_inner().into_inner())?;

		for (at, position) in positions {
			file.seek(SeekFrom::Start(at))?;
			match position {
				Position::Short(position) => file.write_u32::<BigEndian>(position)?,
				Position::Long(position) => file.write_u64::<BigEndian>(position)?,
			}
		}

		Ok(())
	}

	/// The positions in fragments and their index once the contents are in the file, each with the
	/// place that it is at then.
	///
	/// When all media follow moov, the fragments, their data and their index move together.
	/// Relative positions stay valid, such as all those of a `sidx` atom.
	fn moved_positions<F>(&self, file: &mut F) -> Result<Vec<(u64, Position)>, FileEncodingError>
	where
		F: FileLike,
	{
		let atoms = &self.atoms;
		let difference = self.contents.borrow().get_ref().len() as i64
			- (self.range.end - self.range.start) as i64;
		let is_fragmented = atoms.find_atom(*b"moof").is_some()
			|| atoms
				.find_atom(*b"moov")
				.is_some_and(|moov| moov.find_all_children(*b"mvex", false).next().is_some());
		if difference == 0 || !is_fragmented {
			return Ok(Vec::new());
		}

		let refuse = || {
			FileEncodingError::new(
				FileType::Mp4,
				"Moving the media in this fragmented file could break playback".into(),
			)
		};
		let movie_end = self.range.end;
		if atoms
			.0
			.last()
			.is_none_or(|last| last.info.start + last.info.len != self.file_len)
		{
			return Err(refuse());
		}

		let mut positions = Vec::new();
		for atom in &atoms.0 {
			let AtomIdent::Fourcc(ident) = atom.info.ident else {
				continue;
			};
			if matches!(&ident, b"moof" | b"mdat" | b"sidx" | b"mfra")
				&& atom.info.start < movie_end
			{
				return Err(refuse());
			}
			match &ident {
				b"moof" => {
					for header in atom.find_all_children(*b"tfhd", true) {
						read_base(file, header, &mut positions)?;
					}
				},
				b"mfra" => {
					for table in atom.find_all_children(*b"tfra", false) {
						read_index(file, table, &mut positions)?;
					}
				},
				_ => {},
			}
		}

		let moved = |position: u64| position.checked_add_signed(difference).ok_or_else(refuse);
		for (at, position) in &mut positions {
			*at = moved(*at)?;
			match position {
				Position::Short(value) => {
					let new = moved(u64::from(*value))?;
					*value = u32::try_from(new).map_err(|_| refuse())?;
				},
				Position::Long(value) => *value = moved(*value)?,
			}
		}
		Ok(positions)
	}
}

/// A position in the file, as it is written
enum Position {
	Short(u32),
	Long(u64),
}

/// Read the position of the data of a fragment, if its `tfhd` atom has one
fn read_base<F>(
	file: &mut F,
	header: &AtomInfo,
	positions: &mut Vec<(u64, Position)>,
) -> Result<(), FileEncodingError>
where
	F: FileLike,
{
	file.seek(SeekFrom::Start(header.data_start()))?;
	let version_flags = file.read_u32::<BigEndian>()?;
	if version_flags & 1 != 0 {
		if header.data_len() < 16 {
			return Err(SizeMismatchError.into());
		}
		file.seek(SeekFrom::Current(4))?; // Track ID
		let at = file.stream_position()?;
		positions.push((at, Position::Long(file.read_u64::<BigEndian>()?)));
	}
	Ok(())
}

/// Read the positions of the fragments from a `tfra` atom, by which players find a time in the file
fn read_index<F>(
	file: &mut F,
	table: &AtomInfo,
	positions: &mut Vec<(u64, Position)>,
) -> Result<(), FileEncodingError>
where
	F: FileLike,
{
	file.seek(SeekFrom::Start(table.data_start()))?;
	let is_long = file.read_u8()? == 1;
	file.seek(SeekFrom::Current(3 + 4))?; // Flags, track ID
	let lengths = file.read_u32::<BigEndian>()?;
	let count = file.read_u32::<BigEndian>()?;

	// The numbers of the track, the run and the sample in the fragment have up to 4 bytes each
	let numbers: u32 = [4, 2, 0].map(|bits| (lengths >> bits & 3) + 1).iter().sum();
	let time_len = if is_long { 8 } else { 4 };
	let entry_len = u64::from(2 * time_len + numbers);
	let header_len = 4 * 4;
	if u64::from(count).saturating_mul(entry_len) + header_len > table.data_len() {
		return Err(SizeMismatchError.into());
	}
	for _ in 0..count {
		file.seek(SeekFrom::Current(i64::from(time_len)))?;
		let at = file.stream_position()?;
		let position = if is_long {
			Position::Long(file.read_u64::<BigEndian>()?)
		} else {
			Position::Short(file.read_u32::<BigEndian>()?)
		};
		positions.push((at, position));
		file.seek(SeekFrom::Current(i64::from(numbers)))?;
	}
	Ok(())
}

/// The actual handler of the writing operations
///
/// NOTE: The writer **must** be `finish()`ed before dropping
pub(super) struct AtomWriterCompanion<'a> {
	shift_pos: Option<u64>,
	range: Range<u64>,
	is_last: bool,
	atoms: &'a ContextualAtoms,
	contents: RefMut<'a, Cursor<Vec<u8>>>,
}

impl AtomWriterCompanion<'_> {
	/// Replace the contents of the given range
	///
	/// NOTE: This will not affect the position of the inner [`Cursor`]
	pub(super) fn splice<I>(&mut self, range: Range<u64>, replacement: I)
	where
		I: IntoIterator<Item = u8>,
	{
		self.shift_pos = Some(self.shift_pos.map_or(range.start, |p| p.min(range.start)));
		let [start, end] = [range.start, range.end].map(|pos| (pos - self.range.start) as usize);
		self.contents.get_mut().splice(start..end, replacement);
	}

	/// Write an atom's size
	///
	/// NOTES:
	/// * This expects the cursor to be at the start of the atom size
	/// * This will leave the cursor at the start of the atom's data
	pub(super) fn write_atom_size(
		&mut self,
		start: u64,
		size: u64,
		extended: bool,
	) -> std::io::Result<()> {
		// If an atom already has an extended size, we'll just overwrite it instead of replacing it
		// with a 32-bit size, even if it fits
		if !extended && u32::try_from(size).is_ok() {
			// ???? (identifier)
			self.write_u32::<BigEndian>(size as u32)?;
			self.seek(SeekFrom::Current(IDENTIFIER_LEN as i64))?;
			return Ok(());
		}

		// 64-bit extended size
		// 0001 (identifier) ????????

		// Extended size indicator
		self.write_u32::<BigEndian>(1)?;
		// Skip identifier
		self.seek(SeekFrom::Current(IDENTIFIER_LEN as i64))?;

		if extended {
			// Overwrite existing extended size
			self.write_u64::<BigEndian>(size)?;
		} else {
			let data_start = start + ATOM_HEADER_LEN;
			self.splice(data_start..data_start, size.to_be_bytes());

			self.seek(SeekFrom::Current(8))?;
		}

		Ok(())
	}

	pub(super) fn len(&self) -> usize {
		self.contents.get_ref().len()
	}

	/// Whether nothing in the file has to move if the contents grow
	pub(super) fn is_last(&self) -> bool {
		self.is_last
	}

	/// Whether what follows can move closer to the start of the file
	///
	/// Other atoms can have positions that would need a change, too. A tag that grows can only try, but
	/// one that shrinks does not need to move anything.
	pub(super) fn can_shrink(&self) -> bool {
		let atoms = self.atoms;
		!atoms.locates_items()
			&& atoms.find_atom(*b"moof").is_none()
			&& atoms.find_atom(*b"moov").is_some_and(|moov| {
				let has = |ident| moov.find_all_children(ident, true).next().is_some();
				!has(*b"mvex") && !has(*b"saio")
			})
	}

	/// Finishes the write operation and updates offset atoms if needed
	fn finish(mut self) -> Result<(), FileEncodingError> {
		self.update_offsets()
	}

	/// Update `moov` offset atoms, if needed
	///
	/// This updates:
	///
	/// * `moov.stco`
	/// * `moov.co64`
	///
	/// Whenever a write handle is finished.
	fn update_offsets(&mut self) -> Result<(), FileEncodingError> {
		let Some(shift_pos) = self.shift_pos else {
			// No edits were made
			return Ok(());
		};

		let difference = self.len() as i64 - (self.range.end - self.range.start) as i64;
		if difference == 0 {
			// Contents didn't shift at all
			return Ok(());
		}

		if self.atoms.locates_items() {
			return Err(FileEncodingError::new(
				FileType::Mp4,
				"Moving the media in this file could break other data that is embedded in it"
					.into(),
			));
		}

		let Some(moov) = self.atoms.find_atom(*b"moov") else {
			return Ok(());
		};

		// Positions of what players need to decrypt the media, which can be anywhere in the file
		if moov.find_all_children(*b"saio", true).next().is_some() {
			return Err(FileEncodingError::new(
				FileType::Mp4,
				"Moving the media in this encrypted file could break playback".into(),
			));
		}

		log::debug!("Checking for offset atoms to update");

		// 32-bit offsets
		for stco in moov.find_all_children(*b"stco", true) {
			log::trace!("Found `stco` atom");

			let mut stco_start = stco.start;
			if stco_start >= shift_pos {
				stco_start = (stco_start as i64 + difference) as u64;
			}

			// Header (4 or 8)
			// Version (1)
			// Flags (3)
			self.seek(SeekFrom::Start(stco_start + stco.header_size() + 1 + 3))?;

			let count = self.read_u32::<BigEndian>()?;
			if stco.data_len() < 8 + u64::from(count) * 4 {
				return Err(SizeMismatchError.into());
			}
			for _ in 0..count {
				let read_offset = self.read_u32::<BigEndian>()?;
				if u64::from(read_offset) < shift_pos {
					continue;
				}
				let Ok(new_offset) = u32::try_from(i64::from(read_offset) + difference) else {
					return Err(FileEncodingError::new(
						FileType::Mp4,
						"The file is almost 4 GiB large, and its index cannot point any further"
							.into(),
					));
				};
				self.seek(SeekFrom::Current(-4))?;
				self.write_u32::<BigEndian>(new_offset)?;

				log::trace!("Updated offset from {read_offset} to {new_offset}");
			}
		}

		// 64-bit offsets
		for co64 in moov.find_all_children(*b"co64", true) {
			log::trace!("Found `co64` atom");

			let mut co64_start = co64.start;
			if co64_start >= shift_pos {
				co64_start = (co64_start as i64 + difference) as u64;
			}

			// Header (4 or 8)
			// Version (1)
			// Flags (3)
			self.seek(SeekFrom::Start(co64_start + co64.header_size() + 1 + 3))?;

			let count = self.read_u32::<BigEndian>()?;
			if co64.data_len() < 8 + u64::from(count) * 8 {
				return Err(SizeMismatchError.into());
			}
			for _ in 0..count {
				let read_offset = self.read_u64::<BigEndian>()?;
				if read_offset < shift_pos {
					continue;
				}

				self.seek(SeekFrom::Current(-8))?;
				self.write_u64::<BigEndian>((read_offset as i64 + difference) as u64)?;

				log::trace!(
					"Updated offset from {read_offset} to {}",
					((read_offset as i64) + difference) as u64
				);
			}
		}

		Ok(())
	}
}

impl Seek for AtomWriterCompanion<'_> {
	fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
		let start = self.range.start;
		let pos = match pos {
			SeekFrom::Start(pos) => {
				SeekFrom::Start(pos.checked_sub(start).ok_or(ErrorKind::InvalidInput)?)
			},
			pos => pos,
		};
		Ok(start + self.contents.seek(pos)?)
	}
}

impl Read for AtomWriterCompanion<'_> {
	fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
		self.contents.read(buf)
	}
}

impl Write for AtomWriterCompanion<'_> {
	fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
		self.contents.write(buf)
	}

	fn flush(&mut self) -> std::io::Result<()> {
		self.contents.flush()
	}
}

pub struct AtomFindAll<I> {
	atoms: I,
	expected_fourcc: [u8; 4],
	recurse: bool,
	current_container: Option<Box<AtomFindAll<I>>>,
}

impl<'a> Iterator for AtomFindAll<std::slice::Iter<'a, ContextualAtom>> {
	type Item = &'a AtomInfo;

	fn next(&mut self) -> Option<Self::Item> {
		if let Some(ref mut container) = self.current_container {
			match container.next() {
				Some(next) => {
					return Some(next);
				},
				None => {
					self.current_container = None;
				},
			}
		}

		loop {
			let atom = self.atoms.next()?;
			let AtomIdent::Fourcc(fourcc) = atom.info.ident else {
				continue;
			};

			if fourcc == self.expected_fourcc {
				return Some(&atom.info);
			}

			if self.recurse {
				if atom.children.is_empty() {
					continue;
				}

				self.current_container = Some(Box::new(
					atom.find_all_children(self.expected_fourcc, self.recurse),
				));

				return self.next();
			}
		}
	}
}

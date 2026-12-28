use super::atom_info::{ATOM_HEADER_LEN, AtomIdent, AtomInfo};
use super::ilst::Ilst;
use super::ilst::read::parse_ilst;
use super::quicktime;
use super::read::{AtomReader, find_child_atom, meta_is_full, skip_atom};
use crate::config::ParseOptions;
use crate::error::TagParseError;
use crate::mp4::error::Mp4ParseError;
use crate::mp4::ilst::error::IlstParseError;

use std::io::{Read, Seek, SeekFrom};

pub(crate) struct Moov {
	// Represents the trak.mdia atom
	pub(crate) traks: Vec<AtomInfo>,
	// Represents a parsed moov.udta.meta.ilst
	pub(crate) ilst: Option<Ilst>,
	// Whether media can be in fragments as well, whose length the traks do not have
	pub(crate) is_fragmented: bool,
}

impl Moov {
	pub(super) fn find<R>(reader: &mut AtomReader<R>) -> Result<AtomInfo, Mp4ParseError>
	where
		R: Read + Seek,
	{
		let mut moov = None;

		while let Ok(Some(atom)) = reader.next() {
			if atom.ident == AtomIdent::Fourcc(*b"moov") {
				moov = Some(atom);
				break;
			}

			skip_atom(reader, atom.extended, atom.len)?;
		}

		moov.ok_or_else(Mp4ParseError::missing_moov)
	}

	pub(super) fn parse<R>(
		reader: &mut AtomReader<R>,
		parse_options: ParseOptions,
		is_quicktime: bool,
	) -> Result<Self, Mp4ParseError>
	where
		R: Read + Seek,
	{
		let mut traks = Vec::new();
		let mut ilst = None;
		let mut is_fragmented = false;

		while let Ok(Some(atom)) = reader.next() {
			is_fragmented |= atom.ident == AtomIdent::Fourcc(*b"mvex");
			if let AtomIdent::Fourcc(fourcc) = atom.ident {
				match &fourcc {
					b"trak" if parse_options.read_properties => {
						// All we need from here is trak.mdia
						if let Some(mdia) = find_child_atom(
							reader,
							atom.data_len(),
							*b"mdia",
							parse_options.parsing_mode,
						)? {
							skip_atom(reader, mdia.extended, mdia.len)?;
							traks.push(mdia);
						}
					},
					b"udta" if parse_options.read_tags => {
						let ilst_parsed =
							ilst_from_udta(reader, parse_options, atom.data_len(), is_quicktime)
								.map_err(TagParseError::from)?;
						if let Some(ilst_parsed) = ilst_parsed {
							let Some(mut existing_ilst) = ilst else {
								ilst = Some(ilst_parsed);
								continue;
							};

							log::warn!("Multiple `ilst` atoms found, combining them");
							for atom in ilst_parsed.atoms {
								existing_ilst.insert(atom);
							}

							ilst = Some(existing_ilst);
						}
					},
					_ => skip_atom(reader, atom.extended, atom.len)?,
				}

				continue;
			}

			skip_atom(reader, atom.extended, atom.len)?
		}

		Ok(Self {
			traks,
			ilst,
			is_fragmented,
		})
	}
}

/// Read the tag in a `udta` atom, and leave the reader at the end of that
fn ilst_from_udta<R>(
	reader: &mut AtomReader<R>,
	parse_options: ParseOptions,
	mut len: u64,
	is_quicktime: bool,
) -> Result<Option<Ilst>, IlstParseError>
where
	R: Read + Seek,
{
	let mut found_meta = false;
	let mut ilst = None;
	let mut texts = Vec::new();

	// The texts of `QuickTime` can be on both sides of `meta`
	while len >= ATOM_HEADER_LEN && (is_quicktime || !found_meta) {
		// A size of zero ends the list, whatever is after that
		let is_end = reader.read_u32()? == 0;
		reader.seek(SeekFrom::Current(-4))?;
		if is_end {
			break;
		}
		let Some(atom) = reader.next()? else {
			break;
		};
		len = len.saturating_sub(atom.len);

		if atom.ident == AtomIdent::Fourcc(*b"meta") && !found_meta {
			found_meta = true;
			ilst = ilst_from_meta(reader, parse_options, atom.data_len())?;
		} else if is_quicktime {
			texts.extend(quicktime::read(reader, &atom)?);
		} else {
			skip_atom(reader, atom.extended, atom.len)?;
		}
	}
	reader.seek(SeekFrom::Current(len as i64))?;

	quicktime::fill_in(&mut ilst, &texts);
	Ok(ilst)
}

/// Read the tag in a `meta` atom, and leave the reader at the end of that
fn ilst_from_meta<R>(
	reader: &mut AtomReader<R>,
	parse_options: ParseOptions,
	mut len: u64,
) -> Result<Option<Ilst>, IlstParseError>
where
	R: Read + Seek,
{
	// It's possible for the `meta` atom to be non-full,
	// so we have to check for that case
	if meta_is_full(reader)? {
		len = len.saturating_sub(4);
	}

	let mut ilst = None;
	while len >= ATOM_HEADER_LEN {
		let Some(atom) = reader.next()? else {
			break;
		};
		len = len.saturating_sub(atom.len);

		if atom.ident == AtomIdent::Fourcc(*b"ilst") {
			ilst = Some(parse_ilst(reader, parse_options, atom.data_len())?);
			break;
		}
		skip_atom(reader, atom.extended, atom.len)?;
	}
	reader.seek(SeekFrom::Current(len as i64))?;

	Ok(ilst)
}

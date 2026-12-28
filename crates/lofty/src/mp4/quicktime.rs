//! The texts that `QuickTime` and FFmpeg keep in `udta` itself, where MP4 has an `ilst`

use super::atom_info::{ATOM_HEADER_LEN, AtomIdent, AtomInfo};
use super::error::AtomParseError;
use super::ilst::Ilst;
use super::ilst::atom::Atom;
use super::read::skip_atom;
use super::writer::AtomWriterCompanion;
use crate::config::ParsingMode;
use crate::macros::try_vec;

use std::io::{Read, Seek, SeekFrom, Write};

use encoding_rs::{BIG5, EUC_KR, Encoding, GBK, MACINTOSH, SHIFT_JIS, UTF_8, X_MAC_CYRILLIC};

/// The major brand of a file, which older ones do not have
pub(super) const BRAND: &str = "qt  ";

/// What an older file can start with, as only later ones have an `ftyp`
const FIRST_ATOMS: [&[u8; 4]; 6] = [b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot"];

/// Whether a file that starts with an atom of this name can be from `QuickTime`
pub(crate) fn is_first(name: &[u8]) -> bool {
	FIRST_ATOMS.iter().any(|first| *first == name)
}

/// A size and a language come before each text
const TEXT_HEADER_LEN: usize = 4;

/// The item of an `ilst` for a text in `udta`
fn item(name: [u8; 4]) -> Option<AtomIdent<'static>> {
	Some(AtomIdent::Fourcc(match &name {
		b"\xa9nam" | b"\xa9ART" | b"\xa9alb" | b"\xa9day" | b"\xa9cmt" | b"\xa9gen"
		| b"\xa9wrt" => name,
		b"\xa9cpy" => *b"cprt",
		b"\xa9des" => *b"desc",
		_ => return None,
	}))
}

/// The text of an atom, unless it has one in each of several languages
fn text(contents: &[u8]) -> Option<String> {
	let (header, text) = contents.split_at_checked(TEXT_HEADER_LEN)?;
	let size = u16::from_be_bytes([header[0], header[1]]);
	if usize::from(size) != text.len() {
		return None;
	}
	let encoding = match u16::from_be_bytes([header[2], header[3]]) {
		// The languages of the Macintosh, each with an encoding
		11 => SHIFT_JIS,
		19 => BIG5,
		23 => EUC_KR,
		32 => X_MAC_CYRILLIC,
		33 => GBK,
		0..0x400 | 0x7FFF => MACINTOSH,
		_ => Encoding::for_bom(text).map_or(UTF_8, |(encoding, _)| encoding),
	};
	let (text, is_broken) = encoding.decode_with_bom_removal(text);
	(!is_broken).then(|| text.trim_end_matches('\0').to_owned())
}

/// Read an atom of `udta` whose header was just read, if it is such a text
///
/// This leaves the reader at the end of the atom.
pub(super) fn read<R>(
	reader: &mut R,
	atom: &AtomInfo,
) -> Result<Option<Atom<'static>>, AtomParseError>
where
	R: Read + Seek,
{
	let found = match atom.ident {
		AtomIdent::Fourcc(name) => item(name),
		AtomIdent::Freeform { .. } => None,
	};
	let longest = TEXT_HEADER_LEN + usize::from(u16::MAX);
	let len = usize::try_from(atom.data_len())
		.ok()
		.filter(|len| *len <= longest);
	let (Some(ident), Some(len)) = (found, len) else {
		skip_atom(reader, atom.extended, atom.len)?;
		return Ok(None);
	};
	let mut contents = try_vec![0; len]?;
	reader.read_exact(&mut contents)?;
	let text = text(&contents).filter(|text| !text.is_empty());
	Ok(text.map(|text| Atom::text(ident, text)))
}

/// Add the texts that the tag has no item for
pub(super) fn fill_in(tag: &mut Option<Ilst>, texts: &[Atom<'static>]) {
	let comment = texts
		.iter()
		.find(|text| text.ident == AtomIdent::Fourcc(*b"\xa9cmt"));
	for text in texts {
		// FFmpeg writes a comment as a description too
		let repeats = text.ident == AtomIdent::Fourcc(*b"desc")
			&& comment.is_some_and(|comment| comment.data().eq(text.data()));
		let has = |tag: &Ilst| tag.get(text.ident()).is_some();
		if !repeats && !tag.as_ref().is_some_and(has) {
			tag.get_or_insert_default().insert(text.clone());
		}
	}
}

/// Make the texts in `udta` padding, as the `ilst` has them after a save
///
/// Players that know both would show both. Nothing has to move for this.
pub(super) fn clear(
	writer: &mut AtomWriterCompanion<'_>,
	udta: &AtomInfo,
	parse_mode: ParsingMode,
) -> Result<(), AtomParseError> {
	let end = udta.start + udta.len;
	let mut at = udta.data_start();
	while end - at >= ATOM_HEADER_LEN {
		writer.seek(SeekFrom::Start(at))?;
		let Some(atom) = AtomInfo::read(writer, end - at, parse_mode)? else {
			break;
		};
		if read(writer, &atom)?.is_some() {
			writer.seek(SeekFrom::Start(atom.start + 4))?;
			writer.write_all(b"free")?;
			writer.seek(SeekFrom::Start(atom.data_start()))?;
			std::io::copy(&mut std::io::repeat(0).take(atom.data_len()), writer)?;
		}
		at = atom.start + atom.len;
	}
	Ok(())
}

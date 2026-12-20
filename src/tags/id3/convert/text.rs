//! Text fields, including those embedded in binary frames.

use super::Frame;
use crate::tags::{
    genre,
    id3::{leading_text, texts, utf16},
};

pub(super) fn encoded(encoding: u8, value: &str) -> Vec<u8> {
    let mut bytes = vec![encoding];
    match encoding {
        0 => bytes.extend(value.chars().filter_map(|c| u8::try_from(c).ok())),
        1 => bytes.extend(utf16(value)),
        2 => bytes.extend(value.encode_utf16().flat_map(u16::to_be_bytes)),
        _ => bytes.extend(value.as_bytes()),
    }
    bytes
}

pub(super) fn convert(frame: &mut Frame, v4: bool) {
    let Some((&encoding, data)) = frame.body.split_first() else {
        return;
    };
    // A malformed text frame still has value to a program that knows how to read it.
    if encoding > 3 {
        return;
    }
    if frame.id == *b"TCON"
        && let Some(values) = texts(encoding, data)
    {
        let values = values.iter().map(String::as_str);
        let genres = if v4 {
            genre::separate(values).join("\0")
        } else {
            genre::joined(values)
        };
        frame.body = encoded(if !v4 && encoding > 1 { 1 } else { encoding }, &genres);
        return;
    }
    if v4 {
        return;
    }
    let body = match &frame.id {
        b"IPLS" | b"COMM" | b"USLT" | [b'T', ..] | b"GRP1" | b"MVNM" | b"MVIN" => {
            strings(&frame.id, encoding, data)
        }
        _ if encoding > 1 => embedded(&frame.id, encoding, data),
        _ => None,
    };
    if let Some(body) = body {
        frame.body = body;
    }
}

fn strings(id: &[u8], encoding: u8, data: &[u8]) -> Option<Vec<u8>> {
    let language = matches!(id, b"COMM" | b"USLT");
    let (prefix, rest) = data.split_at_checked(if language { 3 } else { 0 })?;
    let values = texts(encoding, rest)?;
    let descriptions = usize::from(language || id == b"TXXX");
    let pairs = id == b"IPLS";
    if encoding <= 1 && (pairs || values.len() <= descriptions + 1) {
        return None;
    }
    let mut body = vec![1];
    body.extend(prefix);
    if pairs {
        for text in values {
            body.extend(utf16(&text));
            body.extend([0, 0]);
        }
    } else {
        let (description, values) = values.split_at_checked(descriptions)?;
        if let Some(text) = description.first() {
            body.extend(utf16(text));
            body.extend([0, 0]);
        }
        body.extend(utf16(&values.join("; ")));
    }
    Some(body)
}

/// Only the encoded strings change. Copy the Latin-1 fields, timestamps and opaque
/// remainder exactly, even when they contain bytes that look like terminators.
fn embedded(id: &[u8], encoding: u8, mut data: &[u8]) -> Option<Vec<u8>> {
    fn copy(out: &mut Vec<u8>, data: &mut &[u8], count: usize) -> Option<()> {
        let (part, rest) = data.split_at_checked(count)?;
        out.extend(part);
        *data = rest;
        Some(())
    }
    fn latin(out: &mut Vec<u8>, data: &mut &[u8]) -> Option<()> {
        let end = data.iter().position(|&b| b == 0)?;
        copy(out, data, end + 1)
    }
    let mut out = vec![1];
    match id {
        b"APIC" => {
            latin(&mut out, &mut data)?;
            copy(&mut out, &mut data, 1)?;
        }
        b"GEOB" => latin(&mut out, &mut data)?,
        b"WXXX" => {}
        b"SYLT" => copy(&mut out, &mut data, 5)?,
        b"OWNE" | b"COMR" => {
            latin(&mut out, &mut data)?;
            copy(&mut out, &mut data, 8)?;
            if id == b"COMR" {
                latin(&mut out, &mut data)?;
                copy(&mut out, &mut data, 1)?;
            }
        }
        b"USER" => copy(&mut out, &mut data, 3)?,
        _ => return None,
    }
    if matches!(id, b"USER" | b"OWNE") {
        out.extend(utf16(&leading_text(encoding, data)?));
        return Some(out);
    }
    let mut count = 0;
    loop {
        if id == b"SYLT" && count > 0 && data.is_empty() {
            break;
        }
        let end = if encoding == 2 {
            2 * data
                .as_chunks::<2>()
                .0
                .iter()
                .position(|unit| *unit == [0, 0])?
        } else {
            data.iter().position(|&b| b == 0)?
        };
        out.extend(utf16(&leading_text(encoding, &data[..end])?));
        out.extend([0, 0]);
        data = &data[end + if encoding == 2 { 2 } else { 1 }..];
        if id == b"SYLT" {
            if count > 0 {
                copy(&mut out, &mut data, 4)?;
            }
        } else if count > 0 || !matches!(id, b"GEOB" | b"COMR") {
            break;
        }
        count += 1;
    }
    out.extend(data);
    Some(out)
}

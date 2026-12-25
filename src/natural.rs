//! Natural text order for sorting values and paths.

use std::{borrow::Cow, cmp::Ordering};

/// Text that sorts in natural order: digit runs compare by numeric value and other text compares
/// case-insensitively, so `Track 9` sorts before `Track 10` and `abc` next to `ABC`.
///
/// Values that differ only in case or leading zeros fall back to code point order, so the order
/// is total and deterministic. Letters compare by code point after lowercasing rather than by a
/// locale's collation, so accented letters sort after unaccented ones.
#[derive(Debug)]
pub struct Natural<T>(pub T);

impl<T: AsRef<str>> Ord for Natural<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        compare(self.0.as_ref(), other.0.as_ref())
    }
}

impl<T: AsRef<str>> PartialOrd for Natural<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T: AsRef<str>> PartialEq for Natural<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl<T: AsRef<str>> Eq for Natural<T> {}

/// A number with all of its three decimals, for the natural order. That would have 3.25 after 3.5
/// otherwise, as 25 is more than 5.
pub(crate) fn padded(number: Cow<'_, str>) -> Cow<'_, str> {
    match number.split_once('.') {
        Some((whole, decimals)) => format!("{whole}.{decimals:0<3}").into(),
        None => number,
    }
}

/// Compare text in the natural order described on [`Natural`].
#[must_use]
pub fn compare(a: &str, b: &str) -> Ordering {
    // Sorted columns often repeat values, and equal text needs no chunking.
    if a == b {
        return Ordering::Equal;
    }
    compare_chunks(a, b).then_with(|| a.cmp(b))
}

fn compare_chunks(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (Chunks(a), Chunks(b));
    loop {
        let ordering = match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(Chunk::Digits(a)), Some(Chunk::Digits(b))) => {
                let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
                a.len().cmp(&b.len()).then_with(|| a.cmp(b))
            }
            (Some(Chunk::Text(a)), Some(Chunk::Text(b))) => compare_folded(a, b),
            (Some(Chunk::Digits(_)), Some(Chunk::Text(_))) => Ordering::Less,
            (Some(Chunk::Text(_)), Some(Chunk::Digits(_))) => Ordering::Greater,
        };
        if ordering.is_ne() {
            return ordering;
        }
    }
}

fn compare_folded(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        let a = a.bytes().map(|byte| byte.to_ascii_lowercase());
        a.cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
    } else {
        let a = a.chars().flat_map(char::to_lowercase);
        a.cmp(b.chars().flat_map(char::to_lowercase))
    }
}

enum Chunk<'a> {
    Digits(&'a str),
    Text(&'a str),
}

/// Splits text into maximal runs of ASCII digits and of everything else.
struct Chunks<'a>(&'a str);

impl<'a> Iterator for Chunks<'a> {
    type Item = Chunk<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let digits = self.0.as_bytes().first()?.is_ascii_digit();
        // ASCII digits never occur inside a multi-byte character, so a byte index is a boundary.
        let end = self
            .0
            .bytes()
            .position(|byte| byte.is_ascii_digit() != digits)
            .unwrap_or(self.0.len());
        let (chunk, rest) = self.0.split_at(end);
        self.0 = rest;
        Some(if digits {
            Chunk::Digits(chunk)
        } else {
            Chunk::Text(chunk)
        })
    }
}

#[cfg(test)]
mod tests;

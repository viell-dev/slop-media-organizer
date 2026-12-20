//! Genres as ID3 stores them: by name, or by a reference to one of the numbered ones of `ID3v1`.
//!
//! `ID3v2.3` has the references in parentheses before the text, as in `(4)Eurodisco`, and a
//! parenthesis that begins a text twice. `ID3v2.4` has several texts, of which a number alone is a
//! reference. Programs mix the two.

use lofty::id3::v1::GENRES;

/// The name that a reference stands for.
fn named(code: &str) -> Option<&'static str> {
    match code {
        "RX" => Some("Remix"),
        "CR" => Some("Cover"),
        _ if code.bytes().all(|byte| byte.is_ascii_digit()) => {
            GENRES.get(code.parse::<usize>().ok()?).copied()
        }
        _ => None,
    }
}

/// Whether a text is a reference, also to a genre that nobody has numbered.
fn is_reference(text: &str) -> bool {
    matches!(text, "RX" | "CR") || !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// The references and names in the texts of a frame, one after the other. A reference before its own
/// name, as in `(17)Rock`, says nothing more.
fn parts<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut parts = Vec::new();
    for text in texts {
        let mut rest = text;
        while let Some((code, tail)) = rest.strip_prefix('(').and_then(|rest| rest.split_once(')'))
            && is_reference(code)
        {
            parts.push(code);
            rest = tail;
        }
        let name = if rest.starts_with("((") {
            &rest[1..]
        } else {
            rest
        };
        if !name.is_empty() {
            parts.push(name);
        }
    }
    let names = parts.clone();
    parts.retain(|part| {
        let name = named(part);
        name.is_none_or(|name| !names.iter().any(|other| other.eq_ignore_ascii_case(name)))
    });
    parts
}

/// The names of the genres in the texts of a frame.
pub(super) fn names<'a>(texts: &[&'a str]) -> Vec<&'a str> {
    let parts = parts(texts.iter().copied());
    parts
        .into_iter()
        .map(|part| named(part).unwrap_or(part))
        .collect()
}

/// The texts of a frame in the form of `ID3v2.4`.
pub(super) fn separate<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    parts(texts)
}

/// The texts of a frame as the single one of `ID3v2.3`.
pub(super) fn joined<'a>(texts: impl IntoIterator<Item = &'a str>) -> String {
    let mut joined = String::new();
    let mut parts = parts(texts).into_iter().peekable();
    while let Some(code) = parts.next_if(|part| is_reference(part)) {
        joined.extend(["(", code, ")"]);
    }
    let text = parts.collect::<Vec<_>>().join(super::SEPARATOR);
    if text.starts_with('(') {
        joined.push('(');
    }
    joined + &text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_and_names_are_told_apart() {
        for (texts, expected, single) in [
            (&["Rock"][..], &["Rock"][..], "Rock"),
            (&["17"], &["Rock"], "(17)"),
            (&["(17)"], &["Rock"], "(17)"),
            (&["(17)Rock"], &["Rock"], "Rock"),
            (&["(4)Eurodisco"], &["Disco", "Eurodisco"], "(4)Eurodisco"),
            (&["(51)(39)"], &["Techno-Industrial", "Noise"], "(51)(39)"),
            (&["(RX)(CR)"], &["Remix", "Cover"], "(RX)(CR)"),
            (&["17", "Shoegaze"], &["Rock", "Shoegaze"], "(17)Shoegaze"),
            (&["Dub", "Roots"], &["Dub", "Roots"], "Dub; Roots"),
            (&["((Post) Rock"], &["(Post) Rock"], "((Post) Rock"),
            (&["(Post) Rock"], &["(Post) Rock"], "((Post) Rock"),
            (&["(17"], &["(17"], "((17"),
            (&["999"], &["999"], "(999)"),
            (&["", "Rock"], &["Rock"], "Rock"),
            (&[""], &[], ""),
        ] {
            assert_eq!(names(texts), expected, "{texts:?}");
            assert_eq!(joined(texts.iter().copied()), single, "{texts:?}");
            let expected = expected.join("; ");
            assert_eq!(names(&[single]).join("; "), expected, "{single}");
        }
        assert_eq!(separate(["(4)(17)Rock"]), ["4", "Rock"]);
    }
}

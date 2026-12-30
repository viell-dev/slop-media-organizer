//! What the parts of a template write for a file.

use unicode_normalization::char::is_combining_mark;

use super::{
    template::{Case, Condition, Content, Missing, Part, Test, When, Written},
    value::{Kind, Value},
};
use crate::tags::{DatePart, SEPARATOR};

/// Finds a value of a file, which is empty if the file does not have it.
pub(crate) type Find<'a> = &'a dyn Fn(Value) -> String;

/// Write the name of a folder or file, before anything in it is replaced, or the text of a computed
/// column. It is empty if none of its values are there, as texts that belong around them say nothing
/// by themselves.
pub(crate) fn level(parts: &[Part], find: Find<'_>) -> String {
    let texts = parts
        .iter()
        .all(|part| matches!(part.content, Content::Text(_)));
    let mut name = String::new();
    let mut found = texts;
    for part in parts {
        if !is_used(&part.when, find) {
            continue;
        }
        match &part.content {
            Content::Text(text) => name.push_str(text),
            Content::Value(written) => {
                if let Some(value) = value(written, find) {
                    name.extend([&*written.before, &value, &written.after]);
                    found = true;
                }
            }
        }
    }
    if found { name } else { String::new() }
}

/// What is written for a value, or `None` if it is left out with its texts.
fn value(written: &Written, find: Find<'_>) -> Option<String> {
    let known = |value| Some(find(value)).filter(|text| !text.is_empty());
    let formatted = |value| known(value).map(|text| format(written, value, &text));
    let text = formatted(written.value).or_else(|| match &written.missing {
        Missing::LeaveOut => None,
        Missing::Text(text) => Some(text.clone()),
        Missing::Other(other, text) => formatted(*other).or_else(|| Some(text.clone())),
    });
    text.filter(|text| !text.is_empty())
}

fn format(written: &Written, value: Value, text: &str) -> String {
    let text = match value.kind() {
        Kind::Text => with_case(written.case, text),
        Kind::Number => with_digits(usize::from(written.digits), text),
        Kind::Date => {
            let dates = text.split(SEPARATOR).map(|text| date(written, text));
            dates.collect::<Vec<_>>().join(SEPARATOR)
        }
    };
    match usize::from(written.length) {
        0 => text,
        length => text.chars().take(length).collect(),
    }
}

/// A number with zeros in front. Other text stays as it is, such as the A1 of a record.
fn with_digits(digits: usize, text: &str) -> String {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return text.to_owned();
    }
    let number = match text.trim_start_matches('0') {
        "" => "0",
        number => number,
    };
    format!("{number:0>digits$}")
}

/// The known parts of a date. One that is not known is only written before one that is. Text that
/// is no date stays as it is.
fn date(written: &Written, text: &str) -> String {
    let parts = DatePart::ALL.map(|part| part.read()(text));
    let Some(last) = parts
        .iter()
        .rposition(|part| part.is_some_and(|p| !p.is_empty()))
    else {
        return text.to_owned();
    };
    let parts = parts.into_iter().zip(DatePart::ALL).take(last + 1);
    let parts = parts.map(|(part, kind)| {
        let digits = if kind == DatePart::Year { 4 } else { 2 };
        match part.unwrap_or_default() {
            "" => written.unknown.repeat(digits),
            known => format!("{known:0>digits$}"),
        }
    });
    parts.collect::<Vec<_>>().join(&written.between)
}

fn with_case(case: Case, text: &str) -> String {
    match case {
        Case::Same => text.to_owned(),
        Case::Upper => text.to_uppercase(),
        Case::Lower => text.to_lowercase(),
        Case::Sentence => with_capitals(text, false),
        Case::Title => with_capitals(text, true),
    }
}

/// The text with a capital for its first letter, or for that of each word, and small letters
/// otherwise. An apostrophe does not end a word, while a hyphen does.
fn with_capitals(text: &str, each: bool) -> String {
    let mut written = String::with_capacity(text.len());
    let (mut within, mut any) = (false, false);
    for character in text.to_lowercase().chars() {
        let letter = character.is_alphanumeric();
        if letter && !within && (each || !any) {
            written.extend(character.to_uppercase());
        } else {
            written.push(character);
        }
        any |= letter;
        within =
            letter || within && (matches!(character, '\'' | '’') || is_combining_mark(character));
    }
    written
}

/// Whether a part is used for a file.
pub(super) fn is_used(when: &When, find: Find<'_>) -> bool {
    let mut conditions = when.conditions.iter();
    if when.any && !when.conditions.is_empty() {
        conditions.any(|condition| holds(condition, find))
    } else {
        conditions.all(|condition| holds(condition, find))
    }
}

/// Whether a file is one that a condition is about.
fn holds(condition: &Condition, find: Find<'_>) -> bool {
    let value = find(condition.value);
    let number = |text: &str| text.trim().parse::<f64>().ok();
    match &condition.test {
        Test::There => !value.is_empty(),
        Test::Missing => value.is_empty(),
        Test::Is(text) => value == *text,
        Test::IsNot(text) => value != *text,
        Test::MoreThan(text) => {
            let numbers = number(&value).zip(number(text));
            numbers.is_some_and(|(value, limit)| value > limit)
        }
        Test::SameAs(other) => value == find(*other),
        Test::DiffersFrom(other) => value != find(*other),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{rename::template::Template, tags::Field};

    /// The values of a made-up file.
    pub(in crate::rename) fn file(values: &[(Value, &str)]) -> impl Fn(Value) -> String {
        let values = values.to_vec();
        let values: Vec<_> = values
            .into_iter()
            .map(|(value, text)| (value, text.to_owned()))
            .collect();
        move |value| {
            let known = values.iter().find(|(known, _)| *known == value);
            known.map_or_else(String::new, |(_, text)| text.clone())
        }
    }

    fn name(parts: &[Part], values: &[(Value, &str)]) -> String {
        level(parts, &file(values))
    }

    const ARTIST: Value = Value::Tag(Field::Artist);
    const ALBUM_ARTIST: Value = Value::Tag(Field::AlbumArtist);
    const TITLE: Value = Value::Tag(Field::Title);
    const TRACK: Value = Value::Tag(Field::TrackNumber);
    const ALBUM: Value = Value::Tag(Field::Album);
    const DATE: Value = Value::Tag(Field::ReleaseDate);

    #[test]
    fn a_date_has_its_known_parts_and_those_before_them() {
        let after = |value, after: &str| Written {
            after: after.to_owned(),
            ..Written::new(value)
        };
        let parts = [after(DATE, ". ").into(), Part::value(ALBUM)];
        for (date, expected) in [
            ("2012-11-12", "2012.11.12. Encore"),
            ("2012-XX-12", "2012.xx.12. Encore"),
            ("2012-11", "2012.11. Encore"),
            ("2012-XX", "2012. Encore"),
            ("2012", "2012. Encore"),
            ("XXXX-11-12", "xxxx.11.12. Encore"),
            ("XXXX-XX-12", "xxxx.xx.12. Encore"),
            ("XXXX-11", "xxxx.11. Encore"),
            ("2012-1-2T10:00", "2012.01.02. Encore"),
            ("May 2012", "May 2012. Encore"),
            ("2012; 2014-02", "2012; 2014.02. Encore"),
            ("", "Encore"),
        ] {
            assert_eq!(name(&parts, &[(DATE, date), (ALBUM, "Encore")]), expected);
        }
        let own = Written {
            between: "-".into(),
            unknown: String::new(),
            length: 7,
            ..Written::new(DATE)
        };
        assert_eq!(name(&[own.into()], &[(DATE, "2012-XX-12")]), "2012--1");
    }

    #[test]
    fn a_text_gets_other_capitals() {
        for (case, text, expected) in [
            (Case::Same, "aB", "aB"),
            (Case::Sentence, "the QUIET hours", "The quiet hours"),
            (Case::Sentence, "(the) hours", "(The) hours"),
            (
                Case::Title,
                "don't stop hip-hop (édition)",
                "Don't Stop Hip-Hop (Édition)",
            ),
            (Case::Title, "ROCK ’N’ ROLL 2nd", "Rock ’N’ Roll 2nd"),
            (Case::Title, "nai\u{308}ve", "Nai\u{308}ve"),
            (Case::Upper, "aß", "ASS"),
            (Case::Lower, "ÅB", "åb"),
        ] {
            assert_eq!(with_case(case, text), expected);
        }
    }

    #[test]
    fn a_value_can_be_cut_off_or_filled_up() {
        let album = Written {
            length: 4,
            ..Written::new(ALBUM)
        };
        assert_eq!(name(&[album.into()], &[(ALBUM, "Naïve songs")]), "Naïv");
        for (track, expected) in [("3", "03"), ("012", "12"), ("0", "00"), ("A1", "A1")] {
            assert_eq!(name(&[Part::value(TRACK)], &[(TRACK, track)]), expected);
        }
    }

    #[test]
    fn a_missing_value_is_left_out_or_replaced() {
        let artist = |missing| {
            let written = Written {
                before: "[".into(),
                after: "]".into(),
                missing,
                ..Written::new(ALBUM_ARTIST)
            };
            [written.into()]
        };
        let either = artist(Missing::Other(ARTIST, "Unknown".into()));
        assert_eq!(name(&either, &[(ALBUM_ARTIST, "A"), (ARTIST, "B")]), "[A]");
        assert_eq!(name(&either, &[(ARTIST, "B")]), "[B]");
        assert_eq!(name(&either, &[]), "[Unknown]");
        assert_eq!(
            name(&artist(Missing::Text("Nobody".into())), &[]),
            "[Nobody]"
        );
        for missing in [
            Missing::LeaveOut,
            Missing::Text(String::new()),
            Missing::Other(ARTIST, String::new()),
        ] {
            assert_eq!(name(&artist(missing), &[]), "");
        }
    }

    #[test]
    fn texts_alone_name_nothing_unless_there_is_nothing_else() {
        let version = Value::Tag(Field::AlbumVersion);
        let edition = [Part::text("Edition "), Part::value(version)];
        assert_eq!(name(&edition, &[]), "");
        assert_eq!(name(&edition, &[(version, "Gold")]), "Edition Gold");
        assert_eq!(name(&edition[..1], &[]), "Edition ");
    }

    #[test]
    fn a_part_can_depend_on_the_file() {
        let total = Value::Tag(Field::DiscTotal);
        for (test, value, used) in [
            (Test::There, "x", true),
            (Test::There, "", false),
            (Test::Missing, "", true),
            (Test::Missing, "x", false),
            (Test::Is("Folk".into()), "Folk", true),
            (Test::Is("Folk".into()), "folk", false),
            (Test::IsNot("Folk".into()), "", true),
            (Test::MoreThan("1".into()), "2", true),
            (Test::MoreThan("1".into()), "1", false),
            (Test::MoreThan("1".into()), "10", true),
            (Test::MoreThan("9".into()), "", false),
            (Test::MoreThan("x".into()), "2", false),
            (Test::SameAs(ARTIST), "A", true),
            (Test::SameAs(ARTIST), "B", false),
            (Test::DiffersFrom(ARTIST), "B", true),
            (Test::DiffersFrom(ARTIST), "A", false),
        ] {
            let part = Part {
                when: Condition { value: total, test }.into(),
                ..Part::value(TITLE)
            };
            let values = [(total, value), (ARTIST, "A"), (TITLE, "T")];
            let written = name(std::slice::from_ref(&part), &values);
            assert_eq!(written == "T", used, "{part:?} with {value}");
        }
    }

    #[test]
    fn a_part_can_depend_on_several_things() {
        let (album, total) = (Value::Tag(Field::Album), Value::Tag(Field::DiscTotal));
        let there = Condition {
            value: album,
            test: Test::There,
        };
        let more = Condition {
            value: total,
            test: Test::MoreThan("1".into()),
        };
        for (discs, name_of_album, all, any) in [
            ("2", "Album", true, true),
            ("2", "", false, true),
            ("1", "Album", false, true),
            ("1", "", false, false),
        ] {
            for (one_is_enough, used) in [(false, all), (true, any)] {
                let part = Part {
                    when: When {
                        conditions: vec![there.clone(), more.clone()],
                        any: one_is_enough,
                    },
                    ..Part::value(TITLE)
                };
                let values = [(album, name_of_album), (total, discs), (TITLE, "T")];
                let written = name(std::slice::from_ref(&part), &values);
                assert_eq!(written == "T", used, "{part:?} with {values:?}");
            }
        }
    }

    #[test]
    fn the_built_in_templates_leave_out_what_a_file_lacks() {
        let [loose, albums] = Template::built_in();
        let song = [(ARTIST, "Ada Fern"), (TITLE, "Glass Harbor")];
        assert_eq!(name(&loose.file, &song), "Ada Fern - Glass Harbor");
        assert_eq!(name(&loose.file, &song[1..]), "Glass Harbor");
        assert_eq!(name(&loose.file, &song[..1]), "Ada Fern - ");
        assert_eq!(name(&loose.file, &[]), "");

        let year = Value::DatePart(Field::ReleaseDate, DatePart::Year);
        let (disc, discs) = (Value::Tag(Field::DiscNumber), Value::Tag(Field::DiscTotal));
        let more = |total| {
            let more = [(TRACK, "1"), (disc, "1"), (discs, total), (year, "2019")];
            [&song[..], &more].concat()
        };
        assert_eq!(
            name(&albums.file, &more("2")),
            "1.01. Ada Fern - Glass Harbor"
        );
        assert_eq!(
            name(&albums.file, &more("1")),
            "01. Ada Fern - Glass Harbor"
        );
        assert_eq!(name(&albums.folders[0], &song), "Unknown Artist");
        assert_eq!(name(&albums.folders[1], &more("1")), "");
        let album = [&more("1")[..], &[(ALBUM, "Paper Lanterns")]].concat();
        assert_eq!(name(&albums.folders[1], &album), "Paper Lanterns (2019)");
    }
}

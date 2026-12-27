//! The parts of a name as text, for the file that keeps templates: `{album-artist}` is a tag,
//! `{"Edition "}` a text, and `{disc-number after="." if=disc-total more="1"}` a tag with options. A
//! part with several conditions needs all of them, or one of them if it has the option `any`.

use std::fmt::Write as _;

use super::{
    template::{Case, Condition, Content, Level, Missing, Part, Test, Written},
    value::Value,
};

const CASES: [(Case, &str); 4] = [
    (Case::Sentence, "sentence"),
    (Case::Title, "title"),
    (Case::Upper, "upper"),
    (Case::Lower, "lower"),
];

/// Write the parts of a name as text. Options that are as usual are left out.
#[must_use]
pub fn write(parts: &[Part]) -> String {
    let mut text = String::new();
    for part in parts {
        text.push('{');
        match &part.content {
            Content::Text(content) => quote(&mut text, content),
            Content::Value(written) => value(&mut text, written),
        }
        if part.when.any {
            text.push_str(" any");
        }
        for condition in &part.when.conditions {
            let _ = write!(text, " if={}", condition.value.key());
            let (name, with) = match &condition.test {
                Test::There => ("there", None),
                Test::Missing => ("absent", None),
                Test::Is(with) => ("is", Some(with)),
                Test::IsNot(with) => ("not", Some(with)),
                Test::MoreThan(with) => ("more", Some(with)),
                Test::SameAs(other) => ("same", Some(&other.key().into_owned())),
                Test::DiffersFrom(other) => ("differs", Some(&other.key().into_owned())),
            };
            match with {
                Some(with) => option(&mut text, name, with),
                None => text.extend([" ", name]),
            }
        }
        text.push('}');
    }
    text
}

fn value(text: &mut String, written: &Written) {
    let usual = Written::new(written.value);
    text.push_str(&written.value.key());
    for (name, with, usual) in [
        ("before", &written.before, &usual.before),
        ("after", &written.after, &usual.after),
        ("between", &written.between, &usual.between),
        ("unknown", &written.unknown, &usual.unknown),
    ] {
        if with != usual {
            option(text, name, with);
        }
    }
    if let Some((_, case)) = CASES.iter().find(|(case, _)| *case == written.case) {
        let _ = write!(text, " case={case}");
    }
    if written.digits != usual.digits {
        let _ = write!(text, " digits={}", written.digits);
    }
    if written.length != usual.length {
        let _ = write!(text, " length={}", written.length);
    }
    match &written.missing {
        Missing::LeaveOut => {}
        Missing::Text(with) => option(text, "missing", with),
        Missing::Other(other, with) => {
            let _ = write!(text, " or={}", other.key());
            option(text, "missing", with);
        }
    }
}

fn option(text: &mut String, name: &str, with: &str) {
    text.extend([" ", name, "="]);
    quote(text, with);
}

fn quote(text: &mut String, content: &str) {
    text.push('"');
    for character in content.chars() {
        match character {
            '"' | '\\' => text.extend(['\\', character]),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            _ => text.push(character),
        }
    }
    text.push('"');
}

/// Read the parts that [`write()`] has written. Returns `None` for text that is none of them, such as
/// one with an option of a later version.
#[must_use]
pub fn read(text: &str) -> Option<Level> {
    let mut rest = Reader(text.trim_start());
    let mut parts = Vec::new();
    while !rest.0.is_empty() {
        parts.push(rest.part()?);
        rest.0 = rest.0.trim_start();
    }
    Some(parts)
}

/// The rest of the text that is still to be read.
struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    fn part(&mut self) -> Option<Part> {
        self.take('{')?;
        let mut part = if self.0.starts_with('"') {
            Part::text(self.quoted()?)
        } else {
            Part::value(Value::from_key(self.word())?)
        };
        // The value of a condition whose test comes next.
        let mut tested = None;
        loop {
            self.0 = self.0.trim_start();
            if self.take('}').is_some() {
                break;
            }
            let name = self.word();
            let with = match self.take('=') {
                Some(()) if self.0.starts_with('"') => self.quoted()?,
                Some(()) => self.word().to_owned(),
                None => String::new(),
            };
            match (name, &mut part.content) {
                ("if", _) if tested.is_none() => tested = Some(Value::from_key(&with)?),
                (name, _) if let Some(value) = tested.take() => {
                    let test = test(name, with)?;
                    part.when.conditions.push(Condition { value, test });
                }
                ("any", _) => part.when.any = true,
                (name, Content::Value(written)) => set(written, name, with)?,
                (_, Content::Text(_)) => return None,
            }
        }
        // Without a test, nobody knows what the condition was.
        tested.is_none().then_some(part)
    }

    fn take(&mut self, character: char) -> Option<()> {
        self.0 = self.0.strip_prefix(character)?;
        Some(())
    }

    /// A key or the name of an option.
    fn word(&mut self) -> &'a str {
        let ends = |c: char| c.is_whitespace() || matches!(c, '{' | '}' | '=' | '"');
        let (word, rest) = self.0.split_at(self.0.find(ends).unwrap_or(self.0.len()));
        self.0 = rest;
        word
    }

    fn quoted(&mut self) -> Option<String> {
        self.take('"')?;
        let mut text = String::new();
        let mut characters = self.0.char_indices();
        while let Some((index, character)) = characters.next() {
            match character {
                '"' => {
                    self.0 = &self.0[index + 1..];
                    return Some(text);
                }
                '\\' => text.push(match characters.next()?.1 {
                    'n' => '\n',
                    'r' => '\r',
                    character => character,
                }),
                _ => text.push(character),
            }
        }
        None
    }
}

fn set(written: &mut Written, name: &str, with: String) -> Option<()> {
    match name {
        "before" => written.before = with,
        "after" => written.after = with,
        "between" => written.between = with,
        "unknown" => written.unknown = with,
        "case" => written.case = CASES.iter().find(|(_, name)| *name == with)?.0,
        "digits" => written.digits = with.parse().ok()?,
        "length" => written.length = with.parse().ok()?,
        "or" => written.missing = Missing::Other(Value::from_key(&with)?, String::new()),
        "missing" => match &mut written.missing {
            Missing::Other(_, text) => *text = with,
            missing => *missing = Missing::Text(with),
        },
        _ => return None,
    }
    Some(())
}

fn test(name: &str, with: String) -> Option<Test> {
    Some(match name {
        "there" => Test::There,
        "absent" => Test::Missing,
        "is" => Test::Is(with),
        "not" => Test::IsNot(with),
        "more" => Test::MoreThan(with),
        "same" => Test::SameAs(Value::from_key(&with)?),
        "differs" => Test::DiffersFrom(Value::from_key(&with)?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rename::template::{Template, When},
        tags::{CustomId, Field},
    };

    #[test]
    fn the_built_in_templates_are_readable() {
        let [loose, albums] = Template::built_in();
        assert_eq!(write(&loose.file), r#"{artist after=" - "}{title}"#);
        assert_eq!(
            write(&albums.folders[0]),
            r#"{album-artist missing="Unknown Artist"}"#
        );
        assert_eq!(
            write(&albums.folders[1]),
            r#"{album}{release-date-year before=" (" after=")" if=album there}"#
        );
        assert_eq!(
            write(&albums.file),
            r#"{disc-number after="." if=disc-total more="1"}{track-number after=". "}{artist after=" - "}{title}"#
        );
    }

    #[test]
    fn every_option_is_read_as_it_was_written() {
        let artist = Value::Tag(Field::Artist);
        let own = Value::Tag(Field::Custom(CustomId(3)));
        let tests = [
            Test::There,
            Test::Missing,
            Test::Is("a \"b\" \\ }".into()),
            Test::IsNot(String::new()),
            Test::MoreThan("1".into()),
            Test::SameAs(artist),
            Test::DiffersFrom(own),
        ];
        let conditions = tests.map(|test| Condition { value: own, test });
        let mut parts: Level = conditions
            .iter()
            .map(|condition| Part {
                when: condition.clone().into(),
                ..Part::text("{x}\n\r")
            })
            .collect();
        for any in [false, true] {
            parts.push(Part {
                when: When {
                    conditions: conditions.to_vec(),
                    any,
                },
                ..Part::value(artist)
            });
        }
        for missing in [
            Missing::LeaveOut,
            Missing::Text(" ".into()),
            Missing::Text(String::new()),
            Missing::Other(own, "x".into()),
            Missing::Other(artist, String::new()),
        ] {
            let case = CASES[parts.len() % CASES.len()].0;
            let written = Written {
                before: "\t".into(),
                after: "é".into(),
                case,
                digits: 3,
                between: String::new(),
                unknown: "?".into(),
                length: 300,
                missing,
                ..Written::new(own)
            };
            parts.push(written.into());
        }
        let text = write(&parts);
        assert!(!text.contains('\n'));
        assert_eq!(read(&text), Some(parts), "{text}");
        assert_eq!(read(""), Some(Vec::new()));
    }

    #[test]
    fn text_of_a_later_version_is_not_taken_for_something_else() {
        for text in [
            "{",
            "{artist",
            "artist",
            "{no-such-tag}",
            "{artist color=red}",
            "{artist case=odd}",
            "{artist digits=many}",
            "{artist if=album}",
            "{artist if=album likes=\"x\"}",
            "{artist if=album if=title there}",
            "{artist if=album there if=title}",
            "{artist or=nobody}",
            "{\"x}",
            "{\"x\" before=\"y\"}",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}

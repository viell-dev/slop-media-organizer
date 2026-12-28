//! Templates for names: which folders a file goes into, and what it is called.

use std::path::PathBuf;

use super::value::Value;
use crate::tags::{Custom, DatePart, Field};

/// How files are named, and where they go.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Template {
    /// What the user calls it.
    pub name: String,
    /// What happens to the files.
    pub action: Action,
    /// Where the [`folders`](Self::folders) are. It does not matter if files stay in theirs.
    pub place: Place,
    /// Whether the other files of a folder, such as covers, go along with all its songs.
    pub others: bool,
    /// Whether each file gets the usual extension for what it is.
    pub extensions: bool,
    /// The folders from the outermost one on, if files do not stay in theirs.
    pub folders: Vec<Level>,
    /// The file name without its extension.
    pub file: Level,
}

/// What a template does with files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// They stay in their folders and get other names.
    Rename,
    /// They go into the folders of the template.
    Move,
    /// They stay as they are, and copies go into the folders of the template.
    Copy,
}

/// Where the folders of a template are.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Place {
    /// In the library folder that each file is in.
    Own,
    /// In this folder, which can be a library folder.
    Folder(PathBuf),
}

/// The parts of the name of one folder or file.
pub type Level = Vec<Part>;

/// One part of a name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Part {
    /// What it writes.
    pub content: Content,
    /// When it is used.
    pub when: When,
}

/// What a part writes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Content {
    /// The same for every file.
    Text(String),
    /// Something that each file has another of.
    Value(Written),
}

/// A value, and how a name has it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Written {
    /// Which one it is.
    pub value: Value,
    /// A text before it, which is left out with it.
    pub before: String,
    /// A text after it, which is left out with it.
    pub after: String,
    /// The capitals of a text.
    pub case: Case,
    /// How many digits a number has at least.
    pub digits: u8,
    /// What is between the parts of a date.
    pub between: String,
    /// What stands for each digit of a part of a date that is not known, while a later part is.
    pub unknown: String,
    /// The number of characters after which the value is cut off, or 0 for no limit.
    pub length: u16,
    /// What is written if a file does not have it.
    pub missing: Missing,
}

/// The capitals that a text is written with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Case {
    /// Those that it has.
    Same,
    /// One for the first letter.
    Sentence,
    /// One for each word.
    Title,
    /// All capitals.
    Upper,
    /// None.
    Lower,
}

/// What to write for a file without a value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Missing {
    /// Nothing, also without the texts around it.
    LeaveOut,
    /// This text.
    Text(String),
    /// Another value in the same way, and this text if that is missing too.
    Other(Value, String),
}

/// When a part is used.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct When {
    /// What a file has to be like. Without any of them, the part is used for all files.
    pub conditions: Vec<Condition>,
    /// Whether one of several conditions is enough.
    pub any: bool,
}

impl From<Condition> for When {
    fn from(condition: Condition) -> Self {
        Self {
            conditions: vec![condition],
            any: false,
        }
    }
}

/// Something that a part can depend on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Condition {
    /// The value that it depends on.
    pub value: Value,
    /// What that has to be.
    pub test: Test,
}

/// What a [`Condition`] asks of a value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Test {
    /// The file has it.
    There,
    /// The file does not have it.
    Missing,
    /// It is this text.
    Is(String),
    /// It is not this text.
    IsNot(String),
    /// It is a number that is more than this one.
    MoreThan(String),
    /// It is the same as another value.
    SameAs(Value),
    /// It is not the same as another value.
    DiffersFrom(Value),
}

/// The parts as text, with the tags by the names of their columns.
#[must_use]
pub fn outline(parts: &[Part], custom: &Custom) -> String {
    parts.iter().map(|part| part.outline(custom)).collect()
}

impl Part {
    /// The part as text, with the tag by the name of its column.
    #[must_use]
    pub fn outline(&self, custom: &Custom) -> String {
        match &self.content {
            Content::Text(text) => text.clone(),
            Content::Value(written) => {
                let title = written.value.title(custom);
                format!("{}{{{title}}}{}", written.before, written.after)
            }
        }
    }

    /// A part with the same text for every file.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: Content::Text(text.into()),
            when: When::default(),
        }
    }

    /// A part with a value, written in the usual way.
    #[must_use]
    pub fn value(value: Value) -> Self {
        Self {
            content: Content::Value(Written::new(value)),
            when: When::default(),
        }
    }
}

impl From<Written> for Part {
    fn from(written: Written) -> Self {
        Self {
            content: Content::Value(written),
            when: When::default(),
        }
    }
}

impl Written {
    /// A value as it is written until the user chooses otherwise.
    #[must_use]
    pub fn new(value: Value) -> Self {
        Self {
            value,
            before: String::new(),
            after: String::new(),
            case: Case::Same,
            digits: value.usual_digits(),
            between: ".".to_owned(),
            unknown: "x".to_owned(),
            length: 0,
            missing: Missing::LeaveOut,
        }
    }

    fn followed_by(value: Value, after: &str) -> Self {
        Self {
            after: after.to_owned(),
            ..Self::new(value)
        }
    }
}

impl Template {
    /// The templates that come with the app, which nobody can change. The first one is used until
    /// the user chooses another.
    #[must_use]
    pub fn built_in() -> [Self; 2] {
        let artist = || Written::followed_by(Value::Tag(Field::Artist), " - ");
        let title = || Part::value(Value::Tag(Field::Title));
        let loose = Self {
            name: "Loose Tracks".to_owned(),
            action: Action::Rename,
            place: Place::Own,
            others: true,
            extensions: false,
            folders: Vec::new(),
            file: vec![artist().into(), title()],
        };
        let album = Value::Tag(Field::Album);
        let year = Written {
            before: " (".to_owned(),
            ..Written::followed_by(Value::DatePart(Field::ReleaseDate, DatePart::Year), ")")
        };
        let only = |written: Written, value, test| Part {
            when: Condition { value, test }.into(),
            ..written.into()
        };
        let disc = Written::followed_by(Value::Tag(Field::DiscNumber), ".");
        let several = Test::MoreThan("1".to_owned());
        let albums = Self {
            name: "Albums".to_owned(),
            action: Action::Move,
            folders: vec![
                vec![
                    Written {
                        missing: Missing::Text("Unknown Artist".to_owned()),
                        ..Written::new(Value::Tag(Field::AlbumArtist))
                    }
                    .into(),
                ],
                // Without an album, the year would be the name of the folder.
                vec![Part::value(album), only(year, album, Test::There)],
            ],
            file: vec![
                only(disc, Value::Tag(Field::DiscTotal), several),
                Written::followed_by(Value::Tag(Field::TrackNumber), ". ").into(),
                artist().into(),
                title(),
            ],
            ..loose.clone()
        };
        [loose, albums]
    }

    /// The template without what does nothing: folders that are empty, or all of them if files stay
    /// in theirs.
    #[must_use]
    pub fn tidy(mut self) -> Self {
        if self.action == Action::Rename {
            self.folders.clear();
        }
        self.folders.retain(|parts| !parts.is_empty());
        self
    }

    /// Every value that the names depend on, some of them several times.
    pub fn values(&self) -> impl Iterator<Item = Value> {
        let levels = self
            .folders
            .iter()
            .filter(|_| self.action != Action::Rename);
        let parts = levels.chain([&self.file]).flatten();
        parts.flat_map(|part| {
            let written = match &part.content {
                Content::Value(written) => Some(written),
                Content::Text(_) => None,
            };
            let other = written.and_then(|written| match written.missing {
                Missing::Other(other, _) => Some(other),
                Missing::LeaveOut | Missing::Text(_) => None,
            });
            let conditions = part.when.conditions.iter().flat_map(|condition| {
                let compared = match condition.test {
                    Test::SameAs(other) | Test::DiffersFrom(other) => Some(other),
                    _ => None,
                };
                [Some(condition.value), compared]
            });
            let values = [written.map(|written| written.value), other];
            values.into_iter().chain(conditions).flatten()
        })
    }
}

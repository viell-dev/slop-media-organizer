//! Browse files by tags, one level of rows below the other: names under their first letter, or
//! years under their decade, and what the files with a name or year have in other fields.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    rc::Rc,
};

use super::{Content, Entry, search::fold};
use crate::{
    natural::{self, Natural},
    tags::{Custom, Field},
};

/// The group that a name is listed under, after its first character. Letter case and accents
/// make no difference.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Initial {
    /// A digit from 0 to 9.
    Digit,
    /// This letter from A to Z, in upper case.
    Letter(char),
    /// Anything else, such as a quotation mark or a letter of another script.
    Other,
}

impl Initial {
    /// Every group in order.
    pub fn all() -> impl Iterator<Item = Self> {
        let letters = ('A'..='Z').map(Self::Letter);
        [Self::Digit]
            .into_iter()
            .chain(letters)
            .chain([Self::Other])
    }

    fn of(name: &str) -> Self {
        let Some(first) = name.trim_start().chars().next() else {
            return Self::Other;
        };
        let mut folded = String::new();
        fold(first.encode_utf8(&mut [0; 4]), &mut folded);
        match folded.chars().next() {
            Some(digit) if digit.is_ascii_digit() => Self::Digit,
            Some(letter) if letter.is_ascii_alphabetic() => {
                Self::Letter(letter.to_ascii_uppercase())
            }
            _ => Self::Other,
        }
    }
}

impl fmt::Display for Initial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Digit => f.write_str("0-9"),
            Self::Letter(letter) => write!(f, "{letter}"),
            Self::Other => f.write_str("Other"),
        }
    }
}

/// Something to tell files apart by.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level {
    /// The groups of names in this field.
    Initial(Field),
    /// The values of this field.
    Value(Field),
    /// The decades of release.
    Decade,
    /// The years of release.
    Year,
}

/// What files have in common. Files that have not been read or could not be read meet none.
///
/// A file is of the year in its release date, or else in its date. Only dates that start with a
/// year of four digits count.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Condition {
    /// A name of this field is in this group.
    Initial(Field, Initial),
    /// The field has this value, or none.
    Value(Field, Option<String>),
    /// The file is of this decade, given as its first year.
    Decade(i32),
    /// The file is of this year, or of none.
    Year(Option<i32>),
}

impl Condition {
    /// The level that this condition is a choice of.
    #[must_use]
    pub fn level(&self) -> Level {
        match self {
            Self::Initial(field, _) => Level::Initial(*field),
            Self::Value(field, _) => Level::Value(*field),
            Self::Decade(_) => Level::Decade,
            Self::Year(_) => Level::Year,
        }
    }

    /// Whether a file meets this condition. `order` must know the names of its field.
    pub(super) fn holds(&self, entry: &Entry, order: &SortOrder) -> bool {
        match self {
            Self::Initial(field, initial) => order.values(entry, *field).is_some_and(|names| {
                let mut initials = names.iter().map(|name| order.initial(*field, name));
                initials.any(|known| known == *initial)
            }),
            Self::Value(field, value) => {
                order
                    .values(entry, *field)
                    .is_some_and(|values| match value {
                        Some(value) => values.contains(value),
                        None => values.is_empty(),
                    })
            }
            Self::Decade(_) => order.year(entry).map(decade_of).as_ref() == Some(self),
            Self::Year(_) => order.year(entry).as_ref() == Some(self),
        }
    }

    /// Where the condition comes among the choices of its level. The one for files without a
    /// value is last.
    fn place(&self, order: &SortOrder) -> (bool, i32, Natural<String>, Natural<String>) {
        let text = |text: &str| Natural(text.to_owned());
        match self {
            Self::Value(field, Some(value)) => {
                let mut folded = String::new();
                fold(order.text(*field, value).trim_start(), &mut folded);
                (false, 0, Natural(folded), text(value))
            }
            Self::Decade(year) | Self::Year(Some(year)) => (false, *year, text(""), text("")),
            Self::Initial(..) => (false, 0, text(""), text("")),
            Self::Value(_, None) | Self::Year(None) => (true, 0, text(""), text("")),
        }
    }
}

/// The conditions that decide, leaving out those that the next one implies: a name says what its
/// group is, and a year its decade. A group would leave a name's files out while the name is
/// being moved to another group.
pub(super) fn deciding(conditions: &[Condition]) -> impl Iterator<Item = &Condition> {
    let next = conditions.iter().skip(1).map(Some).chain([None]);
    conditions.iter().zip(next).filter_map(|(condition, next)| {
        let implied = match (condition, next) {
            (Condition::Initial(field, _), Some(Condition::Value(next, _))) => field == next,
            (Condition::Decade(_), Some(Condition::Year(_))) => true,
            _ => false,
        };
        (!implied).then_some(condition)
    })
}

/// The text that names are put in order by: their sort order if files give one, or else the name.
///
/// Files can disagree or leave it out, so each name goes by the sort order that most files with
/// one give it. Otherwise it would be listed in several places, none with all its files.
#[derive(Debug, Default)]
pub struct SortOrder {
    /// The definitions of tags, which say where files have the names and their sort orders.
    custom: Custom,
    known: HashMap<Field, HashMap<String, String>>,
}

impl SortOrder {
    /// An order that has yet to learn the names, for tags that are defined by `custom`.
    #[must_use]
    pub fn new(custom: Custom) -> Self {
        Self {
            custom,
            known: HashMap::new(),
        }
    }

    /// Learn the sort orders that files give the names in a field, unless they are known.
    pub fn learn(&mut self, field: Field, entries: &[Rc<Entry>]) {
        let sort = match field {
            Field::Title => Field::TitleSort,
            Field::Artist => Field::ArtistSort,
            Field::AlbumArtist => Field::AlbumArtistSort,
            Field::Album => Field::AlbumSort,
            _ => return,
        };
        if !self.known.contains_key(&field) {
            let names = self.sort_orders(entries, field, sort);
            self.known.insert(field, names);
        }
    }

    fn text<'a>(&'a self, field: Field, name: &'a str) -> &'a str {
        let known = self.known.get(&field).and_then(|names| names.get(name));
        known.map_or(name, String::as_str)
    }

    fn initial(&self, field: Field, name: &str) -> Initial {
        Initial::of(self.text(field, name))
    }

    fn sort_orders(
        &self,
        entries: &[Rc<Entry>],
        field: Field,
        sort: Field,
    ) -> HashMap<String, String> {
        let mut counts = HashMap::<String, HashMap<String, usize>>::new();
        for entry in entries {
            let sorts = self.values(entry, sort).unwrap_or_default();
            if sorts.is_empty() {
                continue;
            }
            let names = self.values(entry, field).unwrap_or_default();
            // With another number of them, nothing says which belongs to which.
            if names.len() == sorts.len() {
                for (name, sort) in names.into_iter().zip(sorts) {
                    *counts.entry(name).or_default().entry(sort).or_default() += 1;
                }
            }
        }
        let most = |sorts: HashMap<String, usize>| {
            sorts.into_iter().max_by(|(a, files), (b, other)| {
                files.cmp(other).then_with(|| natural::compare(b, a))
            })
        };
        let names = counts.into_iter();
        names
            .filter_map(|(name, sorts)| Some((name, most(sorts)?.0)))
            .collect()
    }

    /// The values of a file in a field, or `None` if its tags are not known.
    fn values(&self, entry: &Entry, field: Field) -> Option<Vec<String>> {
        match &entry.content {
            Content::Readable(info) => Some(info.field(field, &self.custom)),
            Content::Unread | Content::Unreadable { .. } => None,
        }
    }

    /// The condition on the year that a file meets, or `None` if its tags are not known.
    fn year(&self, entry: &Entry) -> Option<Condition> {
        let year = |field| {
            Some(
                self.values(entry, field)?
                    .iter()
                    .find_map(|date| year(date)),
            )
        };
        Some(Condition::Year(
            year(Field::ReleaseDate)?.or(year(Field::Date)?),
        ))
    }
}

/// One of the conditions to choose from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Choice {
    /// What the files behind this choice have in common.
    pub condition: Condition,
    /// Whether no file meets it.
    pub empty: bool,
}

/// The choices of a level for the files that meet the conditions `above` it, in order.
///
/// Every group of names is a choice, also without files. Otherwise only what files have is one,
/// and `chosen` if it is given, which is for a choice that should stay although its files may
/// have gone. Files without a value give the last choice.
#[must_use]
pub fn choices(
    entries: &[Rc<Entry>],
    above: &[Condition],
    level: Level,
    chosen: Option<&Condition>,
    order: &mut SortOrder,
) -> Vec<Choice> {
    for level in above.iter().map(Condition::level).chain([level]) {
        if let Level::Initial(field) | Level::Value(field) = level {
            order.learn(field, entries);
        }
    }
    let order = &*order;
    let deciding: Vec<_> = deciding(above).collect();
    let group = match (above.last(), level) {
        (Some(Condition::Initial(known, initial)), Level::Value(field)) if *known == field => {
            Some(*initial)
        }
        _ => None,
    };
    let mut found = HashSet::new();
    for entry in entries {
        if !deciding
            .iter()
            .all(|condition| condition.holds(entry, order))
        {
            continue;
        }
        match level {
            Level::Initial(field) => match order.values(entry, field) {
                Some(names) if names.is_empty() => {
                    found.insert(Condition::Value(field, None));
                }
                names => found.extend(
                    names
                        .iter()
                        .flatten()
                        .map(|name| Condition::Initial(field, order.initial(field, name))),
                ),
            },
            Level::Value(field) => match order.values(entry, field) {
                Some(values) if values.is_empty() => {
                    found.insert(Condition::Value(field, None));
                }
                values => found.extend(
                    values
                        .into_iter()
                        .flatten()
                        .filter(|name| {
                            group.is_none_or(|group| order.initial(field, name) == group)
                        })
                        .map(|value| Condition::Value(field, Some(value))),
                ),
            },
            Level::Decade => found.extend(order.year(entry).map(decade_of)),
            Level::Year => found.extend(order.year(entry)),
        }
    }
    let mut choices: Vec<_> = found
        .into_iter()
        .map(|condition| Choice {
            condition,
            empty: false,
        })
        .collect();
    let mut groups = Vec::new();
    if let Level::Initial(field) = level {
        groups = Initial::all()
            .map(|initial| {
                let condition = Condition::Initial(field, initial);
                let empty = !choices.iter().any(|choice| choice.condition == condition);
                Choice { condition, empty }
            })
            .collect();
        choices.retain(|choice| !matches!(choice.condition, Condition::Initial(..)));
    }
    if let Some(chosen) = chosen
        && !matches!(chosen, Condition::Initial(..))
        && !choices.iter().any(|choice| choice.condition == *chosen)
    {
        choices.push(Choice {
            condition: chosen.clone(),
            empty: true,
        });
    }
    choices.sort_by_cached_key(|choice| choice.condition.place(order));
    groups.extend(choices);
    groups
}

/// The condition on the decade that a file of this year meets. Having no year is the same.
fn decade_of(year: Condition) -> Condition {
    match year {
        Condition::Year(Some(year)) => Condition::Decade(year - year % 10),
        none => none,
    }
}

/// The year at the start of a date such as `1999`, `1999-12-31` or `19991231`.
fn year(date: &str) -> Option<i32> {
    let date = date.trim_start();
    let digits = date.bytes().take_while(u8::is_ascii_digit).count();
    let year = date.get(..4).filter(|_| matches!(digits, 4 | 8))?;
    year.parse().ok().filter(|year| *year > 0)
}

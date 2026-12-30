//! Browse files by tags, one level of rows below the other: names under their first letter, or
//! years under their decade, and what the files with a name or year have in other fields. Ratings
//! are in groups of half stars.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fmt,
    rc::Rc,
};

use super::{Entry, search::fold};
use crate::{
    natural::{self, Natural},
    tags::{Custom, Field, half_stars, release},
    tr_in,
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
        let first = name.trim_start().chars().next();
        let first = first.and_then(|first| {
            if first.is_ascii() {
                return Some(first);
            }
            let mut folded = String::new();
            fold(first.encode_utf8(&mut [0; 4]), &mut folded);
            folded.chars().next()
        });
        match first {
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
            Self::Other => f.write_str(tr_in!("initial letter", "Other")),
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
    /// The decades of the years in this date.
    Decade(Field),
    /// The years in this date.
    Year(Field),
    /// The half stars of this rating.
    HalfStars(Field),
}

impl Level {
    /// The choice of this level that a file with this name or year is in.
    #[must_use]
    pub fn choice(self, value: &str, order: &SortOrder) -> Option<Condition> {
        Some(match self {
            Self::Initial(field) => Condition::Initial(field, order.initial(field, value)),
            Self::Value(field) => Condition::Value(field, Some(value.to_owned())),
            Self::Decade(field) => Condition::Decade(field, decade_of(value.parse().ok()?)),
            Self::Year(field) => Condition::Year(field, Some(value.parse().ok()?)),
            Self::HalfStars(field) => Condition::HalfStars(field, half_stars(value)?),
        })
    }
}

/// What files have in common. Files that have not been read or could not be read meet none.
///
/// Only dates that start with a year of four digits count. A release type is given by its
/// [name](release::english_name).
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Condition<Text = String> {
    /// A name of this field is in this group.
    Initial(Field, Initial),
    /// The field has this value, or this name in the split of its text, or none.
    Value(Field, Option<Text>),
    /// The year in this date is in this decade, given as its first year.
    Decade(Field, i32),
    /// The date has this year, or none.
    Year(Field, Option<i32>),
    /// The rating has this many half stars, rounded down.
    HalfStars(Field, u8),
}

impl Condition {
    /// The level that this condition is a choice of.
    #[must_use]
    pub fn level(&self) -> Level {
        match self {
            Self::Initial(field, _) => Level::Initial(*field),
            Self::Value(field, _) => Level::Value(*field),
            Self::Decade(field, _) => Level::Decade(*field),
            Self::Year(field, _) => Level::Year(*field),
            Self::HalfStars(field, _) => Level::HalfStars(*field),
        }
    }

    /// Whether a file meets this condition.
    pub(super) fn holds(&self, file: &mut Facts<'_>) -> bool {
        match self {
            Self::Initial(field, initial) => {
                let mut names = file.names(*field).iter();
                names.any(|(_, known)| known == initial)
            }
            Self::Value(field, Some(value)) => {
                let mut names = file.names(*field).iter();
                names.any(|(name, _)| name == value)
            }
            Self::Value(field, None) => file.names(*field).is_empty(),
            Self::Decade(field, decade) => file.year(*field).map(decade_of) == Some(*decade),
            Self::Year(field, year) => file.year(*field) == *year,
            Self::HalfStars(field, halves) => file.half_stars(*field) == Some(*halves),
        }
    }

    /// Where the condition comes among the choices of its level. The one for files without a
    /// value is last.
    fn place(&self, order: &SortOrder) -> (bool, i32, Natural<String>, Natural<String>) {
        let text = |text: &str| Natural(text.to_owned());
        match self {
            Self::Value(field, Some(value)) => {
                let mut folded = String::new();
                let shown = if *field == Field::ReleaseType {
                    release::display_name(value)
                } else {
                    order.text(*field, value)
                };
                fold(shown.trim_start(), &mut folded);
                (false, 0, Natural(folded), text(value))
            }
            Self::Decade(_, year) | Self::Year(_, Some(year)) => (false, *year, text(""), text("")),
            Self::Initial(..) | Self::HalfStars(..) => (false, 0, text(""), text("")),
            Self::Value(_, None) | Self::Year(_, None) => (true, 0, text(""), text("")),
        }
    }
}

impl Condition<Cow<'_, str>> {
    fn to_owned(&self) -> Condition {
        match *self {
            Self::Initial(field, initial) => Condition::Initial(field, initial),
            Self::Value(field, ref value) => {
                Condition::Value(field, value.as_deref().map(str::to_owned))
            }
            Self::Decade(field, decade) => Condition::Decade(field, decade),
            Self::Year(field, year) => Condition::Year(field, year),
            Self::HalfStars(field, halves) => Condition::HalfStars(field, halves),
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
            (Condition::Initial(field, _), Some(Condition::Value(next, _)))
            | (Condition::Decade(field, _), Some(Condition::Year(next, _))) => field == next,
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
    pub fn learn<'a>(&mut self, field: Field, entries: impl Iterator<Item = &'a Rc<Entry>>) {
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

    fn sort_orders<'a>(
        &self,
        entries: impl Iterator<Item = &'a Rc<Entry>>,
        field: Field,
        sort: Field,
    ) -> HashMap<String, String> {
        let mut counts = HashMap::<Cow<'_, str>, HashMap<Cow<'_, str>, usize>>::new();
        for entry in entries {
            let sorts = entry.names(sort, &self.custom);
            if sorts.is_empty() {
                continue;
            }
            let names = entry.names(field, &self.custom);
            // With another number of them, nothing says which belongs to which.
            if names.len() == sorts.len() {
                for (name, sort) in names.into_iter().zip(sorts) {
                    *counts.entry(name).or_default().entry(sort).or_default() += 1;
                }
            }
        }
        let most = |sorts: HashMap<Cow<'_, str>, usize>| {
            let most = sorts.into_iter().max_by(|(a, files), (b, other)| {
                files.cmp(other).then_with(|| natural::compare(b, a))
            });
            most.map(|(sort, _)| sort.into_owned())
        };
        let names = counts.into_iter();
        names
            .filter_map(|(name, sorts)| Some((name.into_owned(), most(sorts)?)))
            .collect()
    }

    /// What files are told apart by in a file, or `None` if its tags are not known. The names of
    /// fields that are looked at must have been learned.
    pub(super) fn facts<'a>(&'a self, entry: &'a Entry) -> Option<Facts<'a>> {
        entry.content.info()?;
        Some(Facts {
            entry,
            order: self,
            names: Vec::new(),
            years: Vec::new(),
        })
    }
}

type GroupedName<'a> = (Cow<'a, str>, Initial);

/// What a file is told apart by, each found when it is first looked at.
pub(super) struct Facts<'a> {
    entry: &'a Entry,
    order: &'a SortOrder,
    /// What fields have to be found by, with the group that each name is listed under.
    names: Vec<(Field, Vec<GroupedName<'a>>)>,
    /// The year for a date.
    years: Vec<(Field, Option<i32>)>,
}

impl<'a> Facts<'a> {
    fn names(&mut self, field: Field) -> &[GroupedName<'a>] {
        let known = self.names.iter().position(|(known, _)| *known == field);
        let index = known.unwrap_or_else(|| {
            let mut names = self.entry.names(field, &self.order.custom);
            if field == Field::ReleaseType {
                let types = release::english_names(&names).into_iter();
                names = types.map(Cow::Owned).collect();
            }
            let names = names.into_iter().map(|name| {
                let initial = self.order.initial(field, &name);
                (name, initial)
            });
            self.names.push((field, names.collect()));
            self.names.len() - 1
        });
        &self.names[index].1
    }

    fn year(&mut self, field: Field) -> Option<i32> {
        if let Some((_, year)) = self.years.iter().find(|(known, _)| *known == field) {
            return *year;
        }
        let year = self.entry.year(field, &self.order.custom);
        self.years.push((field, year));
        year
    }

    fn half_stars(&self, field: Field) -> Option<u8> {
        half_stars(self.entry.values(field, &self.order.custom).first()?)
    }
}

impl Entry {
    /// The year in a date, unless its tag is hidden.
    #[must_use]
    pub fn year(&self, date: Field, custom: &Custom) -> Option<i32> {
        if custom.hidden(date) {
            return None;
        }
        let mut dates = self.values(date, custom).into_iter();
        dates.find_map(|date| year(&date))
    }
}

/// A list of choices to find.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// The conditions that the files meet.
    pub above: &'a [Condition],
    /// What to tell these files apart by.
    pub level: Level,
    /// A choice that stays although its files may have gone.
    pub chosen: Option<&'a Condition>,
}

/// One of the conditions to choose from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Choice {
    /// What the files behind this choice have in common.
    pub condition: Condition,
    /// Whether no file meets it.
    pub empty: bool,
}

/// The choices for each of the requests, in order.
///
/// At the top level, every group of names is a choice, also without files, and so is every rating from
/// 5 stars to half a star. Otherwise only what files have is one, and the chosen one if there is any.
/// Files without a value give the last choice, unless it is a rating.
#[must_use]
pub fn choices<'a>(
    entries: impl Iterator<Item = &'a Rc<Entry>> + Clone,
    requests: &[Request<'_>],
    order: &mut SortOrder,
) -> Vec<Vec<Choice>> {
    for request in requests {
        let above = request.above.iter().map(Condition::level);
        for level in above.chain([request.level]) {
            if let Level::Initial(field) | Level::Value(field) = level {
                order.learn(field, entries.clone());
            }
        }
    }
    let order = &*order;
    let mut lists: Vec<_> = requests.iter().map(List::new).collect();
    for entry in entries {
        // One look at each file is enough for all lists.
        if let Some(mut file) = order.facts(entry) {
            for list in &mut lists {
                list.add(&mut file);
            }
        }
    }
    lists.into_iter().map(|list| list.choices(order)).collect()
}

/// A list of choices while files are being looked at.
struct List<'a> {
    request: &'a Request<'a>,
    /// The conditions that decide whether a file counts.
    deciding: Vec<&'a Condition>,
    found: HashSet<Condition<Cow<'a, str>>>,
}

impl<'a> List<'a> {
    fn new(request: &'a Request<'a>) -> Self {
        Self {
            request,
            deciding: deciding(request.above).collect(),
            found: HashSet::new(),
        }
    }

    /// Add what a file has, if it counts.
    fn add(&mut self, file: &mut Facts<'a>) {
        if !self.deciding.iter().all(|condition| condition.holds(file)) {
            return;
        }
        match self.request.level {
            Level::Initial(field) | Level::Value(field) if file.names(field).is_empty() => {
                self.found.insert(Condition::Value(field, None));
            }
            Level::Initial(field) => {
                let names = file.names(field).iter();
                let initials = names.map(|(_, initial)| Condition::Initial(field, *initial));
                self.found.extend(initials);
            }
            Level::Value(field) => {
                // Below a group, a file can also have names of others.
                let group = match self.request.above.last() {
                    Some(Condition::Initial(known, group)) if *known == field => Some(group),
                    _ => None,
                };
                let names = file.names(field).iter();
                let names = names.filter(|(_, initial)| group.is_none_or(|group| group == initial));
                self.found
                    .extend(names.map(|(name, _)| Condition::Value(field, Some(name.clone()))));
            }
            Level::Decade(field) => {
                let decade = file.year(field).map(decade_of);
                self.found.insert(match decade {
                    Some(decade) => Condition::Decade(field, decade),
                    None => Condition::Year(field, None),
                });
            }
            Level::Year(field) => {
                self.found.insert(Condition::Year(field, file.year(field)));
            }
            Level::HalfStars(field) => {
                let halves = file.half_stars(field);
                self.found
                    .extend(halves.map(|halves| Condition::HalfStars(field, halves)));
            }
        }
    }

    /// The choices among what was found, in order.
    fn choices(self, order: &SortOrder) -> Vec<Choice> {
        let groups: Vec<_> = match self.request.level {
            Level::Initial(field) => Initial::all()
                .map(|initial| Condition::Initial(field, initial))
                .collect(),
            Level::HalfStars(field) => (1..=10)
                .rev()
                .map(|halves| Condition::HalfStars(field, halves))
                .collect(),
            _ => Vec::new(),
        };
        let top = self.request.above.is_empty();
        let found: HashSet<_> = self
            .found
            .iter()
            .map(Condition::<Cow<'_, str>>::to_owned)
            .collect();
        let groups = groups.into_iter().map(|condition| Choice {
            empty: !found.contains(&condition),
            condition,
        });
        let mut groups: Vec<_> = groups
            .filter(|choice| top || !choice.empty || self.request.chosen == Some(&choice.condition))
            .collect();
        let grouped = |condition: &Condition| {
            matches!(condition, Condition::Initial(..) | Condition::HalfStars(..))
        };
        let mut choices: Vec<_> = found
            .into_iter()
            .filter(|condition| !grouped(condition))
            .map(|condition| Choice {
                condition,
                empty: false,
            })
            .collect();
        if let Some(chosen) = self.request.chosen
            && !grouped(chosen)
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
}

/// The first year of the decade that a year is in.
fn decade_of(year: i32) -> i32 {
    year - year % 10
}

/// The year at the start of a date such as `1999`, `1999-12-31` or `19991231`.
fn year(date: &str) -> Option<i32> {
    let date = date.trim_start();
    let digits = date.bytes().take_while(u8::is_ascii_digit).count();
    let year = date.get(..4).filter(|_| matches!(digits, 4 | 8))?;
    year.parse().ok().filter(|year| *year > 0)
}

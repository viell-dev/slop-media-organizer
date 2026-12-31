//! Guessing the names in a text such as `Nora Vale feat. Tom Reed`, by rules of the user.
//!
//! The rules say which texts come between names, the [joiners](Joiner), and which names stay whole
//! although they have one of those in them. Tags other than artists have a [list of
//! values](super::values) instead, all of which have the [separator](super::SEPARATOR) as their
//! joiner.

mod cells;
mod draft;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    iter,
    ops::Range,
    sync::LazyLock,
};

pub use self::cells::{
    Guess, Origin, Outcome, Sorted, can_split, guesses, sorted_names, split, split_selected,
};
pub use self::draft::{Draft, Missing, Row};
use super::values::Separators;
use crate::tags::Split;

/// A text between two names, with its spaces.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Joiner {
    /// The text as it is between the names. Its letter case does not count.
    pub text: String,
    /// What to write instead of it if joiners are replaced. Nothing if it stays.
    pub replacement: String,
    /// Whether it also comes between names in a sort order. A comma does not, as it is within one,
    /// as in `Vale, Nora`.
    pub in_sort_orders: bool,
}

impl Joiner {
    /// Whether this is a joiner for the same text as another one.
    #[must_use]
    pub fn is_like(&self, text: &str) -> bool {
        folded(&self.text) == folded(text)
    }

    /// The text that a split has for it when joiners are replaced.
    fn becomes(&self) -> &str {
        if self.replacement.is_empty() {
            &self.text
        } else {
            &self.replacement
        }
    }
}

/// How texts are split.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rules {
    /// The joiners to look for. Of two that fit, the longer one counts, whatever their order.
    pub joiners: Vec<Joiner>,
    /// Whether joiners become their replacements.
    pub replace: bool,
    /// Where the values of the other tags end.
    pub separators: Separators,
    /// The names that stay whole in any tag.
    pub whole: WholeNames,
}

impl Default for Rules {
    fn default() -> Self {
        let joiners = JOINERS
            .iter()
            .flat_map(|(replacement, texts)| iter::repeat(replacement).zip(*texts));
        let joiners = joiners.map(|(replacement, text)| Joiner {
            text: (*text).to_owned(),
            replacement: (*replacement).to_owned(),
            in_sort_orders: *text != ", ",
        });
        Self {
            joiners: joiners.collect(),
            replace: false,
            separators: Separators::default(),
            whole: WholeNames::default(),
        }
    }
}

/// The joiners to start with, after what replaces them.
const JOINERS: [(&str, &[&str]); 8] = [
    (
        "",
        &[
            ", ",
            "; ",
            " / ",
            " & ",
            ", & ",
            " and ",
            ", and ",
            " und ",
            " et ",
            " och ",
            " og ",
            " x ",
            " with ",
            " with special guest ",
            " mit ",
            " med ",
            " met ",
            " m.m.v. ",
            " avec ",
            " en duo avec ",
            " con ",
            " feat. ",
            " vs. ",
            " presents ",
            " meets ",
            " meet ",
            " joins ",
            " remixed by ",
            " introducing ",
            " starring ",
            " duet with ",
            " accompanied by ",
        ],
    ),
    (" accompanied by ", &[" acc. by "]),
    (" and ", &[" + "]),
    (
        " feat. ",
        &[
            " ft ",
            " ft. ",
            " f/ ",
            " f./ ",
            " feat ",
            " feat: ",
            " featuring ",
            " featuring: ",
        ],
    ),
    (" vs. ", &[" vs ", " versus "]),
    (
        " presents ",
        &[
            " pres ",
            " pres. ",
            " present ",
            " present. ",
            " presenting ",
            " presents: ",
        ],
    ),
    (" with ", &[" w/ "]),
    (" x ", &[" × "]),
];

/// Names that stay whole, in any letter case. Many come with the app.
///
/// It keeps how the user's names differ from those, so that an update can bring more of them and
/// does not bring back one that the user has removed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WholeNames {
    /// The names that the user has added, by how they are compared.
    added: BTreeMap<String, String>,
    /// The ones of the app that the user has removed, as they are compared.
    removed: BTreeSet<String>,
}

/// The names that have one of the characters that separate the values of other tags than artists.
const WITH_SEPARATORS: [&str; 3] = ["AC/DC", "M/A/R/R/S", "R&B/Hip-Hop"];

/// The names that come with the app, by how they are compared.
///
/// Most are artists with one of the joiners in their name, in the spellings on their records since
/// the 1960s. They are chosen from the data of Discogs of December 2026, which is free of copyright.
static WELL_KNOWN: LazyLock<BTreeMap<String, &str>> = LazyLock::new(|| {
    let names = include_str!("splitting/whole-names.txt").lines();
    let names = names.chain(WITH_SEPARATORS);
    names.map(|name| (folded(name), name)).collect()
});

impl WholeNames {
    /// The names of the app with the changes of the user.
    #[must_use]
    pub fn new<T: AsRef<str>>(added: &[T], removed: &[T]) -> Self {
        let mut names = Self::default();
        for name in added {
            names.insert(name.as_ref());
        }
        for name in removed {
            names.remove(name.as_ref());
        }
        names
    }

    /// The names that the user has added.
    pub fn added(&self) -> impl Iterator<Item = &str> {
        self.added.values().map(String::as_str)
    }

    /// The names of the app that the user has removed.
    pub fn removed(&self) -> impl Iterator<Item = &str> {
        let removed = self.removed.iter();
        removed.filter_map(|name| WELL_KNOWN.get(name).copied())
    }

    /// All names, in alphabetical order.
    #[must_use]
    pub fn all(&self) -> Vec<&str> {
        let known = WELL_KNOWN.iter();
        let known = known.filter(|(name, _)| !self.removed.contains(*name));
        let mut all: BTreeMap<&str, &str> =
            known.map(|(key, name)| (key.as_str(), *name)).collect();
        let added = self.added.iter();
        all.extend(added.map(|(key, name)| (key.as_str(), name.as_str())));
        all.into_values().collect()
    }

    /// The names that have a text in them, in alphabetical order.
    #[must_use]
    pub fn with(&self, text: &str) -> Vec<&str> {
        let text = folded(text);
        let mut names = self.all();
        names.retain(|name| folded(name).contains(&text));
        names
    }

    /// Whether a name is among them.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        let name = folded(name.trim());
        self.added.contains_key(&name)
            || WELL_KNOWN.contains_key(&name) && !self.removed.contains(&name)
    }

    /// Add a name, without the space around it. Nothing happens if it is there.
    pub fn insert(&mut self, name: &str) {
        let name = name.trim();
        let key = folded(name);
        self.removed.remove(&key);
        if !name.is_empty() && !WELL_KNOWN.contains_key(&key) {
            self.added.entry(key).or_insert_with(|| name.to_owned());
        }
    }

    /// Have a name be split like any other text.
    pub fn remove(&mut self, name: &str) {
        let key = folded(name.trim());
        self.added.remove(&key);
        if WELL_KNOWN.contains_key(&key) {
            self.removed.insert(key);
        }
    }
}

/// A text as it is compared, in which neither the letter case nor the kind of apostrophe counts.
fn folded(text: &str) -> String {
    folded_characters(text).map(|(_, c)| c).collect()
}

/// The characters of a text as they are compared, each with where it comes from in the text.
fn folded_characters(text: &str) -> impl Iterator<Item = (usize, char)> {
    text.char_indices().flat_map(|(place, c)| {
        let straight = if matches!(c, '’' | '‘') { '\'' } else { c };
        straight.to_lowercase().map(move |c| (place, c))
    })
}

/// Rules that are ready to split many texts.
pub struct Splitter<'a> {
    rules: &'a Rules,
    joiners: Vec<Known<'a>>,
    /// Where the first of the joiners for each text is, by how it is compared.
    places: HashMap<String, usize>,
    /// The names that stay whole by their first character.
    whole: Protected,
}

/// A joiner of the rules, ready to look for it.
struct Known<'a> {
    characters: Vec<char>,
    /// What it becomes when joiners are replaced, as that is compared. Those for which it is the
    /// same are one joiner in other spellings.
    becomes: String,
    rule: &'a Joiner,
}

impl<'a> Splitter<'a> {
    /// Prepare to split texts by these rules.
    #[must_use]
    pub fn new(rules: &'a Rules) -> Self {
        let joiners = rules.joiners.iter().map(|rule| Known {
            characters: folded(&rule.text).chars().collect(),
            becomes: folded(rule.becomes()),
            rule,
        });
        let mut places = HashMap::new();
        for (place, joiner) in rules.joiners.iter().enumerate() {
            places.entry(folded(&joiner.text)).or_insert(place);
        }
        Self {
            rules,
            joiners: joiners.collect(),
            places,
            whole: Protected::new(&rules.whole),
        }
    }

    /// The rules that this splits by.
    pub(super) fn rules(&self) -> &'a Rules {
        self.rules
    }

    /// The names that stay whole.
    pub(super) fn whole(&self) -> &Protected {
        &self.whole
    }

    /// Guess the names in a text, and return its split as it is stored. There is none if the text
    /// looks like a single name.
    #[must_use]
    pub fn split(&self, text: &str) -> Option<String> {
        self.split_at(text, self.joiners.iter().map(|joiner| &*joiner.characters))
    }

    /// Whether a text becomes several values.
    #[must_use]
    pub fn separates(&self, text: &str) -> bool {
        self.rules.separators.separates(text, &self.whole)
    }

    /// Guess the names in a sort order, given the split of the text that it is for.
    ///
    /// Only joiners that are also in that split count, so that `Cave, Nick & the Bad Seeds` is a
    /// single name.
    #[must_use]
    pub fn split_sort_order(&self, text: &str, of: Split<'_>) -> Option<String> {
        let mut among = HashSet::new();
        let mut others: Vec<Vec<char>> = Vec::new();
        for joiner in between(of) {
            let becomes = self.known(joiner).map(|known| known.becomes.clone());
            among.insert(becomes.unwrap_or_else(|| {
                // The user can have typed one that the rules lack.
                let joiner = folded(joiner);
                others.push(joiner.chars().collect());
                joiner
            }));
        }
        let known = self.joiners.iter();
        let known =
            known.filter(|joiner| joiner.rule.in_sort_orders && among.contains(&*joiner.becomes));
        let known = known.map(|joiner| &*joiner.characters);
        self.split_at(text, known.chain(others.iter().map(Vec::as_slice)))
    }

    /// Put the replacements into a split, as it is stored.
    #[must_use]
    pub fn replace(&self, split: Split<'_>) -> String {
        let last = split.parts().count() - 1;
        let parts = split.parts().enumerate().map(|(index, part)| {
            let between = index % 2 == 0 && index != 0 && index != last;
            if between { self.name(part) } else { part }
        });
        Split::stored(parts)
    }

    /// The first of the joiners of the rules for a text.
    fn known(&self, joiner: &str) -> Option<&Known<'a>> {
        let place = self.places.get(&folded(joiner))?;
        Some(&self.joiners[*place])
    }

    /// What a joiner becomes when joiners are replaced.
    fn name<'b>(&self, joiner: &'b str) -> &'b str
    where
        'a: 'b,
    {
        let replacement = self.known(joiner).map(|known| &*known.rule.replacement);
        replacement
            .filter(|text| !text.is_empty())
            .unwrap_or(joiner)
    }

    fn split_at<'b>(
        &self,
        text: &str,
        joiners: impl Iterator<Item = &'b [char]>,
    ) -> Option<String> {
        let (places, characters): (Vec<_>, Vec<_>) = folded_characters(text).unzip();
        let place = |index: usize| places.get(index).copied().unwrap_or(text.len());
        // Some letters become several, which belong together.
        let whole_letters = |range: &Range<usize>| {
            let mut ends = [range.start, range.end].into_iter();
            ends.all(|end| end == 0 || place(end) != place(end - 1))
        };
        let whole = self.whole.in_text(&characters);
        let joiners = joiners.filter(|joiner| !joiner.is_empty());
        let found = joiners.flat_map(|joiner| find(&characters, joiner));
        let found = found.filter(|range| !whole.iter().any(|name| overlap(name, range)));
        let mut found: Vec<_> = found.filter(whole_letters).collect();
        found.sort_by_key(|range| (Reverse(range.len()), range.start));
        let mut joiners: Vec<Range<usize>> = Vec::new();
        for range in found {
            if !joiners.iter().any(|joiner| overlap(joiner, &range)) {
                joiners.push(range);
            }
        }
        joiners.sort_by_key(|range| range.start);

        // There is a name on both sides of each.
        let blank = |range: Range<usize>| characters[range].iter().all(|c| c.is_whitespace());
        let mut end = 0;
        joiners.retain(|range| {
            let follows_name = !blank(end..range.start);
            end = if follows_name { range.end } else { end };
            follows_name
        });
        while joiners
            .pop_if(|last| blank(last.end..characters.len()))
            .is_some()
        {}
        if joiners.is_empty() {
            return None;
        }
        let mut parts = vec![""];
        let mut start = 0;
        for range in joiners {
            let range = place(range.start)..place(range.end);
            parts.extend([&text[start..range.start], &text[range.clone()]]);
            start = range.end;
        }
        parts.extend([&text[start..], ""]);
        let stored = Split::stored(parts);
        // A text with the mark of splits in it cannot have one.
        let complete = Split::new(&stored).is_some_and(|split| split.is_of(text));
        complete.then_some(stored)
    }
}

/// An index of the names to keep together.
pub(super) struct Protected(HashMap<char, Vec<Vec<char>>>);

impl Protected {
    pub(super) fn new(names: &WholeNames) -> Self {
        let mut whole = HashMap::<_, Vec<_>>::new();
        for name in names.all() {
            let name: Vec<_> = folded(name).chars().collect();
            whole.entry(name[0]).or_default().push(name);
        }
        Self(whole)
    }

    /// Byte ranges in the original spelling, even when a letter folds to several characters.
    pub(super) fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        let (places, characters): (Vec<_>, Vec<_>) = folded_characters(text).unzip();
        let byte = |index: usize| places.get(index).copied().unwrap_or(text.len());
        self.in_text(&characters)
            .into_iter()
            .map(|range| byte(range.start)..byte(range.end))
            .collect()
    }

    /// Where the names that stay whole are. They are no parts of longer words.
    fn in_text(&self, text: &[char]) -> Vec<Range<usize>> {
        let letter = |index: usize| text.get(index).is_some_and(|c| c.is_alphanumeric());
        let cut = |index: usize| index > 0 && letter(index - 1) && letter(index);
        let starts = (0..text.len()).filter(|start| !cut(*start));
        let found = starts.flat_map(|start| {
            let names = self.0.get(&text[start]).into_iter().flatten();
            let names = names.filter(move |name| text[start..].starts_with(name));
            names.map(move |name| start..start + name.len())
        });
        found.filter(|range| !cut(range.end)).collect()
    }
}

/// The texts between the names of a split.
pub fn between(split: Split<'_>) -> impl Iterator<Item = &str> {
    let between = split.names().count() - 1;
    split.parts().skip(2).step_by(2).take(between)
}

fn find(text: &[char], part: &[char]) -> impl Iterator<Item = Range<usize>> {
    let places = text.windows(part.len()).enumerate();
    let places = places.filter(move |(_, window)| *window == part);
    places.map(move |(start, window)| start..start + window.len())
}

fn overlap(one: &Range<usize>, other: &Range<usize>) -> bool {
    one.start < other.end && other.start < one.end
}

#[cfg(test)]
mod tests;

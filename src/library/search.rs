//! Search files by words in their names, folders and tags.

use std::{
    collections::{BTreeSet, HashMap, hash_map},
    path::Path,
    rc::Rc,
};

use unicode_normalization::UnicodeNormalization;

use super::{Entry, FileId, Names, Root};
use crate::tags::{Custom, Field};

/// The words of a search. A file matches when it has each of them somewhere in what the search
/// looks at, in any order.
///
/// Letter case, accents, full-width forms and typographic quotes and dashes make no difference.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Query {
    words: Vec<String>,
}

impl Query {
    /// Split `text` into its words.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut folded = String::new();
        fold(text, &mut folded);
        Self {
            words: folded.split_whitespace().map(str::to_owned).collect(),
        }
    }

    /// Whether there are no words, which every file matches.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// What a search looks at in each file.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Targets {
    /// The file name with its extension.
    pub file_name: bool,
    /// The folder, as lists show it.
    pub folder: bool,
    /// The values of these tag fields.
    pub fields: BTreeSet<Field>,
}

/// The searched text of files, prepared when a search first needs it and kept for the next.
///
/// Preparing it takes most of the time of a search. A file's text is prepared again once its
/// entry has been replaced, and every text once the targets, the custom tags or the names of the
/// library folders change.
#[derive(Debug, Default)]
pub struct Texts {
    targets: Targets,
    custom: Custom,
    names: Names,
    files: HashMap<FileId, (Rc<Entry>, Box<str>)>,
}

impl Texts {
    /// Return a test of whether a file matches `query` in its `targets`. `roots` supply the
    /// names of the library folders, and `custom` the definitions of the custom tags.
    pub fn filter<'a>(
        &'a mut self,
        query: &'a Query,
        targets: &Targets,
        roots: &'a [Root],
        custom: &Custom,
    ) -> impl FnMut(&Rc<Entry>) -> bool + 'a {
        let names = Names::new(roots);
        if self.targets != *targets || self.custom != *custom || self.names != names {
            self.targets = targets.clone();
            self.custom = custom.clone();
            self.names = names;
            self.files.clear();
        }
        let Self {
            targets,
            custom,
            names,
            files,
        } = self;
        let roots: HashMap<_, _> = roots.iter().map(|root| (root.id, &*root.path)).collect();
        move |entry| {
            if query.is_empty() {
                return true;
            }
            let prepare = || {
                let root = roots.get(&entry.root).copied().unwrap_or(Path::new(""));
                (
                    Rc::clone(entry),
                    searched(entry, targets, &names.folder_of(root, &entry.path), custom),
                )
            };
            let (_, text) = match files.entry(entry.id) {
                hash_map::Entry::Occupied(slot) => {
                    let known = slot.into_mut();
                    // Entries are shared and never change in place.
                    if !Rc::ptr_eq(&known.0, entry) {
                        *known = prepare();
                    }
                    known
                }
                hash_map::Entry::Vacant(slot) => slot.insert(prepare()),
            };
            query.words.iter().all(|word| text.contains(word.as_str()))
        }
    }
}

/// The folded text of a file's targets, one name or value per line. No word has a line break, so
/// none matches across two of them.
fn searched(entry: &Entry, targets: &Targets, folder: &str, custom: &Custom) -> Box<str> {
    let mut text = String::new();
    let mut add = |value: &str| {
        fold(value, &mut text);
        text.push('\n');
    };
    if targets.folder {
        add(folder);
    }
    if let Some(name) = entry.path.file_name().filter(|_| targets.file_name) {
        add(&name.to_string_lossy());
    }
    for field in &targets.fields {
        for value in entry.values(*field, custom) {
            add(&value);
        }
    }
    text.into()
}

/// Add `text` to `folded` without the differences a search ignores.
pub(super) fn fold(text: &str, folded: &mut String) {
    if text.is_ascii() {
        folded.extend(text.chars().map(|letter| letter.to_ascii_lowercase()));
        return;
    }
    // Decomposing takes accents off their letters and turns compatibility forms, such as
    // full-width letters, into plain ones.
    for letter in text.nfkd().flat_map(char::to_lowercase) {
        match letter {
            // Combining accents of Latin, Greek and Cyrillic. The marks of other scripts, such as
            // the Japanese voicing marks, tell words apart.
            '\u{300}'..='\u{36f}' => {}
            // Letters people also write without their stroke or ligature, which do not decompose.
            'ø' => folded.push('o'),
            'đ' | 'ð' => folded.push('d'),
            'ħ' => folded.push('h'),
            'ı' => folded.push('i'),
            'ł' => folded.push('l'),
            'æ' => folded.push_str("ae"),
            'œ' => folded.push_str("oe"),
            'ß' => folded.push_str("ss"),
            'þ' => folded.push_str("th"),
            'ς' => folded.push('σ'),
            '‘' | '’' | 'ʼ' => folded.push('\''),
            '“' | '”' => folded.push('"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => folded.push('-'),
            letter => folded.push(letter),
        }
    }
}

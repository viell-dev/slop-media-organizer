//! The part of GNU gettext's PO format used here. Both the template and the translations are
//! UTF-8. Each entry has a context and a singular, and may have a plural. Consecutive quoted
//! strings belong together. Entries are separated by a blank line.

use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Catalog(HashMap<String, HashMap<String, Entry>>);

#[derive(Default, Debug)]
pub(super) struct Entry {
    pub context: String,
    pub original: String,
    pub plural: String,
    pub translated: [String; 2],
    pub fuzzy: bool,
}

impl Catalog {
    pub(super) fn read(file: &str, testing: bool) -> Self {
        let mut texts = Self::default();
        for mut entry in entries(file) {
            if entry.fuzzy {
                continue;
            }
            if testing {
                entry.translated = [lengthen(&entry.original), lengthen(&entry.plural)];
            }
            let group = texts
                .0
                .entry(std::mem::take(&mut entry.context))
                .or_default();
            group.insert(std::mem::take(&mut entry.original), entry);
        }
        texts
    }

    pub(super) fn get(
        &self,
        context: &str,
        text: &str,
        plural: Option<&str>,
        many: bool,
    ) -> Option<&str> {
        let entry = self.0.get(context)?.get(text)?;
        let translated = entry.translated[usize::from(many)].as_str();
        (entry.plural == plural.unwrap_or_default() && !translated.is_empty()).then_some(translated)
    }
}

fn lengthen(text: &str) -> String {
    let extra = "·".repeat(text.chars().count().div_ceil(3));
    format!("⟦{text}{extra}⟧")
}

/// These files come from the source tree only. The tests read every one, including drafts.
pub(super) fn entries(file: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut current = Entry::default();
    let mut field = None;
    for line in file.lines().chain([""]) {
        let line = line.trim();
        if line.is_empty() {
            field = None;
            let entry = std::mem::take(&mut current);
            // Skip the header and obsolete entries (all lines commented out).
            if !entry.original.is_empty() {
                entries.push(entry);
            }
        } else if let Some(flags) = line.strip_prefix("#,") {
            current.fuzzy = flags.split(',').any(|flag| flag.trim() == "fuzzy");
        } else if !line.starts_with('#') {
            let at = line.find('"').expect("quoted PO string");
            let key = line[..at].trim();
            if !key.is_empty() {
                field = Some(key);
            }
            let target = match field {
                Some("msgctxt") => &mut current.context,
                Some("msgid") => &mut current.original,
                Some("msgid_plural") => &mut current.plural,
                Some("msgstr" | "msgstr[0]") => &mut current.translated[0],
                Some("msgstr[1]") => &mut current.translated[1],
                _ => panic!("unexpected field: {line}"),
            };
            // Quotes, backslashes, tabs and line breaks have the same escapes in JSON.
            let value: String = serde_json::from_str(&line[at..]).expect("UTF-8 PO string");
            target.push_str(&value);
        }
    }
    entries
}

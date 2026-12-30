//! Rules that tidy a name up before tags are read from it.

use std::fmt;

use crate::{tr, tr_count, tr_in};

/// What a rule does with its text. Upper and lower case differ.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// Put another text in its place, wherever it is.
    Replace,
    /// Take it out, wherever it is.
    Remove,
    /// Take it off the start of a name.
    StripStart,
    /// Take it off the end of a name.
    StripEnd,
}

/// One step of the cleanup.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule {
    /// Whether the cleanup includes it.
    pub enabled: bool,
    /// What it does.
    pub action: Action,
    /// The text it looks for, taken literally. Without one it does nothing.
    pub text: String,
    /// What [`Action::Replace`] puts there instead. It can be empty.
    pub replacement: String,
}

impl Rule {
    /// The name after this rule.
    #[must_use]
    pub fn apply(&self, name: String) -> String {
        let text = self.text.as_str();
        if !self.enabled || text.is_empty() {
            return name;
        }
        let stripped = match self.action {
            Action::Replace => return name.replace(text, &self.replacement),
            Action::Remove => return name.replace(text, ""),
            Action::StripStart => name.strip_prefix(text),
            Action::StripEnd => name.strip_suffix(text),
        };
        stripped.map(str::to_owned).unwrap_or(name)
    }
}

/// What the rule does, in words that show where there are spaces.
impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = if self.text.is_empty() {
            "…".to_owned()
        } else {
            visible(&self.text)
        };
        let message = match self.action {
            Action::Replace => tr!(
                // Translators: Each value is quoted text, a number of spaces, or “nothing”.
                "Replace {text} with {replacement}",
                text,
                replacement = visible(&self.replacement)
            ),
            Action::Remove => tr!("Remove {text}", text),
            Action::StripStart => tr!("Strip {text} from the start", text),
            Action::StripEnd => tr!("Strip {text} from the end", text),
        };
        f.write_str(&message)
    }
}

/// A text as it reads in a sentence: quoted, or the number of spaces if it has nothing else. Spaces
/// that would be easy to miss are shown as `␣`.
#[must_use]
pub fn visible(text: &str) -> String {
    if text.is_empty() {
        return tr_in!("empty replacement", "nothing").to_owned();
    }
    if text.bytes().all(|byte| byte == b' ') {
        return tr_count!(
            // Translators: The number of space characters in a text.
            "{count} space",
            "{count} spaces",
            count = text.len()
        );
    }
    let mut shown = String::new();
    let mut characters = text.chars().peekable();
    let mut before = None;
    while let Some(character) = characters.next() {
        let after = characters.peek();
        let hidden = |other: Option<&char>| other.is_none_or(|other| other.is_whitespace());
        match character {
            ' ' if hidden(before.as_ref()) || hidden(after) => shown.push('␣'),
            '\t' => shown.push('⇥'),
            _ => shown.push(character),
        }
        before = Some(character);
    }
    tr!(
        // Translators: Quote a literal text in a file name or tag cleanup rule.
        "“{text}”",
        text = shown
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(action: Action, text: &str, replacement: &str) -> Rule {
        Rule {
            enabled: true,
            action,
            text: text.into(),
            replacement: replacement.into(),
        }
    }

    #[test]
    fn rules_take_their_text_literally() {
        for (action, text, replacement, name, expected) in [
            (Action::Replace, "_", " ", "01_-_A__B", "01 - A  B"),
            (Action::Replace, ".", "$0", "a.b", "a$0b"),
            (Action::Replace, "", "x", "ab", "ab"),
            (Action::Remove, "(x)", "", "a(x)b(X)(x)", "ab(X)"),
            (Action::StripStart, "0", "", "001 0", "01 0"),
            (
                Action::StripStart,
                "[Site] ",
                "",
                "A [Site] B",
                "A [Site] B",
            ),
            (
                Action::StripEnd,
                " (Official Video)",
                "",
                "A - B (Official Video)",
                "A - B",
            ),
            (Action::StripEnd, "AB", "", "AB", ""),
        ] {
            let mut rule = rule(action, text, replacement);
            assert_eq!(rule.apply(name.to_owned()), expected, "{rule}");
            rule.enabled = false;
            assert_eq!(rule.apply(name.to_owned()), name);
        }
    }

    #[test]
    fn descriptions_show_spaces() {
        for (action, text, replacement, expected) in [
            (Action::Replace, "_", " ", "Replace “_” with 1 space"),
            (Action::Replace, "  ", "", "Replace 2 spaces with nothing"),
            (Action::Replace, "", "-", "Replace … with “-”"),
            (Action::Remove, "a b  c", "x", "Remove “a b␣␣c”"),
            (Action::StripStart, " - ", "", "Strip “␣-␣” from the start"),
            (Action::StripEnd, "\tx", "", "Strip “⇥x” from the end"),
        ] {
            assert_eq!(rule(action, text, replacement).to_string(), expected);
        }
    }
}

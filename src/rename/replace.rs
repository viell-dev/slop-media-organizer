//! Replacements for what a system does not allow in the names of files and folders.

use crate::tr_in;

/// What a [`Replacement`] looks for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Found {
    /// This text, wherever it is.
    Text(String),
    /// Characters that cannot be seen, such as a line break.
    Control,
    /// A full stop at the start of a name.
    FirstStop,
    /// A full stop at the end of the name of a folder. That of a file ends with its extension.
    LastStop,
    /// A name that Windows has for a device, such as `CON`, also with an extension.
    Device,
}

/// One text or other thing that names do not have, and what they have instead.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Replacement {
    /// Whether it is replaced, if it does not [have to be](Self::is_needed).
    pub on: bool,
    /// What is replaced.
    pub found: Found,
    /// What is written in its place, or after the name of a device. It can be empty.
    pub with: String,
}

/// Every replacement, in the order in which the user has them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Replacements(pub Vec<Replacement>);

/// What separates folders, so that no name can have it.
const SLASH: &str = "/";

/// The characters that Windows does not allow.
const RESERVED: [&str; 9] = [SLASH, "\\", ":", "*", "?", "\"", "<", ">", "|"];

impl Default for Replacements {
    fn default() -> Self {
        let texts = RESERVED.map(|text| Found::Text(text.to_owned()));
        let others = [
            Found::Control,
            Found::FirstStop,
            Found::LastStop,
            Found::Device,
        ];
        let all = texts.into_iter().chain(others);
        let all = all.map(|found| Replacement {
            on: true,
            found,
            with: "_".to_owned(),
        });
        Self(all.collect())
    }
}

impl Replacement {
    /// Whether names cannot do without it. On Windows, these are all that it does not allow.
    #[must_use]
    pub fn is_needed(&self) -> bool {
        match &self.found {
            Found::Text(text) if cfg!(windows) => RESERVED.contains(&text.as_str()),
            Found::Text(text) => text == SLASH,
            Found::FirstStop => false,
            Found::Control | Found::LastStop | Found::Device => cfg!(windows),
        }
    }

    /// The systems that do not allow what it replaces, none if the user has added it.
    #[must_use]
    pub fn systems(&self) -> &'static str {
        match &self.found {
            Found::Text(text) if text == SLASH => {
                tr_in!("file name restriction", "Windows, macOS, Linux")
            }
            Found::Text(text) if text == ":" => tr_in!("file name restriction", "Windows, macOS"),
            Found::FirstStop => tr_in!(
                "file name restriction",
                // Translators: A full stop at the start of a name hides a file on Linux.
                "macOS, hides files on Linux"
            ),
            _ if self.is_own() => "",
            _ => tr_in!("file name restriction", "Windows"),
        }
    }

    /// Whether the user has added it.
    #[must_use]
    pub fn is_own(&self) -> bool {
        matches!(&self.found, Found::Text(text) if !RESERVED.contains(&text.as_str()))
    }
}

impl Replacements {
    /// Those that everyone has, with the choices about them from these, followed by the user's own.
    /// Of several for the same text, only the first one counts, and one without a text does nothing.
    #[must_use]
    pub fn complete(&self) -> Self {
        let Self(mut all) = Self::default();
        for one in &mut all {
            if let Some(chosen) = self.0.iter().find(|other| other.found == one.found) {
                one.on = chosen.on || one.is_needed();
                one.with.clone_from(&chosen.with);
            }
        }
        for one in &self.0 {
            let empty = matches!(&one.found, Found::Text(text) if text.is_empty());
            if !empty && !all.iter().any(|other| other.found == one.found) {
                all.push(one.clone());
            }
        }
        Self(all)
    }

    /// What is written for something that these find, or `None` if they leave it alone.
    fn with(&self, found: &Found) -> Option<String> {
        let mut all = self.0.iter();
        let one = all.find(|one| (one.on || one.is_needed()) && one.found == *found)?;
        Some(allowed(&one.with))
    }

    /// Make a text one that a folder can be named, or a file if an extension follows. It is empty if
    /// nothing is left of it.
    #[must_use]
    pub fn clean(&self, text: &str, folder: bool) -> String {
        let text = self.replaced(text);
        let mut name = text.trim();
        let changed;
        if let Some(with) = self.with(&Found::FirstStop)
            && let Some(rest) = name.strip_prefix('.')
        {
            changed = if with.is_empty() {
                rest.trim_start_matches(['.', ' ']).to_owned()
            } else {
                with + rest
            };
            name = &changed;
        }
        let ended;
        if folder
            && let Some(with) = self.with(&Found::LastStop)
            && let Some(rest) = name.strip_suffix('.')
        {
            // With another one at its end, this would do nothing.
            ended = match with.trim_end_matches(['.', ' ']) {
                "" => rest.trim_end_matches(['.', ' ']).to_owned(),
                with => rest.to_owned() + with,
            };
            name = &ended;
        }
        if folder && matches!(name, "." | "..") {
            // These are the folder itself and the one around it.
            return "_".repeat(name.len());
        }
        let Some((with, end)) = self.with(&Found::Device).zip(device(name)) else {
            return name.to_owned();
        };
        let with = match with.trim_end_matches(['.', ' ']) {
            // Something has to be there on Windows.
            "" if cfg!(windows) => "_",
            with => with,
        };
        format!("{}{with}{}", &name[..end], &name[end..])
    }

    /// The text without anything that is replaced wherever it is. Where several texts fit, that is
    /// the longest one. What takes its place is not looked at again.
    fn replaced(&self, text: &str) -> String {
        let texts = self.0.iter().filter(|one| one.on || one.is_needed());
        let mut texts: Vec<_> = texts
            .filter_map(|one| match &one.found {
                Found::Text(text) if !text.is_empty() => Some((text.as_str(), allowed(&one.with))),
                _ => None,
            })
            .collect();
        texts.sort_by_key(|(text, _)| std::cmp::Reverse(text.len()));
        let control = self.with(&Found::Control);
        let control = control.as_ref();
        let mut name = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(character) = rest.chars().next() {
            let known = texts.iter().find(|(text, _)| rest.starts_with(text));
            let (length, with) = match (known, control) {
                (Some((text, with)), _) => (text.len(), Some(with)),
                (None, Some(with)) if character.is_control() => (character.len_utf8(), Some(with)),
                _ => (character.len_utf8(), None),
            };
            match with {
                Some(with) => name.push_str(with),
                None if character == '\0' => {}
                None => name.push(character),
            }
            rest = &rest[length..];
        }
        name
    }
}

/// What takes the place of something, without what no name can have. A slash cannot come back by
/// another way.
fn allowed(with: &str) -> String {
    let forbidden = |character: char| {
        let reserved = || RESERVED.iter().any(|text| text.starts_with(character));
        cfg!(windows) && (character.is_control() || reserved())
    };
    with.replace(['/', '\0'], "").replace(forbidden, "")
}

/// Where the name of a device ends that a name starts with. Windows takes it for the device with
/// anything after a full stop.
fn device(name: &str) -> Option<usize> {
    let end = name.find('.').unwrap_or(name.len());
    let stem = name[..end].trim_end();
    let numbered = |kind: &str| {
        let start = stem.get(..kind.len());
        let number = stem.get(kind.len()..).unwrap_or_default();
        let mut digits = number.chars();
        start.is_some_and(|start| start.eq_ignore_ascii_case(kind))
            && matches!(digits.next(), Some('1'..='9' | '¹' | '²' | '³'))
            && digits.next().is_none()
    };
    let plain = ["con", "prn", "aux", "nul"];
    let known = plain.iter().any(|known| stem.eq_ignore_ascii_case(known));
    (known || numbered("com") || numbered("lpt")).then_some(stem.len())
}

/// Cut a name off before it is longer than `limit` bytes together with its `extension`. A folder,
/// which has none, does not end with a full stop then.
#[must_use]
pub fn shorten(name: &str, extension: &str, limit: usize) -> String {
    let room = limit.saturating_sub(extension.len());
    if name.len() <= room {
        return name.to_owned();
    }
    let end = name.floor_char_boundary(room);
    let ends =
        |character: char| character.is_whitespace() || extension.is_empty() && character == '.';
    name[..end].trim_end_matches(ends).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(all: &mut Replacements, found: &Found, on: bool, with: &str) {
        let one = all.0.iter_mut().find(|one| one.found == *found).unwrap();
        (one.on, one.with) = (on, with.to_owned());
    }

    #[test]
    fn names_have_nothing_that_a_system_does_not_allow() {
        let all = Replacements::default();
        for (text, folder, file) in [
            ("Rain/Slate", "Rain_Slate", "Rain_Slate"),
            (
                "a\\b:c*d?e\"f<g>h|i",
                "a_b_c_d_e_f_g_h_i",
                "a_b_c_d_e_f_g_h_i",
            ),
            ("What Now?", "What Now_", "What Now_"),
            ("One\nTwo\0", "One_Two_", "One_Two_"),
            ("  a b  ", "a b", "a b"),
            ("...And Justice", "_..And Justice", "_..And Justice"),
            ("Vol.", "Vol_", "Vol."),
            ("Etc...", "Etc.._", "Etc..."),
            ("..", "__", "_."),
            (".", "_", "_"),
            ("CON", "CON_", "CON_"),
            ("nul.tar", "nul_.tar", "nul_.tar"),
            ("com1", "com1_", "com1_"),
            ("LPT³.x", "LPT³_.x", "LPT³_.x"),
            ("Console", "Console", "Console"),
            ("com10", "com10", "com10"),
            ("com", "com", "com"),
            ("COMé", "COMé", "COMé"),
            ("", "", ""),
            (" / ", "_", "_"),
        ] {
            assert_eq!(all.clean(text, true), folder, "{text:?} as a folder");
            assert_eq!(all.clean(text, false), file, "{text:?} as a file");
        }
    }

    #[test]
    fn replacements_can_be_changed_and_turned_off() {
        let mut all = Replacements::default();
        let text = |text: &str| Found::Text(text.to_owned());
        set(&mut all, &text("?"), true, "？");
        set(&mut all, &text("\""), true, "''");
        set(&mut all, &text(":"), false, "_");
        set(&mut all, &Found::FirstStop, false, "_");
        let colon = if cfg!(windows) { "_" } else { ":" };
        assert_eq!(all.clean(".a: \"b\"?", true), format!(".a{colon} ''b''？"));
        // Neither of these is a name of its own.
        assert_eq!(all.clean(".", true), "_");
        // Nothing gets a slash by a replacement.
        for found in [&Found::FirstStop, &Found::LastStop, &Found::Device] {
            let mut all = all.clone();
            set(&mut all, found, true, "../");
            assert_eq!(all.clean("CON.", true).find('/'), None);
            assert_eq!(all.clean(".a", true).find('/'), None);
        }
        set(&mut all, &Found::LastStop, false, "_");
        let own = if cfg!(windows) { "._" } else { "__" };
        assert_eq!(all.clean("..", true), own);
        // A slash is always replaced, whatever takes its place.
        set(&mut all, &text("/"), false, "/-/");
        assert_eq!(all.clean("a/b", true), "a-b");
        set(&mut all, &text("?"), true, "");
        assert_eq!(all.clean("??", true), "");

        set(&mut all, &Found::FirstStop, true, "");
        set(&mut all, &Found::LastStop, true, "");
        assert_eq!(all.clean("... a ...", true), "a");
        assert_eq!(all.clean("...", true), "");
        // Windows does not allow these, whatever the user has chosen.
        let mut chosen = Replacements::default();
        set(&mut chosen, &text(":"), true, "?|-\n");
        set(&mut chosen, &Found::LastStop, false, ".");
        set(&mut chosen, &Found::Device, false, " ");
        for (name, allowed, anywhere) in [
            ("a:b", "a?|-\nb", "a-b"),
            ("a..", "a..", "a"),
            ("con", "con", "con_"),
        ] {
            let expected = if cfg!(windows) { anywhere } else { allowed };
            assert_eq!(chosen.clean(name, true), expected);
        }
        // The longest text counts, and nothing is replaced twice.
        all.0.extend(
            [("...", "…"), ("a", "b"), ("b", "a"), ("", "x")].map(|(found, with)| Replacement {
                on: true,
                found: text(found),
                with: with.to_owned(),
            }),
        );
        assert_eq!(all.clean("ab...", false), "ba…");
        assert!(all.0.last().unwrap().is_own() && !all.0[0].is_own());
    }

    #[test]
    fn a_long_name_is_cut_before_its_extension() {
        assert_eq!(shorten("abc", ".flac", 8), "abc");
        assert_eq!(shorten("abcd", ".flac", 8), "abc");
        assert_eq!(shorten("ab cd", ".mp3", 7), "ab");
        assert_eq!(shorten("aéé", "", 4), "aé");
        assert_eq!(shorten("ab. cd", "", 4), "ab");
        assert_eq!(shorten("ab. cd", ".mp3", 8), "ab.");
    }
}

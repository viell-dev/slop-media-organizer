use std::{collections::BTreeSet, fs, path::Path};

use proc_macro2::{TokenStream, TokenTree};

use super::{
    Language,
    catalog::{self, Catalog},
    choose, fill, find, find_in,
    offered::offered,
    parts,
};
use crate::{tr, tr_count, tr_in, tr_mark, tr_mark_in};

#[test]
fn arguments_are_evaluated_once_and_never_used_as_formats() {
    const NAME: &str = tr_mark!("Files");
    const LABEL: &str = tr_mark_in!("tag", "Label");
    assert_eq!(find(NAME), "Files");
    assert_eq!(find_in("tag", LABEL), "Label");
    assert_eq!(tr_in!("a button", "Open"), "Open");
    let file = String::from("{n}.flac");
    let mut calls = 0;
    let message = tr_count!(
        "{n} file: {file}",
        "{n} files: {file}",
        n = {
            calls += 1;
            calls
        },
        file
    );
    assert_eq!(calls, 1);
    assert_eq!(message, "1 file: {n}.flac");
    assert_eq!(tr!("{{{file}}}", file), "{{n}.flac}");
    assert_eq!(tr_count!("{n} file", "{n} files", n = 0), "0 files");
    assert_eq!(fill("{b} {a} {b}", &[("a", &1), ("b", &2)]), "2 1 2");
}

#[test]
fn contexts_missing_outdated_and_multiline_texts() {
    let po = r#"
msgid ""
msgstr "header\n"

msgctxt "button"
msgid "Open"
msgstr "Start"

#, fuzzy, rust-format
msgid "Gone"
msgstr "Old"

msgid "Empty"
msgstr ""

#~ msgid "Obsolete"
#~ msgstr "Old"

msgid "One"
msgid_plural "Many"
msgstr[0] "First"
msgstr[1] ""
"Second\n"
"line"
"#;
    let texts = Catalog::read(po, false);
    assert_eq!(texts.get("button", "Open", None, false), Some("Start"));
    for key in ["Open", "Gone", "Empty", "Obsolete"] {
        assert_eq!(texts.get("", key, None, false), None);
    }
    assert_eq!(texts.get("", "One", Some("Changed"), true), None);
    assert_eq!(
        texts.get("", "One", Some("Many"), true),
        Some("Second\nline")
    );
    let marked = Catalog::read(po, true);
    assert_eq!(marked.get("", "One", Some("Many"), false), Some("⟦One·⟧"));
}

#[test]
fn preferences_and_the_build_switch() {
    let swedish = Language {
        key: "sv",
        name: "Svenska",
        checked: true,
        messages: "",
    };
    let english = Language::ENGLISH;
    assert_eq!(choose(&["de", "sv_SE.UTF-8", "sv"], &[swedish]), swedish);
    let draft = Language {
        checked: false,
        ..swedish
    };
    assert_eq!(choose(&["sv_SE", "sv"], &[english, draft]), english);
    assert_eq!(swedish.label(), "Svenska");
    assert_eq!(draft.label(), "Svenska · not checked yet");
    assert_eq!(choose(&["en", "sv"], &[swedish]), english);
    assert_eq!(choose(&["sv", "C"], &[english]), english);
    for line in include_str!("../../po/languages")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let fields: Vec<_> = line.split('|').collect();
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("po")
            .join(format!("{}.po", fields[0]));
        assert!(file.is_file(), "missing {}", file.display());
    }
    let built = Language::ALL[1..].iter();
    let built: Vec<_> = built.map(|it| (it.key, it.name, it.checked)).collect();
    let allowed = option_env!("ALLOW_UNCHECKED_LANGUAGES");
    let [languages, drafts] = [
        include_str!("../../po/languages"),
        include_str!("../../po/drafts"),
    ];
    assert_eq!(
        built,
        offered(languages, drafts, crate::VERSION, allowed),
        "what build.rs has chosen"
    );
}

/// `packaging/gtk_translations.py` has the same rule, with a test of its own.
#[test]
fn only_the_betas_before_the_first_stable_version_have_drafts() {
    let languages = "# Test\none|One|Signer\ntwo|Two|\nthree|Three| \t\n";
    let has = |version, allowed| {
        let offered = offered(languages, include_str!("../../po/drafts"), version, allowed);
        offered.into_iter().map(|(key, ..)| key).collect::<Vec<_>>()
    };
    let all = ["one", "two", "three"];
    for version in ["0.1.0-beta.3", "0.1.0-beta.12"] {
        assert_eq!(has(version, None), all, "{version}");
        assert_eq!(has(version, Some("")), all, "{version}");
        assert_eq!(has(version, Some("0")), ["one"], "{version}");
    }
    for version in [
        "0.1.0-rc.1",
        "0.1.0",
        "0.1.1",
        "0.1.1-beta.1",
        "0.2.0-alpha.1",
        "0.2.0-beta.1",
        "1.0.0",
        "10.1.0-beta.1",
    ] {
        assert_eq!(has(version, None), ["one"], "{version}");
        assert_eq!(has(version, Some("1")), all, "{version}");
    }
    let checked = offered(languages, "", "1.0.0", Some("1"));
    let checked: Vec<_> = checked.into_iter().map(|(.., checked)| checked).collect();
    assert_eq!(checked, [true, false, false]);
}

/// Desktops read the entry as it is, so it only has the languages that every release has.
#[test]
fn the_desktop_entry_has_the_languages_that_are_signed_off() {
    let entry = include_str!("../../packaging/io.github.viell_dev.MediaOrganizer.desktop");
    for line in include_str!("../../po/languages")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let fields: Vec<_> = line.split('|').collect();
        let comment = format!("Comment[{}]=", fields[0]);
        assert_eq!(
            entry.lines().any(|line| line.starts_with(&comment)),
            !fields[2].trim().is_empty(),
            "{comment}"
        );
    }
}

/// Context, English text and plural. Match the first arguments of the same macros as
/// xgettext. Token trees skip comments and quoted examples, and keep nested macro calls.
type Key = (String, String, String);

fn collect(tokens: TokenStream, keys: &mut BTreeSet<Key>) {
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Group(group) => collect(group.stream(), keys),
            TokenTree::Ident(name) if matches!(tokens.peek(), Some(TokenTree::Punct(p)) if p.as_char() == '!') =>
            {
                let name = name.to_string();
                if !matches!(
                    name.as_str(),
                    "tr" | "tr_mark" | "tr_in" | "tr_mark_in" | "tr_count"
                ) {
                    continue;
                }
                tokens.next();
                let Some(TokenTree::Group(group)) = tokens.next() else {
                    panic!("missing arguments")
                };
                let mut args = group.stream().into_iter();
                let mut literal = || {
                    let token = args.next().unwrap();
                    args.next(); // comma, if any
                    syn::parse2::<syn::LitStr>(TokenStream::from(token))
                        .unwrap()
                        .value()
                };
                let first = literal();
                let key = match name.as_str() {
                    "tr_in" | "tr_mark_in" => (first, literal(), String::new()),
                    "tr_count" => (String::new(), first, literal()),
                    _ => (String::new(), first, String::new()),
                };
                keys.insert(key);
                collect(group.stream(), keys);
            }
            _ => {}
        }
    }
}

#[test]
fn nested_marks_keep_their_context() {
    let code = r#"
        glib::clone!(move || crate::tr!("Details"));
        fields!(tr_mark_in!("tag", "Label"), tr_mark_in!("widget", "Label"));
    "#;
    let mut keys = BTreeSet::new();
    collect(code.parse().unwrap(), &mut keys);
    assert_eq!(
        keys,
        BTreeSet::from([
            (String::new(), "Details".into(), String::new()),
            ("tag".into(), "Label".into(), String::new()),
            ("widget".into(), "Label".into(), String::new()),
        ])
    );
}

fn sources(dir: &Path, keys: &mut BTreeSet<Key>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.file_stem().is_some_and(|name| name == "tests") {
            continue;
        }
        if path.is_dir() {
            sources(&path, keys);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && !path.ends_with("translation/macros.rs")
        {
            let code = fs::read_to_string(path).unwrap();
            collect(code.parse().unwrap(), keys);
        }
    }
}

fn names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    parts(text, |_, name| {
        if let Some(name) = name {
            names.insert(name.to_owned());
        }
    })
    .unwrap_or_else(|| panic!("Invalid placeholder in {text:?}. Use plain `{{name}}`."));
    names
}

fn check(file: &Path) -> BTreeSet<Key> {
    let mut keys = BTreeSet::new();
    for entry in catalog::entries(&fs::read_to_string(file).unwrap()) {
        let expected = names(&entry.original);
        if !entry.plural.is_empty() {
            assert_eq!(names(&entry.plural), expected, "{entry:?}");
        }
        if !entry.fuzzy {
            for translation in entry.translated.iter().filter(|text| !text.is_empty()) {
                if expected.is_empty() {
                    assert!(
                        !translation.contains(['{', '}']),
                        "Braces in a fixed text: {entry:?}"
                    );
                }
                assert_eq!(
                    names(translation),
                    expected,
                    "{}: {entry:?}",
                    file.display()
                );
            }
        }
        let key = (entry.context, entry.original, entry.plural);
        assert!(keys.insert(key), "duplicate in {}", file.display());
    }
    keys
}

#[test]
fn every_text_and_its_placeholders_are_in_the_catalogs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut source = BTreeSet::new();
    sources(&root.join("src"), &mut source);
    let po = root.join("po");
    let template = check(&po.join("media-organizer.pot"));
    let difference: Vec<_> = source.symmetric_difference(&template).collect();
    assert!(
        difference.is_empty(),
        "Missing or obsolete texts: {difference:#?}\nRun packaging/update-translations.sh",
    );
    for file in fs::read_dir(po).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "po") {
            let entries = check(&path);
            let difference: Vec<_> = template.symmetric_difference(&entries).collect();
            assert!(
                difference.is_empty(),
                "{}: {difference:#?}\nRun packaging/update-translations.sh",
                path.display()
            );
        }
    }
}

//! Which languages a version of the app has. build.rs has this file too, so it uses nothing else.

/// The languages of a build besides American English, each with its locale, its name and whether
/// somebody has signed it off. `languages` and `drafts` are the files of that name in po/. With `1`
/// or `0`, `allowed` decides about those that nobody has signed off, and not the `version`.
pub fn offered<'a>(
    languages: &'a str,
    drafts: &str,
    version: &str,
    allowed: Option<&str>,
) -> Vec<(&'a str, &'a str, bool)> {
    let has_drafts = match allowed {
        Some("1") => true,
        Some("0") => false,
        _ => lines(drafts).any(|start| version.starts_with(start)),
    };
    let languages = lines(languages).map(|line| {
        let fields: Vec<_> = line.split('|').collect();
        let [key, name, checked_by] = fields[..] else {
            panic!("invalid language: {line}")
        };
        (key, name, !checked_by.trim().is_empty())
    });
    languages
        .filter(|(.., checked)| has_drafts || *checked)
        .collect()
}

/// The lines without the comments.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.starts_with('#'))
}

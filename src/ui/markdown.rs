//! Release notes for a label to show: the parts of Markdown that they use, as Pango markup.

use gtk::glib;

/// The marks around text, with the tag that shows it.
const MARKS: [(&str, &str); 3] = [("`", "tt"), ("**", "b"), ("_", "i")];

/// Turn text into markup. Links only keep their text, as nothing opens them.
pub(super) fn markup(text: &str) -> String {
    // Headings and paragraphs, whose lines are put together before their marks are looked for.
    let mut blocks: Vec<(bool, String)> = Vec::new();
    // Whether the next line goes on with the last block.
    let mut open = false;
    for line in text.lines() {
        let rest = line.trim();
        if rest.is_empty() {
            open = false;
        } else if let Some(title) = heading(rest) {
            blocks.push((true, title.to_owned()));
            open = false;
        } else if let Some(item) = rest.strip_prefix("- ") {
            blocks.push((false, format!("• {item}")));
            open = true;
        } else if let Some((_, block)) = blocks.last_mut().filter(|_| open) {
            block.push(' ');
            block.push_str(rest);
        } else {
            blocks.push((false, rest.to_owned()));
            open = true;
        }
    }
    let blocks = blocks.into_iter().map(|(is_heading, block)| {
        let block = inline(&block);
        if is_heading {
            format!("<b>{block}</b>")
        } else {
            block
        }
    });
    blocks.collect::<Vec<_>>().join("\n\n")
}

fn heading(line: &str) -> Option<&str> {
    let title = line.trim_start_matches('#');
    title.strip_prefix(' ').filter(|_| title != line)
}

/// The marks within a paragraph.
fn inline(text: &str) -> String {
    let mut markup = String::new();
    let mut rest = text;
    let mut before = None;
    while let Some(first) = rest.chars().next() {
        // An underscore within a word is only that.
        let starts = |mark: &str| {
            rest.starts_with(mark) && (mark != "_" || !before.is_some_and(char::is_alphanumeric))
        };
        let marked = MARKS.into_iter().find_map(|(mark, tag)| {
            let (inner, after) = rest.get(mark.len()..)?.split_once(mark)?;
            (starts(mark) && !inner.is_empty()).then_some((tag, inner, after))
        });
        if let Some((tag, inner, after)) = marked {
            let inner = if tag == "tt" {
                String::from(glib::markup_escape_text(inner))
            } else {
                inline(inner)
            };
            if tag == "tt" && inner.starts_with('.') {
                // A line would never end before a full stop, even after a space.
                markup.push('\u{200b}');
            }
            markup.extend(["<", tag, ">", &inner, "</", tag, ">"]);
            rest = after;
            before = None;
        } else if let Some((name, after)) = link(rest) {
            markup.push_str(&inline(name));
            rest = after;
            before = None;
        } else {
            let length = first.len_utf8();
            markup.push_str(&glib::markup_escape_text(&rest[..length]));
            rest = &rest[length..];
            before = Some(first);
        }
    }
    markup
}

/// The text of a link at the start, and what is after it.
fn link(text: &str) -> Option<(&str, &str)> {
    let (name, address) = text.strip_prefix('[')?.split_once("](")?;
    Some((name, address.split_once(')')?.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_notes_become_markup() {
        let notes = "This build is **new** & small.\nIt goes\non.\n\n### Added\n\n\
                     - **Rename <Files>** (F2), with\n  `a_b_c` and [an issue](https://example.com/1).\n\
                     - A name_with_marks, _once_ and 2 * 3 ** 4.\n\nEnd";
        assert_eq!(
            markup(notes),
            "This build is <b>new</b> &amp; small. It goes on.\n\n<b>Added</b>\n\n\
             • <b>Rename &lt;Files&gt;</b> (F2), with <tt>a_b_c</tt> and an issue.\n\n\
             • A name_with_marks, <i>once</i> and 2 * 3 ** 4.\n\nEnd"
        );
        assert_eq!(
            markup("Files ending in `.avi`, `.mkv`"),
            "Files ending in \u{200b}<tt>.avi</tt>, \u{200b}<tt>.mkv</tt>"
        );
        assert_eq!(markup(""), "");
        assert_eq!(markup("[not a link] `open"), "[not a link] `open");
        let html = "<b>Not</b> & <i>markup\n\n# <u>Here</a>\n\n**`<`**";
        let expected = "&lt;b&gt;Not&lt;/b&gt; &amp; &lt;i&gt;markup\n\n\
                        <b>&lt;u&gt;Here&lt;/a&gt;</b>\n\n<b><tt>&lt;</tt></b>";
        assert_eq!(markup(html), expected);
        gtk::pango::parse_markup(expected, '\0').unwrap();
    }

    #[test]
    fn the_changelog_is_valid_markup() {
        let changelog = include_str!("../../CHANGELOG.md");
        gtk::pango::parse_markup(&markup(changelog), '\0').unwrap();
    }
}

# Contributing

The app is in beta. The [guide](https://viell-dev.github.io/slop-media-organizer/) says what it
does, and the [open issues](https://github.com/viell-dev/slop-media-organizer/issues) what is
planned. Discuss other features and major dependencies in an issue before implementing them.

[How the app is built](./docs/architecture.md) says what is where in the code, and what must never
happen to a user's file. [Building and checking](./docs/building.md) has what you need to build the
app on Linux and on Windows. Translators start with [Translating the app](./docs/translating.md).

Use a task branch from `main` and submit a pull request. Run
[the checks](./docs/building.md#the-checks) first; CI must pass before merge. Review the whole
diff for correctness, idiomatic Rust, privacy, and agreement with documentation.
The author reviews every change after verification. Request an independent
review when complexity or sensitivity warrants it.

Follow [RELEASING.md](./RELEASING.md) to prepare and publish a prerelease.

Keep `Cargo.lock` tracked. Use the pinned toolchain and stable rustfmt options.
The root package contains the application. The workspace also checks the
modified [Lofty crates](./crates/README.md), which use their upstream lints and
stable formatting settings. Define application lints in `Cargo.toml`. Prefer
narrowly scoped `#[expect(..., reason = "...")]` over blanket lint suppression.
Unsafe code is denied by default and any exception needs a specific safety
justification and review.

What differs between Linux and Windows is in small modules with the same functions, such
as `src/stat/unix.rs` and `src/stat/windows.rs`, and not in conditions throughout the code.
Where one way works on both systems, there is only that way. If you can only try a change
on one system, say so in the pull request. CI runs the tests on both, including those of
the window.

GTK's inspector shows and changes the widgets of a window. Its keys are turned off, because one of
them is close to **Fill Down**. Start the app with `GTK_DEBUG=interactive` to open it.

The original texts in the app and its documentation are in American English and use these words.

- **Media Organizer** is the app, and `media-organizer` its program. `slop-media-organizer` is only
  the repository.
- **Panel**: a part of the main window. They are **Navigation**, **Files**, **Playlist**, **Now
  Playing** and **Video**. What a dialog has several of is a list, a page or a section.
- **Tag**: a value that the library knows, such as the artist. A save writes it into the **fields**
  of a file, and a **column** shows it.
- **File**: anything in the library. **Song** is only for music, such as the songs of an album.
- **Track**: a song on an album, as in **Track gain**. A video has **audio tracks**.
- **Position bar**: the line in the player that shows how far a file is.
- **Library index**: the file on disk that holds the library.

Every issue and pull request uses one `Type:` label and at most one `Status:`
label. `Needs: Owner` and `Needs: Human` identify required action and are mutually
exclusive. The catalog is [.github/labels.json](./.github/labels.json).

Agent-authored issues, pull requests, and reviews must prominently disclose the
authoring and submitting agent, model and harness, and the owner's actual review
status. Use an `Assisted-by: <model> via <harness>` commit trailer for agent work.

Contributions are provided under `GPL-3.0-or-later`, unless explicitly stated
otherwise. Keep third-party license notices when incorporating existing work.

## The documentation site

The site is in [`docs/`](./docs), with its Node files, and is built with
[VitePress](https://vitepress.dev/). Use the version of Node that `docs/.nvmrc` names.

```sh
cd docs
npm ci
npm run dev    # shows the site while you write, and follows your changes
npm run check  # builds the site and checks its links
node check-links.mjs --external  # also asks the other sites that it links to
```

The **Docs** workflow does the same for a pull request that changes something in `docs/`. Each
release starts the **Pages** workflow, which publishes the site from the tag of the newest release
and reads the published pages back. So a page on the site describes what that release does, in the
version that `Cargo.toml` has there, and a page on `main` what the next one is going to do.
Write a link to a file of a release as
`https://github.com/viell-dev/slop-media-organizer/releases/latest/download/<file>`. The build
makes it lead to the file of the version that the site describes.
A new page also needs its line in the sidebar, in
[`docs/.vitepress/config.mts`](./docs/.vitepress/config.mts).

[`docs/tag-fields.md`](./docs/tag-fields.md) is a page of the site, and the packages have a copy of
it too. Tests in [`src/tags/tests/added.rs`](./src/tags/tests/added.rs) read the entries of its tags
and its tables and compare them with the fields that the app has, so a new tag or field needs its
place there. A failed test says what is missing. Keep the headings, as other pages link to them.

The pictures in `docs/screenshots/` show songs, a music video and a disc that nobody has made. The
part `picturing` of the window test makes them and takes the pictures, in
[`src/ui/library/tests/screenshots.rs`](./src/ui/library/tests/screenshots.rs). It runs with the
other parts, so a change that breaks it shows in CI. To take the pictures again on Linux, after a
change that shows in them, run this and look at each one:

```sh
docs/screenshots.sh
```

It needs what the window test needs, and `Xvfb`. It takes each picture twice, as `lyrics.png` in the
light look and as `lyrics-dark.png` in the dark one. A page only names the first, as in
`![…](./screenshots/lyrics.png)`, and the site shows the one that fits its own look, at half its
pixels, as the pictures have two for each one of the window. To show the other look on purpose, as
where a page explains it, name both, and give each the class of the look of the site that it is for:
`![…](./screenshots/window-dark.png){.light-only}` and `![…](./screenshots/window.png){.dark-only}`.

Give each picture an alt text that says what it shows in both looks, and keep paths and names of
people out of it.

## Marking texts for translation

Import the macros you use from `media_organizer` in the app or `crate` in the library. Write the
whole text, including its punctuation. Look it up where you display it.

```rust
use media_organizer::{tr, tr_count, tr_in, tr_mark, tr_mark_in, translation};

const SEARCH: &str = tr_mark!("Search these files");
const LABEL: &str = tr_mark_in!("tag", "Label");
let label = translation::find(SEARCH);
let tag = translation::find_in("tag", LABEL);
let title = tr!("Edit Tags");
let action = tr_in!("button", "Open");
let failure = tr!("Could not read {name}", name = path.display());
```

- A fixed text gives a `&'static str`. Use `tr_in!` when a word has more than one meaning. For
  instance, “Label” can mean a record label or the caption of a control.
- In a `const`, `static` or `const fn`, mark the English text with `tr_mark!` and call
  `translation::find` at display time. With `tr_mark_in!`, give `find_in` the same context. In a
  table built by a macro such as `standard_fields!`, mark each literal at the call site. Let the
  macro accept an expression for that field. Gettext reads the source before Rust expands macros, so
  a mark around a variable in the macro body would leave out every entry.
- With values the result is a `String`. Use plain `{name}` and pass each value once. Format a value
  such as a rounded number before passing it. Pass literal braces as a value too, for example
  `tr!("Show {example}", example = "{Title}")`. A fixed text cannot contain braces.
- Keep keys separate from labels. Do not compare translated names to decide what to do. Keep tags,
  file names, settings keys, templates, exports, the command line and technical details of errors
  independent of the language.

### Counts and notes for translators

In `tr_count!` the first argument after the two texts decides which form to use. Name it in both
texts. When a sentence has two counts, translate one counted phrase first and pass it to the other.
Put a note starting with `// Translators:` on the line directly above the English text. In a call
that spans several lines the note goes **inside** the call, or gettext can miss it.

```rust
let problems = tr_count!("{errors} error", "{errors} errors", errors);
let summary = tr_count!(
    // Translators: {problems} includes the count and noun, for example “3 errors”.
    "{files} file with {problems}",
    "{files} files with {problems}",
    files,
    problems,
);
```

### Markup and keyboard shortcuts

Pass markup as values so the translator can move a pair of tags with the words it surrounds. Escape
user text with `glib::markup_escape_text` before inserting it into markup. For example,
`tr!("Open {start}{name}{end}", start = "<b>", name, end = "</b>")` expects an escaped `name`.
Explain the pair in a translator note. Keep the placeholder names and put the opening tag before the
closing tag in every translation.

For a GTK mnemonic such as `_Language`, keep one underscore before the chosen shortcut letter. The
letter can change with the language. Check for conflicts with the other controls in the same window.
A literal underscore in a label with mnemonics is written as `__`.

### Updating and checking the catalogs

After changing texts, run `packaging/update-translations.sh` with GNU gettext 0.24 or newer and
commit the changes under `po/`. When pull requests conflict there, keep the translations from both
sides, resolve the source changes and run the script again. Check the notes in the template. A close
match to changed English text can keep the old translation marked `fuzzy`. The app uses English
until a translator checks the new wording and removes that flag.

Building and testing do not need gettext. The tests compare the source and the catalogs and check
the placeholders in each translation. Run `cargo test --doc -p media-organizer --locked` for the
macro examples, including the ones that must fail to compile. The last part of the GTK test,
`translating`, opens the main window with longer texts in brackets. Use `ui::testing::unmarked` on a
dialog in that test to find labels, tips and placeholders without brackets. Remove a panel’s texts
from the list of exceptions as you mark them.

[Translating the app](./docs/translating.md) says how a language starts, how a draft is tried in the
app, and when a release has it. The two forms for one and many work for English and Swedish. A
language with other rules needs a change to the code in `src/translation` first. A new language also
needs a `Comment` in the desktop entry and the texts of the Windows setup, which are in
`packaging/windows_setup.iss`. The `Comment` has a `#` in front of it until the sign-off, as desktops
would show it at once. A test fails if the entry and [po/languages](./po/languages) do not match.
The setup leaves its texts out until then by itself. [po/drafts](./po/drafts) names the versions
that offer languages without a sign-off. `build.rs` and `packaging/gtk_translations.py` both follow
it, so change them together.

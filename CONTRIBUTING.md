# Contributing

The app is in beta. [README.md](./README.md) says what it does, and the
[open issues](https://github.com/viell-dev/slop-media-organizer/issues) what is planned.
Discuss other features and major dependencies in an issue before implementing them.

Use a task branch from `main` and submit a pull request. Run every check listed in
[README.md](./README.md#development); CI must pass before merge. Review the whole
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

The **Docs** workflow does the same for a pull request that changes something in `docs/`. The
**Pages** workflow publishes the site from the tag of the newest release, and reads the published
pages back. So a page describes what that release does, in the version that `Cargo.toml` has there.
Write a link to a file of a release as
`https://github.com/viell-dev/slop-media-organizer/releases/latest/download/<file>`. The build
makes it lead to the file of the version that the site describes.
[`docs/tag-fields.md`](./docs/tag-fields.md) is not a page of the site yet. A new page also needs
its line in the sidebar, in [`docs/.vitepress/config.mts`](./docs/.vitepress/config.mts).

The pictures in `docs/screenshots/` show songs, a music video and a disc that nobody has made. The
part `picturing` of the window test makes them and takes the pictures, in
[`src/ui/library/tests/screenshots.rs`](./src/ui/library/tests/screenshots.rs). It runs with the
other parts, so a change that breaks it shows in CI. To take the pictures again on Linux, after a
change that shows in them, run this and look at each one:

```sh
docs/screenshots.sh
```

It needs what the window test needs, and `Xvfb`. Give each picture an alt text that says what it
shows, and keep paths and names of people out of it. The pictures have two pixels for each one of
the window. One that is narrower than the text of a page gets its own width, which is half its
pixels, as in `![…](./screenshots/lyrics.png){width=326}`.

## Marking texts for translation

Import the macros you use from `media_organizer` in the app or `crate` in the library. Write their
names without a path at the call site so that gettext finds them.

```rust
use media_organizer::{tr, tr_count, tr_in, tr_mark, translation};

const SEARCH: &str = tr_mark!("Search these files");
let label = translation::find(SEARCH);
let title = tr!("Edit Tags");
let action = tr_in!("button", "Open");
let failure = tr!("Could not read {name}", name = path.display());
let summary = tr_count!("{n} file in {folder}", "{n} files in {folder}", n, folder);
```

- A literal gives a `&'static str`. Look it up where it is displayed. Use `tr_in!` for a word with
  more than one meaning. A comment beginning with `// Translators:` just above a call goes into
  the catalog.
- Give a whole sentence, including its punctuation. Name each placeholder and pass each value
  once. With values the result is a `String`. Use plain `{name}` and do any formatting of the
  value, such as rounding, before passing it. In `tr_count!` the first argument after the two
  texts is the number that decides which form to use. Name it in both texts.
- Keep keys separate from labels. Do not compare translated names to decide what to do. Keep
  tags, file names, settings keys, templates, exports, the command line and technical details
  of errors independent of the language.

After changing texts, run `packaging/update-translations.sh` with GNU gettext 0.24 or newer and
commit the changes under `po/`. Building and testing do not need gettext. The tests compare the
source and the catalogs and check the names in each translation. The last part of the GTK test,
`translating`, opens the main window with longer texts in brackets to find missing marks.

Each row in [po/languages](./po/languages) has the locale, the name in that language and the
maintainer who signed off on it. Leave the last field empty until then. To try drafts, set
`ALLOW_UNCHECKED_LANGUAGES=1` when building, then choose a language in **Settings → Appearance**
and restart. The two forms for one and many work for English and Swedish. Check the rules before
adding another language.

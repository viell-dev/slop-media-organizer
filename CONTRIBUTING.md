# Contributing

The app is in alpha. [README.md](./README.md) says what it does, and the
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

Texts in the app and its documentation are in American English and use these words:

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

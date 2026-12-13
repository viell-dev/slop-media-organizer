# Media Organizer

Media Organizer is planned as a music-first library manager and tag editor for the
Linux desktop that also plays music and video. Organizing and tagging files is its
main purpose; playback is secondary.

The project is unreleased and in early development. The first milestone is a
spreadsheet-style tag editor for audio files, without playback, tracked in
[#2](https://github.com/viell-dev/slop-media-organizer/issues/2). The binary lists
the audio files of a folder with their tags and file properties. Edits are not saved
to the files yet.

Agents write and maintain this project. No person reviews the code.

## Development

Install [Rust through rustup](https://rustup.rs/) and your platform's native linker
and build tools. The repository pins Rust 1.100.1 with Clippy, rust-analyzer, and
rustfmt in `rust-toolchain.toml`; rustup installs them when you run Cargo here.
The crate uses edition 2024. Install `pkg-config` and GTK 4.12 or newer, including
the development headers (`libgtk-4-dev` on Ubuntu). `Cargo.lock` is committed for
reproducible application builds.

```sh
git clone https://github.com/viell-dev/slop-media-organizer.git
cd slop-media-organizer
cargo run --locked
```

Choose **Open Folder…** (Ctrl+O), or pass a folder as in
`cargo run --locked -- ~/Music`, to list the audio files it contains: files ending
in `.aif`, `.aifc`, `.aiff`, `.ape`, `.flac`, `.m4a`, `.mp3`, `.oga`, `.ogg`,
`.opus`, `.wav`, or `.wv`. **Include Subfolders**, on by default, lists the files in
subfolders too. Names starting with a dot are skipped, and links to folders are not
followed. Rows appear at once in natural path order, and their tags and file
properties fill in as background threads read the files. The status line shows
progress and how many files or folders could not be read, and the **Status** column
says why a file failed. Tag cells become editable once their file has loaded. File
names, folders, and file properties are read-only, and so are tag values containing
NUL characters, which are shown as `␀`. Opening another folder asks before
discarding unsaved edits. The grid shows at most 1,000,000 files.

Set `GRID_ROWS` to an integer from 0 to 1,000,000 to show that many synthetic rows
with 15 columns instead of a folder.

Use the arrows, Tab, Shift+Tab, Home, End, Page Up and Page Down to move between
cells. Ctrl+arrow jumps to the data edge in that direction. Ctrl+Home and
Ctrl+End jump to the first and last cell. Hold Shift with arrows, Home, End,
Page Up, Page Down, or a click to extend the active range. Ctrl+click keeps
that range and starts another at the clicked cell or heading. Click a row
number or a column heading to select it. Shift+Space expands the active
range to whole rows and Ctrl+Space expands it to whole columns. Ctrl+Tab and
Ctrl+Shift+Tab move focus out of the grid.

Press F2 or Enter, or double-click a cell, to edit it. Enter commits the edit,
Escape cancels it, and Tab or Shift+Tab commits and moves to the next or previous
cell. Clicking elsewhere or moving focus out of the editor also commits. Ctrl+D or
**Fill Down** copies the top row of the active range into the rows below it,
skipping read-only cells and any column whose top cell is read-only. Drag the right
edge of a column heading to resize it. Scroll with the mouse wheel, touchpad,
touchscreen, or scrollbars. The headings and row numbers stay fixed. The buttons
move the current column left or right and sort by its displayed text. Sorting
compares numbers by value and ignores case, so `9` sorts before `10`. Press
**Sort Column** again to reverse the order. Rows stay in place when an edit changes
the sorted column, and its heading shows a hollow arrow until **Sort Column** sorts
again in the same direction. The grid exposes a named table region and a native
editor to assistive technology. Cell contents and selection are drawn and have no
corresponding accessible objects.

The **Edit** menu groups bulk operations. **Fill with Value** sets selected editable
cells to one value. Leave it empty to clear them. **Auto-number** numbers selected
editable cells in the current column from the start value in display order. Set a
minimum digit count to add leading zeros. **Find and Replace** (Ctrl+H) works on the
selection or the entire grid. Enable regular expressions to use captures such as `$1`
or `${name}` in the replacement. The menu also offers upper, lower, title, and sentence
case for selected cells.

Ctrl+C copies the active range as spreadsheet-compatible tab-separated text. Ctrl+V
pastes a block from the current cell, clipping it at the grid edges. A single value
fills all selected ranges. Bulk operations skip read-only cells and report the number
of cells changed. Ctrl+Z undoes one pending edit command, including a whole bulk
operation. Ctrl+Shift+Z or Ctrl+Y redoes it.

Use **Tag Form** (Ctrl+Shift+E) to show or hide the panel beside the grid. The form
includes every row touched by any selection range. It shows shared tag values and
marks differing values as **Multiple values**. Use Ctrl+Tab to leave the grid and
Tab to reach the fields. Enter or moving focus away applies a changed field to all
selected files that accept it. Grid commands and the check for unsaved edits also
commit pending form text. Escape restores the field before it is applied. Clear a
shared value by deleting its text and committing. A mixed field keeps each file’s
value when its text returns to empty. To clear a mixed field, press Delete or
Backspace while it is empty to remove the placeholder, then commit. Close the form
with Ctrl+Shift+E to return focus to the grid, where Ctrl+Z undoes a form edit.

Run the same checks as CI:

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-targets --all-features --locked
cargo doc --no-deps --all-features --locked
```

Run the GTK smoke test with Xvfb (requires `xvfb` and `xauth` on Ubuntu) or
on a GTK display using the same Cargo command without `xvfb-run -a`:

```sh
GTK_A11Y=test G_DEBUG=fatal-criticals xvfb-run -a cargo test --locked \
  --bin slop-media-organizer gtk_smoke -- --ignored
```

CI checks the application on Linux, the only target platform for now, with Rust and
Rustdoc warnings treated as errors. Clippy's default and pedantic lint groups are
enabled. The nursery and restriction groups are disabled.

There are no releases or installable player packages. This README describes the
unreleased default branch. To update a checkout, use `git pull --rebase` and rerun
the checks. Remove the clone to remove the application. It creates no settings or
user data. A documentation site and release procedures are deferred until distribution
requires them.

## Contributing and reporting problems

Read [CONTRIBUTING.md](./CONTRIBUTING.md) for verification and contribution rules.
Report build problems through [GitHub issues](https://github.com/viell-dev/slop-media-organizer/issues),
including the revision, operating system, `rustc --version`, command, and output.
Use the [security policy](./SECURITY.md) for security-sensitive reports.

## License

Licensed under the [GNU General Public License](./LICENSE), version 3 or (at your
option) any later version (`GPL-3.0-or-later`).

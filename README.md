# Media Organizer

Media Organizer is planned as a music-first library manager and tag editor for the
Linux desktop that also plays music and video. Organizing and tagging files is its
main purpose; playback is secondary.

The project is in early development. The first milestone is a
spreadsheet-style tag editor for audio files, without playback, tracked in
[#2](https://github.com/viell-dev/slop-media-organizer/issues/2). Its browsing,
editing, saving and file name features are in place, and `0.1.0-alpha.1` is the
first [test build](#installing-a-test-build). No stable release exists yet. This
README describes the `main` branch; each build installs the README for its version
in `~/.local/share/doc/slop-media-organizer`.

Agents write and maintain this project. No person reviews the code.

## Development

Install [Rust through rustup](https://rustup.rs/) and your platform's native linker
and build tools. The repository pins Rust 1.100.1 with Clippy, rust-analyzer, and
rustfmt in `rust-toolchain.toml`; rustup installs them when you run Cargo here. The
crate uses edition 2024. Install `pkg-config` and GTK 4.14 or newer, including the
development headers (`libgtk-4-dev` on Ubuntu). `Cargo.lock` is committed for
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
says why a file failed. Tag cells and UTF-8 file names become editable once their
file has loaded. Folders and file properties are read-only, and so are tag values
containing NUL characters, which are shown as `␀`. Opening another folder asks
before discarding unsaved edits. The grid shows at most 1,000,000 files.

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
again in the same direction.

Use **Columns** to show or hide fields. At least one column stays visible. Showing a
field restores its slot in the column order. Changing visibility starts a new
selection at the cursor or the nearest visible column. Grid navigation, bulk edits,
copy and paste use visible columns. Hidden fields keep their pending edits and are
included in **Save**. **Reset Columns** restores the default visibility, order and
widths. The folder grid remembers one layout across folders and sessions.

The grid follows the GTK font and theme, including high contrast and the theme's
selection or accent colors. Row height adjusts to the font. Use the arrow keys to
move between cells and F2 to open a native text entry. The grid exposes the visible
rows and keeps the cursor row available when it scrolls out of view. GTK 4.24's
AT-SPI backend lacks table navigation commands. Cell names and announcements give
the column, row and value. Announcements also report selection changes.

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
lists every tag field regardless of grid visibility and includes every row touched
by any selection range. It shows shared tag values and marks differing values as
**Multiple values**. Use Ctrl+Tab to leave the grid and Tab to reach the fields.
Enter or moving focus away applies a changed field to all selected files that accept
it. Grid commands and the check for unsaved edits also commit pending form text.
Escape restores the field before it is applied. Clear a shared value by deleting its
text and committing. A mixed field keeps each file’s value when its text returns to
empty. To clear a mixed field, press Delete or Backspace while it is empty to remove
the placeholder, then commit. Close the form with Ctrl+Shift+E to return focus to
the grid, where Ctrl+Z undoes a form edit.

### Converting tags and file names

Select cells in the rows to change and use the **Edit** menu. Both commands read
current grid values, including pending edits. Check the preview in the grid, use
Ctrl+Z to undo the whole conversion or choose **Save** to write it. The status line
counts changed cells and skipped rows. **Status** explains each skip until you edit
that row, undo or redo a change to it, or run another conversion.

- **Tags from File Name…** matches the entire name without its extension. For
  example, `%track% - %artist% - %title%` reads `01 - A - B - C.flac` as track `1`,
  artist `A` and title `B - C`. Each field matches the shortest nonempty text that
  lets the rest match. Use each field once. Literal text is case sensitive. Track
  and disc numbers and totals lose leading zeros when all digits. Unmatched rows and
  read-only cells stay unchanged.
- **File Name from Tags…** builds the name without its extension. For example,
  `%track:2% - %title%` gives `01 - B - C.flac`. On track and disc numbers and
  totals, a width from 1 to 20 pads digits with zeros. Missing fields contribute
  empty text. If every placeholder is empty, the command skips the file even when
  the template contains literal text. Multiple values use the grid separator `; `.

Use `%%` for a percent sign and include at least one of `%title%`, `%artist%`,
`%album%`, `%albumartist%`, `%track%`, `%tracktotal%`, `%disc%`, `%disctotal%`,
`%date%`, `%genre%`, `%composer%`, `%comment%`, `%titlesort%`, `%artistsort%`,
`%albumsort%`, `%albumartistsort%` or `%composersort%`.

**File name** includes the extension. Case conversion and **Find and Replace** act
only on the part before the extension. Templates append the original extension. Keep
it exactly as shown when typing, pasting or filling names. Names must fit 255 UTF-8
bytes including the extension. Empty stems and names starting with a dot are refused
because the folder scan skips hidden files. Templates replace each control
character, each of `/ \ : * ? " < > |` and each trailing space or dot before the
extension with `_`. Typed names with these characters are refused. Bulk edits skip
invalid names and report the count. Files stay in their current folder.

### Saving edits

Once the folder has loaded, choose **Save** (Ctrl+S) to commit the open cell and tag
form and write all pending edits. An empty cell clears the field. For fields that
accept multiple values, a semicolon followed by one space separates values. `A; B`
writes two values and `A;B` writes one. There is no escape for a literal separator
in these fields. A trailing separator creates an empty value and fails validation.
Other whitespace stays intact.

Single-value fields keep the text together. For example, `A; B` is one value in
ID3v2.3 text fields, ID3 comments, RIFF INFO and AIFF titles and artists. M4A stores
track and disc numbers and totals as integers from 1 to 65535. Omit signs and
leading zeros. Use a minimum digit count of one when auto-numbering these fields.

Editing and folder changes pause during a save. Wait for the batch to finish before
closing the window. Follow progress on the status line and check **Status** for each
result. A failed tag write leaves the file and pending edits unchanged and prevents
renaming. If only the rename fails, the summary counts a partial save. Written tags
stay saved and the rename stays pending. Correct the problem and save again. Written
edits leave the Ctrl+Z history.

Save and Undo Save never overwrite another file during a rename. Both refuse linked
files and require filesystem support for atomic no-replace renames. Duplicate
destinations, chains and swaps block all involved renames, comparing lowercased
names within each folder. If the new spelling already refers to the same file on
case-insensitive storage, the editor uses a temporary name in the same folder. If
interrupted, check for a file starting with `rename-` and the original extension.

**Undo Save** restores previous names and field values from the last batch with
successful changes in this session. A save can repair a value the writer cannot put
back. **Status** identifies those files and the status line counts them. Their
renames can still be undone. Undo restores listed files first. Reopen the folder for
missing files and retry **Undo Save** for outstanding failures. Later pending edits
stay visible over restored values. Closing asks before discarding unsaved edits and
ends the session’s undo history.

A rename alone can succeed on a read-only file if the folder allows it. Writing tags
needs space for a temporary copy beside the original. The editor checks the selected
tag’s fields on the copy, then replaces the target, following symbolic links. Edit
only one row per target and reopen to refresh aliases. Tag writes refuse read-only
files, hard links, special mode bits and replacements that would change owner or
group. The editor preserves Unix permission bits, POSIX access control lists and
`user.*` extended attributes. It does not copy NFSv4 or SMB access control lists or
other extended attributes.

Atomic replacement has been verified on local filesystems only. Network shares are
unverified. Avoid concurrent writers. File identity checks require stable inode
numbers. On vfat, exFAT, CIFS mounted with `noserverino` and some FUSE filesystems,
the editor may report “File replaced” even when the file has not changed.

Only the selected tag is edited. Secondary tags such as ID3v1 can still show old
values. The ID3v2.3 writer refuses tags containing any of 14 ID3v2.4-only frame
types it would discard, including sort frames. **Status** lists the affected frame
IDs.

Before rewriting ID3 tags, the editor warns that malformed or duplicate frames can
disappear and date normalization can lose precision. For example, `2004-6-5` reads
as `2004-06`. Verification covers the fields the parser reads and blocks further
loss on write. For ID3v2.3, use a year or a full date, or clear the date. Undo
cannot recover skipped frames or the original encoding.

### Verification

Install `acl` for `setfacl` and use storage with POSIX ACL and user attribute
support. Run the same checks as CI:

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

To update a source checkout, use `git pull --rebase` and rerun the checks.
Remove the clone to remove a source checkout.

## Installing a test build

Test builds for x86-64 Linux use prerelease versions such as `0.1.0-alpha.1`. Stable
versions omit the suffix. You need GTK 4.14 or newer and glibc 2.39 or newer (Ubuntu
24.04's version). Ubuntu 24.04 and Fedora 43 meet those requirements with their GTK
4 runtime installed.

Download the tarball and matching `.sha256` file from the [Releases
page](https://github.com/viell-dev/slop-media-organizer/releases). In your download
directory, substitute the version you downloaded and run:

```sh
version=0.1.0-alpha.1
archive="slop-media-organizer-$version-x86_64-linux.tar.gz"
sha256sum --check "$archive.sha256" &&
  mkdir -p "$HOME/.local" &&
  tar -xzf "$archive" -C "$HOME/.local"
```

Open **Media Organizer** from your application menu or run
`~/.local/bin/slop-media-organizer`. The menu entry uses `slop-media-organizer` from
your desktop session's `PATH`, which must include `~/.local/bin`.

To update, verify and extract the newer build over the existing installation. To go
back, verify and extract the older build into the same directory. Both operations
keep the column layout in `$XDG_CONFIG_HOME/slop-media-organizer/columns.ini`
(`~/.config/slop-media-organizer/columns.ini` by default) and leave audio files in
their original folders.

To remove the build, delete these installed files and its documentation directory:

```sh
rm -f ~/.local/bin/slop-media-organizer \
  ~/.local/share/applications/io.github.viell_dev.SlopMediaOrganizer.desktop
rm -r ~/.local/share/doc/slop-media-organizer
```

## Contributing and reporting problems

Read [CONTRIBUTING.md](./CONTRIBUTING.md) for verification and contribution rules.
Report build problems through [GitHub issues](https://github.com/viell-dev/slop-media-organizer/issues),
including the revision, operating system, `rustc --version`, command, and output.
Use the [security policy](./SECURITY.md) for security-sensitive reports.

## License

Licensed under the [GNU General Public License](./LICENSE), version 3 or (at your
option) any later version (`GPL-3.0-or-later`).

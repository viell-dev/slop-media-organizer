# Media Organizer

Media Organizer is planned as a music-first library manager and tag editor for the
Linux desktop that also plays music and video. Organizing and tagging files is its
main purpose; playback is secondary.

The project is unreleased and in early development. The first milestone is a
spreadsheet-style tag editor for audio files, without playback, tracked in
[#2](https://github.com/viell-dev/slop-media-organizer/issues/2). The binary opens
the grid prototype with synthetic data.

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

The prototype starts with 50,000 synthetic rows and 15 columns. Set `GRID_ROWS` to
an integer from 0 to 1,000,000 to change the row count.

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
**Fill Down** copies the top row of the active range into the rows below it. Drag
the right edge of a column heading to resize it. The buttons move the current column
left or right and sort by its displayed text. Sorting compares numbers by value and
ignores case, so `9` sorts before `10`. Press **Sort Column** again to reverse the
order. Rows stay in place when an edit changes the sorted column, and its heading
shows a hollow arrow until **Sort Column** sorts again in the same direction. The
grid exposes a named table region and a native editor to assistive technology. Cell
contents and selection are drawn and have no corresponding accessible objects.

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

To compare the custom grid and `GtkColumnView`, run both benchmarks on the same
display. Each scrolls a fixed-size window for 180 frame-clock ticks and reports
frame intervals, process memory, and the number of cells painted or label
widgets retained.

```sh
cargo run --release --locked -- --benchmark snapshot
cargo run --release --locked -- --benchmark column-view
```

CI checks the prototype on Linux, the only target platform for now, with Rust and
Rustdoc warnings treated as errors. Clippy's default and pedantic lint groups are
enabled. The nursery and restriction groups are disabled.

There are no releases or installable player packages. This README describes the
unreleased default branch. To update a checkout, use `git pull --rebase` and rerun
the checks. Remove the clone to remove the prototype. It creates no settings or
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

# Media Player

Media Player is planned as a music-first library manager and tag editor for the Linux
desktop that also plays music and video. Organizing and tagging files is its main
purpose; playback is secondary.

The project is unreleased and in early development: the binary is still a scaffold that
prints `Hello, world!` and exits. The first milestone is a spreadsheet-style tag editor
for audio files, without playback, tracked in
[#2](https://github.com/viell-dev/slop-media-player/issues/2). Nothing in this
description is implemented yet.

Agents write and maintain this project. No person reviews the code.

## Development

Install [Rust through rustup](https://rustup.rs/) and your platform's native linker
and build tools. The repository pins Rust 1.100.1 with Clippy, rust-analyzer, and
rustfmt in `rust-toolchain.toml`; rustup installs them when you run Cargo here.
The crate uses edition 2024. `Cargo.lock` is committed for reproducible application
builds. There are no third-party crate dependencies.

```sh
git clone https://github.com/viell-dev/slop-media-player.git
cd slop-media-player
cargo run --locked
```

Run the same checks as CI:

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-targets --all-features --locked
cargo doc --no-deps --all-features --locked
```

CI checks the scaffold on Linux, the only target platform for now, with Rust and
Rustdoc warnings treated as errors. These checks establish build compatibility for the
starter binary, not media playback support. Clippy's default and pedantic lint groups
are enabled; experimental nursery and blanket restriction groups are not enabled.

There are no releases or installable player packages. This README describes the
unreleased default branch. To update a checkout, use `git pull --rebase` and rerun
the checks. Remove the clone to remove the scaffold; it creates no settings or user
data. A documentation site and release procedures are deferred until distribution
requires them.

## Contributing and reporting problems

Read [CONTRIBUTING.md](./CONTRIBUTING.md) for verification and contribution rules.
Report build problems through [GitHub issues](https://github.com/viell-dev/slop-media-player/issues),
including the revision, operating system, `rustc --version`, command, and output.
Use the [security policy](./SECURITY.md) for security-sensitive reports.

## License

Licensed under the [GNU General Public License](./LICENSE), version 3 or (at your
option) any later version (`GPL-3.0-or-later`).

---
description: What you need to build Media Organizer from its source on Linux and on Windows, and the checks and tests that a change has to pass.
---

# Building and checking

This page is for building the app from its source, and for checking a change before you send it
in. If you only want to use the app, [install it](./install.md) instead.

The app is written in [Rust](https://www.rust-lang.org/). Its window is made with GTK 4, and it
plays with the library of the [mpv](https://mpv.io/) player.

## On Linux

Install these first:

- [Rust through rustup](https://rustup.rs/), with the linker and the build tools of your system.
- `pkg-config`.
- GTK 4.14 or later, and the library of mpv, version 0.37 or later, both with their development
  files. On Ubuntu, those are the packages `libgtk-4-dev` and `libmpv-dev`.

Then get the source, and build and start the app:

```sh
git clone https://github.com/viell-dev/slop-media-organizer.git
cd slop-media-organizer
cargo run --locked
```

The file `rust-toolchain.toml` names the version of Rust that the app is built with, together
with Clippy and rustfmt. rustup installs them by itself when you run Cargo in the folder.
`--locked` makes Cargo use the versions of the libraries that `Cargo.lock` names.

The first build takes a while. It also builds SQLite, which holds the library index, and the
libraries that read and write tags, which are in [`crates/`][crates] of the repository.

A build of your own uses the same library index and the same settings as an installed copy:

- Close the installed app first. While it runs, a second start only brings its window to the
  front.
- A build of newer source can upgrade the library index, and the installed version cannot open
  it then. So [copy the index](./app-files.md#back-up-move-start-anew) before the first start.

## On Windows

GTK, mpv and the linker come from [MSYS2](https://www.msys2.org/). Install it, and then these
packages in its shell:

```sh
pacman -S --needed mingw-w64-clang-x86_64-{clang,lld,llvm-tools,librsvg,pkgconf,gtk4,mpv}
```

Rust needs the toolchain that links programs in the same way as the CLANG64 environment of
MSYS2. Do the rest in PowerShell, and not in the shell of MSYS2. That shell gives programs rights
that an app does not have otherwise, so a test could pass there and fail for a user.

```powershell
git clone https://github.com/viell-dev/slop-media-organizer.git
cd slop-media-organizer
$env:PATH = "C:\msys64\clang64\bin;$env:PATH"
$version = (Select-String '^channel = "(.*)"$' rust-toolchain.toml).Matches[0].Groups[1].Value
$env:RUSTUP_TOOLCHAIN = "$version-x86_64-pc-windows-gnullvm"
rustup toolchain install $env:RUSTUP_TOOLCHAIN --component clippy,rustfmt --force-non-host
cargo run --locked
```

The two lines with `$env:` hold for the PowerShell window that you typed them in. Type them again
in a new one.

## The checks

A change has to pass these five commands, which are the same that run for every pull request:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --all-features --locked
cargo test --doc -p media-organizer --locked
cargo doc --workspace --no-deps --all-features --locked
```

| Command            | What it checks                                                              |
| ------------------ | --------------------------------------------------------------------------- |
| `cargo fmt`        | That the code is formatted as rustfmt formats it.                           |
| `cargo clippy`     | The lints of Clippy, with its pedantic group. A warning counts as an error. |
| `cargo test`       | The tests, which need no display.                                           |
| `cargo test --doc` | The examples in the documentation of the code.                              |
| `cargo doc`        | That the documentation of the code can be built.                            |

The tests make their own files in temporary folders, and play them without a sound. They need a
few things beyond the build:

- **FFmpeg**, with its programs `ffmpeg` and `ffprobe`. The tests of the tag library let it read
  the files that they wrote, as a second opinion. On Windows, the package is
  `mingw-w64-clang-x86_64-ffmpeg`.
- **`opusinfo`**, from the package `opus-tools`, checks Opus files in the same way where it is
  installed. On Windows, the package is `mingw-w64-clang-x86_64-opus-tools`.
- **On Linux**, the program `setfacl` from the package `acl`, and a drive for the temporary
  folder that can store access lists and user attributes. Most file systems of Linux can.
- **On Windows**, the Developer Mode turned on in the settings of Windows, as some tests make
  symbolic links.

If you changed something in `packaging/`, also run its tests:

```sh
python3 -B packaging/test_release_version.py
python3 -B packaging/test_third_party_licenses.py
python3 -B packaging/test_package_windows.py
```

## The test of the window

One more test opens the windows of the app and uses them as a user would: it presses keys,
clicks, drags, and looks at what the windows show then. It needs a display, so `cargo test`
leaves it out, and it takes several minutes.

On Linux, run it on a display that nobody sees. That needs the packages `xvfb`, `xauth` and
`dbus-daemon` on Ubuntu:

```sh
GTK_A11Y=test G_DEBUG=fatal-criticals dbus-run-session -- xvfb-run -a \
  cargo test --locked --bin media-organizer gtk_smoke -- --ignored
```

- `xvfb-run -a` starts the hidden display. Without it, the windows open on your own screen, one
  after the other. Leave the computer alone then until the test has ended.
- `dbus-run-session` gives the test a session bus of its own, so that your media keys and the
  player controls of your desktop do not see it.
- `G_DEBUG=fatal-criticals` makes the test fail at the first error that GTK reports.
- `GTK_A11Y=test` lets the test read the windows as a screen reader would, without one.

On Windows, it needs a session with a screen that is not too small, such as one with
1920 × 1080 pixels:

```powershell
$env:G_DEBUG = "fatal-criticals"
cargo test --locked --bin media-organizer gtk_smoke -- --ignored
```

The test has parts, such as `library`, `playing` and `renaming`. The function `gtk_smoke` in
[`src/ui/canvas/imp/tests.rs`][smoke] lists them. To run one part alone, name it in the variable
`GTK_SMOKE_PART`:

```sh
GTK_SMOKE_PART=renaming GTK_A11Y=test G_DEBUG=fatal-criticals dbus-run-session -- xvfb-run -a \
  cargo test --locked --bin media-organizer gtk_smoke -- --ignored
```

## Damaged files

The tests have the files that once broke the app. Another program looks for new ones, and is part of
[preparing a release][releasing]. It needs FFmpeg, as the tests do. Its first argument is how many
minutes it takes:

```sh
cargo run --release --locked --example damaged_files -- 60
```

It starts from the files of the tests, also with more tags, chapters and pictures in them. In most
of its copies, it changes a few places at random: bytes, sizes, or parts that are missing, there
twice or from another file. Some stay as they are. Then the app reads the file, saves a shorter or a
longer title in it and reads it again. The app can refuse a file or a save, but these are mistakes:

- The app crashes, or takes more than 20 seconds or 1 GB of memory for one file.
- A save changes the sound.
- The tags are not those that the app had planned, or a value of another program is gone and the app
  did not say so.
- A save that fails changes the file.

Each mistake ends only one of up to four processes, and the others go on. At the end, the program
says where it left these files and how to try one of them again. Their names start with their
numbers, and `saved` stands in the name of what the save made of one. If the app is wrong, correct
it, and add a test with the smallest file that shows it.

The second argument is the seed, which is the version of the app without it. With the same seed, you
get the same files, as long as the files of the tests and your version of FFmpeg are the same. As
that differs between computers, the program does not run for pull requests. On Windows, it does not
limit the memory.

## What runs for a pull request

GitHub runs the checks and the test of the window for every pull request, on Linux and on
Windows:

- On Ubuntu 24.04, which has the oldest GTK that the app supports, and on the newest Ubuntu
  that GitHub has.
- On Windows, where it also makes the package and the installer, installs, updates and removes
  the app, and runs the test of the window with only the libraries of the package.
- In the container that the AppImage is built in. It runs the tests with the libraries that go
  into the AppImage, builds it, and starts it on several distributions. CI also builds the `.deb`
  and `.rpm` and tries installing, updating and removing them.

Warnings of Rust and of its documentation count as errors there. If you can only try a change on
one of the two systems, say so in the pull request.

A change to a page of this guide has its own check, which builds the site and follows its links.
[CONTRIBUTING.md][contributing] has the commands for it.

## If the build fails

Look at the [issues](https://github.com/viell-dev/slop-media-organizer/issues) first. If nobody
has reported it, open one with the commit that you built, your system and its version, what
`rustc --version` prints, the command, and what it printed.

## Update or remove the source

`git pull --rebase` gets the newest source. Run the checks again after it. To remove everything,
delete the folder. The library index and the settings are not in it, and
[Remove it](./install.md#remove-it) says how to delete those.

[crates]: https://github.com/viell-dev/slop-media-organizer/blob/main/crates/README.md
[smoke]: https://github.com/viell-dev/slop-media-organizer/blob/main/src/ui/canvas/imp/tests.rs
[contributing]: https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md#the-documentation-site
[releasing]: https://github.com/viell-dev/slop-media-organizer/blob/main/RELEASING.md#try-to-break-the-app

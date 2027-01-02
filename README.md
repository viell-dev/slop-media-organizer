# Media Organizer

**Your music and the video around it, organized, tagged and played in one place.** Media Organizer
is an app for Linux and Windows that lists a collection of music and videos, plays it, edits its
tags, and names and sorts its files after them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/window-dark.png">
  <img src="./docs/screenshots/window.png" alt="The window of Media Organizer. The Navigation panel on the left lists a library with a folder for each of three artists. The list in the middle has a disc, thirteen songs and a music video, and the playlist below it the five songs of one album. The Now Playing panel on the right shows the cover, the tags and the lyrics of the song that plays, and the player is at the bottom.">
</picture>

**[The guide](https://viell-dev.github.io/slop-media-organizer/)** explains the app from the first
start to every setting, with pictures.
[What Media Organizer is](https://viell-dev.github.io/slop-media-organizer/what-it-is) and the
[quick guide](https://viell-dev.github.io/slop-media-organizer/quick-guide) are the places to
begin.

<a id="installing-a-test-build"></a>

## Download

- **Windows 10 (22H2) and 11:**
  [Media_Organizer-x86_64-setup.exe](https://github.com/viell-dev/slop-media-organizer/releases/download/0.1.0-beta.7/Media_Organizer-x86_64-setup.exe),
  an installer. Edge and Windows may warn you about it.
  [What to do then](https://viell-dev.github.io/slop-media-organizer/install#if-windows-warns-you).
- **Linux:**
  [Media_Organizer-x86_64.AppImage](https://github.com/viell-dev/slop-media-organizer/releases/download/0.1.0-beta.7/Media_Organizer-x86_64.AppImage),
  one file that runs on most desktops from 2024 or later.
  [How to start it](https://viell-dev.github.io/slop-media-organizer/install#linux).
- **Debian 13, Ubuntu 24.04 and 26.04, Fedora 44 and 45**, for everyone on the computer:
  [Media_Organizer-x86_64.deb](https://github.com/viell-dev/slop-media-organizer/releases/download/0.1.0-beta.7/Media_Organizer-x86_64.deb)
  or [Media_Organizer-x86_64.rpm](https://github.com/viell-dev/slop-media-organizer/releases/download/0.1.0-beta.7/Media_Organizer-x86_64.rpm).
  [How to install them](https://viell-dev.github.io/slop-media-organizer/packages#debian-ubuntu-and-fedora).

All are for x86-64 processors. The installer and the AppImage update themselves, and with the other
two, the app says when there is a new version. This is the test build `0.1.0-beta.7`, as no
stable version exists yet.

- [Install it on Windows or Linux](https://viell-dev.github.io/slop-media-organizer/install) has
  the steps, the updates, and how to remove the app.
- [Other packages and older versions](https://viell-dev.github.io/slop-media-organizer/packages)
  also has the `.zip` for Windows and the archive for Linux, how to check a download, and how to
  back up the library and go back to an earlier build.
- The [Releases page](https://github.com/viell-dev/slop-media-organizer/releases) has all builds.

## The project

**The app is in beta.** Everything that is planned for the first stable version, `0.1.0`, is in
it, and what follows until then are fixes and translations.
[The goal for `0.1.0`](https://github.com/viell-dev/slop-media-organizer/issues/589) says what
that version contains. A test build can have defects that its tests have not found, so keep a
backup of the files that you let it change.

**AI agents write and maintain this project. No person reviews the code.** The owner of the
repository decides what is worked on, and tries the builds.

**Music comes first, and the video around it**, such as music videos, concerts on DVD and
recorded live streams. The goal is all audio and video that makes sense in a collection.

Where to find what:

| For                                             | Look in                                                                                                             |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Using the app, as the newest build has it       | [The guide](https://viell-dev.github.io/slop-media-organizer/)                                                      |
| What has changed, also what is not released yet | [CHANGELOG.md](./CHANGELOG.md)                                                                                      |
| What is planned, and what is known to be wrong  | The [issues](https://github.com/viell-dev/slop-media-organizer/issues)                                              |
| Changing the app                                | [CONTRIBUTING.md], and [For developers](https://viell-dev.github.io/slop-media-organizer/architecture) in the guide |
| Publishing a build                              | [RELEASING.md]                                                                                                      |

The guide is in [`docs/`](https://github.com/viell-dev/slop-media-organizer/tree/main/docs) of
this repository. The website shows it as the newest build has it. The pages there on `main` also
have what is not released yet.

## Report a problem

Defects and wishes are collected as
[issues](https://github.com/viell-dev/slop-media-organizer/issues).
[Problems and reports](https://viell-dev.github.io/slop-media-organizer/reporting) in the guide
says where to look first and what a report needs. For something that could harm other users, use
the private route that the [security policy] describes, and not a public issue.

## Contribute

Read [CONTRIBUTING.md] first. It has the rules for changes, the words that the app uses, and how
texts are marked for translation. Discuss a new feature in an issue before you build it.

The guide has three pages for those who want to change something:

- [How the app is built](https://viell-dev.github.io/slop-media-organizer/architecture): the parts
  of the code, how a file gets from the drive into the list and an edit back into the file, what
  must never happen to a file, and how the app is tested.
- [Building and checking](https://viell-dev.github.io/slop-media-organizer/building): what you
  need on Linux and on Windows, and the checks that a change has to pass.
- [Translating the app](https://viell-dev.github.io/slop-media-organizer/translating): for
  translators, who do not have to be programmers.

## Build from source

Install [Rust through rustup](https://rustup.rs/), `pkg-config`, GTK 4.14 or later and the
library of the [mpv](https://mpv.io/) player, version 0.37 or later, with their development
files. On Ubuntu, those are the packages `libgtk-4-dev` and `libmpv-dev`. The repository names
the version of Rust that it needs, and rustup installs it by itself.

```sh
git clone https://github.com/viell-dev/slop-media-organizer.git
cd slop-media-organizer
cargo run --locked
```

[Building and checking](https://viell-dev.github.io/slop-media-organizer/building) has the build
on Windows, the checks and the test of the window.

## What the app does

Each of these has its pages in the guide.

### Songs and videos side by side

Keep the music video of a single in the folder of its songs: it is listed with them, has tags
like them, and plays in the same playlist. DVDs and Blu-ray discs play too, from a drive or from
a folder on your computer, with their menus.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/album-dark.png">
  <img src="./docs/screenshots/album.png" alt="The window while the album Paper Maps plays. The Playlist panel has its four songs and the music video, which is the fifth file and plays. The Video panel on the right shows its picture, and the player says &quot;5/5 · Velvet Static · Signal Fires&quot;.">
</picture>

[Playing music and the playlist](https://viell-dev.github.io/slop-media-organizer/playing) ·
[Videos and discs](https://viell-dev.github.io/slop-media-organizer/videos) ·
[Sound](https://viell-dev.github.io/slop-media-organizer/sound)

### Two ways to edit tags

A table for a whole album at once, with the commands of a spreadsheet, or a wizard that goes
through your files one by one and shows all that a file has. Tags also come from file names and
from MusicBrainz, and nothing is written before you save.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/edit-tags-dark.png">
  <img src="./docs/screenshots/edit-tags.png" alt="The tag editor with the title &quot;Edit Tags of 5 Files&quot;. The title of the fifth song now reads &quot;Paper Boats&quot;, and its cell is marked. The line at the bottom says &quot;Saving will change 1 edited file&quot;.">
</picture>

[Edit tags in the table](https://viell-dev.github.io/slop-media-organizer/edit-tags) ·
[Edit tags one file at a time](https://viell-dev.github.io/slop-media-organizer/wizard) ·
[Look up tags](https://viell-dev.github.io/slop-media-organizer/lookup) ·
[Pictures, lyrics and credits](https://viell-dev.github.io/slop-media-organizer/pictures)

### Files named after their tags

Put your own templates together from tags, texts and conditions. They name the files and sort
them into folders. You see every new name before a file moves, and you can undo the last rename.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/rename-files-dark.png">
  <img src="./docs/screenshots/rename-files.png" alt="The window Rename Files with the template Albums. The line below the template reads &quot;Moves and renames inside the library folder that each file is in.&quot; The tree shows the folder &quot;Northern Quay&quot;, in it the folder &quot;Low Tide Signals (2023)&quot;, and in that the four songs, each with its track number and the artist in front of its title. The button at the bottom reads &quot;Move 4 Files&quot;.">
</picture>

[Rename and sort files](https://viell-dev.github.io/slop-media-organizer/renaming)

### From MP3 to Blu-ray

The player is built on [mpv](https://mpv.io/) and FFmpeg, so it plays FLAC, DSD, WavPack, TAK,
Matroska and many more. The app writes tags into nearly all of them.

[Supported formats](https://viell-dev.github.io/slop-media-organizer/formats)

### You decide what is in your files

Choose in which fields of a file each tag is stored, and what a save adds, keeps or removes.
The tag editor shows what a save is going to change before you save.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/metadata-in-files-dark.png">
  <img src="./docs/screenshots/metadata-in-files.png" alt="The start of the page Metadata in Files in Settings. Each row has a file format, a kind of metadata and a choice. For MPEG audio, ID3v2 is on &quot;Read and write&quot;, APEv2 and ID3v1 are on &quot;Read and update&quot;, and Lyrics3 is on &quot;Read only&quot;. Raw AAC follows with the same choices.">
</picture>

[What a save changes in a file](https://viell-dev.github.io/slop-media-organizer/metadata) ·
[Where tags are stored](https://viell-dev.github.io/slop-media-organizer/tag-mapping) ·
[Tags of your own](https://viell-dev.github.io/slop-media-organizer/custom-tags)

### From the shelf into your collection

Rip a music CD with a check of what was read, look up its tags, convert songs to FLAC or MP3,
and split a long recording into its songs without changing the file.

[Rip a CD](https://viell-dev.github.io/slop-media-organizer/ripping) ·
[Convert files](https://viell-dev.github.io/slop-media-organizer/converting) ·
[Recordings with several songs](https://viell-dev.github.io/slop-media-organizer/subtracks)

## License

Licensed under the [GNU General Public License](./LICENSE), version 3 or (at your
option) any later version (`GPL-3.0-or-later`).

The modified Lofty crates use MIT OR Apache-2.0. See their
[provenance and licenses](./crates/README.md).

The packages come with the license texts of everything that is in them, and each release has the
source code of the libraries whose licenses ask for it.
[The license texts](https://viell-dev.github.io/slop-media-organizer/packages#the-license-texts)
in the guide says where they are.

<!-- The packages have this file without the documents that these lead to. -->
[CONTRIBUTING.md]: https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md
[RELEASING.md]: https://github.com/viell-dev/slop-media-organizer/blob/main/RELEASING.md
[security policy]: https://github.com/viell-dev/slop-media-organizer/blob/main/SECURITY.md

---
description: The parts of the code of Media Organizer, how a file gets from the drive into the list and an edit back into the file, what must never happen to a file, and how the app is tested.
---

# How the app is built

This page is for someone who wants to change the app for the first time. It says which part of
the code does what, follows a file from the drive into the list and an edit back into the file,
and names what must never happen to a file of a user.
[Building and checking](./building.md) says how to build and test the app, and
[CONTRIBUTING.md][contributing] has the rules for a change.

## What it is made of

The app is one program, written in [Rust](https://www.rust-lang.org/). It builds on a few
things that others maintain:

| Part                                            | What the app uses it for                                                  |
| ----------------------------------------------- | ------------------------------------------------------------------------- |
| [GTK 4](https://www.gtk.org/)                   | The windows, on Linux and on Windows.                                     |
| The library of [mpv](https://mpv.io/)           | Playing music, videos and discs. It decodes with FFmpeg.                  |
| [SQLite](https://sqlite.org/)                   | The library index, the one file that holds the library.                   |
| [Lofty](https://github.com/Serial-ATA/lofty-rs) | Reading and writing the metadata of most file formats.                    |
| The program `ffmpeg`                            | Converting files, and ripping. The app starts it as a program of its own. |

Lofty is in the repository as a copy with changes, under [`crates/`][crates]. That page lists
what was changed and why. The formats that Lofty does not know, such as Musepack and DSD, are
read and written by the app's own code.

## Two halves

The code of the app is in `src/`, in two halves with a firm border between them:

- **The library half** starts at `src/lib.rs`. It has everything that needs no window: reading
  and writing files, the library index, the rules of renaming, the player. None of it uses a
  widget of GTK.
- **The window half** starts at `src/main.rs` and is in `src/ui/`. It shows what the first half
  knows, and turns keys and clicks into calls to it.

The border is there for the tests. What is decided in the library half can be tested in a moment
and without a display. So a rule such as "which name does this file get" belongs there, and the
window only shows the answer.

## What is where

The library half, by what a user does:

| Folder or file in `src/` | What it has                                                                |
| ------------------------ | -------------------------------------------------------------------------- |
| `tags/`                  | Reading the metadata of a file, the tags and their fields, and saving.     |
| `library/`               | The library index, the refresh, searching, browsing, the playlist.         |
| `grid/`                  | A table without a window: rows, their order, the selection, unsaved edits. |
| `player/`                | Playing with mpv: gapless playing, crossfade, discs, the equalizer.        |
| `rename/`                | Templates, the names that they give, and moving the files.                 |
| `convert/`, `cd/`        | Converting with FFmpeg, and reading a music CD.                            |
| `subtracks/`             | The songs within one long recording: CUE sheets, chapters and other lists. |
| `delete/`                | Deleting files, for good or into the trash.                                |
| `loudness/`, `tempo.rs`  | Measuring ReplayGain and BPM.                                              |
| `musicbrainz/`           | Looking up a release.                                                      |
| `update/`                | Finding a newer version and installing it.                                 |
| `translation/`           | The texts of the app in other languages.                                   |

The window half:

| Folder or file in `src/ui/`          | What it has                                                                                    |
| ------------------------------------ | ---------------------------------------------------------------------------------------------- |
| `library/`                           | The main window with its panels, the player bar and the video.                                 |
| `canvas/`                            | The widget that draws a table and takes its keys and clicks.                                   |
| `cells/`                             | What edits a cell: the commands of a table, and windows such as **Edit Pictures**.             |
| `editor/`, `wizard/`                 | The two tag editors.                                                                           |
| `rename/`, `convert/`, `replaygain/` | The windows **Rename Files**, **Convert Files** and **Rip Songs**, and the one for ReplayGain. |
| `settings/` and its neighbors        | **Settings** and its pages, and the file that keeps the settings.                              |

Most files start with a few lines that say what the file is for. Read those first. `cargo doc
--open` shows them as pages.

What differs between Linux and Windows is in small files with the same functions, such as
`src/stat/unix.rs` and `src/stat/windows.rs`, and not in conditions all over the code.

## From the drive into the list

This is what happens after **Refresh**, or when a library folder is added:

1. **Listing.** `library/refresh.rs` walks through the library folders and lists their files.
2. **Comparing.** For each file, it compares the size and the time of the last change with what
   the index has. A file that has not changed is not read again, unless **Force refresh** is on.
   `library/moves.rs` tells a file that was moved or renamed outside the app from a new one, so
   that it keeps what the library knows of it.
3. **Reading.** New and changed files are read on several threads. `tags::read` opens a file and
   returns what it has: the format, the length, and every item of each kind of metadata, by the
   name that the file itself has for it, such as `TPE1`.
4. **Giving it a meaning.** The definitions of the tags say which item belongs to which tag.
   They are what **Tag Mapping** in the settings edits. The index stores the items as well as
   the tags, so a change to the mapping needs no second look at the files.
5. **Storing.** `library/store.rs` writes the result into the index, some files at a time.
6. **Showing.** The index belongs to one thread of its own (`ui/library/worker.rs`), which does
   one job after the other. So the window never waits for the drive. That thread sends what has
   changed to the window, which keeps its own copy of the entries and updates the list.

The list itself has two layers. `grid/` knows the rows, their order, the selection and the
unsaved edits, and is tested without a window. `ui/canvas/` draws only the rows that are in
view, however long the list is, and tells screen readers what is in them.

## From an edit back into the file

1. **Opening.** The tag editor reads the selected files from the drive again, in the background,
   so that it shows what the files have now.
2. **Editing.** An edit only changes the table. `grid/edits.rs` keeps it as an unsaved value
   beside the value of the file, which is why **Undo** and the marks on edited cells work
   without touching a file.
3. **Planning.** For each file with edits, `tags/plan.rs` works out the plan: what is written
   into each kind of metadata, what is taken out, what the file has afterwards, and which
   values only the library can keep, as the file has no place for them. The settings in
   **Metadata in Files** and **Tag Mapping** decide much of that. **Info** in the tag editor
   shows the same plan before anything is saved.
4. **Saving.** `tags/save.rs` carries the plan out for one file. It does not write into the file
   itself:
   1. It makes a copy in the same folder, with a name that starts with `~media-organizer-`.
   2. It checks that the copy still has the tags and pictures that the plan was made for.
   3. It writes into the copy, reads the copy again, and compares it with the plan.
   4. It gives the copy the rights and attributes of the file, and puts it in the file's place
      in one step.

   If anything differs on the way, the copy is deleted, the file is as it was, and the user is
   told why.

   For up to a minute after the last step, a drive with FAT, exFAT or NTFS can have neither file on
   Linux, should it be pulled out. On Windows, that is so for half a minute with FAT and exFAT, if
   the drive is not set to **Quick removal**. So `Drive` in `tags/save/unix.rs` and
   `tags/save/windows.rs` has it write the new file and its folder before the app says that the file
   is saved. It does the same for every drive that it does not know. On Linux, ext4, Btrfs and XFS
   have the old or the new file at any moment, and on a network drive, that is up to the server.
   These write the new one when they get to it, as waiting for that would make each save slower. So
   does NTFS on Windows, where it can rarely be the copy that is there instead. The next refresh
   puts that in the place of the file.

   On a network share, the last step can be two steps of the system if the file is open: the old
   file gets another name first. If the connection breaks between them, the copy is all there is. It
   can also break after them, before the answer is there. If another computer has the file open too,
   Linux can fail to replace it, but have it deleted once both have closed it. So after an error in
   that step, the app looks which file the folder has, and has the drive open it, as Linux itself
   may still say that it is there. With the new one, the save has worked. With the old one, the copy
   is deleted. If there is none, the copy gets its name. If the drive does not say, or the file is
   about to go, the app asks again for about ten seconds. Then the copy stays, and its `.lock` file
   says which file it is for. `pending.rs` later gives it that name or deletes it: while the app
   runs, or in the next refresh of the folder.
5. **Remembering.** The index gets what the file has now, together with the values that only
   the library keeps.

Renaming, converting, ripping and deleting are built in the same way: first a plan that the
window shows (`rename/plan.rs`, `convert/plan.rs`), then the work (`rename/work.rs`,
`convert/work.rs`).

## What must never happen to a file

The app changes the files of a collection, and many of those cannot be had again. These rules
come before any feature. If a change cannot keep one of them, it is not ready.

- **No file is left half written.** A save, a conversion and a rip write a new file beside the place
  and only put it there once it is complete and was checked. A crash or a full drive leaves the
  earlier file as it was. A drive that could lose both files writes the new one before the save is
  done.
- **The last copy of a file is not deleted.** A broken connection does not say whether the file is
  still there. Until that is certain, its new copy stays.
- **Nothing is written that was not read back.** After a save, the file has to read as exactly
  what the plan said, or the save fails and changes nothing.
- **A save does not overwrite the work of another program.** If the file has changed since it
  was read, by its size, its time or its tags, the save stops and says so.
- **A tag edit does not change the sound.** Tests compare the sound of files before and after
  a save, byte for byte.
- **The app refuses where it cannot be sure.** Some files are built in a way that cannot be
  rewritten safely. The save then says why, and does not try.
- **Nothing goes that the user could not see first.** Removing things is part of the app, and
  settings can make a save remove a lot. But the plan has all of it, and **Info** shows it before
  the save. A value that has no place in a file stays in the library and is marked there.
- **Reading does not write.** A refresh, a search and the player never change a file.
- **A rename moves all files or none.** What it is going to do is noted before it starts, so
  that it can be put back after a crash. It does not replace a file that is in the way.
- **Only what was shown is deleted.** What is going to be deleted is found first and shown.
  What comes into a folder after that stays.
- **A conversion changes or replaces no file that is there.**

A change to the saving of a format needs tests that hold these rules for that format.

## How it is tested

- **Tests beside the code.** Most files have their tests in the same file or in a folder
  `tests` beside it. They run with `cargo test` and need no display. They make their files in
  temporary folders, from short generated sounds in `tests/fixtures/`.
- **A second opinion.** Where FFmpeg is installed, tests let it read the files that the app
  wrote, so that a file is not only correct in the eyes of the code that wrote it.
- **The test of the window.** One test opens the real windows on a hidden display and uses
  them with keys and the pointer, in parts such as `library`, `tagging` and `renaming`.
  [Building and checking](./building.md#the-test-of-the-window) says how to run it. A new window
  or command gets its steps in the part that fits.
- **Texts.** Tests compare the catalogs of the translations with the code, and one part of the
  window test shows every text longer than it is, to find texts that are cut off or not marked.
  [Translating the app](./translating.md) has more.
- **The pictures of this guide.** One part of the window test makes the windows that the
  pictures show, so a change that breaks them fails a test.
- **Both systems.** Every pull request runs all of it on Linux and on Windows, and with the
  libraries that the packages have.

A test uses made-up files. Never point a test at a real collection.

## A first change

- **A text.** Change it in the code, mark it as [CONTRIBUTING.md][marking] says, and update the
  catalogs. If a page of this guide names the text, change the page too.
- **A tag or a field.** They are defined in `src/tags/field.rs` and the files beside it. The
  page [Fields of each tag](./tag-fields.md) is compared with them by a test, so it needs its
  entry in the same change.
- **A setting.** Its page in `src/ui/settings/` shows it, the file with the settings keeps it,
  and what it changes is decided in the library half. [Settings](./settings.md) lists every
  setting for users.
- **Something that a user sees.** Add it to **Unreleased** in the changelog, and to the page of
  this guide that covers it.

[contributing]: https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md
[marking]: https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md#marking-texts-for-translation
[crates]: https://github.com/viell-dev/slop-media-organizer/blob/main/crates/README.md

# Changelog

This project follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0-beta.7] - 2027-01-02

The seventh beta. Saves no longer lose or damage songs in three cases: the connection to a network
share breaks while the song plays, two computers have the song on a share open, or a USB drive is
pulled out right after the save. **Edit Tags** and **Rename Files** take all files in the list if
you have not selected any. On Linux, renaming and its undo work on network shares in cases where
they stopped or left files.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. The packages for Debian, Ubuntu and Fedora tell you about it, and you [install the
new one](https://viell-dev.github.io/slop-media-organizer/packages#debian-ubuntu-and-fedora) in the
same way. If you use the tarball, extract it over an earlier build. The library, the custom tags, the
settings and the playlist stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index and keeps [one copy of the old
one](https://viell-dev.github.io/slop-media-organizer/packages#go-back-to-an-older-version) for 30
days. If the drive has no room for the copy, the upgrade goes on without one.

### Changed

- If no file is selected, **Edit Tags**, **Edit Tags (wizard)** and **Rename Files** take all files in
  the list. To edit an album, choose it in **Navigation** and then **Edit Tags**
  ([#762](https://github.com/viell-dev/slop-media-organizer/issues/762)).
- The first library is called **My Library** in the language of the app, as long as you have not
  renamed it. To get that name back, rename it and leave the name empty
  ([#757](https://github.com/viell-dev/slop-media-organizer/issues/757)).

### Fixed

- On Linux, if only the capitals in a file or folder name change on a network share or a USB drive,
  **Refresh** now keeps the song and its tags in the library instead of adding it again
  ([#753](https://github.com/viell-dev/slop-media-organizer/issues/753)).
- On Linux, **Rename Files** could stop on a network share when only the capitals in a file or
  folder name changed. It now checks again whether the name is taken
  ([#754](https://github.com/viell-dev/slop-media-organizer/issues/754)).
- On Linux, **Undo Last Rename** also deletes the copies that **Rename Files** has made on a network
  share. They stayed with "has changed since it was copied", although nothing had changed them
  ([#761](https://github.com/viell-dev/slop-media-organizer/issues/761)).
- A song on a network share is no longer lost if the connection breaks just when a save replaces it
  while somebody plays it, also in the app itself. This could happen on Linux. The app deleted the
  copy with the new tags, though that can be all that is left of the song. Now the save waits about
  ten seconds for the share, and puts the copy in its place. After a longer break, the copy stays,
  and gets the name of the song once the share is there again, or with the next refresh
  ([#755](https://github.com/viell-dev/slop-media-organizer/issues/755)).
- A song on a network share is no longer lost if you save it while it is open on your computer and
  on another one, such as in the players of both. This could happen on Linux, which cannot replace
  the song then, but has it deleted once both have closed it. Now the save waits about ten seconds
  for that, and puts the copy with the new tags in its place. If it takes longer, the save fails,
  but the copy still gets the name of the song once both have closed it
  ([#765](https://github.com/viell-dev/slop-media-organizer/issues/765)).
- On Linux, songs on a USB drive with FAT, exFAT or NTFS are no longer damaged or missing if the
  drive is pulled out right after a save. Linux could take up to a minute to write them. Now a song
  is only saved once it is on the drive. On Windows, the same is true of drives with FAT or exFAT
  that are set to **Better performance**. Those with **Quick removal**, the usual setting of a
  stick, were not affected. Still eject a drive before you pull it out
  ([#766](https://github.com/viell-dev/slop-media-organizer/issues/766)).

## [0.1.0-beta.6] - 2027-01-02

The sixth beta. If one of your fields holds a CUE sheet or an XML list, you can add it to
**Subtracks** under **Tag Mapping**. The app finds the subtracks in more M4A and WavPack files. If
you stop a save, or a drive is full, the subtracks in a `.cue` file and in the tags no longer end up
different. Files that cannot be written get another try with the next **Save**.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. The packages for Debian, Ubuntu and Fedora tell you about it, and you [install the
new one](https://viell-dev.github.io/slop-media-organizer/packages#debian-ubuntu-and-fedora) in the
same way. If you use the tarball, extract it over an earlier build. The library, the custom tags, the
settings and the playlist stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index and keeps [one copy of the old
one](https://viell-dev.github.io/slop-media-organizer/packages#go-back-to-an-older-version) for 30
days. If the drive has no room for the copy, the upgrade goes on without one.

### Added

- In **Tag Mapping**, add a field to **Subtracks** to read CUE sheets or XML lists stored under
  another name. It starts with **Read only**. You can also update, move, ignore or remove its lists
  ([#740](https://github.com/viell-dev/slop-media-organizer/issues/740)).

### Changed

- **Edit Subtracks**, **Library issues** and **Info** name the field that holds each list of
  subtracks, such as `CUESHEET` or `H2_SUBTRACKS`
  ([#740](https://github.com/viell-dev/slop-media-organizer/issues/740)).

### Fixed

- The app now finds subtracks in M4A files whose `sutr` field has no type and in WavPack files whose
  last subtrack has no length. In WAV, RF64 and BW64 files, a save also copies the list from RIFF
  INFO to ID3v2 when needed, so that programs that read ID3v2 first still find it
  ([#743](https://github.com/viell-dev/slop-media-organizer/issues/743)).
- On Windows, **Delete Permanently** also deletes read-only files on a network drive. They stayed with
  "Access is denied", while those on other drives went
  ([#734](https://github.com/viell-dev/slop-media-organizer/issues/734)).
- If a save fails for a file that you have not edited, the next **Save** in the tag editor tries it
  again. It left the file out and closed the editor, as if all files were written
  ([#735](https://github.com/viell-dev/slop-media-organizer/issues/735)).
- The tooltip of **Info** in the tag editor counts a file with subtracks once
  ([#735](https://github.com/viell-dev/slop-media-organizer/issues/735)).
- If the app ends while it writes a new `.cue` file, the next refresh of the folder removes the
  unfinished one. Until now, a file with a name such as `.tmpx5RrBq` stayed beside the music. Delete
  one that an earlier version has left by hand. A refresh also removes an empty copy of an unfinished
  save once it is a day old ([#736](https://github.com/viell-dev/slop-media-organizer/issues/736)).
- If a save changes the subtracks in a `.cue` file and in the tags of the audio file, it makes the
  copy of the audio file before it writes the `.cue` file. So if you stop it, or there is no room,
  neither of them changes. If the last step still fails, the next **Save** writes the edit to the tags
  as well. It was left out of them before
  ([#741](https://github.com/viell-dev/slop-media-organizer/issues/741)).
- M4A and MP4 files that have a tag in UTF-16 can be saved. Until now, every save that left this tag
  alone stopped with "Verification failed", and the file stayed as it was
  ([#746](https://github.com/viell-dev/slop-media-organizer/issues/746)).

## [0.1.0-beta.5] - 2027-01-01

The fifth beta. You choose under **Tag Mapping** what happens to the lists of subtracks that other
programs have stored in your files, and can convert a whole collection with ordinary saves. The
Swedish texts are clearer. A refresh of a network drive leaves out its recycle bin and its
snapshots.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. The packages for Debian, Ubuntu and Fedora tell you about it, and you [install the
new one](https://viell-dev.github.io/slop-media-organizer/packages#debian-ubuntu-and-fedora) in the
same way. If you use the tarball, extract it over an earlier build. The library, the custom tags, the
settings and the playlist stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index and keeps [one copy of the old
one](https://viell-dev.github.io/slop-media-organizer/packages#go-back-to-an-older-version) for 30
days. If the drive has no room for the copy, the upgrade goes on without one.

### Added

- **Tag Mapping** has the tag **Subtracks**, with the fields in which files list the songs of a
  recording: a CUE sheet in the tags, and the list of Helium Music Manager. They start with **Read
  and update**. **Read and remove** moves the subtracks to where a new list goes, so that you can
  convert a whole collection with ordinary saves. **Remove** takes such a list out, and with
  **Ignore** it does not count
  ([#725](https://github.com/viell-dev/slop-media-organizer/issues/725)).

### Changed

- The list of Helium Music Manager now follows when you change where subtracks start, rounded to
  whole seconds. **Edit Subtracks** no longer asks whether to keep it, and the line at the bottom
  says what becomes of it ([#725](https://github.com/viell-dev/slop-media-organizer/issues/725)).
- Several Swedish texts are clearer after a first part of them was read
  ([#653](https://github.com/viell-dev/slop-media-organizer/issues/653)). A question about unsaved
  changes now asks whether to close the window without saving them, the keys are called Enter and
  Mellanslag everywhere, and the button for a new version is **Uppdatera**.

### Fixed

- On Windows, a folder that has an icon of its own is deleted like any other. With **Delete
  Permanently**, all files in it went, but the empty folder stayed. **Rename Files** left it behind
  after everything in it had moved elsewhere
  ([#720](https://github.com/viell-dev/slop-media-organizer/issues/720)).
- Songs that were deleted on a network drive are no longer in the library, and songs are not listed
  once more for each snapshot. A refresh leaves out `#recycle`, `#snapshot` and `@eaDir` of Synology,
  `@Recycle` and `@Recently-Snapshot` of QNAP, and `.recycle` of Samba. The folder `lost+found` at the
  top of a Linux drive is not a library issue any more
  ([#723](https://github.com/viell-dev/slop-media-organizer/issues/723)).
- The cover in **Now Playing** takes less than half of the height of the panel. In a wide panel, it
  filled all of it, and hid the artist, the title and the lyrics
  ([#728](https://github.com/viell-dev/slop-media-organizer/issues/728)).

## [0.1.0-beta.4] - 2027-01-01

The fourth beta. Songs and videos open with the app from Explorer and from the file manager of a
Linux desktop. You can split genres and composers in the same window as artists, and only additional
libraries have columns of their own. The AppImage and the `.rpm` package open folders and web pages
on every Linux system.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. The packages for Debian, Ubuntu and Fedora tell you about it, and you [install the
new one](https://viell-dev.github.io/slop-media-organizer/packages#debian-ubuntu-and-fedora) in the
same way. If you use the tarball, extract it over an earlier build. The library, the custom tags, the
settings and the playlist stay. The columns can change, as **Changed** says.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index and keeps [one copy of the old
one](https://viell-dev.github.io/slop-media-organizer/packages#go-back-to-an-older-version) for 30
days. If the drive has no room for the copy, the upgrade goes on without one.

### Added

- Songs and videos can be opened with the app, from Explorer and from the file manager of a Linux
  desktop, also several at once. They play and do not become a part of the library. If the playlist
  has files, the app asks once whether to replace them, or to keep them after the opened ones. The
  app does not make itself the default for any files
  ([#705](https://github.com/viell-dev/slop-media-organizer/issues/705)).

### Changed

- The tag editor has one window for splitting artists and other lists of values
  ([#692](https://github.com/viell-dev/slop-media-organizer/issues/692)):
  - F4 opens the same window for a genre or a composer as for an artist, with **Join with Previous**,
    **Never Split** and **Remove Split**.
  - What is between two values is lighter and in italics in the cell, so that the genres Rock and Pop
    look different from a single one that is called `Rock; Pop`.
  - **Split Selected Cells** takes the place of **Split Multiple Artists** and **Split Multiple
    Values**. If artists are among the selected cells, it splits these too, and says how many.
  - **Settings → Splitting** takes the place of **Multiple Artists** and **Multiple Values**, and has
    what you set on these. There is one list of names that are never split, for all tags.
- Typing `Rock; Pop` in **Genre** gives a file in the library two genres, even with ID3v2.3. Before,
  it gave the file one genre if the tag had room for a single text. Songs within a file still keep
  one text per tag.
- In titles, comments and artists, `; ` is part of the text unless the file already has several
  values for that tag. Before, a title such as _Adagio; Allegro_ that you typed for a FLAC file
  became two titles.
- **Files** and **Edit Tags** each remember separate columns for every additional library and its
  folders. Everywhere else they use their columns for the first library. On an update, the columns
  of **Files** for that library replace those for **Entire collection**, **This device** and the
  rows for tags. **Navigation** marks the first library once you have another. You can still rename
  the first library. Only additional libraries can be removed
  ([#680](https://github.com/viell-dev/slop-media-organizer/issues/680)).
- A rating of 0 stars is the same as no rating. If you enter 0 for **Rating**, the cell becomes empty
  and a save removes the rating. A song with a 0 in its file is shown as not rated, and the file
  keeps the 0 until you rate the song
  ([#684](https://github.com/viell-dev/slop-media-organizer/issues/684)).

### Fixed

- An MP3 file whose ID3v2.4 tag still has the day and the month of an ID3v2.3 tag can be saved as
  ID3v2.3. Every save of it that left the date alone failed before. **Info** names what the save
  leaves out ([#697](https://github.com/viell-dev/slop-media-organizer/issues/697)).
- On Windows, starting the app while it is open behind other windows brings its window to the front
  ([#705](https://github.com/viell-dev/slop-media-organizer/issues/705)).
- On Windows, the app can no longer be opened while an update replaces its files, which stopped the
  update with an error. Windows says that another program is using the file, and the new version
  opens by itself ([#691](https://github.com/viell-dev/slop-media-organizer/issues/691)).
- On Windows, an update no longer says that the app is still open when it is another program, such
  as GIMP or Inkscape, that uses some of its files
  ([#694](https://github.com/viell-dev/slop-media-organizer/issues/694)).
- At a deep scratch, a CD drive can go on at another place of the disc without saying so, and then a
  piece of the song is wrong. The app now also names such a place as not certain where the next
  minute of the song does not go on from it. It could miss that with **Read each song until two
  readings are the same** turned off
  ([#706](https://github.com/viell-dev/slop-media-organizer/issues/706)).
- The player shows which library is missing when a copy-protected DVD or Blu-ray disc cannot be
  played. In a small window, that part of the message was left out. Hold the pointer over a message
  of the player to see all of it
  ([#689](https://github.com/viell-dev/slop-media-organizer/issues/689)).
- If you put another CD into the drive while a song of the first one is paused, the song ends when it
  goes on. Before, the app could play sound of the new CD as that song
  ([#681](https://github.com/viell-dev/slop-media-organizer/issues/681)).
- Two songs of an old CD with pre-emphasis that go on into each other no longer have a faint click
  between them when they are played or ripped
  ([#682](https://github.com/viell-dev/slop-media-organizer/issues/682)).
- The AppImage and the `.rpm` package open folders, pictures and web pages on every Linux system. On
  Arch Linux and Fedora, for example, this failed with an error about `gio-launch-desktop`
  ([#711](https://github.com/viell-dev/slop-media-organizer/issues/711)).
- **Fill Down**, copying and pasting between cells, changing case and **Find and Replace** could
  turn one genre such as `Rock; Pop` into two. They now keep one genre as one and two as two, even
  when the text looks the same
  ([#712](https://github.com/viell-dev/slop-media-organizer/issues/712)).
- On Linux, **Rename Files** no longer fails for a song on a network drive that plays and whose tags
  you have just saved. It tried to take along the old file, which Linux keeps under a name such as
  `.__smbfile_silly2` until the player has closed it
  ([#716](https://github.com/viell-dev/slop-media-organizer/issues/716)).
- Showing, hiding and arranging columns no longer scrolls a table to the cell with the focus, which
  was often far to the left or further up
  ([#717](https://github.com/viell-dev/slop-media-organizer/issues/717)).

## [0.1.0-beta.3] - 2026-12-31

The third beta. The app is there in Swedish and British English, which agents have translated and no
person has read through yet. There are packages for Debian, Ubuntu and Fedora, you choose which
updates the app offers, and Space, J, K, L and I control the player. Agents have tried to break the
app with damaged files, interrupted updates and unusual settings, and many of the corrections come
from that.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. The library, the custom
tags, the settings, the playlist and the columns stay.

To get the app in another language, open **Settings → Appearance**, choose one and then **Apply and
Restart**. To get only some of the test versions from now on, unlock the advanced settings and
choose under **Settings → Updates → Versions to offer**.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index and keeps [one copy of the old
one](https://viell-dev.github.io/slop-media-organizer/packages#go-back-to-an-older-version) for 30
days. If the drive has no room for the copy, the upgrade goes on without one.

### Added

- The app is there in British English and Swedish. Agents have translated it, and no person has read
  all of it yet, so both say **not checked yet** in the list of languages, and the app only uses
  them if you choose one. They are in the betas of `0.1.0`. The release candidate leaves out those
  that are not checked by then ([#564](https://github.com/viell-dev/slop-media-organizer/issues/564)).
- The page that a new installation shows has a list with the languages, and the app starts again in
  the one that you choose. In **Settings → Appearance**, **Apply and Restart** does that at any time
  ([#660](https://github.com/viell-dev/slop-media-organizer/issues/660)).
- **Versions to offer** under **Updates** in **Settings** chooses which updates the app offers: only
  stable versions, as at first, or also release candidates, betas or alphas. The last two are there
  once the advanced settings are unlocked. A test version always offers the later ones of the same
  number until the stable version is there
  ([#676](https://github.com/viell-dev/slop-media-organizer/issues/676)).
- On Linux, install the app for everyone on the computer with a `.deb` for Debian and Ubuntu or an
  `.rpm` for Fedora. The app tells you about new versions. Download the new package and install it
  in the same way ([#659](https://github.com/viell-dev/slop-media-organizer/issues/659)).
- In the main window, the theater and on the whole screen, Space plays and pauses, J and L go 10
  seconds back and forward, and I and K turn the volume up and down. At the start or the end of a
  file, J and L go to the previous or the next one. In the list of files and the playlist, Space no
  longer selects the row with the focus. Ctrl+Space still does
  ([#695](https://github.com/viell-dev/slop-media-organizer/issues/695)).
- **Rip All Songs** in the context menu of a music CD in **Navigation** opens **Rip Songs** with the
  whole CD.

### Changed

- Each library without folders says how to add one, with a button for it, and not only the first one
  ([#649](https://github.com/viell-dev/slop-media-organizer/issues/649)).
- On Windows, the folders in **Home** under **This device** have the names that Explorer shows in the
  language of Windows, such as “Musik” for `Music`, and are sorted by them
  ([#655](https://github.com/viell-dev/slop-media-organizer/issues/655)).
- Before an update changes the form of the library, the app makes a copy of it, so that you can [go
  back to an older
  version](https://viell-dev.github.io/slop-media-organizer/packages#go-back-to-an-older-version).
  There is only ever one copy, and the app deletes it after 30 days. If the drive has no room for
  it, the update goes on without one. An older version that finds a library of a newer one says what
  to do ([#662](https://github.com/viell-dev/slop-media-organizer/issues/662)).

### Fixed

- A file with an edit that cannot be saved, such as the date `2021-13`, is an issue in the tag editor
  as soon as you enter it, and no longer counts among the files that a save changes. Until now, the
  editor said **No issues** until a save had failed
  ([#646](https://github.com/viell-dev/slop-media-organizer/issues/646)).
- For a file outside the library, the number of tracks or discs no longer stays marked in red after
  you have entered the number of the track or the disc beside it.
- When two tags have the same name after an update or a change of language, “(custom tag)” tells
  yours apart. When you add or rename a tag, the app checks the name in both English and the
  language of the app ([#652](https://github.com/viell-dev/slop-media-organizer/issues/652)).
- **Disc Menu** opens the menu of a Blu-ray disc that goes on to its video after the introduction, as
  many from a shop do. Until now, that video played from its start, and the menu only came when you
  chose **Disc Menu** once more
  ([#657](https://github.com/viell-dev/slop-media-organizer/issues/657)).
- On Windows, a letter or sign that needs AltGr begins the text when you type it on a selected cell of
  the tag editor. Until now, it was lost without a word, so that “łódź” became “dź” and “@home”
  became “home” ([#667](https://github.com/viell-dev/slop-media-organizer/issues/667)).
- Songs of old CDs with pre-emphasis no longer sound too bright. Their treble is louder on the disc
  than it should sound, and the app turns it down as a CD player does, when it plays and when it
  [rips](https://viell-dev.github.io/slop-media-organizer/ripping#old-cds-with-pre-emphasis) them.
  **Rip Songs** has an option for the sound as it is on the CD
  ([#663](https://github.com/viell-dev/slop-media-organizer/issues/663)).
- Songs of a CD no longer have short silent gaps with some drives on USB 3, at their end when they
  are played, and also within them when they are ripped
  ([#700](https://github.com/viell-dev/slop-media-organizer/issues/700)).
- On Linux, a song of a CD whose title is only a space counts as one without a title, as on Windows,
  and gets a file name such as `Track 06`.
- On Windows, the app waits for a moment if a backup or another program keeps one of its files when
  it starts. If that takes longer, it no longer replaces the settings in that file, such as your
  columns, with the first ones, and it can write to the library again once the other program is done
  ([#670](https://github.com/viell-dev/slop-media-organizer/issues/670)).
- On Windows, a save or a conversion no longer leaves its unfinished copy in the music folder for
  good if another program, such as a scanner for viruses, has it open just then
  ([#669](https://github.com/viell-dev/slop-media-organizer/issues/669)).
- If you start the app with a song, for example with **Open with** in Explorer, it says that it
  opens folders, and no longer adds the song as a library folder. If you start it with several
  files, it no longer ends without a word
  ([#673](https://github.com/viell-dev/slop-media-organizer/issues/673)).
- A file with an unusual ID3 tag no longer ends the app or fills the memory when the app reads it. The
  app skips chapters inside of other chapters, and a compressed frame that would unpack to more than
  64 MB or 32 times its size. A save keeps them as they are
  ([#661](https://github.com/viell-dev/slop-media-organizer/issues/661)).
- A picture with more than 100 million pixels, such as 12,000 × 9,000, no longer fills the memory
  when its song plays or the tag editor lists it. The app does not show it, and it stays in the file
  ([#661](https://github.com/viell-dev/slop-media-organizer/issues/661)).
- The window no longer stands still when a song plays that has very long lyrics or a very long title.
  **Now Playing** shows the first 3,000 lines or 64 KB of the lyrics and says that there is more. The
  file and the tag editor still have all of them
  ([#661](https://github.com/viell-dev/slop-media-organizer/issues/661)).
- A Matroska or WebM file whose list of contents is wrong no longer keeps the app busy for minutes when
  it reads the file ([#661](https://github.com/viell-dev/slop-media-organizer/issues/661)).
- A save no longer makes a file worse that is damaged already. All versions so far could do that to two
  kinds of files. In an MP4 or M4A file whose list of positions says that it is longer than it is, a
  save could destroy the sound or the picture, also if the file still played before. The app now
  refuses to save such a file. In an Ogg, Opus or Speex file, a save could make players play a damaged
  part as noise that they skipped before. An Ogg file whose start is damaged could also stop playing
  after a save, and the app refuses that now. Files without damage are not affected
  ([#661](https://github.com/viell-dev/slop-media-organizer/issues/661)).
- If you close the app right after a conversion or a rip, the new files keep what [only the
  library knows](https://viell-dev.github.io/slop-media-organizer/library-only) about them, such as
  the month of a date that the file has no room for. If the app waits for a drive that has not
  answered for 30 seconds, it closes without that.
- A new file from a conversion or a rip no longer shows what only the library knows about a deleted
  file that had the same name.
- **Restart to Update** is off while files are converted or songs are copied from a CD. Until now, it
  ended that work, and the app did not start again
  ([#683](https://github.com/viell-dev/slop-media-organizer/issues/683)).
- If you open the app again while it restarts for another language or a new version, it no longer
  comes back in the old one. On Windows, the installer closes what you have opened meanwhile, until
  it begins to replace files. If it then says that access to a file is denied, close the app and
  choose **Try again** ([#691](https://github.com/viell-dev/slop-media-organizer/issues/691)).

## [0.1.0-beta.2] - 2026-12-30

The second beta. The [guide](https://viell-dev.github.io/slop-media-organizer/) on the website is
complete now, from installing the app to a reference of every setting, and F1 opens it. The Java
menus of Blu-ray discs, which many films from a shop have, work on more computers. Many texts in the
app are clearer, as they were read again while the app was translated. The British English and
Swedish translations are not in this version yet, as a person has to read them first.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. The library, the custom
tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the guide explains [how to back it
up and go back](https://viell-dev.github.io/slop-media-organizer/packages#go-back-to-an-older-version).

### Added

- F1 opens the guide in your browser, from every window of the app. The new page **About** in
  **Settings** has the name and the version of the app as text that you can select and copy, and the
  buttons **Open Guide** and **Report a Problem**.
- The guide has what the README said about using the app, and more: walkthroughs of all tasks, a
  reference, [other packages and older
  versions](https://viell-dev.github.io/slop-media-organizer/packages), and pages for
  [developers](https://viell-dev.github.io/slop-media-organizer/architecture) and
  [translators](https://viell-dev.github.io/slop-media-organizer/translating). The README is about
  the project now.

### Changed

- Escape ends a search from the list of files too, unless several files are selected. Until now,
  the search field had to have the focus.
- **Replace the front covers that the files have** in **Edit Pictures** can be turned off before you
  add a picture.
- **Rename Files** lists a file without the tags for a name as, for example, “01.mp4 gets no name, as
  the tags for it are missing”, instead of “(empty).mp4”. While there are errors, the button at the
  bottom no longer says how many files it renames, and the line beside it says **Correct the errors
  first.**
- Some messages say more, or come at a better time
  ([#634](https://github.com/viell-dev/slop-media-organizer/issues/634)):
  - If no file fits a track of the album that you chose in **Look Up Tags**, the window says so, and
    how to go on.
  - **Edit Credits**, **Split Artist** and **Add Custom Tag** no longer say that something is wrong
    before you have entered a name.
  - If all files have the same value already when you close a lock in the tag wizard, the line at the
    bottom says that the tag now goes to all files.
  - While **Info** in the tag editor is gray, its tooltip says that a save does nothing beyond the
    edits that are shown.
  - If no format makes sense for the files in **Convert Files**, **Format** says **No useful
    format** instead of **(None)**.
  - A save that refuses a file because of a hard link or special permissions says so in plain words,
    and what to do.
  - If a Blu-ray disc in a drive cannot be unlocked because MakeMKV finds no drive on Linux, the
    player says that the kernel module `sg` is missing.
- Some things have one name everywhere:
  - The window that **Refresh** opens is called **Refresh** too, instead of **Refresh All**, and the
    one that **Edit Subtracks** opens is called **Edit Subtracks of** the file.
  - The menu button of the **Video** panel is called **Video menu** instead of **Chapters and
    tracks**, as it also has the menu and the titles of a disc.
  - Bitrates are in kbit/s, also in the **Bitrate** column and in the player, which had kbps.
  - Half a star is “0.5 stars” in **Navigation** as in the player.
  - Under **Settings → Renaming Files**, two replacements are for a **Period** instead of a **Full
    stop**, as the app is in American English.

### Fixed

- Menus of Blu-ray discs that are written in Java show up on Linux if your system writes numbers
  with a decimal comma, as in Swedish or German. There was only a blue picture
  ([#539](https://github.com/viell-dev/slop-media-organizer/issues/539)).
- If the menu of a Blu-ray disc goes on in the middle of a film, the film plays. At some places,
  only its subtitles went on, over a picture that stood still.
- **Open Website** in the search for an album opens the page of the release on Windows. Before, it
  only said “Failed to execute helper program”.
- On Windows, **Home** under **This device** no longer lists folders such as **Application Data** and
  **My Documents**. These are hidden links that Windows keeps for old programs, and none of them
  could be opened ([#645](https://github.com/viell-dev/slop-media-organizer/issues/645)).
- Escape closes **Edit Subtracks** if only one cell is selected in its table. The table kept the key
  to itself.
- **Add Folder** in the window for a rename template had an empty box in front of it, instead of a
  plus sign, on systems without a font for East Asian characters.

## [0.1.0-beta.1] - 2026-12-30

The first beta. Everything that is planned for `0.1.0` is in the app. Its main tasks were tried on
Linux and Windows, and no file was lost or damaged. What follows until the first stable version are
fixes, translations into British English and Swedish, and the rest of the guide on the new
[website](https://viell-dev.github.io/slop-media-organizer/).

The menus of a Blu-ray disc from a shop have not been tried yet, only those of a bought DVD and of
discs made for testing. If one does not work, please
[report it](https://github.com/viell-dev/slop-media-organizer/issues/539).

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. The library, the custom
tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the README explains [how to back
it up and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-beta.1/README.md#installing-a-test-build).

### Fixed

- If the pop-up menu of a Blu-ray disc is closed right after it has opened, the position bar goes on
  with the video. On a slow computer, it could stand still until the video ended
  ([#539](https://github.com/viell-dev/slop-media-organizer/issues/539)).
- In a small window, the text for an empty library no longer covers the toolbar and the search field
  ([#623](https://github.com/viell-dev/slop-media-organizer/issues/623)).
- Refreshing a folder on the same computer removes unfinished copies left by an interrupted save,
  conversion or CD rip. **Rename Files** leaves them in place. If the folder does not allow saving,
  **Tag editor issues** explains why beside the song
  ([#617](https://github.com/viell-dev/slop-media-organizer/issues/617)).
- The player, equalizer and panels keep their settings soon after a change, even if the desktop
  ends the session without closing the window
  ([#618](https://github.com/viell-dev/slop-media-organizer/issues/618)).
- In **Edit Tags**, the first column leaves room for the indent of subtrack numbers
  ([#619](https://github.com/viell-dev/slop-media-organizer/issues/619)).

## [0.1.0-alpha.48] - 2026-12-30

DVDs and Blu-ray discs can show their menus, and **Rename Files** sorts discs that are folders like
your other files. DVDs in a drive also play on Windows. This version has everything that is planned
for `0.1.0`. What follows are fixes, translations and a website with a guide.

The menus were tried with a bought DVD and with discs made for testing, but not with a bought Blu-ray
disc yet. If one does not work, please
[report it](https://github.com/viell-dev/slop-media-organizer/issues/539).

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. The library, the custom
tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the README explains [how to back
it up and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.48/README.md#installing-a-test-build).

### Added

- **Rename Files** names and moves a DVD or Blu-ray disc that is a folder, like one file without an
  extension. The folder that has `VIDEO_TS` or `BDMV` in it gets the name of the template and goes
  into its folders, with everything in it. **Undo Last Rename** brings it back, and a disc in a drive
  can be copied to a folder this way. Before, such a disc stayed as it was. A folder with other audio
  or video files in it still does
  ([#462](https://github.com/viell-dev/slop-media-organizer/issues/462)).
- **Disc Menu** opens the menus on DVDs and Blu-ray discs with mpv 0.42 or later. Use the mouse or
  the arrow keys and Enter. A disc still starts with its main video. Menus of Blu-ray discs that are
  Java programs need Java, which you install yourself. The AppImage and the Windows packages have
  everything else for them
  ([#539](https://github.com/viell-dev/slop-media-organizer/issues/539)).

### Changed

- A disc in a folder whose tags make no name for it is red in **Rename Files**, like any other file,
  so that nothing is renamed before it has one or is left out. Before, it was yellow, as it stayed
  anyway ([#462](https://github.com/viell-dev/slop-media-organizer/issues/462)).

### Fixed

- If a recording has the same subtracks in a CUE sheet beside it and in its tags, the tag editor
  changes both. Before, it only changed the first one, and **Library issues** then said that they are
  different ([#615](https://github.com/viell-dev/slop-media-organizer/issues/615)).
- DVDs in a drive play on Windows, and so do those whose files are at the top of any other drive.
  Before, the player said that the disc could not be opened
  ([#609](https://github.com/viell-dev/slop-media-organizer/issues/609)).
- If a drive goes away while its files are renamed, **Refresh** (F5) finishes the rename or puts the
  files back once the drive is there again, and so does **Rename Files** when it opens. Before, only
  the next start of the app or another rename did. A refresh listed the files as missing until then
  ([#613](https://github.com/viell-dev/slop-media-organizer/issues/613)).
- If a file cannot be renamed on Windows because another program uses it, the message names the file
  where it is, and no longer the path that it was to get
  ([#613](https://github.com/viell-dev/slop-media-organizer/issues/613)).

## [0.1.0-alpha.47] - 2026-12-30

The first steps in the app are easier: drag your folders to the window, play a whole folder or artist
from **Navigation**, and look up the tags of all open files at once. **Rip Songs** and **Convert
Files** put new files into one folder, `incoming`, where you check them before they go into the
collection. The app also repairs covers that Windows has damaged.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. What each package needs
is the same as before, and the library, the custom tags, the settings, the playlist and the columns
stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the README explains [how to back
it up and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.47/README.md#installing-a-test-build).

### Added

- **Common Patterns** in **Tags from File Name** has a few patterns to choose from. The window
  starts with the one that you applied last, instead of with none
  ([#600](https://github.com/viell-dev/slop-media-organizer/issues/600)).
- The app shows covers that Windows has damaged. That happens to many MP3 files if you change a tag
  in the **Properties** window of Windows. **Repair All** in **Edit Pictures** repairs those of all
  selected files at once, so that other programs show them again
  ([#515](https://github.com/viell-dev/slop-media-organizer/issues/515)).
- **Play** and **Add to Playlist** in the context menu of a folder, an artist, an album and other
  rows in **Navigation** take all files that the list shows for the row
  ([#599](https://github.com/viell-dev/slop-media-organizer/issues/599)).
- Folders can be dragged from the file manager to the window to add them to the library
  ([#599](https://github.com/viell-dev/slop-media-organizer/issues/599)).

### Changed

- **Rip Songs** puts new songs into the folder `incoming` at the top of a library folder, in a
  folder for the album. There you can check their tags, and then move them into the collection with
  **Rename Files**. With several library folders, you choose which one. If you have ripped songs
  into a library folder before, they now go to `incoming` in there. To have them in the library
  folder itself, choose **In another folder**, and the app remembers that. Any other folder that you
  chose stays ([#593](https://github.com/viell-dev/slop-media-organizer/issues/593)).
- **Convert Files** offers `incoming` in place of the folder `converted`. A folder `converted` that
  you have stays as it is, with its files. **Rename Files** leaves `incoming` in place when it is
  empty ([#593](https://github.com/viell-dev/slop-media-organizer/issues/593)).
- An empty library says how to start in the middle of the list, with a button for **Add Folder**. Its
  dialog opens in your folder for music then
  ([#599](https://github.com/viell-dev/slop-media-organizer/issues/599)).
- **Look Up Tags** and **Tags from File Name** in the table take all files if a single cell is
  selected. Before, they took only the file of that cell, which you can still choose by its row
  number ([#600](https://github.com/viell-dev/slop-media-organizer/issues/600)).
- **Look Up Tags** finds the tracks of files without titles and numbers by their order, if there are
  as many files as tracks and all lengths fit
  ([#600](https://github.com/viell-dev/slop-media-organizer/issues/600)).
- **Rename Files** selects the first file with an error and says what is wrong with it. The tooltips
  of files with an error or a warning say it too
  ([#601](https://github.com/viell-dev/slop-media-organizer/issues/601)).
- The context menu of songs on a music CD only has what works there, such as **Rip Songs**, and no
  longer offers to edit or delete them
  ([#601](https://github.com/viell-dev/slop-media-organizer/issues/601)).
- The window opens as large as it was, and maximized if it was that, also after an update inside the
  app ([#587](https://github.com/viell-dev/slop-media-organizer/issues/587)).
- The AppImage uses mpv 0.42 instead of 0.40 to play audio and video, in preparation for
  [disc menus](https://github.com/viell-dev/slop-media-organizer/issues/539).
- The README starts with what the app can do and with links to the downloads, and so do the notes of
  each release. It also says how to keep the installer when Edge holds it back
  ([#598](https://github.com/viell-dev/slop-media-organizer/issues/598)).

### Fixed

- **Rip Songs** no longer uses the texts of a CD that are only a space. Before, such an artist left
  a gap in the names of the new files
  ([#596](https://github.com/viell-dev/slop-media-organizer/issues/596)).
- **Look Up Tags** also tries again when MusicBrainz is busy on a computer without IPv6. Before, it
  said that the network is unreachable
  ([#596](https://github.com/viell-dev/slop-media-organizer/issues/596)).
- **Look Up Tags** also finds an album whose title in the files ends with a part in brackets that
  MusicBrainz does not have there, such as "(Deluxe Edition)", "[Disc 2]" or the title in another
  language ([#596](https://github.com/viell-dev/slop-media-organizer/issues/596)).
- **Info** in the tag editors shows the other changes of a save at once if there is nothing else to
  show. Before, its window was empty until you turned on **Show other changes**
  ([#596](https://github.com/viell-dev/slop-media-organizer/issues/596)).

## [0.1.0-alpha.46] - 2026-12-29

**Rip Songs** repairs scratched places of a CD with the marks that many drives give for them. Both
tag editors get **Review Edits** for what is left after a save that failed for some files. On
Windows, maximized windows stay so, and windows open large enough for a scale of 125% or 150%.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. What each package needs
is the same as before, and the library, the custom tags, the settings, the playlist and the columns
stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the README explains [how to back
it up and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.46/README.md#installing-a-test-build).

### Added

- **Review Edits** in both tag editors shows what is left after a save fails because files changed
  or became unavailable. Choose which tag values to keep, try a file again or discard its edits.
  One **Undo** brings back all edits you dropped
  ([#561](https://github.com/viell-dev/slop-media-organizer/issues/561)).

### Changed

- **Convert Files** and **Rip Songs** list the songs with their new names before you have chosen a
  folder. Before, they only said that a folder has to be chosen. Warnings are right above the list,
  so that no choice moves away.
- **Rip Songs** repairs scratched places better with a drive that marks the sound that it could not
  correct, as many do. It reads such a place up to 20 times, and puts it together from the sound
  without a mark. **State** counts the readings, and names what could not be repaired even if you
  have each song read only once
  ([#572](https://github.com/viell-dev/slop-media-organizer/issues/572)).

### Fixed

- On Windows, **Convert Files** and **Rip Songs** find FFmpeg at once while other programs keep the
  whole computer busy. Before, that could take many seconds, or the app said that FFmpeg was not
  found ([#569](https://github.com/viell-dev/slop-media-organizer/issues/569)).
- **Look Up Tags** gives **Album**, **Artist** and **Label** the space that the other columns do not
  need, and the tracks to choose from are below each other
  ([#573](https://github.com/viell-dev/slop-media-organizer/issues/573)).
- The columns of **Convert Files** and **Rip Songs** stay where they are while the files are made.
  A path that is too long for **New file** now shows its end, which is the name of the file
  ([#573](https://github.com/viell-dev/slop-media-organizer/issues/573)).
- The CUE sheet beside an MP3 file that was converted from another format says that it is for an MP3
  file ([#573](https://github.com/viell-dev/slop-media-organizer/issues/573)).
- **Rip Songs** says that the drive is no longer connected if it was unplugged before a song. Before,
  the reason was only "not found"
  ([#543](https://github.com/viell-dev/slop-media-organizer/issues/543)).
- A maximized window stays maximized on Windows after theater mode and the whole screen, and a dialog
  fills the screen if you maximize it with the menu that a right-click on its heading opens
  ([#577](https://github.com/viell-dev/slop-media-organizer/issues/577)).
- The menu of the visualizer's styles no longer covers a part of the heading with a gray strip
  ([#578](https://github.com/viell-dev/slop-media-organizer/issues/578)).
- Windows open larger where the desktop has larger text, such as with a scale of 125% or 150% on
  Windows. Before, **Convert Files** cut off most names there
  ([#584](https://github.com/viell-dev/slop-media-organizer/issues/584)).
- A list to choose from has no darker box behind its text any more with the pointer over it, and some
  space before the check mark
  ([#585](https://github.com/viell-dev/slop-media-organizer/issues/585)).

## [0.1.0-alpha.45] - 2026-12-29

**Convert Files** makes copies of songs as FLAC or MP3, and **Rip Songs** makes files of the songs
of a music CD, which now also shows up on Windows. **Look Up Tags** finds an album in MusicBrainz,
with its cover. The visualizer has six more styles.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. It uses the `ffmpeg` of
your system to convert and rip, which all other packages bring along. Everything else that they need
is the same as before, and the library, the custom tags, the settings, the playlist and the columns
stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the README explains [how to back
it up and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.45/README.md#installing-a-test-build).

### Added

- **Export Template** and **Import Template** beside **Edit** in **Rename Files** and the tag wizard
  let you take one template to another computer as a JSON file. Importing adds a copy and leaves
  your other templates alone ([#556](https://github.com/viell-dev/slop-media-organizer/issues/556)).
- **Convert Files** in the context menu makes copies of songs as FLAC or MP3, with their tags,
  pictures and subtracks. Selected subtracks become files of their own. It leaves out formats that
  would only make a file larger or worse, unless you ask for them, and checks the new files. **Show
  Advanced Settings** has the bitrate and all else that there is to choose, and remembers it. The
  program FFmpeg does the work, which comes with the Windows packages and the AppImage. The new page
  **Converting Files** in the settings shows which one is used, and lets you take another one
  ([#542](https://github.com/viell-dev/slop-media-organizer/issues/542)).
- **Rip Songs** in the context menu of the songs on a music CD makes FLAC or MP3 files of them.
  **Look Up Tags** in its window finds the album, also by the lengths of the songs alone, and your
  templates name the files. Each song is read until two readings are the same, and the window says
  where they never are ([#543](https://github.com/viell-dev/slop-media-organizer/issues/543)).
- Music CDs show under **This device** on Windows as well, and play from there. The list has the
  length of each song, and the names if the CD has them
  ([#558](https://github.com/viell-dev/slop-media-organizer/issues/558)).
- **Remove from Library** in the context menu takes files that are missing or not reachable out of
  the library, such as those of a drive that will not be back. It asks first, and changes nothing on
  any drive ([#538](https://github.com/viell-dev/slop-media-organizer/issues/538)).
- **More** → **Look Up Tags** in the table and tag wizard finds an album in MusicBrainz. Check the
  matches, choose which tags to take and apply them as edits, with one **Undo** for the whole album
  ([#496](https://github.com/viell-dev/slop-media-organizer/issues/496)).
- **Look Up Tags** can also fill in MusicBrainz IDs. Save the release and track IDs to match the
  same files next time. The **MusicBrainz** group starts visible in **Tag Mapping**, with fields
  that store edits ([#496](https://github.com/viell-dev/slop-media-organizer/issues/496)).
- **Look Up Tags** shows the front cover of the chosen release from the Cover Art Archive. Check
  **Front cover** to add it to the matched files. The tags can be applied while it loads
  ([#496](https://github.com/viell-dev/slop-media-organizer/issues/496)).
- The visualizer has six more styles beside the bars, in the manner of old media players: **Wave**,
  **Fire**, **Mist**, **Star**, **Dots** and **Whirl**. Choose one with the new button in the
  heading of its panel or with a right-click on the picture
  ([#566](https://github.com/viell-dev/slop-media-organizer/issues/566)).

### Changed

- Buttons and menu items no longer end in “…”, such as **Edit Tags (wizard)** and **Rename Files**.
  In the tag wizard, the small buttons beside the tags say **Split** or **Choose** instead
  ([#537](https://github.com/viell-dev/slop-media-organizer/issues/537)).
- The name of a file without a title has the usual text color in the column **Title**. In the
  lighter color, such a video looked as if it could not be played
  ([#344](https://github.com/viell-dev/slop-media-organizer/issues/344)).
- One button in the player opens and closes the picture of a video and the visualizer, which share
  the panel below **Now Playing**. Its icon and its tooltip say which of the two it is for now, and
  each stays as you left it. The button for videos at the end of the toolbar, which was easy to miss
  after closing the panel, is gone
  ([#562](https://github.com/viell-dev/slop-media-organizer/issues/562)).

### Fixed

- **Edit Subtracks** is no longer offered for the songs of a music CD, where it cannot save any
  ([#558](https://github.com/viell-dev/slop-media-organizer/issues/558)).

## [0.1.0-alpha.44] - 2026-12-29

You can drop covers on **Edit Pictures…** or paste them there. A click in its list also selects only
one picture now, so that **Remove** no longer takes others out of the files as well.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.42` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the README explains [how to back
it up and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.44/README.md#installing-a-test-build).

### Added

- **Edit Pictures…** takes picture files that you drop on its list. **Paste** and Ctrl+V add files
  that you have copied, or a picture from a web browser or an image editor
  ([#523](https://github.com/viell-dev/slop-media-organizer/issues/523)).

### Fixed

- A click on a picture in **Edit Pictures…** selects only that one. It kept the others selected
  before, so **Remove** took them out of the files too. The list also goes to a picture that you have
  just added ([#534](https://github.com/viell-dev/slop-media-organizer/issues/534)).

## [0.1.0-alpha.43] - 2026-12-29

**Rename Files** keeps the playlists of an album working when its songs get new names. On Windows,
it also copies files from a write-protected drive instead of failing to move them.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.42`, the library index stays as it is, and you can go back to that build.
From an older one, the first start upgrades the index, and the README explains [how to back it up
and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.43/README.md#installing-a-test-build).

### Added

- **Rename Files** updates `.m3u` and `.m3u8` playlists beside the songs or in the album folder
  around the discs, even if the playlist stays there. **Copy** changes only the copy. A playlist
  whose encoding may be wrong or cannot store a new name is yellow in the preview
  ([#330](https://github.com/viell-dev/slop-media-organizer/issues/330)).

### Fixed

- **Save As…** in **Edit Pictures…** gives a picture the extension of its format on Windows, such as
  `.jpg`, if you type a name without one. Such a file did not open with a double-click before
  ([#526](https://github.com/viell-dev/slop-media-organizer/issues/526)).
- **Rename Files** on Windows copies files from a write-protected drive, such as a memory card with
  its lock on, and says so before you start. It tried to move them before, which failed at the first
  one ([#525](https://github.com/viell-dev/slop-media-organizer/issues/525)).
- The list of files in the tag wizard marks the song that you hear, as the tag editor does
  ([#529](https://github.com/viell-dev/slop-media-organizer/pull/529)).
- **Folders and file** always shows at least four rows in the template of **Rename Files**. It got
  too low for two of them with **Move and rename**
  ([#531](https://github.com/viell-dev/slop-media-organizer/issues/531)).
- **Add Tag** keeps its name in the windows for templates and computed columns if your text is
  larger than usual. With text at 150%, only dots were left of it on Linux
  ([#532](https://github.com/viell-dev/slop-media-organizer/pull/532)).

## [0.1.0-alpha.42] - 2026-12-28

You can now see and edit the covers in Matroska files too, and remove those in WebM files. **Read
and remove** also moves pictures to the metadata that stays, where a save used to drop them.

**The first start upgrades the library index, and older builds cannot open it afterwards.** Your
files, playlists, column layouts, settings and the values that only the library has stay in place.
If you may want to go back, close the app and [back up the
index](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.42/README.md#installing-a-test-build) before you update.
The first refresh then reads Matroska and WebM files again.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before.

### Added

- **Edit Pictures…** adds, replaces and removes attached pictures in Matroska files. In WebM files
  you can remove them. Only **Pictures** under **Tag Mapping** can remove them on each save
  ([#509](https://github.com/viell-dev/slop-media-organizer/issues/509)).
- The **Pictures** column shows attached pictures in Matroska and WebM files
  ([#509](https://github.com/viell-dev/slop-media-organizer/issues/509)).

### Changed

- **Read and remove** under **Metadata in Files** now moves the pictures along with the text, for
  example from the APE tag of an MP3 file to its ID3v2 tag, or from an ID3v2 tag in a FLAC file to
  its comments. **Info** lists them before you save, and **Edit Pictures…** can change them on their
  way. A picture without another place, such as a second front cover, keeps its whole tag in the
  file, and the issues of the tag editor say why. Before this, a save removed such pictures. To let
  them go, choose **Remove**
  ([#510](https://github.com/viell-dev/slop-media-organizer/issues/510)).

### Fixed

- **Edit Pictures…** can give a picture in an APE tag a description like the name of its field, such
  as `Cover Art (Front)`. The save failed before. Such a description says nothing that the type does
  not say, so it is left out
  ([#521](https://github.com/viell-dev/slop-media-organizer/pull/521)).

## [0.1.0-alpha.41] - 2026-12-28

You can now add, replace and remove the covers and other pictures in your files, for one file or a
whole album at once. There are also more tags for links and for the series that a release belongs
to.

**The first start upgrades the library index, and older builds cannot open it afterwards.** Your
files, playlists, column layouts, settings and the values that only the library has stay in place.
If you may want to go back, close the app and [back up the
index](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.41/README.md#installing-a-test-build) before you update.
The first refresh then reads files with links to the artist or to a shop in ID3 tags again.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before.

### Added

- **Links & series** on **Tag Mapping** has **Release series** and links to the recording, source,
  label, radio station, purchase information and payment page. Show the tags you want to use
  ([#494](https://github.com/viell-dev/slop-media-organizer/issues/494)).
- **Edit Pictures…** adds, replaces and removes the covers and other pictures in the selected files,
  changes their type and description, and saves them as files of their own. A new front cover takes
  the place of the old ones unless you want to keep them. It is under **More** in the tag editor, and
  opens with Enter in the **Pictures** column. The tag wizard shows the first picture of each file on
  the tab **Album**, with buttons to edit those of one file or of all. With a template of your own,
  it is on **Not in This Template** until you add **Pictures** to it. Matroska and WebM files are to
  follow ([#497](https://github.com/viell-dev/slop-media-organizer/issues/497)).

### Changed

- **Remove all unmapped fields** now leaves the fields of **Links & series** to their tags. Existing
  custom tags keep the fields they already use.
- The fields of **Pictures** under **Tag Mapping** start as **Read and write** instead of **Ignore**.
  A save still leaves every picture that you have not edited as it is. If you have chosen something
  for these fields yourself, that stays, also **Ignore**. Choose **Default** for them to edit
  pictures ([#497](https://github.com/viell-dev/slop-media-organizer/issues/497)).
- M4A, MP4 and Windows Media files get smaller when a save takes large pictures out of them. Before,
  the space stayed in the file, as it still does in MP4 files that come in fragments or are
  encrypted.

### Fixed

- Editing an ID3 comment keeps the other languages of the same description. Set the field to
  **Remove** to take them all out.
- **Artist website** and **Purchase information** keep several links in ID3. The first refresh reads
  files with these links again to find further addresses.
- **License** shows the link that MusicBrainz Picard stores in ID3. Editing the license no longer
  leaves an old link in the file
  ([#512](https://github.com/viell-dev/slop-media-organizer/issues/512)).
- An ID3v2 tag that has the same picture twice keeps both when you save the file. Before, a save
  dropped one of them.
- Pictures in ID3v2.2 tags open from the **Pictures** column also if they are neither JPEG nor PNG.
- A save does not break documents that are embedded in an MP4 file any more. If there is no room for
  the tags without moving them, it fails and leaves the file as it was.

## [0.1.0-alpha.40] - 2026-12-28

The tag editor can tap or calculate the tempo of songs, and shows everyone who worked on a song in
one list. Both work in the table and in the tag wizard. Columns can put several tags together, such
as a title with its version.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.39`, the library index stays as it is, and you can go back to that build.
From an older one, the first start upgrades the index, and the README explains [how to back it up
and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.40/README.md#installing-a-test-build).

### Added

- Computed columns put several tags together in one text, for the files and the playlist. **Full
  title** has the title with its subtitle and version. Check it in **Manage Columns**, where you can
  also make columns of your own from the same parts as the names in **Rename Files**
  ([#495](https://github.com/viell-dev/slop-media-organizer/issues/495)).
- Tap along to a song to set its **BPM**, or calculate the tempo of the selected songs. Check the
  results by ear before saving. A question mark shows which ones are unsure. You can halve or double
  the tempo of several songs at once. The tag wizard has buttons for this beside **BPM**
  ([#226](https://github.com/viell-dev/slop-media-organizer/issues/226)).
- **Edit Credits…** in the table and the tag wizard shows everyone who worked on a song in one list,
  with their role, name and instrument. For several files, it has the people that all of them share,
  and leaves everyone else as they are. A custom tag can be another role, such as an executive
  producer ([#493](https://github.com/viell-dev/slop-media-organizer/issues/493)).

### Changed

- **Rename Files** copies files that it cannot move, such as those on a CD, on a drive that can only
  be read, or in a folder that you are not allowed to change. Before, a template that moves files
  could not be used for them
  ([#507](https://github.com/viell-dev/slop-media-organizer/issues/507)).

## [0.1.0-alpha.39] - 2026-12-28

The new tag wizard is a form for thorough work on one file after another, with nearly all of its
tags on tabs that you can arrange yourself. You can also listen while you edit tags, and work with
several genres or labels as a list.

**The first start upgrades the library index, and older builds cannot open it afterwards.** Your
files, playlists, column layouts, settings and the values that only the library has stay in place.
If you may want to go back, close the app and [back up the
index](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.39/README.md#installing-a-test-build) before you update.
The first refresh then reads files with a list of musicians again.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before.

### Added

- **Edit Tags (wizard)** (Ctrl+Shift+E) opens the tag wizard: a form for one file at a time, with
  nearly all of its tags on tabs. Page Down goes to the same tag of the next file, and a closed lock
  gives all files the same value. Choose between a default and an advanced set of tabs, or make your
  own: which tabs there are, and which tags are in them and in what order
  ([#39](https://github.com/viell-dev/slop-media-organizer/issues/39)).
- Listen while you edit tags. The buttons beside **Filepath** play, pause and stop a song or play
  the previous or next row without moving the cursor or closing the cell you are editing.
- **Split Cell…** also opens tags with several values, such as **Genre** or **Label**, as a list.
  **Split Multiple Values** divides all selected cells in one step. Choose the separators and the
  names to keep whole under **Settings → Multiple Values**. **Info** shows which files can only have
  the values together, in one text.
- **Performer** shows the musicians that MP3, AAC, TTA, WAV, AIFF, DSF and DFF files list with their
  instruments, such as those from MusicBrainz Picard, and a save updates that list. It is the field
  `TMCL` under **Tag Mapping**, which a custom tag can have too
  ([#493](https://github.com/viell-dev/slop-media-organizer/issues/493)).

### Changed

- **Remove all unmapped fields** leaves the musicians in ID3 tags, as **Performer** has them now
  ([#493](https://github.com/viell-dev/slop-media-organizer/issues/493)).

### Fixed

- A value that only the library has stays when an update of the app reads more from the same file.
  Before, the library could show the value of the file until the next start, and an edit of any other
  tag in that time dropped yours
  ([#500](https://github.com/viell-dev/slop-media-organizer/pull/500)).

## [0.1.0-alpha.38] - 2026-12-28

You can now divide a recording into songs yourself, and chapters count as subtracks. Listen to a
concert, a mix or a tape, mark where each song begins, and give it a title and an artist.

**The first start upgrades the library index, and older builds cannot open it afterwards.** Your
files, playlists, column layouts, settings and the values that only the library has stay in place.
If you may want to go back, close the app and [back up the
index](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.38/README.md#installing-a-test-build) before you update.
The first refresh then reads M4A files again, and other files with chapters.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before.

### Added

- The Subtrack Editor divides a recording into songs. Mark where they start while it plays, drag the
  borders between them or type their starts, or take them from a CUE sheet. It saves them in the
  tags of the audio file, as a CUE sheet or as chapters, in a CUE file beside it, or both. **Remove
  Subtracks…** takes them away. Both commands are in the context menu of a file
  ([#258](https://github.com/viell-dev/slop-media-organizer/issues/258)).
- Chapters in MP3, WAV, AIFF, Ogg, Opus, Speex, FLAC and M4A files show as subtracks, such as those
  of an audiobook ([#258](https://github.com/viell-dev/slop-media-organizer/issues/258)).

## [0.1.0-alpha.37] - 2026-12-28

A concert, a mix or an album in one file now shows its songs as **subtracks** below it, if a CUE
sheet or Helium Music Manager says where they start. You can play, find, rate and edit them like
files. A window to divide a recording yourself is planned for the next version.

**The first start upgrades the library index, and older builds cannot open it afterwards.** Your
files, playlists, column layouts, settings and the values that only the library has stay in place.
If you may want to go back, close the app and [back up the
index](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.37/README.md#installing-a-test-build) before you update.
The first refresh then finds the CUE sheets beside your files.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before.

### Added

- The songs within one long recording are shown as subtracks if a CUE sheet with the name of the
  file, a CUE sheet in its tags or the list of Helium Music Manager says where they start. They
  play, can be found and go into the playlist like files, and the tag editor edits them and saves
  that to where they are listed. **Calculate ReplayGain** can measure each of them by itself, and
  the player shows the one that is heard while the whole recording plays. The README has a [section
  about them](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.37/README.md#recordings-with-subtracks)
  ([#258](https://github.com/viell-dev/slop-media-organizer/issues/258)).

## [0.1.0-alpha.36] - 2026-12-28

This version only has fixes. **Stop** ends the save of a large file up to the last moment, and files
that end too early no longer get wrong ReplayGain values. On Windows, context menus have their full
height, and the app stays in front after a question.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.34` or later, the library index stays as it is, and you can go back to that
build. From an older one, the first start upgrades the index, and the README explains [how to back
it up and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.36/README.md#installing-a-test-build).

### Fixed

- On Wayland, **Chapters and tracks** scrolls to the current chapter even when the list is taller
  than the screen ([#473](https://github.com/viell-dev/slop-media-organizer/issues/473)).
- On Windows, a context menu has room for all its entries each time it opens
  ([#479](https://github.com/viell-dev/slop-media-organizer/issues/479)).
- The first context menu in the list of files or in the playlist starts at its first entry
  ([#480](https://github.com/viell-dev/slop-media-organizer/issues/480)).
- **Calculate ReplayGain** could give a track or album values based on only part of a damaged file
  that ended too early ([#484](https://github.com/viell-dev/slop-media-organizer/issues/484)).
- **Stop** in the tag editor also works once a large file is copied and the drive is still writing
  the copy. The file then stays as it was
  ([#485](https://github.com/viell-dev/slop-media-organizer/issues/485)).
- On Windows, the app no longer goes behind other programs when you close a window with **Discard
  Edits** or after another question
  ([#478](https://github.com/viell-dev/slop-media-organizer/issues/478)).

## [0.1.0-alpha.35] - 2026-12-28

The tag editor shows how far the save of a large file is, and **Stop** ends it at once. Large WAV
and AIFF files need far less memory for a save. On Windows, windows, menus and tooltips no longer
get in each other's way.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.34`, the library index stays as it is, and you can go back to that build.
From an older one, the first start upgrades the index, and the README explains [how to back it up
and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.35/README.md#installing-a-test-build).

### Changed

- While the tag editor saves a file of 256 MiB or more, such as a long video, it says how much of it
  has been copied. **Stop** no longer waits for the copy to finish, and the file stays as it was
  ([#362](https://github.com/viell-dev/slop-media-organizer/issues/362)).
- Saving a large WAV or AIFF file no longer takes as much memory as the file is large, and a WAV
  file is saved in a fraction of the time
  ([#465](https://github.com/viell-dev/slop-media-organizer/issues/465)).

### Fixed

- On Windows, the app no longer goes behind other programs when you close the lyrics window, or
  another dialog, after choosing a file in it
  ([#467](https://github.com/viell-dev/slop-media-organizer/issues/467)).
- On Windows, **Maximize** in the menu of the window fills the screen, as the button does
  ([#468](https://github.com/viell-dev/slop-media-organizer/issues/468)).
- On Windows, the tooltip of a row in **Navigation**, a column heading or an issue no longer opens on
  top of the context menu ([#469](https://github.com/viell-dev/slop-media-organizer/issues/469)).

## [0.1.0-alpha.34] - 2026-12-28

You can keep folders in separate libraries, each with its own columns and sorting. You can edit
lyrics in the tag editor and save them with the default settings. **Now Playing** follows the lines
that have times.

**The first start upgrades the library index, and older builds cannot open it afterwards.**
If you may want to go back, [back up the index before
updating](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.34/README.md#installing-a-test-build).

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

### Added

- Keep folders in separate libraries. Right-click a library in **Navigation** to create, rename
  or remove one, or a library folder to move it to another library without reading the files
  again ([#64](https://github.com/viell-dev/slop-media-organizer/issues/64)).
- With several libraries, **Files** remembers the columns, their order, widths and sorting
  separately for each library, **Entire collection**, **This device** and the tag rows
  ([#64](https://github.com/viell-dev/slop-media-organizer/issues/64)).
- Tags of QuickTime videos (`.mov`), which a save writes in the same fields as in MP4 files. Texts
  that QuickTime or FFmpeg stored in another place move there with the first save
  ([#320](https://github.com/viell-dev/slop-media-organizer/issues/320)).
- The app reads the RIFF INFO fields of AVI videos and can take them out. What you enter for these
  files stays in the library
  ([#320](https://github.com/viell-dev/slop-media-organizer/issues/320)).
- Lyrics whose lines have times move with the song in **Now Playing**, and a click on a line goes
  there. They can be in the tags or in an `.lrc` file with the name of the song, whose lyrics the
  panel now shows ([#165](https://github.com/viell-dev/slop-media-organizer/issues/165)).
- A window for lyrics in the tag editor, which can also take them from a file or remove their times.
  Lyrics that you paste from another program go into one cell with all their lines
  ([#165](https://github.com/viell-dev/slop-media-organizer/issues/165)).

### Changed

- Save **Lyrics** without changing **Tag Mapping** first. Line breaks, times and semicolons stay
  in the text, and editing one language in ID3 leaves the others in the file
  ([#165](https://github.com/viell-dev/slop-media-organizer/issues/165)).

### Fixed

- Each window for splitting artists stayed in memory after it was closed.
- On Windows, a song on a network share can be rated and its tags can be saved while it plays. Until
  now, this failed with "Access is denied"
  ([#457](https://github.com/viell-dev/slop-media-organizer/issues/457)).

## [0.1.0-alpha.33] - 2026-12-28

The player has an equalizer and a visualizer. A new column shows which files have pictures and opens
them. Signing out no longer loses unsaved changes, and several bugs of the last versions are fixed.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.31` or `0.1.0-alpha.32`, the library index stays as it is, and you can go
back to those builds. From an older one, the first start converts the index, and the README explains
[how to back it up and go
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.33/README.md#installing-a-test-build).

### Added

- An equalizer with ten bands, a preamp and presets, for everything that the app plays. The button
  in the player opens it, and it is off until you turn it on
  ([#232](https://github.com/viell-dev/slop-media-organizer/issues/232)).
- A visualizer with moving bars for the low, middle and high tones of a song, in the panel that
  videos have, in the whole window or on the whole screen. The button in the player opens it
  ([#233](https://github.com/viell-dev/slop-media-organizer/issues/233)).
- Show **Pictures** in **Manage Columns** to see a file’s first picture by name and open it in
  your image viewer ([#208](https://github.com/viell-dev/slop-media-organizer/issues/208)).

### Changed

- The README now explains why some MP3 files cut from a longer recording can start with
  silence and miss the first notes
  ([#266](https://github.com/viell-dev/slop-media-organizer/issues/266)).
- The README now explains why a short Ogg Vorbis file can end early in playback or be too
  short to get a ReplayGain value
  ([#267](https://github.com/viell-dev/slop-media-organizer/issues/267)).

### Fixed

- The buttons in the heading of a panel that has another one above it, such as **Theater mode** for a
  video, only reacted to clicks on their lower half. The line above, which resizes the panel, took
  the others ([#451](https://github.com/viell-dev/slop-media-organizer/issues/451)).
- On Linux, recovering an interrupted rename could leave files under temporary names if the share
  opened in the file manager was disconnected. Recovery and **Undo Last Rename** could also report
  a drive as disconnected when it mounts on demand
  ([#338](https://github.com/viell-dev/slop-media-organizer/issues/338)).
- A save that moved a value from a file to the library could lose it if the app stopped just
  after replacing the file, for example with **Read and remove** for the only field with a title
  ([#196](https://github.com/viell-dev/slop-media-organizer/issues/196)).
- Signing out or shutting down no longer ends the app without a question while the tag editor has
  unsaved changes, or while files are renamed or measured
  ([#351](https://github.com/viell-dev/slop-media-organizer/issues/351)).
- On Windows, a file or folder directly in a network share can be deleted. Until now it stayed, with
  the issue "It was changed or replaced meanwhile"
  ([#433](https://github.com/viell-dev/slop-media-organizer/issues/433)).
- On Windows, the dialog for deleting says "Recycle Bin" where it said "trash"
  ([#433](https://github.com/viell-dev/slop-media-organizer/issues/433)).

## [0.1.0-alpha.32] - 2026-12-28

You can delete files and folders in the app, permanently or to the trash or Recycle Bin, and show
them in your file manager. **Navigation** has icons for folders and drives, and no longer has a
group for videos.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

Coming from `0.1.0-alpha.31`, the library index stays as it is, and you can go back to that build.
From an older one, the first start converts the index, and the README explains [how to back it up
and go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.32/README.md#installing-a-test-build).

### Added

- Icons for folders in **Navigation** and for **Home**, **File System** and the different kinds of
  drives under **This device**
  ([#434](https://github.com/viell-dev/slop-media-organizer/issues/434)).
- **Show in File Manager**, or **Show in Explorer** on Windows, in the context menus of files,
  folders and issues opens the folder with the file selected
  ([#432](https://github.com/viell-dev/slop-media-organizer/issues/432)).
- **Delete _n_ Files…** in the context menu of the files, **Delete Files from Disk…** in that of the
  playlist and **Delete Folder…** in **Navigation**. A dialog says how much would go and asks
  whether to move it to the trash or to delete it permanently
  ([#433](https://github.com/viell-dev/slop-media-organizer/issues/433)).

### Changed

- Choose in **Settings** under **Navigation** whether to include subfolders of library folders and,
  separately, under **This device**. The folder menu no longer has this option
  ([#436](https://github.com/viell-dev/slop-media-organizer/issues/436)).

### Removed

- The **Videos** group in **Navigation**. Videos stay in their folders and in **Entire collection**
  ([#435](https://github.com/viell-dev/slop-media-organizer/issues/435)).

## [0.1.0-alpha.31] - 2026-12-28

The app lists, plays and tags Windows Media files, and reads many old FLAC and MP3 files that it
listed as damaged before. The AppImage can show itself in the menu of your desktop.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` or later that was installed on Windows. With an older one there, run the new
installer over it. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

**The first start converts the library index, and older builds cannot open it after that.** The
README explains [how to back it up and go
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.31/README.md#installing-a-test-build).

### Added

- You can play, tag and calculate ReplayGain for Windows Media audio (`.wma`) and edit the tags of
  Windows Media videos (`.wmv`, `.asf`). A file with sound alone appears with the songs. **Tag
  Mapping** adds Windows Media fields as **Default** even to lists you have changed
  ([#319](https://github.com/viell-dev/slop-media-organizer/issues/319)).
- **Application Menu** in **Settings** shows the AppImage in the menu of your desktop, without
  another tool ([#333](https://github.com/viell-dev/slop-media-organizer/issues/333)).

### Changed

- **Copy** in the lists of issues and of other changes puts the full path of each file in the text,
  so that you can find the file by it
  ([#419](https://github.com/viell-dev/slop-media-organizer/issues/419)).
- When a DVD image has no UDF file system, **Issues** explains how to open the unpacked `VIDEO_TS`
  folder ([#425](https://github.com/viell-dev/slop-media-organizer/issues/425)).

### Fixed

- A FLAC, Ogg, Opus or Speex file with tags in an old encoding, such as Windows-1252, is no longer
  listed as damaged. It plays and shows its tags, and a save stores them in UTF-8
  ([#423](https://github.com/viell-dev/slop-media-organizer/issues/423)).
- An MP3 file is recognized if something is between its tag and the sound, such as the header of a
  WAV file or the rest of an old tag
  ([#424](https://github.com/viell-dev/slop-media-organizer/issues/424)).
- The window for one part of a file name in **Rename Files** keeps the height that you have given
  it, and on Windows it no longer keeps an empty space above its buttons after a row goes away
  ([#415](https://github.com/viell-dev/slop-media-organizer/issues/415)).
- With the AppImage on Wayland and an NVIDIA graphics card, tooltips are not stretched and dialogs
  fill their frame, if the system has the library `egl-wayland2`
  ([#431](https://github.com/viell-dev/slop-media-organizer/issues/431)).
- **Rename Files** says that it works out the new names if that takes a while, as it can on a busy
  network drive. The window was empty until they were there
  ([#430](https://github.com/viell-dev/slop-media-organizer/issues/430)).
- After an update on Windows, the app opens in front of the other windows again. The installer of the
  new version does that, so it already helps with the update to it
  ([#418](https://github.com/viell-dev/slop-media-organizer/issues/418)).
- Windows shows the comments that you save in MP3 files, and keeps them and the lyrics when you edit
  another tag in its **Properties** window. Editing there still damages ratings, ReplayGain values
  and custom tags of MP3 files, and the
  [README](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.31/README.md#editing-mp3-tags-in-windows-explorer)
  has more about that ([#427](https://github.com/viell-dev/slop-media-organizer/issues/427)).

## [0.1.0-alpha.30] - 2026-12-28

The app lists, plays and tags True Audio, TAK, FLAC in Ogg files, and WAV recordings over 4 GB. You
can look for a newer version at any time, and you can see which library folders a refresh is at.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself, and so does a copy of
`0.1.0-alpha.29` that was installed on Windows. With an older one there, run the new installer over
it. If you use the tarball, extract it over an earlier build. All of them need the same as before,
and the library, the custom tags, the settings, the playlist and the columns stay.

**The first start converts the library index, and older builds cannot open it after that.** The
README explains [how to back it up and go
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.30/README.md#installing-a-test-build).

### Added

- The library lists and plays True Audio (`.tta`) files. You can edit their tags and calculate
  ReplayGain. **True Audio** has its own choices in **Metadata in Files**
  ([#317](https://github.com/viell-dev/slop-media-organizer/issues/317)).
- You can play, tag and calculate ReplayGain for TAK files (`.tak`). Choose what to do with APEv2
  and ID3v1 tags under **TAK** in **Metadata in Files**
  ([#317](https://github.com/viell-dev/slop-media-organizer/issues/317)).
- You can play, tag and calculate ReplayGain for long WAV recordings in RF64 and BW64, including
  those over 4 GB. Choose which tags to write under **RF64 and BW64** in **Metadata in Files**
  ([#317](https://github.com/viell-dev/slop-media-organizer/issues/317)).
- You can play, tag and calculate ReplayGain for FLAC recordings in `.oga` and `.ogg` files. **Ogg
  FLAC** has its own choice for Vorbis comments in **Metadata in Files**
  ([#317](https://github.com/viell-dev/slop-media-organizer/issues/317)).
- **Check for Updates** on the page **Updates** of the settings looks for a newer version at once,
  also if the app does not look by itself. The page follows what comes of it
  ([#406](https://github.com/viell-dev/slop-media-organizer/issues/406)).
- Library folders show in **Navigation** what a refresh does with them: a spinner while it looks
  for files or reads their tags, and a clock while the folder waits for its turn. The tooltip says
  how far it is ([#383](https://github.com/viell-dev/slop-media-organizer/issues/383)).
- Library folders with the same name are told apart by the folder above them, such as `Music (old)`
  and `Music (new)`, in **Navigation**, in **Refresh All** and in the column **Folder**
  ([#384](https://github.com/viell-dev/slop-media-organizer/issues/384)).

### Changed

- A folder that you add during a refresh is in the library at once, or refused at once. Before,
  nothing happened until the refresh was over, which can take many minutes
  ([#383](https://github.com/viell-dev/slop-media-organizer/issues/383)).

### Fixed

- On a slow or busy computer, **Edit Tags** and the other commands for the selection could stay
  disabled after a click on a file while a song played
  ([#403](https://github.com/viell-dev/slop-media-organizer/issues/403)).
- Ctrl+Shift+D, which is easily pressed instead of Ctrl+D for **Fill Down**, no longer offers GTK's
  inspector, a tool for developers. Neither does Ctrl+Shift+I
  ([#405](https://github.com/viell-dev/slop-media-organizer/issues/405)).
- A refresh no longer ends with "database is locked" if you save a tag or change the settings while
  it reads files. Such a change no longer waits for seconds either if the refresh reads from a fast
  drive ([#383](https://github.com/viell-dev/slop-media-organizer/issues/383)).

## [0.1.0-alpha.29] - 2026-12-27

This build fixes saves that failed on a network share, and keeps your edits if another program has
changed a file. A new folder shows its files at once. The app lists, plays and tags AAC, Musepack
and Speex files.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself. On Windows, run the new
installer over the version that you have, for the last time: from this version on, the app offers
newer ones there too. If you use the tarball, extract it over an earlier build. All of them need the
same as before, and the library, the custom tags, the settings, the playlist and the columns stay.

**The first start converts the library index, and older builds cannot open it after that.** The
README explains [how to back it up and go
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.29/README.md#installing-a-test-build).

### Added

- The library lists, plays and tags three more kinds of audio files: raw AAC (`.aac`), as recordings
  of radio stations have, Musepack of versions 7 and 8 (`.mpc`, `.mp+`, `.mpp`) and Speex (`.spx`).
  They have rows under **Metadata in Files**. For AAC and Musepack files, the app shows the right
  length where many players do not. The documentation [says what differs from other
  files](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.29/README.md#aac-musepack-and-speex-files)
  ([#316](https://github.com/viell-dev/slop-media-organizer/issues/316)).
- A part of a file name can have several conditions in **Use this part**, joined by **and** or
  **or**, for example to write the disc only if there is an album and more than one disc. Earlier
  versions cannot read a template with several conditions
  ([#394](https://github.com/viell-dev/slop-media-organizer/issues/394)).
- On Windows, the app offers newer versions by itself, as the AppImage does. **Update** downloads the
  installer, and **Restart Now** closes the app, installs the new version and opens it again. A copy
  from the `.zip` only says where to download it. The version with this still has to be installed by
  hand ([#350](https://github.com/viell-dev/slop-media-organizer/issues/350)).

### Changed

- Looking for files on a network share takes much less time, for a new folder and for every refresh.
  In a test on Linux, 41,500 songs took 20 seconds and no longer a minute. On Windows, 4,600 songs
  took 3 seconds and no longer 32
  ([#382](https://github.com/viell-dev/slop-media-organizer/issues/382)).
- If another program changes a file that is open in the tag editor, **Save** still leaves that file
  alone, but no longer means that your edits are lost. The editor shows the new values and keeps the
  edits, and the next **Save** writes them
  ([#388](https://github.com/viell-dev/slop-media-organizer/issues/388)).
- New files show up in the list while a refresh still looks for others, and the first ones get their
  tags. The status line then says how many it has found so far. In a folder with tens of thousands
  of files on a network share, nothing changed for up to a minute before
  ([#382](https://github.com/viell-dev/slop-media-organizer/issues/382)).

### Fixed

- **Save** in the tag editor no longer fails with "File replaced or link retargeted" on a network
  share where Linux gives the files other numbers while they are open. That also happens on drives
  with FAT ([#387](https://github.com/viell-dev/slop-media-organizer/issues/387)).
- A refresh no longer reads every file on such a share or drive again each time that it was mounted.
  A file that still has its size and its time counts as unchanged. If another program has changed a
  file and kept both, use **Force refresh**
  ([#389](https://github.com/viell-dev/slop-media-organizer/issues/389)).
- Spaces that are shown as `␣` no longer disappear with fonts that do not have this symbol, such as
  Noto Sans. This was so in **Rename Files**, in the lists of joiners and replacements in the
  settings, and in the window for several artists ([#391](https://github.com/viell-dev/slop-media-organizer/issues/391)).
- The window for a part of a file name can be resized, and the text for a file that has neither a tag
  nor the one in its place has a line of its own ([#392](https://github.com/viell-dev/slop-media-organizer/issues/392)).
- Ogg Vorbis, Opus and Speex recordings with several streams in a row now show the full duration and
  average bitrate. A save changes only the first stream. For files already in the library, use
  **Refresh** with **Force refresh** to update the numbers
  ([#264](https://github.com/viell-dev/slop-media-organizer/issues/264)).

## [0.1.0-alpha.28] - 2026-12-27

This build reads and writes the tags of `.mkv` and `.webm` videos, and plays and tags DSD files, the
sound of Super Audio CDs. Saving many files on a network share takes much less time.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself. On Windows, run the new
installer over the version that you have. If you use the tarball, extract it over an earlier build.
All of them need the same as before, and the library, the custom tags, the settings, the playlist
and the columns stay.

**The first start converts the library index, and older builds cannot open it after that.** The
README explains [how to back it up and go
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.28/README.md#installing-a-test-build).

### Added

- The app reads the tags of videos in `.mkv` and `.webm` files, and a save writes them, as do
  **Calculate ReplayGain**, the heart and the stars. The picture and the sound stay as they are. The
  files get the fields that FFmpeg writes and most players show, and those of other programs, such
  as Mp3tag, are read and updated. The documentation [lists
  them](https://github.com/viell-dev/slop-media-organizer/blob/main/docs/tag-fields.md#matroska-files).
  **Metadata in Files** in the settings can keep the tags in the library only
  ([#318](https://github.com/viell-dev/slop-media-organizer/issues/318)).
- The library lists `.mka` files, and `.webm` files without a picture, as songs with tags.
- **DSD files**, which have the sound of Super Audio CDs: the library lists `.dsf` and `.dff` files,
  plays them, and saves tags into them. **Calculate ReplayGain** measures them without the noise
  that DSD has above what people can hear. The README has [the
  details](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.28/README.md#dsd-files)
  ([#315](https://github.com/viell-dev/slop-media-organizer/issues/315)).
- A value of a Matroska file in another language, such as a German title, is a field of its own with
  the code of the language, such as `TITLE@GER`. [Tag
  Mapping](https://github.com/viell-dev/slop-media-organizer/blob/main/docs/tag-fields.md#languages)
  says what happens to it.
- **Copy** in the context menu of **Library issues**, **Tag editor issues**, **ReplayGain issues**
  and **Save Information**, and Ctrl+C there, copy the text of the selected entries
  ([#379](https://github.com/viell-dev/slop-media-organizer/issues/379)).

### Changed

- Saving writes up to four files at once, which makes the most difference on a network share
  ([#362](https://github.com/viell-dev/slop-media-organizer/issues/362)).
- Saving FLAC files, and files with an APE tag such as WavPack, is several times faster on a network
  share. The audio is usually not written again if there is space for the tags. FLAC files often have
  some, and get more for later if it is not enough
  ([#362](https://github.com/viell-dev/slop-media-organizer/issues/362)).
- **Chapters and tracks** has the names of all languages with a code of two letters, such as
  Vietnamese, and no longer only of the most common ones.
- Dates without separators, such as `20171018`, show as `2017-10-18`, and a save writes them like
  that. yt-dlp writes such dates into the files that it downloads.
- If a copy-protected Blu-ray disc cannot be opened, the player says what is missing: the library
  `libaacs`, the file with keys, a key for this disc, or `libbdplus` for discs with BD+
  ([#366](https://github.com/viell-dev/slop-media-organizer/issues/366)).
- **Titles** in the menu **Chapters and tracks** leaves out titles of a disc that are shorter than
  10 seconds, which are empty, or a logo or a warning, unless the disc has no others.
- The lists in the menu **Chapters and tracks** open at the current title, chapter or track, and no
  longer at their top.

### Fixed

- An ID3v2.3 tag with the month in front of the day, as `sacd_extract` writes it, showed dates such
  as `2020-25-12`, and a save could store them. Such a date is read in the right order now, and one
  that is not possible in either order stays as it is in the file.
- A single damaged field in an ID3v2 tag no longer prevents the app from reading an MP3 or DSD file.
  A text that does not say how it is stored, as some old programs wrote it, shows, and a save
  repairs it. A field that cannot be read stays in the file as it is
  ([#378](https://github.com/viell-dev/slop-media-organizer/issues/378)).
- After a change to another video, the lists in the menu **Chapters and tracks** could still be
  those of the video before, so that a chapter led to a wrong place.
- The menu on the picture, by a right-click, had room for two items only in a long list of chapters.

## [0.1.0-alpha.27] - 2026-12-27

This build plays DVDs, Blu-ray discs and music CDs, from a drive and as images or folders in the
library. It saves tags into MP4 videos, and it is the first one that also runs on Windows.

An AppImage of `0.1.0-alpha.25` or later offers this version by itself. If you use the tarball,
extract it over an earlier build. Both need the same as before: the AppImage an x86-64 desktop with
glibc 2.39 or newer, and the tarball GTK 4.14 or newer and mpv's library as well. The library, the
custom tags, the settings, the playlist and the columns stay.

**The first start converts the library index, and older builds cannot open it after that.** The
README explains [how to back it up and go
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.27/README.md#installing-a-test-build).

**The program is called `media-organizer` now, without the prefix `slop-`**, and so are its folders
and downloads. The first start renames the folders with your library and settings. If you use the
tarball, [delete the older
program](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.27/README.md#builds-with-the-former-name) after the
update.

[A test request](https://github.com/viell-dev/slop-media-organizer/issues/360) shows what is new
and asks how it looks and feels.

### Added

- **Windows**: the app also runs on 64-bit Windows 11, and on the last version of Windows 10
  (22H2). There is an installer, which adds the app to the Start menu and updates and removes it,
  and a `.zip` to unpack. Both have all libraries in them. The app does not look for newer versions
  there, and screen readers cannot read it. The README explains [installing
  it](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.27/README.md#windows), and says where else Windows
  differs ([#326](https://github.com/viell-dev/slop-media-organizer/issues/326),
  [#336](https://github.com/viell-dev/slop-media-organizer/issues/336)).
- Videos show subtitles that are in files of their own beside them, such as `Concert.srt` or
  `Concert.sv.srt` for `Concert.mkv`. **Chapters and tracks** lists them with the others
  ([#348](https://github.com/viell-dev/slop-media-organizer/issues/348)).
- The library lists DVDs and Blu-ray discs that are an `.iso` image or a folder with `VIDEO_TS` or
  `BDMV`, each as one row. They play from the player and the playlist, and **Titles** in the menu
  **Chapters and tracks** goes to the other videos on the disc, such as an interview. The README
  explains [what they
  need](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.27/README.md#dvds-and-blu-ray-discs)
  ([#348](https://github.com/viell-dev/slop-media-organizer/issues/348)).
- Discs in a drive are listed under **This device** and play: DVDs, Blu-ray discs, discs with files,
  and music CDs, with the names of the songs if the CD has them. The README explains [what they
  need](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.27/README.md#discs-in-a-drive)
  ([#353](https://github.com/viell-dev/slop-media-organizer/issues/353)).
- A save writes the tags of videos into `.mp4` and `.m4v` files, as do **Calculate ReplayGain**, the
  heart and the stars. Values that only the library has so far go into the file when its tags are
  saved again. A save makes a copy of the file first, which takes time and space for a video of many
  gigabytes. **MP4 video** under **Metadata in Files** in the settings can keep the tags in the
  library only ([#320](https://github.com/viell-dev/slop-media-organizer/issues/320)).
- The library lists videos ending in `.vob`, and the recordings of cameras that are in a folder
  named `BDMV`.

### Changed

- On Linux, the program, its folders in `~/.local/share` and `~/.config`, the tarball and the
  sources for the AppImage are called `media-organizer` or `Media_Organizer`, without `slop-`, which
  only the repository has. The app is `io.github.viell_dev.MediaOrganizer` for desktops, so pinned
  icons, shortcuts and window rules have to be set up again. An AppImage updates as before
  ([#343](https://github.com/viell-dev/slop-media-organizer/issues/343)).
- A tag that outgrows its space in an M4A file gets some room to spare, so that the next edits do
  not move the sound again. Tags can also grow in fragmented files that end in an index of their
  fragments, which the app refused before.
- **Metadata in Files** calls the MP4 format of songs **MP4 audio**.
- The app says **file** instead of **song** where it can also be a video or a podcast, such as in the
  playlist, and **panel** only for the parts of the main window
  ([#345](https://github.com/viell-dev/slop-media-organizer/issues/345)).
- The player says **Opening…** if a file takes more than a second to open, such as one on a disc.
- Only one copy of the app can have the library open. It says so if another one does, also where
  the desktop has no message bus that would bring the open window forward.
- A refresh skips the folders `$RECYCLE.BIN` and `System Volume Information`, which Windows has on
  each drive.

### Fixed

- A save of an M4A file wrote some small numbers longer than other programs do, such as the type of
  the file that iTunes stores. FFmpeg, and players that use it, then took them for zero. The next
  save of such a file puts them right.
- Songs in fragmented MP4 files, which some downloads are, had no duration, or only that of their
  first part. **Force refresh** corrects it for files that the library already has
  ([#324](https://github.com/viell-dev/slop-media-organizer/issues/324)).
- The player cut most of the text off that says why a file cannot be played. It now has up to three
  lines for it.
- If a drive went away while its files were being renamed, some of them could keep hidden names. The
  app now puts them back, or finishes the rename, once the drive is there again.
- On a Samba share, Windows no longer hides files and folders that swapped names in a rename, or only
  got other capitals. To show those that it hides already, turn off **Hidden** in their
  **Properties** ([#368](https://github.com/viell-dev/slop-media-organizer/issues/368)).
- The AppImage only knew the drives that another program had opened. It now shows and opens the
  others as well, if the desktop has gvfs.
- Files that **Rename Files** copied from a disc could not be edited, as the disc says so of all its
  files.
- **Calculate ReplayGain** measured files that have no place for the values, and only then said so.
- The window with the notes of a new version cut off the end of long lists of file name extensions.

### Known limits

- The app writes tags only into MP4 videos. Those of other videos and of discs stay in the library,
  and it does not read the tags inside other videos yet
  ([#320](https://github.com/viell-dev/slop-media-organizer/issues/320)).
- Discs play without their own menus. Songs that **Rename Files** copies from a music CD are `.wav`
  files without tags, and Windows does not list music CDs.

## [0.1.0-alpha.26] - 2026-12-27

This build lists and plays videos, such as music videos, recordings and concerts.

An AppImage of `0.1.0-alpha.25` offers this version by itself. If you use the archive, extract it
over an earlier build. Both need the same as before: the AppImage an x86-64 desktop with glibc 2.39
or newer, and the archive GTK 4.14 or newer and mpv's library as well. The library, the custom tags,
the settings, the playlist and the columns stay.

**The first start converts the library index, and older builds cannot open it after that.** The
README explains [how to back it up and go
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.26/README.md#installing-a-test-build).

[A test request](https://github.com/viell-dev/slop-media-organizer/issues/344) shows what is new
and asks how it looks and feels.

### Added

- The library lists videos: files ending in `.asf`, `.avi`, `.flv`, `.m2ts`, `.m4v`, `.mkv`, `.mov`,
  `.mp4`, `.mpeg`, `.mpg`, `.mts`, `.ogv`, `.ts`, `.webm` or `.wmv`. The column **Resolution** has
  the size of their picture, and **Videos** in the **Navigation** panel lists them all. They can be
  rated, put in the playlist and renamed like songs.
- Videos play in the new **Video** panel below **Now Playing**, in a theater mode that fills the
  window, and on the whole screen (F11, or a double-click on the picture). The README explains [how
  to use them](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.26/README.md#playing-videos).
- **Chapters and tracks** in the **Video** panel goes to a chapter, and chooses the sound track and
  the subtitles. Marks above the track in the player show where chapters start, also those of
  audiobooks.

### Changed

- The column **Title** shows the file name in a lighter color where a file has no title.
- **ReplayGain** uses the values that the library shows, so also those that only the library has.
  They no longer need a peak value with mpv older than 0.40.
- An MP4 file with a video is a video whatever it is named, such as `.m4a`.

### Fixed

- The app crashed as soon as it listed a file, on desktops without an accessibility service. Those
  that you set up yourself, such as with a window manager, can lack one
  ([#341](https://github.com/viell-dev/slop-media-organizer/issues/341)).

### Known limits

- The app does not write into video files. Their tags, ratings and ReplayGain values stay in the
  library, and of the tags inside videos, it only reads those of MP4 files.
- DVDs, Blu-ray discs and their images are not listed yet, nor are subtitles in files of their own
  beside a video ([#320](https://github.com/viell-dev/slop-media-organizer/issues/320)).

## [0.1.0-alpha.25] - 2026-12-27

This build also comes as an AppImage: one file that has everything in it, and that updates itself
from now on. It is the easiest way to use the app. Download `Media_Organizer-x86_64.AppImage` below,
and see [the README](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.25/README.md#the-appimage) for how to start
it.

The AppImage needs an x86-64 desktop with glibc 2.39 or newer, as Ubuntu 24.04, Debian 13, Fedora 43
and Arch Linux have it. The tarball needs the same as `0.1.0-alpha.24`, and is extracted over an
earlier build to update. Both use the library, the custom tags, the settings, the playlist and the
columns that you have. The library index stays as it is, so you can go back to `0.1.0-alpha.24` at
any time. An update from `0.1.0-alpha.22` or earlier converts the index, which older builds cannot
open then.

### Added

- An **AppImage**, which is one file with everything that the app needs. It runs on desktops with
  glibc 2.39 or newer, and needs no GTK or mpv from the system. The README explains [how to use
  it](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.25/README.md#the-appimage).
- The AppImage can update itself. It looks for a newer version when it starts, and once a day. An
  **Update** button in the title bar then shows what is new, and puts the new version in the place
  of the old one. **Updates** in **Settings** can turn this off.
- `slop-media-organizer --version` prints the version.

### Changed

- The app has an icon of its own in the application menu.

### Fixed

- With GTK 4.18 and older, as in Ubuntu 24.04 and Debian 13, icons were as large as their buttons.
- The app can play files with an mpv that was built without support for scripts.
- The app ended with an error if you logged out while it was open and the session bus ended before
  it.
- **Undo Last Rename** deleted a copy, and with it the changes to its tags that only the library
  had. Such a copy stays now, like one whose file has changed
  ([#334](https://github.com/viell-dev/slop-media-organizer/issues/334)).

## [0.1.0-alpha.24] - 2026-12-26

This build can name files after their tags, and sort them into folders.

It needs the same as `0.1.0-alpha.23`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the columns stay. An update from `0.1.0-alpha.22` or earlier converts the
library index, which older builds cannot open then. The README explains [installing, updating and
going back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.24/README.md#installing-a-test-build).

[A test request](https://github.com/viell-dev/slop-media-organizer/issues/328) shows the new windows
and asks how they look and feel.

### Added

- **Rename Files** (F2) names the selected files after their tags, and can move or copy them into
  folders that are named after tags. The new names show as a tree first, with what is in the way in
  red. **Loose Tracks** and **Albums** come with the app, and you can put together templates of your
  own, one step for each folder and one for the file name. Covers, lyrics, CUE sheets and other
  files go along. Either all files get their new names or none, and **Undo Last Rename** puts them
  back, also after you have closed the app.
- **Renaming Files** in **Settings** lists the characters that file names cannot have, and what
  takes their place.

## [0.1.0-alpha.23] - 2026-12-26

A tag that you have changed under **Tag Mapping** now gets the fields that later versions add, and
each field has a **Default**. The library also lists audiobooks, MP2 files and MP4 files with only
sound.

**The first start converts the library index, and older builds cannot open it after that.** Back it up
first if you may want to go back. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.23/README.md#installing-a-test-build). Nothing else about
updating has changed: extract the build over an earlier one, and the library, the custom tags, the
settings, the playlist and the columns stay. It needs x86-64 Linux with GTK 4.14 or newer, glibc 2.39
or newer and mpv's library.

### Added

- **Default** is a choice for each field in **Edit Tag**, and for whole tags under **Set All
  Fields** in **Tag Mapping**. A field on **Default** follows the app, also when a later version
  changes it. A new column says what the default is, so you still see it after you have picked
  something else.
- **Reset All** in **Edit Tag** puts all fields of the tag on **Default**.
- The library lists audiobooks (`.m4b`), `.mp4` files with only sound, and `.mp2` files. It finds
  them when it opens. Saving an audiobook keeps its chapters. An `.mp4` file with video is not listed
  yet.
- **File format** shows **MP2** for such a file, also if it is named `.mp3`. If the library already
  has files like that, use **Force refresh** once to see it.

### Changed

- If a later version of the app has more fields for a tag that you have changed, they come into its
  list as **Ignore**, where you can pick **Default** for them, or as **Remove** while a save removes
  all unmapped fields. Until now, a changed tag never got them. A tag that you have not changed gets
  them as **Default**, and uses them at once.
- **Default** and **Reset All** take the place of the option **Use the built-in fields**.
- The fields that come with the app stay in the list of their tag. To give one to another tag,
  choose **Ignore** for it. The button **Remove** is for the fields that you have added.
- Values in the sample file that do not count are gray in **Edit Tag**, and their tooltip says why.
  This takes the place of the check marks under **Used**.
- **Tag Mapping** calls a tag that you have not changed **Default** instead of **Built-in**.
- Tooltips are inverted in the app's own theme: dark in light mode, and light in dark mode.

## [0.1.0-alpha.22] - 2026-12-26

This build is about how the window looks and behaves: panels keep the size that you chose, a favorite
is easier to tell from other songs, tooltips stand out, and the column **File format** shows what is
inside a file.

It needs the same as `0.1.0-alpha.21`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the columns stay. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.22/README.md#installing-a-test-build).

There are two questions about the look of [tooltips](https://github.com/viell-dev/slop-media-organizer/issues/305)
and of [**Edit Tag**](https://github.com/viell-dev/slop-media-organizer/issues/306), with examples to pick from.

### Added

- **Title** and **Album** in **Now Playing** show the subtitle and the version too while the pointer
  is over them, as in `Title - Subtitle (Version)`.

### Changed

- The column **Format** is now **File format** and shows the extension that a file should have by its
  content: MP3, FLAC, Ogg, Opus, M4A, WV, APE, WAV or AIFF. The player shows the same names.
- The heart in the player is an outline until the song is a favorite. It was filled in either case,
  so that a white one in dark mode looked like a favorite.
- Tooltips have a border and the background of the lists, so that they stand out from the window.
- The command under the pointer in a menu has the color of a selected row, not a pale gray one.
- In a narrow window, the player leaves out the visualizer, the equalizer and the time one after the
  other, and the search field shares the last line of the toolbar where it fits.
- The part of **Edit Tag** that scrolls has a line above and below it. **Use the built-in fields**
  has a tooltip that says what it does.

### Fixed

- **Now Playing** in the example in **Appearance** has its background down to the end.
- A panel that had to get smaller for a while, as in a narrow window, gets its size back. The files
  are the first to get smaller, and the app only remembers a size that you chose.
- The seek track, **Shuffle**, **Repeat** and **Crossfade** no longer go away in a narrow window
  while a song of over an hour plays.
- The playlist starts with room for ten songs with every font.

## [0.1.0-alpha.21] - 2026-12-25

This build adds favorites and ratings, which a click in the player saves in the file. **Date** and
**Release date** are one tag, and many small parts of the window are closer to the agreed design.

It needs the same as `0.1.0-alpha.20`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the columns stay. The first start converts the library index, which older
builds cannot open then. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.21/README.md#installing-a-test-build).

### Added

- **Favorite** is a new tag, with a heart in the player and in the lists. A click on the heart in the
  player saves it in the file at once. **Favorite** in the navigation pane lists the favorites.
- Songs can be rated from 0.5 to 5 stars in the player, which saves that in the file at once too. The
  lists show the stars, and **Rating** in the navigation pane has a row for each half star. The tag
  editor takes any number from 0 to 5, such as `3.7`.
- The desktop's media controls can move within a song and show the same cover as the player.
  The player also looks for a cover in the song's folder when it has no readable embedded cover.
- **Edit Tag…** can look for a sample file for one field. **Find Sample with This Field** in the
  context menu of a field, such as `TXXX:LABEL`, shows the next file of the library with something
  in that field, and which one it is, such as "3 of 128".

### Changed

- **Rating** shows stars from 0 to 5 and is stored in `FMPS_RATING`, as a number from 0 to 1. Fields
  that other programs use, such as `RATING`, `rate` and `POPM`, are ignored at first, as they do not
  agree on a scale. The app [can read them as
  stars](https://github.com/viell-dev/slop-media-organizer/blob/main/docs/tag-fields.md#favorites-and-ratings)
  if you turn them on under **Tag Mapping**.
- The presets **Files Simple**, **Files Advanced** and **Playlist Simple** have **Favorite** before
  **Rating**.
- The icons of the player have a bit more room between them, and its second line is left out if there
  is nothing in it.
- **Date** and **Release date** are one tag now, called **Release date**. It shows the date that a
  file has for its release, such as `RELEASEDATE` or `TDRL`, or else its plain date, such as `DATE`
  or `TDRC`. If one of them is a more exact form of the same date, it shows that one. **Year**,
  **Month** and **Day** are called **Release year**, **Release month** and **Release day**. Columns,
  file name patterns, chosen fields and dates that only the library has carry over.
- A save stores the release date in the plain date too, which most programs read, and in each field
  for the release that the file has. This replaces a plain date that differs, also without an edit
  of the date, and **Info** lists it. The README explains [how to use the plain date for something
  else](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.21/README.md#release-date-and-recording-date), such as
  the date of a recording.
- **Release date** also has the field `RELEASE DATE`, with a space, in Vorbis comments, APE and M4A.
  CUETools and CUERipper write it.
- Dates with other separators, such as `2017/10/18`, show as `2017-10-18`, and a save writes them like
  that, with a `T` before a time. **Info** lists it. This goes for **Release date**, **Original date**
  and **Recording date**.
- Lists in dialogs, such as **Tag Mapping**, **Manage Columns** and **Issues**, have free space for
  their scrollbars, which no longer cover the ends of values.
- **Fill with Value**, **Auto-number**, **Find and Replace**, **Tags from File Name**, **Split
  Cell**, **Never Split** and **Add Custom Tag** each have an icon of their own in their window.
- The window with the problems of the tag editor is called **Tag editor issues**, and that of
  **Calculate ReplayGain** is called **ReplayGain issues**.
- The example in **Appearance** shows the column headings of the lists, with lines between its parts.
- The pointer turns into a hand over buttons above the lists, the × of windows and panels, and the
  grips in **Manage Columns**. The path and the buttons below the tag editor take less room.

### Fixed

- A click on the magnifier goes to the search field.
- Following a value in **Now Playing** opens the navigation pane if it was closed.
- A preset can no longer be called **Custom**, or like one that comes with the app in other letter
  case.
- Tall covers in **Now Playing** are no higher than wide, so that the tags below them stay in view.
  Screen readers name the album of the cover.
- Values in **Now Playing** that take several lines no longer shift the ones below them out of line
  with those beside them.
- The divider in the toolbar above the files is no longer at the start or end of a line when the
  buttons take several.
- The buttons that show and hide panels no longer say **Show** for a panel that is there.
- Long names of presets, tags and columns no longer make windows wider. Names that are cut off show
  in full in a tooltip.
- Dragging from a check box in **Manage Columns** no longer moves the column.
- The example in **Appearance** shows the stripe under the outline of the playing song, as the list
  of files does, when **Files** and **Playlist** have the same color.
- **Save** in **Save preset** is gray until there is a name that can be used.
- Dates in ID3 tags that are not written as ID3 has them, such as `2017/10/18` or `2004-6-5`, are read
  in full. The app left them out or only had the year, and refused WAV and AIFF files with one, with
  an empty date, or with a whole date in `TYER`. The next refresh reads files with ID3 tags again.
- **Release year** in the bar, the playlist and the list of files is no longer empty for files that
  only have a year of the release, such as `RELEASEYEAR`.

## [0.1.0-alpha.20] - 2026-12-25

This build calculates ReplayGain for tracks and whole albums from the list of files, and saves it in
one step. Rows in the tag editor and songs in the playlist can be dragged to another place.

It needs the same as `0.1.0-alpha.19`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the columns stay. An update from `0.1.0-alpha.15` or earlier converts the
library index, which older builds cannot open then. The README explains [installing, updating and
going back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.20/README.md#installing-a-test-build).

### Added

- Songs in the playlist can be dragged to another place, from anywhere on their row.
- Rows in the tag editor can be moved: drag them by their number, press Alt+Up and Alt+Down, or use
  **Move Rows Up** and **Move Rows Down** under **More**. This puts files in order before
  **Auto-number**, for example.
- Dragging over cells in the tag editor selects them, as Shift+click does.
- **Calculate ReplayGain** has **Tracks and Albums** and **Albums**. They find the albums among the
  selected files by their tags, and measure each of them.
- **Calculate ReplayGain** is also in the context menu of the cells in the tag editor.
- **Info** in the tag editor lists the edits in hidden columns, with the old and the new values.

### Changed

- **Calculate ReplayGain** in the menu of the selected files no longer opens the tag editor. It asks
  first, then measures the files and saves the values. **Each Track** is called **Tracks** now.
  **Selection as One Track** and **Selection as One Album** are only in the tag editor.
- In the tag editor, **Calculate ReplayGain** no longer shows the columns that it fills in. Hidden
  ones stay hidden.
- Shift+click on a heading in the tag editor selects the column. Ctrl+click still adds it to the
  sort.
- F4 opens the choices or the names of a cell in the tag editor. That was Alt+Down, which moves rows
  now.
- Files are listed by their folder and then by their name. Those of a subfolder no longer come
  between the files of the folder that it is in.
- Songs of a sorted playlist can be moved. The order that is shown then becomes the one in which
  they play.

### Fixed

- A double-click on the right edge of a heading fits the column at the first try. A tiny movement of
  the pointer, or a scrollbar that appeared, counted as a drag before.
- Files that a refresh finds are listed where their folder and name put them. They were at the end of
  the list until the app started again.
- Editing a text of more than 64 KiB in its cell could cut off its end. The editor now says that the
  text is too long and leaves the cell as it is. **Fill with Value** and **Find and Replace** check
  what you enter as well.
- Saving tags could break playback in fragmented M4A files or erase unrelated QuickTime fields. The
  app now refuses these unsafe edits and leaves the file unchanged.

## [0.1.0-alpha.19] - 2026-12-25

This build can calculate ReplayGain, so that you no longer need another program to even out the
volume of your songs, and lets songs go over into each other with a crossfade, if you turn it on.

It needs the same as `0.1.0-alpha.18`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the columns stay. An update from `0.1.0-alpha.15` or earlier converts the
library index, which older builds cannot open then. The README explains [installing, updating and
going back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.19/README.md#installing-a-test-build).

[A test request](https://github.com/viell-dev/slop-media-organizer/issues/269) shows both and asks how
they sound and feel.

### Added

- **Calculate ReplayGain** measures how loud files are and fills in the tags that even out the volume.
  It is in the menu of the selected files, and under **More** in the tag editor. It measures each
  track on its own, or the selection as one track or one album. One track is for songs that run into
  each other, so that the volume does not change between them.
- **Crossfade** in the player bar starts the next song while the current one ends. It is off until you
  turn it on. **Settings** has its length, and whether it is also between songs that follow each
  other on an album, which play without a gap otherwise.

### Changed

- **Track gain**, **Track peak**, **Album gain** and **Album peak** can be edited without a change in
  the settings. A save also adds them to a file that has the same values only in other fields, such
  as the R128 gains of Opus files. Fields for which you chose something on **Tag Mapping** stay as
  you have them.
- The columns of the ReplayGain tags start as wide as their values.
- Showing another column keeps the selected cells in the tag editor, and does not add its own.

### Fixed

- With **ReplayGain**, the last tenth of a second of a song no longer has the volume of the next one.
- **ReplayGain** by album also works for Opus and WavPack files that only have values for the album.

## [0.1.0-alpha.18] - 2026-12-25

This build has what came out of the first look at the new design: dialogs in the color of their
panel, column presets that every list offers, tags for the version and the subtitle of an album, and
a link for each artist in **Now Playing**.

It needs the same as `0.1.0-alpha.17`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the columns stay, but **save your own column presets again**, as those of
`0.1.0-alpha.17` are not taken over. An update from `0.1.0-alpha.15` or earlier converts the library
index, which older builds cannot open then. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.18/README.md#installing-a-test-build).

### Added

- Tags for the **Album version**, such as `Deluxe Edition`, and the **Album subtitle**. The version
  is in the field `ALBUMVERSION`, which other programs use too, and is also read from
  `MusicBrainz Album Comment`.

### Changed

- All column presets are offered for the files, the playlist and the tag editor, also those that you
  save yourself. The built-in ones have other columns, and **Playlist Advanced** is gone. The tag
  editor starts with **Tag Editor Simple** now. Columns that you changed stay as they are, and other
  lists start with their simple preset.
- The ReplayGain tags are named **Track gain**, **Album gain** and so on, without **ReplayGain** in
  front, and can be chosen as columns without showing them on **Tag Mapping** first.
- A dialog has the color of the panel it belongs to in all its parts: hovered and pressed buttons,
  check boxes, selected rows, focused fields and menus. **Settings**, **Edit Tags** and **Library
  issues** go with the files, **Refresh** with the navigation pane, and **Manage Columns** with its
  list. The player goes with the playlist.
- **Now Playing** has a link for each name of an artist that is split, within the text of the artist,
  such as `Nora Vale feat. Tom Reed`. Tags without a value stay in view and say **(empty)**.

### Fixed

- An open context menu of the playlist closes when the next song starts. **Remove from Playlist**
  could remove that song instead of the one the menu was opened for.
- A drag of the player's track that lasts into the next song no longer moves that song too.
- The player's track can no longer be moved after a paused song has come to its end, where that had
  no effect.
- **Now Playing** links to the main release type of a song, such as **EP**, in whatever order the file
  has its types. The group **Release type** of the navigation pane also tells types apart that a file
  has in one value, such as `EP; live`.
- A desktop that sets the volume the player had before it was muted has it heard again.
- A song that is stopped in the middle of a drag of the track shows its start again.

## [0.1.0-alpha.17] - 2026-12-24

The app has a design of its own: panels with their own colors, light and dark, a player with the
cover of the song, **Now Playing**, presets for columns, and new dialogs. The README explains [the
settings for the look](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.17/README.md#settings) and [columns and
presets](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.17/README.md#columns-and-presets). [A test
request](https://github.com/viell-dev/slop-media-organizer/issues/242) shows the new parts and asks
how they look and feel. Buttons that are dim whatever you select, such as **Rename files** and the
stars, are for features that are still to come.

It needs the same as `0.1.0-alpha.16`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings and the playlist stay, and **your column layouts start over**. An update from
`0.1.0-alpha.15` or earlier converts the library index, which older builds cannot open then. The
README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.17/README.md#installing-a-test-build).

### Added

- The app has its own look, with a color for each panel, compact striped lists and its own icons.
  The new **Appearance** page of the settings chooses the theme, light or dark, the panel colors and
  whether the title bar has window buttons. **System default** follows the desktop between light and
  dark, also while the app is open.
- The player shows the cover of the song, its genre, bitrate and format, and its place in the
  playlist. Its track goes to another place in the song.
- **Now Playing**, on the right, has the cover, the tags and the lyrics of the song. A click on an
  artist, title, album, year, genre or release type lists every file of the library with it.
- The speaker beside the volume mutes the sound (Ctrl+M).
- The file list marks the file that is played with a ▶, and with the color of the playlist if it is
  in there. Drag over rows of the file list to select them.
- The heading of a column has a context menu with **Manage Columns…** and **Reset Columns**.
- The files, the playlist and the tag editor each have a simple and an advanced preset of columns.
  **Manage Columns** chooses between them, and can save, overwrite and delete presets of your own.
- The navigation pane has two more groups. **Recording year** leads to files by the year of their
  **Recording date**, and **Release type** to albums, EPs, live albums and other types. Settings →
  **Navigation** can hide and move them like the others.

### Changed

- The window is arranged in panels with a heading and a toolbar each. The commands of the former menu
  are in the toolbars and context menus, and × hides the navigation pane and the playlist. The app
  remembers which panels are shown and their sizes. The playlist is shown from the start.
- The player has larger buttons and names the artist before the title. Where it has little room it
  leaves out whole fields.
- **All files** is now **Entire collection**, and **Locations** is **This device**. **Include
  Subfolders** moved to the context menu of a folder.
- The groups of the navigation pane have icons, and names line up whether or not a row can be
  expanded.
- The playlist selects each song that starts and brings it to the middle once. It no longer scrolls
  back to that song after another sort order or a random one.
- The ▶ of the current song and the mark of a song that cannot be played are beside the number of
  the song instead of in its place.
- **Manage Columns** can select several columns, and move them together with buttons, Alt+Up and
  Alt+Down or by dragging.
- **Reset Columns** asks whether to restore the default preset, the widths or both.
- The files and the playlist start with fewer columns, in a new order that begins with the artist
  and the title. Columns are wider at first, except for durations, dates and the numbers of tracks
  and discs, which are as wide as their values need.
- Dialogs have a large heading that stays in place, and always an × to close them.
- The tag editor opens at 90% of the width and 80% of the height of the main window, and shows the
  path of the file that the cursor is on. **Undo**, **Redo** and **More** are below the table at the
  left, and **Cancel** and **Save** at the right. **More** takes the place of the **Edit** menu, and
  what was in the **Columns** menu is in the context menu of the cells.
- The issues of the library open in a window of that name, without an issue selected at first. Its
  context menu has **Show in List**.
- **Your column layouts start over.** The first start after the update shows the default columns
  and widths of each table. Arrange them again with **Manage Columns**.

### Removed

- **Refresh All…** is not offered while a folder under **This device** is chosen, where **Refresh**
  lists that folder again. The context menu of a library folder can refresh it from there.

## [0.1.0-alpha.16] - 2026-12-21

You can now see everything that a save changes before you save, **Tag Mapping** is a table in which
you can hide tags, and fields that said `(data)` show what is in them. The README explains [the
tag editor](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.16/README.md#the-tag-editor) and [the advanced
settings](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.16/README.md#advanced-settings). [A test
request](https://github.com/viell-dev/slop-media-organizer/issues/219) shows the new parts and asks
how they look and feel.

It needs the same as `0.1.0-alpha.15`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The first start converts the library
index, and the app then reads every file again in the background. The library, the custom tags, the
settings, the playlist and the column layouts stay. **Older builds cannot open the converted
index.** If you may want to go back, close the app and copy the index before you update. The README
explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.16/README.md#installing-a-test-build).

### Added

- Choose **Release type**, **Release status** and **Medium** from a list in the tag editor with
  Alt+Down or the button in the cell. Each choice can change several selected cells at once.
- **Edit Tag…** lists ID3v2 frames by owner. For example, you can now remove one program's
  private frames and keep the rest, or read a peak value into a custom tag. **MusicBrainz
  recording ID** reads the identifier that Picard stores in MP3 files. **Relative volume** and
  **iTunes album ID** can have columns.
- **Edit Tag…**, **Issues** and the list of other changes show numbers, text or a description
  of the data. **Edit Tag…** also shows the type, format and size of each picture in the sample
  file. The first refresh after the update reads every file again. Existing choices for whole
  frames still apply to their owners.
- The information button in the tag editor lists values that only the library has, including those
  in hidden columns. Turn on **Show other changes** to see what else a save changes in each file,
  including metadata conversions, shortened values and removed fields.

### Changed

- The app now reads the release numbers from Helium Music Manager that it used to ignore.
  It shows them as words in **Release type**, **Release status** or **Medium**. A save writes
  the words to the usual fields.
- Helium's artist fields with bars move from **Artist names** to **Artist split**. When the
  text matches **Artist**, a save copies the split and names to the app's fields where the
  file can hold them. If you chose to write Helium's artist or release number fields, that
  choice becomes **Read only**.
- **ReplayGain track gain** and **ReplayGain album gain** now include R128 gains in dB.
  The first start moves the R128 fields and library values to those tags.
- **Save** upgrades APEv1 tags to APEv2 and MP4 genre numbers to names even without an edit
  when their metadata is set to **Read and write** or **Read and update**.
- **Tag Mapping** shows what a save does, groups related tags and lets you hide a tag throughout the
  app without changing its fields. Tags in the seven groups start hidden unless already in use.
  Clear **Hidden** in **Settings** → **Advanced** → **Tag Mapping** to make them available again.
  Showing a tag restores its column and search choices.
- **Edit Tag…** shows column headings and marks the fields used in the sample file. An artist's
  text, names and split share one row in **Tag Mapping** and one dialog. **Set All Fields** applies
  to them together.

## [0.1.0-alpha.15] - 2026-12-21

Pictures, ReplayGain, MusicBrainz identifiers, ratings, lyrics and other data that files often
have now belong to tags of their own, so you can keep or remove each of them, and **Set All
Fields** chooses for many tags at once. The README explains [where files store a
tag](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.15/README.md#where-files-store-a-tag). [A test
request](https://github.com/viell-dev/slop-media-organizer/issues/195) shows the new parts and asks
how they look and feel.

It needs the same as `0.1.0-alpha.14`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the column layouts stay, and the library index needs no conversion.
`0.1.0-alpha.14` can still open it, but takes the fields of the new tags out of your files if you
use **Remove all unmapped fields** there. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.15/README.md#installing-a-test-build).

### Added

- **Tag Mapping** has 48 more tags, including pictures, ReplayGain, MP3Gain, MusicBrainz,
  AcoustID and iTunes identifiers, ratings and lyrics. Text and numbers start as **Read only**
  and binary fields as **Ignore**. The 42 new columns start hidden. Ratings and lyrics show
  the text that files have, without a star scale or a lyrics panel.
- Select several tags in **Tag Mapping** and choose **Set All Fields** to change all their
  fields at once.

### Changed

- **Remove all unmapped fields** leaves the [newly mapped fields](./docs/tag-fields.md)
  alone. To delete them too, select their tags and choose **Set All Fields** → **Remove**.
  The new fields of **Release type**, including `RELEASE_TYPE`, start as **Ignore** so a
  save does not copy them into the main field.
- **Save removes values** lists values that leave the file even when the library keeps them.
  Outside the library, **Read and remove** for a whole kind of metadata can now leave it in
  place when nothing else can store a value, such as ReplayGain in APE. **Save leaves values**
  lists it. Choose **Remove** to take it out.
- Existing libraries use the fields already in the index. No conversion or refresh is needed.
  A new built-in tag such as **Rating** may share a name with an earlier custom tag. The custom
  tag keeps its fields and file-name placeholder. The built-in tag gets a numbered placeholder.
  Removing the custom tag returns its fields to the built-in tag only if that tag still uses
  its default list. A list you chose with **Edit Tag…** or **Set All Fields** stays as chosen.

### Fixed

- A save no longer stops early at a FLAC or Ogg file whose old `COVERART` field holds a picture of
  fewer than 8 bytes. ([#201](https://github.com/viell-dev/slop-media-organizer/issues/201))

## [0.1.0-alpha.14] - 2026-12-20

The app now reads everything that a file has about a song, and you decide what it writes and what
it removes. The README explains [the metadata of a
file](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.14/README.md#the-metadata-of-a-file) and [where files
store a tag](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.14/README.md#where-files-store-a-tag). [A test
request](https://github.com/viell-dev/slop-media-organizer/issues/195) shows the new parts and asks
how they look and feel.

It needs the same as `0.1.0-alpha.13`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and
mpv's library. Extract it over an earlier build to update. The library, the custom tags, the
settings, the playlist and the column layouts stay, except the fields chosen for standard tags and
the choices of the page **Writing**, which **Metadata in Files** replaces. Where a file has its own
value for a tag in a field that the app reads only now, that value counts over one that only the
library had. Earlier builds cannot open the library afterwards. The README explains [installing,
updating and going back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.14/README.md#installing-a-test-build).

### Added

- **Metadata in Files**, a page under **Advanced** in the settings, chooses what happens to each
  kind of metadata in each file format, such as the APE tag of an MP3 file or RIFF INFO in a WAV
  file: **Read and write**, **Read and update**, **Read only**, **Read and remove**, **Remove** or
  **Ignore**. One more choice is for metadata that does not belong in its file, such as an ID3v2 tag
  in a FLAC file. ([#185](https://github.com/viell-dev/slop-media-organizer/issues/185))
- **Edit Tag…** has the same choices for each field of a tag. With **Read and remove** or
  **Remove**, a save takes a field out of your files.
  ([#176](https://github.com/viell-dev/slop-media-organizer/issues/176))
- Tags can have their values in ID3v1 and Lyrics3 tags, in the text chunks of AIFF files and in
  ID3v2 tags of FLAC, WavPack and Monkey's Audio files, also where the file has other metadata
  too. ([#184](https://github.com/viell-dev/slop-media-organizer/issues/184))
- WavPack files with an ID3v2 tag in front can be opened.
  ([#184](https://github.com/viell-dev/slop-media-organizer/issues/184))
- A save can keep the version of the ID3v2 tag that a file has.
  ([#185](https://github.com/viell-dev/slop-media-organizer/issues/185))
- **Stop** ends a save in the tag editor after the file that it is writing.
  ([#186](https://github.com/viell-dev/slop-media-organizer/issues/186))
- **Remove all unmapped fields** on the page **Metadata in Files** makes a save take every field
  out of the metadata that it writes, if no tag has the field in its list. That includes covers,
  lyrics and ReplayGain. It is off at first. To keep a field, put it in the list of a custom tag
  and choose **Ignore**.
  ([#188](https://github.com/viell-dev/slop-media-organizer/issues/188))
- The list of a tag can have fields without text, such as `APIC` with the pictures of an ID3v2 tag,
  `covr` in MP4 or `METADATA_BLOCK_PICTURE` in Vorbis comments, to remove or ignore them.
  **Issues** lists the pictures that a save removes as `(data)`.
  ([#188](https://github.com/viell-dev/slop-media-organizer/issues/188))

### Changed

- **Save** in the tag editor also writes the open files without an edit, if your choices for
  metadata and fields change something in them. The bar at the bottom says how many files a save
  changes, and **Issues** lists what they lose.
  ([#186](https://github.com/viell-dev/slop-media-organizer/issues/186))
- Each tag has one list of fields over all kinds of metadata, in the order they are tried. It shows
  the first one with a value. So far the app picked one kind of metadata in each file and did not
  look at the others. The library reads all files again once after the update.
  ([#184](https://github.com/viell-dev/slop-media-organizer/issues/184))
- A save stores every tag in all its fields that are written, also in other metadata of the file.
  So an old value in an ID3v1 tag no longer stays beside a new one in the ID3v2 tag.
  ([#185](https://github.com/viell-dev/slop-media-organizer/issues/185))
- **Read and update** always stores the value of the tag in the field. A different value there
  stayed until now. `PUBLISHER` and `ORGANIZATION`, which often have another company than the
  **Label**, are **Read only** instead.
  ([#176](https://github.com/viell-dev/slop-media-organizer/issues/176))
- ID3v2 tags are written as ID3v2.4, also where a file has an older version. Choose ID3v2.3 on the
  page **Metadata in Files** if a player of yours needs it.
  ([#185](https://github.com/viell-dev/slop-media-organizer/issues/185))
- WAV files get an ID3v2 tag beside RIFF INFO, which has no field for most tags.
  ([#185](https://github.com/viell-dev/slop-media-organizer/issues/185))
- **Metadata in Files** replaces the page **Writing**. Standard tags for which you had chosen other
  fields have the built-in ones again, and so do the choices of that page. Choose them again if you
  need them. Custom tags keep their fields. Where the library kept a value of a tag that a file
  had no field for, and the file has a value of its own in a field that the app reads now, the
  file's value counts, as after a change by another program, and the next save of the file drops
  the one in the library. Copy the library index before the update to keep a way back to them.
  ([#185](https://github.com/viell-dev/slop-media-organizer/issues/185))
- In M4A files, a number such as `07` is stored as `7`, and the library keeps the rest. The save was
  refused before. ([#184](https://github.com/viell-dev/slop-media-organizer/issues/184))
- If a WAV file has several RIFF INFO items with the same ID, the tag shows every different value,
  and an edit replaces them all. The edit was refused before.
  ([#184](https://github.com/viell-dev/slop-media-organizer/issues/184))
- The settings that decide what is written to your files are in a category of their own,
  **Advanced**. **Tag Mapping** has the custom tags and the fields of each tag, and **Tags** only
  the order. Both advanced pages are locked until you unlock them, as a wrong choice there can
  delete tags from many files with one save. You do this once.
  ([#178](https://github.com/viell-dev/slop-media-organizer/issues/178))
- **Manage Columns** only shows, hides and orders columns. Add, edit and remove custom tags on the
  page **Tag Mapping** instead. A new one still gets a column by itself, which is shown.
  ([#178](https://github.com/viell-dev/slop-media-organizer/issues/178))
- A save that writes the ID3v2 tag of a file with several, or of a WAV or AIFF file with several ID3
  chunks, leaves one tag. It keeps what the first tag has and adds what only the others have.
  Upgrading an ID3v2.2 tag now keeps frames the editor cannot read, too.
  ([#187](https://github.com/viell-dev/slop-media-organizer/issues/187))
- The **Joiners** on the **Multiple Artists** page of the settings no longer start with
  ` battles `, ` aka `, ` a.k.a. ` and a `+` without spaces. ` battles ` and `+` are as often
  within a name, such as _C+C Music Factory_, and ` aka ` is between two names of the same
  artist. You can add them again. What is already split stays.
  ([#171](https://github.com/viell-dev/slop-media-organizer/issues/171))

### Fixed

- In the settings, the list of tags did not scroll to a custom tag that you had just added.
  ([#178](https://github.com/viell-dev/slop-media-organizer/issues/178))
- In the dialog that splits a cell, you could enter a **Text before** the first artist, where it
  joins nothing.
  ([#174](https://github.com/viell-dev/slop-media-organizer/pull/174))
- In MP3 files with two ID3v2 tags in a row, the app showed the values of the second one. It now
  shows those of the first, as other programs do, and takes from the second only what the first
  lacks. The library shows them once it reads the files again.
  ([#175](https://github.com/viell-dev/slop-media-organizer/issues/175))
- A save that removes ID3v1 tags failed for some MP3 files. Several ID3v1 tags in a row are now
  removed together, and so is a Lyrics3 tag, which belongs to them. **Issues** lists the lyrics and
  other values that only such a tag has.
  ([#180](https://github.com/viell-dev/slop-media-organizer/issues/180))
- An APE tag in front of several ID3v1 tags was not found.
  ([#180](https://github.com/viell-dev/slop-media-organizer/issues/180))
- A save of an Ogg Vorbis or Opus file dropped an ID3v1 tag at its end.
  ([#184](https://github.com/viell-dev/slop-media-organizer/issues/184))
- The empty lists of joiners and cleanup rules in the settings did not say that they are empty after
  you removed the last row.
  ([#184](https://github.com/viell-dev/slop-media-organizer/issues/184))
- A save of a FLAC, Ogg Vorbis or Opus file with a comment without a value, such as `GROUP=`,
  failed, as the comment was lost. Such comments now stay.
  ([#188](https://github.com/viell-dev/slop-media-organizer/issues/188))

## [0.1.0-alpha.13] - 2026-12-20

This build can split _Nora Vale ft. Tom Reed_ into two artists, so that the library lists the
song under both. It also has 32 more tags, and you can choose how each field of a tag is used.
[A test request](https://github.com/viell-dev/slop-media-organizer/issues/171) shows the new parts and
asks how they look and feel.

It needs the same as `0.1.0-alpha.12`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or
newer and mpv's library. Extract it over an earlier build to update. The library, the
settings, the playlist and the column layouts stay, but earlier builds cannot open the library
afterwards. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.13/README.md#installing-a-test-build).

### Added

- Each field in **Edit Tag…** says what the app does with it, and you can change that. **Read
  and write** stores every edit in it. **Read and update** changes it only where it has the
  tag's value, as the app already did with further built-in fields such as `PUBLISHER` for
  **Label**. **Read only** takes the tag's value from a field of another program, and never
  changes it.
  ([#160](https://github.com/viell-dev/slop-media-organizer/issues/160))
- The standard tags can do without any field in a format too. The library alone keeps their
  values for such files then.
  ([#160](https://github.com/viell-dev/slop-media-organizer/issues/160))
- 32 more tags: original lyricist, performer, ensemble, writer, arranger, DJ mixer, mixer,
  engineer, producer, label code, medium, release type, status and country, compilation,
  language, work, the name and number of a movement with the total, version, description,
  keywords, recording location, recording copyright, license, artist website, contact, encoder,
  original file name, file owner and radio station. Their columns start hidden. [Where files
  store each tag](https://github.com/viell-dev/slop-media-organizer/blob/main/docs/tag-fields.md)
  lists the fields of all tags.
  ([#160](https://github.com/viell-dev/slop-media-organizer/issues/160))
- The tags show what other programs stored in many more fields, such as the catalog number in
  `LABELNO` or the album artist in `ALBUM ARTIST`. An edit keeps those fields in step.
  ([#160](https://github.com/viell-dev/slop-media-organizer/issues/160))
- The library lists a song with several artists under each of them, if the file says what the
  names in **Artist** or **Album artist** are. It does so in [fields of this
  app](https://github.com/viell-dev/slop-media-organizer/blob/main/docs/tag-fields.md#several-artists),
  with the names alone in `ARTISTS` and `ALBUMARTISTS` for other programs.
  ([#125](https://github.com/viell-dev/slop-media-organizer/issues/125))
- The new page **Multiple Artists** in the settings has the texts that separate artists, such as
  `feat.`, what to write instead of them, and over 1,900 names that are never split, such as
  _Earth, Wind & Fire_. ([#125](https://github.com/viell-dev/slop-media-organizer/issues/125))
- The tag editor can split a text such as `Nora Vale ft. Tom Reed` into its artists. A button in
  the cell, Alt+Down or **Split Cell…** opens a dialog with a guess that you can correct, and
  **Split Multiple Artists** in the **Edit** menu splits all selected cells. The texts between
  the names are in italics there.
  ([#125](https://github.com/viell-dev/slop-media-organizer/issues/125))
- A custom tag can be the people with any role in the list of credits of ID3, such as
  `TIPL:executive producer`, or a web address, such as `WPUB`.
- The **Tags** page of the settings can put all tags in order, with **Move Up** and **Move
  Down**, Alt+Up and Alt+Down, or by dragging. The **Search** page, the placeholders for file
  names and the column **Only in the library** use this order.
  ([#160](https://github.com/viell-dev/slop-media-organizer/issues/160))

### Changed

- The **Search** page of the settings has custom tags among the others, in the order of the
  **Tags** page.
- M4A files have fields for the original artist, album and date. **Encoded by** is in the `©enc`
  atom there instead of `©too`, which has the new tag **Encoder**, as most programs use them.
  ([#160](https://github.com/viell-dev/slop-media-organizer/issues/160))
- A custom tag loses a field that one of the new tags has for its own, such as `PRODUCER`. Its
  values are in the new tag then, and you can remove the custom one.
- The first start converts the library index, and earlier builds cannot open it afterwards. Then
  it reads MP3 and M4A files once more for the new tags.
  Copy it before you update if you may want to [go
  back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.13/README.md#installing-a-test-build).

### Removed

- The **Tag Form** beside the grid of the tag editor. **Fill with Value** and **Fill Down**
  give many files the same value.
  ([#125](https://github.com/viell-dev/slop-media-organizer/issues/125))

### Fixed

- Playback no longer stops for good if you pause or the playlist changes at the very moment at
  which a song ends.

## [0.1.0-alpha.12] - 2026-12-20

This build has what the [answers to the last test](https://github.com/viell-dev/slop-media-organizer/issues/153)
asked for: **Save** asks nothing, and **Date** only shows real dates.

It needs the same as `0.1.0-alpha.11`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or
newer and mpv's library. Extract it over an earlier build to update. The library, the
settings, the playlist and the column layouts stay. Builds from `0.1.0-alpha.4` on can
open the library again if you go back, but those before `0.1.0-alpha.11` can forget the
values that only the library has. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.12/README.md#installing-a-test-build).

### Changed

- **Save** in the tag editor writes the tags and closes, without any question before. What
  you could not see in the grid is listed while you edit instead: the button in the bottom
  right corner lights up if a save would remove values that only another tag of a file has,
  or convert an ID3v2.2 tag. Values that only the library will have get the mark in their
  corner when you enter them, as before.
  ([#153](https://github.com/viell-dev/slop-media-organizer/issues/153))
- **Date** and the other dates only show and take dates. A month without its year is in
  **Month** alone, where `XXXX-05` was in **Date** too. If you enter the year in **Date**,
  that month becomes a part of it. Other text that a file already has, such as `May 2004`,
  is shown until you change it, but cannot be entered any more, in any file format.
  ([#153](https://github.com/viell-dev/slop-media-organizer/issues/153))
- A date with a time can be entered for files with ID3 tags, such as MP3. If the field has no
  place for the time, the file gets the date and the library keeps the time.

### Fixed

- The mark for values that only the library has is on the same parts of a date in the library
  and in the tag editor: those that the file does not have. **Only in the library** names
  these parts, such as **Month**.
  ([#155](https://github.com/viell-dev/slop-media-organizer/issues/155))
- The total tracks or discs of a file get the mark too if it has no place for them because the
  number is missing.
- With **Update if present** or **Always write** for APE tags, an edit of a track or disc number
  no longer removes a total that only the APE tag has.

## [0.1.0-alpha.11] - 2026-12-19

This build has fixes and a cleanup of the library database and of playback, and two things
that the last test asked for: the library keeps values that a file cannot hold, and the
other tags of a file can be removed. Say how it works for you in the [test
request](https://github.com/viell-dev/slop-media-organizer/issues/153).

It needs the same as `0.1.0-alpha.10`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or
newer and mpv's library. Extract it over an earlier build to update. The library, the
settings, the playlist and the column layouts stay. Builds from `0.1.0-alpha.4` on can
open the library again if you go back, but do not show the values that only the library has
and can forget them. Back up the index first. The README explains [installing, updating and
going back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.11/README.md#installing-a-test-build).

### Added

- The library keeps values that a file cannot hold, such as the original artist of an M4A
  file or `2004-06` in ID3v2.3. The file gets what fits, and **Save** lists the rest first.
  A mark in the corner of a cell and the new column **Only in the library** show which
  values these are. A custom tag no longer needs a field in files.
  ([#124](https://github.com/viell-dev/slop-media-organizer/issues/124))
- The choice **Remove** for the [other tags of a
  file](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.11/README.md#the-other-tags-of-a-file), such as
  ID3v1 and APE tags in MP3 files. An edit then takes them out of the file. **Save** first
  lists what only they have.
  ([#136](https://github.com/viell-dev/slop-media-organizer/issues/136))
- Besides **Month** there are columns for the **Year** and the **Day** of a date, and all three
  for the original and the release date. A month or day can be entered without its year. The
  library keeps such a date, as no file can.
  ([#138](https://github.com/viell-dev/slop-media-organizer/issues/138))
- A **Recording date** tag, for files whose **Date** is that of the release. It is stored in
  the field `RECORDINGDATE`. If you have a custom tag with this field, its values are now in
  the new column, and you can remove the custom tag.

### Changed

- Songs play one after the other without a gap, also a song that repeats. Nothing is faded or
  mixed between them. Only a change of sample rate or number of channels leaves about 20
  milliseconds of silence.
  ([#102](https://github.com/viell-dev/slop-media-organizer/issues/102))
- The library takes about a quarter of the memory it did for each song, and opens faster.
- The library index gives back disk space in the background after many files are removed from
  it. ([#141](https://github.com/viell-dev/slop-media-organizer/issues/141))
- A refresh recognizes files and folders that were moved or renamed outside the app, also
  between library folders or when files traded names. They keep their place in the playlist.
  ([#137](https://github.com/viell-dev/slop-media-organizer/issues/137))
- **Refresh All…** lists the files of all library folders before it reads their tags.

### Fixed

- In a library with very many songs, the window no longer stops responding for a moment when
  tags change while many artists or other names are expanded in the navigation pane.
  ([#98](https://github.com/viell-dev/slop-media-organizer/issues/98))
- Clearing a tag such as **Label** asks first if the file has a different value in another
  field of the tag, which is removed too.
- Changing or clearing the total number of tracks or discs of a FLAC, Ogg or Opus file asks
  first if its two fields for the total, such as `TRACKTOTAL` and `TOTALTRACKS`, have
  different values. Both get the new one.
- **Edit Tag…** shows the fields of the file that is selected under **Locations** instead of
  those of a file in the library.
- The values of an MP3 file with only an ID3v1 tag no longer have the spaces at the end that
  fill up that tag.
- WavPack and Monkey's Audio files whose ID3v1 tag has no year can be read and edited. They
  were listed as damaged before.
  ([#81](https://github.com/viell-dev/slop-media-organizer/issues/81))
- An Ogg file with FLAC or other unsupported audio says so instead of being called damaged.
  ([#82](https://github.com/viell-dev/slop-media-organizer/issues/82))

## [0.1.0-alpha.10] - 2026-12-19

This build shows what it reads from file names before it changes a tag, and can keep the
other tags of a file, such as ID3v1, up to date. Say how it works for you in the [test
request](https://github.com/viell-dev/slop-media-organizer/issues/134).

It needs the same as `0.1.0-alpha.9`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or
newer and mpv's library. Extract it over an earlier build to update. The library, the
settings, the playlist and the column layouts stay. Builds from `0.1.0-alpha.4` on can
open the library again if you go back. The README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.10/README.md#installing-a-test-build).

### Added

- **Manage Columns** can show a **Month** column, which edits the month in **Date** and keeps
  the year, the day and any other text.
- A **Writing** page in **Settings…** chooses what an edit does with the other tags of a file,
  such as the ID3v1 tag at the end of many MP3 files: leave them untouched, as before, update
  them if present, or always write them. The tag editor asks before a save shortens a value to
  fit or replaces one that was different.
- The same page chooses ID3v2.3 or ID3v2.4 for MP3 files without a tag. Files that have one of
  these keep its version.
- **Tags from File Name…** shows what it reads and would change in every selected file before
  you apply it. It has placeholders for all tags, also custom ones, and can read the names of
  the folders that a file is in.
- Cleanup rules tidy file names up before tags are read from them. The first one replaces `_`
  with a space. A **File Names** page in **Settings…** has the rules, and what the options of
  **Tags from File Name…** start with.

### Changed

- **Tags from File Name…** keeps existing values unless you choose **Overwrite existing
  values**, and cells that you have cleared.
- The tag editor marks edited dates that no calendar has, such as `2004-02-31`, in every kind
  of file.

### Fixed

- **Save** no longer rewrites an APE tag that is damaged or marked as read-only, RIFF INFO that
  a WAV file has twice, or AIFF text chunks of a kind that a file has twice. It could lose some
  of their values, or a few bytes of audio before a damaged APE tag. It now says what is wrong
  and leaves the file as it was.

## [0.1.0-alpha.9] - 2026-12-19

In this build you choose which fields of a file a tag is read from and written to, such as
the catalog number that some programs keep in `LABELNO`. Say how it works for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/129).

It needs the same as `0.1.0-alpha.8`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or
newer and mpv's library. Extract it over an earlier build to update. The library, the
settings, the playlist and the column layouts stay. Builds from `0.1.0-alpha.4` on can
open the library again if you go back, and use the usual fields of the tags. The README
explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.9/README.md#installing-a-test-build).

### Added

- **Edit Tag…** in **Manage Columns** chooses which fields a tag is read from and written to
  in each kind of file, for the standard tags too. For a catalog number that FLAC files have
  in `CATALOGNUMBER`, `LABELNO` or `CATALOG NUMBER`, list all three. The tag shows the first
  one with a value, and an edit writes them all. The dialog shows what a sample file has in
  these fields and in others.
- A **Tags** page in **Settings…** for the same, and for adding and removing custom tags.
- The tag editor asks before an edit replaces fields of a tag that have different values in a
  file.
- A custom tag can be stored in an ID3 frame that holds plain text, such as `TMED` for the
  kind of medium, besides a `TXXX` frame.

### Changed

- **Edit Custom Tag…** is part of **Edit Tag…**. A custom tag can have several fields in each
  kind of file.

## [0.1.0-alpha.8] - 2026-12-19

This build has the first **Settings**: for the navigation pane, for what the search looks
at, and for ReplayGain. Say how it works for you in the [test
request](https://github.com/viell-dev/slop-media-organizer/issues/122).

It needs the same as `0.1.0-alpha.7`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or
newer and mpv's library. Extract it over an earlier build to update. The library, the
playlist and the column layouts stay, and builds from `0.1.0-alpha.4` on can open the
library again if you go back. They ignore the settings. The README explains [installing,
updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.8/README.md#installing-a-test-build).

### Added

- **Settings…** (Ctrl+Comma) in the library's menu. Its first page, **Navigation**, shows,
  hides and reorders the groups of the navigation pane, and sets whether **Include
  Subfolders** starts on for library folders. The second, **Search**, chooses what searches
  look at.
- **ReplayGain** on the **Audio** page of **Settings…** evens out how loud songs are, by the
  values that a scanner has stored in their tags: by track, by album or, as before, not at
  all.

### Changed

- **This PC** in the navigation pane is now called **Locations**, as it also has network
  shares and other drives.
- **Include Subfolders** starts off for each folder under **Locations**, so that choosing a
  drive or a share never searches all of it. It stays on only for the folders below the
  one you switched it on for.
- The search field looks at the file name, folder, title, artist, album artist and album.
  It used to look at every tag, so that a common word such as a genre found most files.
  **Settings…** can add the others, and custom tags.

## [0.1.0-alpha.7] - 2026-12-19

This build follows the reports on the last two. The playlist can shuffle, repeat and stop,
media keys work, and songs no longer end with a click. Say how it works for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/114).

It needs the same as `0.1.0-alpha.6`: x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or
newer and mpv's library. Extract it over an earlier build to update. The library, the
playlist and the column layouts stay, and builds from `0.1.0-alpha.4` on can open the
library again if you go back. They do not know the random order of a shuffled playlist. The
README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.7/README.md#installing-a-test-build).

### Added

- **Shuffle** (Ctrl+U) plays the playlist in a random order, with each song once before any
  comes again. **Repeat** (Ctrl+L) goes on with the playlist after its last song, or
  repeats one song. Both are kept for the next start.
- **Stop** (Ctrl+Shift+P) ends playing and has the playlist start over the next time.
- **Play Next** in the library's context menu (Ctrl+Shift+Enter) adds files to the playlist
  after the current song.
- **Randomize Order** in the playlist's context menu puts its songs in a new order.
- Media keys and the desktop's player controls work with the app, also while the tag editor
  is open. They play, pause, stop, go to the previous and next song, and show what is
  played.

### Changed

- Sorting the playlist by a column no longer changes the order in which it plays. The
  numbers of the rows say what that order is.
- The playlist keeps the current song in the middle of its panel, with the songs before and
  after it in view.
- The volume in percent is always visible beside the slider. The tooltips of the slider and
  of the song's title are gone.
- **Artist**, **Album** and the other rows for tags in the navigation pane list nothing
  themselves. Choose a row below them. **All files** has every file.
- **Refresh All…** lists the libraries with their folders below them, under the names they
  have in the navigation pane. The check box of a library switches all its folders.
- The **Issues** window shows each issue as a block of text, with what failed, the folders
  the file is in, the reason and the full message. The tag editor has the same window.

### Fixed

- Playing another file, pausing and stopping no longer click. They used to cut the sound
  off in the middle of a wave. Now it goes down to silence first, too fast to notice.

## [0.1.0-alpha.6] - 2026-12-19

The first build that plays your files: one at a time with a double-click, or after each
other from a playlist. Say how it works for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/104).

It runs on x86-64 Linux with GTK 4.14 or newer, glibc 2.39 or newer and now mpv's
library. Install that first, as the app does not start without it. Then extract the
build over an earlier one to update. The library and the column layouts stay.
`0.1.0-alpha.4` and `0.1.0-alpha.5` can open the library again if you go back. The
README explains [installing, updating and going
back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.6/README.md#installing-a-test-build).

### Added

- Double-click a file in the library, or press Enter, to play it. A bar below the list
  shows its title, artists and album and the time, with a button to pause and continue
  (Ctrl+P) and a volume slider. The volume is kept for the next start.
- A playlist between the file list and the player. Select files and press Ctrl+Enter, or
  use their context menu, to add them. It plays its songs after each other, with buttons
  for the previous (Ctrl+B) and the next one (Ctrl+N). A double-click in the library still
  plays only that file. The playlist then goes on with its next song. It is kept for the
  next start, with the song it was at.

### Changed

- The app needs mpv's library, which is in the package `libmpv2` on Ubuntu, `mpv-libs`
  on Fedora and `mpv` on Arch Linux.
- A double-click in the **Issues** window shows the file in the list, as Enter does.

## [0.1.0-alpha.5] - 2026-12-19

The navigation pane now reaches all files by artist, album, title, genre, year and
label, whatever library they are in. Refreshing asks what to do, problems are listed in
one window, and drives that are not mounted can be opened from the app. Say how it works
for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/96).

It runs on x86-64 Linux with GTK 4.14 or newer and glibc 2.39 or newer. Extract it over
an earlier build to update. The library and the column layouts stay. `0.1.0-alpha.4`
can open the library again if you go back. The README explains
[updating and going back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.5/README.md#installing-a-test-build).

### Added

- **All files** at the top of the navigation pane lists every file of every library. The
  library starts there.
- **Unavailable files** in the navigation pane lists the files that are missing or not
  reachable, by the folders they are in. It is there only while there are any.
- **Title**, **Release year** and **Label** in the navigation pane. Years are grouped by
  decade.
- Drives that are not mounted are listed under **This PC**, dimmed. Choose or expand one
  to mount and open it. The summary above the list says why if that fails.
- A **Release date** column for files that keep the release date apart from the date. It
  starts hidden. Show it in **Manage Columns**.
- A button with a warning sign in the bottom right corner of the library and the tag
  editor. It lights up when something went wrong and opens a window that lists each issue
  with its reason: files that could not be read or saved, library folders and entries
  that could not be read or listed, and files that a bulk edit skipped. **Show in List**
  selects the files behind it. It replaces the **Problem Files** window.
- **Refresh…** in the context menu of a library folder, and of the folders in it,
  refreshes only that folder and its subfolders. The menu of a library folder also has
  **Remove Folder from Library…**.

### Changed

- The navigation pane has a new order: **All files**, **My Library** with only its
  library folders below, **This PC**, **Unavailable files**, and then **Artist**, **Album
  artist**, **Album**, **Title**, **Genre**, **Release year** and **Label**, which cover
  every library.
- Artists, album artists, albums, titles and labels are grouped under **0-9**, **A** to
  **Z** and **Other** by their first character. Artists, album artists, albums and titles
  go by their sort order where the files have one.
- **Refresh** is now **Refresh All…** and asks which library folders to refresh. It can
  forget files that are missing, which is on at first, and read every file again, which
  is off. F5 opens it, and Enter starts it.
- A file whose folder cannot be read, such as on a network share that is not connected,
  says that it is not reachable. So does a file on a drive in `/etc/fstab` that is not
  mounted. No refresh forgets such files. Before, they looked as if nothing was wrong or
  as if they were missing.
- **Title sort**, **Album sort** and **Label** show values that other programs, such as
  Helium Music Manager, store under other keys in FLAC, Ogg Vorbis and Opus files. An
  edit keeps those keys in step, and clearing a field clears them all.
- A custom tag that had the key `RELEASEDATE` gives it up for **Release date**, whose
  column shows the values. One that has another key of these fields, such as `PUBLISHER`,
  keeps it, and the field is not read from there.
- The status line shows progress while there is work and is empty otherwise. The summary
  above the list still counts the files.

### Removed

- The **Status** column. Problems are listed in the new **Issues** window. Rest the
  pointer on the name of a file to see that it is missing or why it could not be read.

### Fixed

- The files of a network share or removable drive are no longer all read again because
  the system gave it another number when it was mounted.
- Sort fields of M4A files that another program stored without a type are shown and can
  be edited. Files already in the library show them once they are read again.

## [0.1.0-alpha.4] - 2026-12-18

You can now find music in the library by searching and by browsing artists, albums and
genres, open folders outside the library under **This PC**, and edit eighteen more tags
and tags of your own. Say how it works for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/78).

It runs on x86-64 Linux with GTK 4.14 or newer and glibc 2.39 or newer. Extract it over
an earlier build to update. The library and the column layouts stay, and the first start
reads every file again. `0.1.0-alpha.3` cannot open the updated library index. The
README explains
[how to go back](https://github.com/viell-dev/slop-media-organizer/blob/0.1.0-alpha.4/README.md#installing-a-test-build).

### Added

- Eighteen more tag columns: original artist, album and date, conductor, lyricist,
  remixer, label, catalog number, barcode, ISRC, BPM, key, mood, grouping, subtitle,
  disc subtitle, copyright and encoded by. They are stored where MusicBrainz Picard
  stores them and start hidden. Show them in **Manage Columns**. Existing column
  layouts stay as they are.
- Custom tags. **Add Custom Tag…** in **Manage Columns**, in the library and the tag
  editor, adds a column for a tag of your own and lets you choose the key each kind of
  file stores it under. **Edit Custom Tag…** renames it or changes its keys, and
  **Remove Custom Tag…** removes the column without changing any file. A key cannot
  change while the tag has unsaved edits.
- Libraries. The navigation pane lists **My Library** above its library folders, and
  choosing it lists every file in it. **Add Folder…** adds to the selected library.
  Creating further libraries is planned. Custom tags and column layouts are shared by
  all libraries.
- A **Problem Files** window lists the files that are missing or could not be read,
  each with its folder and a short reason. Open it from their counts in the status
  line, which are now a link, or with **Problem Files…** in the menu. **Show in
  Library** selects the chosen files in the library.
- **This PC** in the navigation pane, below the libraries, lists folders outside the
  library: the home folder, the file system and mounted drives, each with its
  subfolders. Choosing a folder lists its audio files and reads their tags without
  adding anything to the index. **Edit Tags…** works on them, and edited files that
  are also in a library are updated there. **Refresh** lists the chosen folder again.
  Right-click a folder, or press the Menu key or Shift+F10, for **Add to Library** or
  **Show in Library**.
- **Artists**, **Album Artists**, **Albums** and **Genres** under each library in the
  navigation pane list its files by the values of their tags. Files without a value are
  under a last row such as **No Artist**. The library folders are now under **Folders**.
- A search field above the file list (Ctrl+F) narrows the list to the files that have
  every word in their name, folder or tags, also under **This PC**. Case and accents
  make no difference.

### Changed

- **Include Subfolders** keeps one setting for library folders and one for **This
  PC**, which starts off.
- Cancelling a refresh, as when a library folder is removed, also stops it while it is
  still looking for files.
- **My Library** replaces **All Music** in the navigation pane, and the status line
  names the library in its totals.
- **Status** gives a short reason for a missing or unreadable file, such as _Cannot
  access the file: permission denied_. Rest the pointer on it for the full message.
- The library index now holds every text value of a file's tag, so a custom tag shows
  its values without reading the files again. The first start after updating puts the
  library folders into **My Library** and keeps the list of files, then reads every
  file again in the background.
- The tag form lists each of the added tags only while its column is shown. It still
  lists the earlier tags, and custom tags, whether or not their columns are shown.
- **Save** (Ctrl+S) closes the tag editor after all writes succeed. The library then
  shows the saved values and keeps the selected files. If a write fails, the editor
  stays open and marks the failed files. **Cancel** closes the editor after confirming
  any pending edits should be discarded.
- The Lofty tag library is now maintained in this repository so its defects can be
  fixed here.
- The Linux archive includes the license texts of all third-party code in the program.

### Fixed

- On Wayland, the program no longer crashes when the first cell edit is cancelled right
  away and another window then takes the focus. The fault is in GTK 4.24.2.
- An edit no longer replaces data other than text that an M4A file stores under the
  tag's key. The editor refuses the edit, as it does for APE items.
- WAV files show RIFF INFO items whose IDs are in lower case. An edit used to replace
  such an item without showing it.
- WAV and AIFF files with ID3v2.3 or ID3v2.4 tags keep unedited frames on save.
  Sort fields are editable even in ID3v2.3. Only ID3v2.2 upgrades still ask for
  confirmation.
- WAV files with legacy RIFF INFO text such as Big5 open and keep unedited items
  byte for byte.
- MP3 files with a readable ID3v2 tag open even when a trailing APE item has an
  invalid size. Saving leaves those APE bytes untouched.
- A refresh tries again to read the files it could not read before, so one whose
  permissions you corrected recovers. Such a file used to keep its error until its
  size or modification time changed.
- Expanded folders in the navigation pane stay expanded when a refresh finds new files.
- The library includes audio files and folders whose names start with a dot, while
  skipping macOS AppleDouble files and trash folders.
- Starting a save discards any paste still waiting for clipboard text.
- A failed save names the field as its column heading does, such as **Total tracks**
  instead of `TrackTotal`.
- The library's **Manage Columns** points to **Edit Tags…** for changing tags. Screen
  readers can identify library column headings as read-only.
- Extracting the Linux archive no longer changes the permissions of existing folders
  such as `~/.local/share`.

### Removed

- **Undo Save** in the tag editor and **Undo Last Save…** in the library. Undo and Redo
  still apply to pending edits.

## [0.1.0-alpha.3] - 2026-12-18

The app now opens on a music library. It keeps an index of your music folders, lists
their files and opens the tag editor on the files you select. Say how the library works
for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/52).

It runs on x86-64 Linux with GTK 4.14 or newer and glibc 2.39 or newer. Extract it over
an earlier build to update; the editor's column layout stays.

### Added

- A music library. **Add Folder…** indexes a folder's audio files, their tags and file
  properties, and the library shows the stored index at once on the next start. A
  background refresh lists new files, reads new and changed ones and marks missing
  ones, which keep their last values. **Refresh** (F5) runs it again. **Remove Folder
  from Library…** forgets a folder and leaves its files on disk.
- A navigation pane with **All Music** and each library folder's subfolders, and
  **Include Subfolders** for the chosen folder.
- The library selects whole files. Sorting, column changes and refreshes keep the same
  files selected, and a summary counts them. **Edit Tags…** (Ctrl+E) or the
  right-click menu opens the tag editor on exactly those files. After it closes, the
  library shows the saved values, keeps the selection and sorts changed rows into
  place.
- **Undo Last Save…** in the library menu opens the editor on the files of the last
  save, so it can still be undone after the editor has closed.
- Ctrl+X and a right-click menu with **Cut**, **Copy** and **Paste** in the editor.
  Cut clears exactly the range it copies.
- Invalid pending values such as malformed ID3 dates have a red marker, an underline
  and an explanation on hover. In the editor, read-only columns have italic headings
  and labels in **Manage Columns**.

### Changed

- The window opens on the library. A folder on the command line is added to it, or
  shown if a library folder already contains it. Starting the app again while it runs
  brings its window forward instead of opening another.
- The tag editor opens in its own window from the library, with its own column
  layout. **Open Folder** became **Add Folder…** in the library, and **Include
  Subfolders** moved to its navigation pane.
- The Undo Save history lasts until the library window closes rather than until the
  editor reopens a folder.
- Double-clicking a column edge fits the data. Hover over the heading for its full
  text.
- **Auto-number** runs from a single cell to the bottom of its column. Larger
  selections still limit numbering. Its dialog and **Fill with Value** explain the
  selection scope.

### Fixed

- Ctrl+D commits the current cell before filling down. Grid shortcuts work after
  choosing a menu command.
- **Save** drops reverted edits from Undo and Redo, including when nothing needs
  writing. Editing a row clears its stale save error.

## [0.1.0-alpha.2] - 2026-12-16

The grid now works like a spreadsheet, columns are managed from their headings, and
saving an MP3 file leaves the rest of its tag alone. This build follows the first test
report. Say how it works for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/46).

It runs on x86-64 Linux with GTK 4.14 or newer and glibc 2.39 or newer. Extract it over
an earlier build to update; the column layout stays.

### Added

- Type on a cell to replace its text, press Delete to clear the selected cells and
  Ctrl+A to select every cell. Up and Down commit an open edit and move.
- **Clear Visible Tags of Selected Files** in the **Edit** menu.
- A coloured bar and tint on cells with unsaved edits.
- Keyboard shortcuts in the **Edit** menu, which now groups related commands.
- Sort by several columns with Shift+click or Ctrl+click on their headings.
- Drag a column heading to move the column.
- Double-click the right edge of a heading to fit the column to its longest text.
- **Manage Columns** in the **Columns** menu, to order, show and hide columns in one
  list.

### Changed

- Clicking a column heading sorts by it: ascending, descending, then back to path
  order. It used to select the column, which Ctrl+Space still does.
- **Sort Column** is now **Sort by Current Column** in the **Columns** menu.
- Hiding a sorted column keeps the sort.
- Columns can be 40 to 1,000 pixels wide instead of 100 to 600.
- **Fill Down** with one row selected fills every row below it.
- Selected cells have a translucent accent colour over the whole cell, with an outline
  around the current cell.
- Ctrl+Z with nothing left to undo points to **Undo Save**.
- The grid takes the keyboard focus after **Open Folder…**.
- Saving an MP3 file with an ID3v2.3 or ID3v2.4 tag replaces only the edited frames and
  keeps all others as stored. The question before a save now appears only for ID3v2.2
  tags and for ID3 tags in WAV and AIFF files, and says how many files it is about.
- ID3v2.3 tags in MP3 files accept sort fields.
- ID3 genres stored as numbers, such as `(17)`, show their name.

### Fixed

- The cell editor's text was off-centre and hard to read on the selection colour.
- MP3 files refused every edit when their ID3v2.3 tag had sort frames or their
  ID3v2.4 tag was unsynchronized.
- MP3 files could not be read when one frame was invalid or the tag had long padding
  or a second tag after it.
- ID3v2.4 tags with the older year frame had an empty date.
- FLAC files with an empty tag item refused every edit.

### Removed

- Editing file names and building them from tags. Renaming files will return as its
  own feature. **Tags from File Name** still reads tags from names.
- The **Move Column Left** and **Move Column Right** buttons.

## [0.1.0-alpha.1] - 2026-12-13

The first test build of the tag editor, for x86-64 Linux with GTK 4.14 or newer and
glibc 2.39 or newer. Report how it works for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/34).

### Added

- Open a folder and browse supported audio files, including optional subfolders.
- View tags and file properties in a sortable, keyboard-navigable grid and edit tag
  cells in place.
- Choose which grid columns to show and remember their order, widths and visibility.
- Edit selected cells in bulk with fill, numbering, find and replace, case
  conversion and clipboard paste. Undo and redo pending edits.
- Inspect and edit tags shared by selected files in the tag form.
- Convert between tags and file names, preview edits and undo saved renames.
- Save pending tag edits in a batch with per-file feedback and undo the last save
  where the original values can be restored.
- Size grid rows from the current font and draw the grid with theme colours,
  including high contrast and accent colours. Grid lines stay sharp at fractional
  display scales.
- Expose visible grid rows, cells and column headings to screen readers, and
  announce cursor and selection changes.

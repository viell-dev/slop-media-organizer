# Save your edits

**Save** (Ctrl+S) writes your edits into the files at once, and asks nothing before. So this page
is about what a save does, where you see that before it happens, and which settings change it.
It holds for the table and for [the wizard](./wizard.md).

## What a save writes

A save does three things in each open file.

- **It writes your edits.** A tag can be stored in several places of one file. Many MP3 files have
  two sets of tags, a newer one (ID3v2) and an old one for old players (ID3v1). The new value goes
  to every place that the file has for the tag, so that no player shows the old one.
- **It makes the other tags agree.** If the old set of an MP3 file names another artist than the
  newer one, you see the artist of the newer one, and a save writes that one to both. If a value
  is only in a field that another program uses, the usual field gets it too. This includes tags
  that you have not edited.
- **It brings the tags to the form that the settings name.** At first, that is one thing: an
  ID3v2 tag of an older version becomes version 2.4.

The last two also happen in open files that you have not edited at all. The line at the bottom of
the editor says so before you save, as in "Saving will change 1 edited file and 2 others". A file in
which nothing would change is not written. To leave the others alone, open only the files that
you want to change.

A save never changes the sound of a file, or the picture of a video. Tags that the app does not
know stay as they are, and so do the covers and other pictures that you have not edited.

## The choices, and where to change them

The app starts with choices that fit most collections and players. They are on two pages under
**Advanced** in **Settings**, **Metadata in Files** and **Tag Mapping**. The first time, these
pages ask you to unlock them.

| A save at first                                                                       | To change it                                                                                                      |
| ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Writes ID3v2 tags as version 2.4, also where a file has an older one                  | **Metadata in Files** → **Version that a save writes**: **ID3v2.3**, or **The version that the file has**         |
| Keeps an old ID3v1 or APE tag of an MP3 file up to date, and adds none                | **Metadata in Files**: **Read and write** adds it to every file, **Remove** takes it out, **Read only** leaves it |
| Leaves what belongs to no tag of the app                                              | **Metadata in Files** → **Remove all unmapped fields** takes it out                                               |
| Keeps the pictures in a file                                                          | **Tag Mapping** → **Pictures** → **Set All Fields** → **Remove** takes them out with each save                    |
| Writes the tags of videos into MP4, QuickTime, Matroska, WebM and Windows Media files | **Metadata in Files**: **Read only** for these keeps their tags in the library                                    |

**Metadata in Files** has such a choice for each kind of tags in each file format. **Tag Mapping**
has one for each tag, down to the single place in a file where it is stored. A change of these
settings changes no file by itself. The next save of a file goes by it.

## Look before you save

- **The marks in the table.** A colored bar marks each edit. A red one marks a value that cannot be
  stored, and a save leaves out the file that has it.
- **The line at the bottom** counts the files that a save changes.
- **Info** lights up when a save does more than write what you see: edits in columns that are
  hidden, pictures, and the other changes from above. Its window, **Save Information**, lists them
  for each file. Turn on **Show other changes** there to see every place in a file that gets
  another value.
- **The warning button** beside it counts what is wrong. Its window, **Tag editor issues**, lists
  the files that could not be read or saved, those with a value that cannot be stored, and what a
  save would remove that nothing else in the file has.

In both windows, select an entry and choose **Show in List** to go to its row in the table.

![The window Save Information for two songs that nobody has edited. For each, it says "Convert ID3v2.3 to ID3v2.4", and that the artist in ID3v1 changes from "MARIGOLD" to "Marigold". "Show other changes" is checked at the bottom.](./screenshots/save-information.png)

The two songs in the picture were opened and not edited. Their tags are of an old version, and
their old set of tags has the artist in capitals. A save would bring both in line, as the window
says. The table above names the settings that leave such files as they are.

## While it saves

The line at the bottom shows how far the save is, and **Stop** takes the place of **Cancel**. Files
that are not written by then stay as they were. When all files are written, the editor closes, and
the list shows the new values.

For each file, the app writes a copy with the new tags beside it, reads that copy to check it, and
then puts it in the place of the file. So a file is either saved in full or left as it was. The
copy needs as much free room as the file has, which matters for long videos.

Eject a USB drive before you pull it out, also when the save is done, as the system can still be
writing to it.

There is one exception. Subtracks can be listed both in a `.cue` file and in the tags of the audio
file beside it, and then a save changes two files for one edit. The app makes the copy of the audio
file first, writes the `.cue` file, and puts the copy in its place at the very end. Only if that
last step fails, or the app ends just then, are the subtracks saved while the audio file is as it
was. If it failed, **Tag editor issues** says so, and the next **Save** finishes it. Until then,
subtracks are in both places if they were to [move out of the
tags](./subtracks.md#choose-what-happens-to-lists-in-the-tags).

## When a file is not saved

If a file cannot be written, the editor stays open with your edits. The other files are saved.
**Save** then tries those that failed again, also the ones that you have not edited. To leave them
as they are, choose **Cancel**. **Tag editor issues** has the reason for each file that failed. The
common ones:

- **The file is read-only**, or it is on a drive that cannot be written.
- **Another program has changed the file** since the editor read it. The editor reads it again, and
  **Review Edits** shows what is different. Where both of you changed the same tag, choose **Your
  edit** or **In file**. Then save again. If the window says **Missing**, **Cannot read** or
  **Different recording** for a file, the editor could not read the file that it had opened. Put
  the file back or connect the drive, and choose **Try Again**. **Discard edits for this file**
  goes on without it, and drops all its edits.
- **The file has something that the app cannot keep safely**, such as a damaged tag. The app then
  leaves the whole file alone instead of losing a part of it.

## Values that a file cannot hold

Not every file can store everything. An MP3 file with ID3v2.3 tags has a year or a full date, and
no month alone. An M4A file stores a track number as `7`, not as `07`.

For a file in your library, you can enter such a value anyway. The file gets the part that it can
hold, and the library keeps the whole value and shows it. A small mark in the top right corner of
the cell says that only the library has it. Other programs do not see such a value.

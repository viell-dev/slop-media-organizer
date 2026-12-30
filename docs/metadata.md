# What a save changes in a file

[Save your edits](./saving.md) said what a save does at first. Two pages of **Settings** decide
that, and with them you decide what is in your files. This page is about the first one,
**Metadata in Files**, which is for whole sets of tags. The next page is about the second one,
which is for single tags.

## The kinds of metadata in a file

Most file formats have one place for tags. A FLAC file has its Vorbis comments, and an M4A file
its MP4 tags. Some formats have several places, and programs have filled them differently over
the years. The app calls each place a kind of **metadata**. An MP3 file can have four:

- **ID3v2** at the start of the file. Every current program reads it, and it has room for all tags
  and for pictures.
- **ID3v1** at the end of the file, for old players. It has seven tags, and 30 characters for a
  title.
- **APEv2**, which a few programs add, often only for the values that make songs equally loud.
- **Lyrics3**, which is rare.

The app reads all kinds that a file has. Where two of them have the same tag, you see the value
that comes first in [the list of the tag](./tag-mapping.md#the-fields-of-a-tag), which is the one
in ID3v2 in an MP3 file.

## Open the page

Choose **Settings** and then **Metadata in Files** under **Advanced**. The first time, the page
says **These settings are locked**. Choose **Unlock Advanced Settings** and then **Unlock**. The
lock is there because one save with a wrong choice can take tags out of many files. It opens both
pages under **Advanced**, and they stay open.

![The start of the page Metadata in Files in Settings. Each row has a file format, a kind of metadata and a choice. For MPEG audio, ID3v2 is on "Read and write", APEv2 and ID3v1 are on "Read and update", and Lyrics3 is on "Read only". Raw AAC follows with the same choices.](./screenshots/metadata-in-files.png){width=669}

The page has a row for each kind of metadata in each file format. **MPEG audio** is for MP3
files, and **Raw AAC** for `.aac` files. Songs and videos have rows of their own where a format
has both, as in **MP4 audio** and **MP4 video**.

## The six choices

| Choice              | Do its values count? | What a save does with it                                            |
| ------------------- | -------------------- | ------------------------------------------------------------------- |
| **Read and write**  | Yes                  | Stores your tags there, and adds it to files that do not have it    |
| **Read and update** | Yes                  | Stores your tags there if the file has it, and adds nothing         |
| **Read only**       | Yes                  | Leaves it as it is                                                  |
| **Read and remove** | Yes                  | Takes it out, after the values have gone to the metadata that stays |
| **Remove**          | No                   | Takes it out with everything in it                                  |
| **Ignore**          | No                   | Leaves it as it is                                                  |

At first, the main kind of each format is on **Read and write**: ID3v2 in MP3 files, Vorbis
comments in FLAC and Ogg files, MP4 tags in M4A files, and so on. The old kinds beside it, such
as ID3v1 and APEv2 in MP3 files, are on **Read and update**: a file that has one keeps it, with
the same values as the main kind, and no file gets a new one. What can only be read, such as
Lyrics3, is on **Read only**.

**Apply** keeps your choices. That changes no file. The next save of a file goes by them, in all
files that are open in the tag editor, also in those that you have not edited.

## Common aims

### One set of tags in each MP3 file

1. Under **MPEG audio**, set **ID3v1** and **APEv2** to **Read and remove**.
2. Choose **Apply**.
3. Open the files in the tag editor, look at [what the save does](#see-it-before-you-save), and
   choose **Save**.

**Read and remove** is the careful choice: a value that only the old tag has goes to ID3v2
first. **Remove** takes the old tag out with all that is in it, also if nothing else in the file
has it.

### Tags that an old player can read

- **A player that only knows ID3v1:** set **ID3v1** under **MPEG audio** to **Read and write**.
  Then each save adds this tag to the files that do not have it. Its limits stay: a title longer
  than 30 characters is cut, and it has no album artist.
- **A player that cannot read new ID3v2 tags**, as many car radios: set **Version that a save
  writes**, below the list, to **ID3v2.3**. At first it is **ID3v2.4**, and a save brings older
  tags to that version. **The version that the file has** leaves each file at its own.

ID3v2.3 holds a little less. It stores a date as a year or as a full date, and
[not as a year with a month](./dates.md#what-a-file-can-hold). It stores one text in each tag, so
[several values](./several-values.md#files-that-hold-one-value) are written as one text.

### Files that a save does not touch

Set every kind of metadata of a format to **Read only**. You can still edit the tags of such files
in the app. They are then [kept in the library](./library-only.md) and not in the file. This suits
videos of many gigabytes, for which each save writes a copy of the whole file.

### Nothing in the files that the app has no tag for

Files often have more in their metadata than the tags that you see: notes of the program that
made them, or values of another player. A save leaves all of that as it is. To take it out,
turn on **Remove all unmapped fields** at the bottom of the page.

A field is unmapped if no tag on the page [**Tag Mapping**](./tag-mapping.md) has it in its list.
The usual fields for pictures, lyrics, ratings and loudness have a tag and stay. With this
setting, every save deletes the rest from the metadata that it writes, in every open file. The
app keeps no copy, so look at the issues before you save.

To keep one such field, make it a [tag of your own](./custom-tags.md).

## See it before you save

All of this happens in a save, and the tag editor shows it before:

1. Open the files in the tag editor. The line at the bottom counts the files that a save changes,
   also without an edit.
2. Choose **Info**, and turn on **Show other changes**. The window lists for each file which
   metadata a save adds, removes or converts, and each value that changes with it.
3. Look at the warning button beside **Info**. If it counts something, its window **Tag editor
   issues** has these entries:
   - **Save removes values** lists what goes and nothing else in the file has.
   - **Save leaves values** lists what **Read and remove** leaves in place, as there is no other
     place for it.
   - **Save converts the tag** names files with a very old ID3v2.2 tag, which becomes a newer
     one.
   - **Cannot save** names a file with an edit that a save refuses, and says why. The line at the
     bottom does not count it.

If you do not like what you see, choose **Cancel**, change the setting, and open the files again.

## When a save leaves a file alone

A save does not guess. If taking metadata out or writing it could lose something, the file stays
as it was, and **Tag editor issues** has the reason. That happens with a damaged APE tag, for
example. Set that kind of metadata to **Read only**, and the other tags of such a file can be
saved.

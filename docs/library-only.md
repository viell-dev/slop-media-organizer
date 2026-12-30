# What only the library knows

The tags of your music are in the files, and every program can read them there. The **library**
is the list that the app keeps of your files, so that it does not have to read them each time.
A few things are in that list alone. This page says which, how to see them, and how to keep them
safe.

## Values that a file cannot hold

A file does not have room for everything that you can enter:

- **A part of a date**: an MP3 file with ID3v2.3 tags has no month without a day, and no file
  has a month without its year. [Dates](./dates.md#what-a-file-can-hold) has the list.
- **A number as you wrote it**: an M4A file stores the track `07` as `7`, and a tempo as a whole
  number.
- **A tag without a field that is written**: a [tag of your own](./custom-tags.md) without any
  field, or a tag whose fields you have set to [**Ignore** or **Read only**](./tag-mapping.md).
- **The tags of a video that the app does not write into**, such as an `.avi` or `.mpg` file.
- **The tags of a [subtrack](./subtracks.md)** that the list of the songs has no room for.

For a file in your library, you can enter such values anyway. A save gives the file the part
that it can hold, such as `2004` of `2004-06`, and the library keeps the whole value. The app
shows it, and searches, sorts and groups by it, like any other value.

Files under **This device** that are in no library folder only take what they can hold.

## See which values these are

- **A small mark in the top right corner of a cell** says that only the library has the value,
  or has more of it than the file. In the tag editor, the mark is there as soon as you enter such
  a value, before you save. Hold the pointer over the cell for the reason.
- **The column Only in the library**, which [**Manage Columns**](./columns.md#choose-the-columns)
  shows, names the tags of each file that have such values. Sort by it to bring these files
  together.
- **Info** in the tag editor lists them under **Only in the library** before a save.

## What becomes of them

These values belong to the file as the library knows it.

- **They stay with a file that you rename or move**, in the app or with another program, as
  [the library knows the file again](./library.md).
- **Other programs do not see them**, and neither does the app on another computer.
- **If another program gives the file a value for the tag**, the value in the file counts.
- **If the file can hold the value later**, because it got other tags or you gave the tag
  [another field](./tag-mapping.md#write-a-tag-where-another-program-looks-for-it), the next save
  of an edit in that file writes it.
- **They are lost when the library forgets the file**: when you delete the file, take it or its
  folder out of the library, or remove a custom tag. The app says so before, and for how many
  files.

## Keep them in the files where you can

Most of what is in the library alone can be in the files with another setting:

- [Give the tag a field](./tag-mapping.md#store-a-tag-that-is-read-only-at-first) that is written.
- [Write ID3v2.4 tags](./metadata.md#tags-that-an-old-player-can-read), which hold all forms of a
  date and several values.
- Keep [favorites and ratings](./favorites.md) in the files, as they are at first.

Whatever is in the files is the same in every program and on every computer.

## Back up the library

The library is one folder on your computer:

| System  | The folder of the library                                     |
| ------- | ------------------------------------------------------------- |
| Linux   | `~/.local/share/media-organizer`                              |
| Windows | `%LOCALAPPDATA%\media-organizer`, which also has the settings |

To back it up, close the app and copy the file `library.sqlite3` from there, with any files
beside it whose names start with `library.sqlite3`. To bring a backup back, close the app and put
these files in their place again.

The library lists your files by where they are. So a backup fits the computer that it is from,
and another one only if the music is in the same folders there. The app has no command that
takes a library to another computer.

## One music folder on several computers

Several computers can have the same folder in their libraries, such as one on a network drive.
Each computer has its own library, its own settings and its own playlist.

- **What is saved in the files is the same everywhere**: tags, pictures, and favorites and
  ratings. What only the library has stays on the computer where you entered it.
- **A change from another computer shows after the next refresh**, which also runs when the app
  starts.
- **Use the same settings on each computer** that saves tags: the same choices on **Metadata in
  Files** and **Tag Mapping**, and the same custom tags. Otherwise a file changes by the rules of
  the computer that saved it last.
- **Let one computer at a time** save, rename, move or delete in the folder, and refresh the
  library on the others before you go on there. The app does not lock the folder, as other
  programs would not know about a lock. It does refuse to save a file that any program has
  changed since you opened it.

## What comes next

This is the last page of the guide. The pages under **Reference** are for looking things up:
[all settings](./settings.md), [the keys](./keyboard.md), [the formats](./formats.md),
[the fields of each tag](./tag-fields.md), [the files of the app](./app-files.md),
[its limits](./limits.md), and [where to report a problem](./reporting.md).

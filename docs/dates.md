# Dates

Of many songs, only the year is known. Of others you know the day, and of some a month without
its year. The app takes each of these, and shows what the files and the library have.

## How to write a date

A date is a year, a year with a month, or a full date:

| You enter    | It means             |
| ------------ | -------------------- |
| `2004`       | The year 2004        |
| `2004-06`    | June 2004            |
| `2004-06-05` | The 5th of June 2004 |

The year comes first, and hyphens are between the parts. Anything else is marked in red and not
saved, such as `2004-13` or a February 31.

Some programs write a date as `2017/10/18`, `2017.10.18` or `20171018`. The app shows such a date
as `2017-10-18`, and a save writes it like that, also if you have not edited it. A date that
starts with the day or the month, such as `10/11/2017`, stays as it is, as nothing says which of
the two numbers is the month. The same holds for a text such as `May 2004`: you see it until you
replace it.

## Three dates

- **Release date** is when the album or the song came out. The column **Release year** shows its
  year, and is in the list at first.
- **Recording date** is when the music was recorded, which matters for live recordings and for
  classical music.
- **Original date** is when the music first came out, for an album that was released again later.

Show the other columns with [**Manage Columns**](./columns.md#choose-the-columns).

### The parts of a date

Each date also has a column for its year, its month and its day, such as **Release year**,
**Release month** and **Release day**. They show and edit the parts of the one date: if the date
is `2004-06-05` and you change the month to `9`, it becomes `2004-09-05`.

With these columns, you can enter a part without the ones before it, such as a month whose year
you do not know. The column of the whole date shows what is known from the year on.

## Which date a file means

Most files have one plain date that does not say what it is the date of: the field `DATE` in a
FLAC file, or `TDRC` in an MP3 file. The app takes it as the release date, as most programs
write the release there and show it as the year of the album. Where a file also has a field that
is named after the release, such as `RELEASEDATE`, the two belong to the same tag, and a save
gives them the same value.

If the plain dates in your files are those of the recording, give that field to the other tag:

1. On the page [**Tag Mapping**](./tag-mapping.md) of **Settings**, select **Release date** and
   choose **Edit Tag**.
2. Set the plain date of each kind of metadata that you use to **Ignore**: `TDRC` for ID3v2,
   `DATE` for Vorbis comments, `©day` for MP4. Choose **Save**.
3. Choose **Edit Tag** for **Recording date**. Add the same fields there, as **Read and write**,
   and move them above `RECORDINGDATE` if they are to count first. Choose **Save**.
4. Choose **Apply**.

The columns show the dates in their new places at once. Your files change with their next save.

## What a file can hold

- **Most formats store all three forms**: FLAC and Ogg files, M4A files, and MP3 files with
  ID3v2.4 tags.
- **ID3v2.3 stores a year or a full date**, and no year with a month. If you have chosen
  [that version](./metadata.md#tags-that-an-old-player-can-read), such a file gets the year.
- **ID3v1 stores the year.**
- **No file stores a part without the ones before it**, such as a month without its year.

What a file cannot hold is not lost for a file in your library:
[the library keeps the whole date](./library-only.md), the columns show it, and a small mark in
the corner of the cell says that the file has less. Once you fill in what is missing, or the
file gets tags that have room for it, the next save of an edit in that file writes the whole
date.

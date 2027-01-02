# Rename and sort files

Once the tags are right, the names of the files can follow them. **Rename Files** names files
after their tags, and can sort them into folders that are named after tags too.

## Rename the selected files

1. Select the files in the **Files** panel and choose **Rename Files** above the list (F2). If none
   is selected, it takes all files in the list.
2. Choose a **Template**. The line below it says what the template does.
3. Look at the tree. It shows the folders and the names that the files would get. Point at a file
   to see where it is now.
4. Choose the button at the bottom right. It names what happens, such as **Rename 4 Files** or
   **Move 4 Files**.

Nothing changes on your drive before the last step. The app comes with two templates:

| Template         | What it does                                                      | Example                                                        |
| ---------------- | ----------------------------------------------------------------- | -------------------------------------------------------------- |
| **Loose Tracks** | Only renames. The files stay in their folders.                    | `Ada Fern - Slow Tide.flac`                                    |
| **Albums**       | Moves and renames inside the library folder that each file is in. | `Ada Fern/Paper Lanterns (2019)/02. Ada Fern - Slow Tide.flac` |

**Albums** makes a folder for the album artist and in it one for each album, with the year of its
release. If an album has more than one disc, the number of the disc is in front of that of the
track. Songs without an album artist go to `Unknown Artist`.

![The window Rename Files with the template Albums. The line below the template reads "Moves and renames inside the library folder that each file is in." The tree shows the folder "Northern Quay", in it the folder "Low Tide Signals (2023)", and in that the four songs, each with its track number and the artist in front of its title. The button at the bottom reads "Move 4 Files".](./screenshots/rename-files.png)

Either all files get their new names or none of them. If something goes wrong halfway, the app
puts every file back.

## What goes along

- **Files that are named like a song**, such as `02 Slow Tide.lrc` with the lyrics, get the new
  name and go with the song.
- **Covers and the other files of a folder** go along once all songs and videos of the folder go
  to the same new folder.
- **CUE sheets and playlists** beside the songs (`.m3u` and `.m3u8`) get the new names written
  into them.
- **A folder that is empty afterwards** is removed. Your library folders stay.

For the library, the files are the same ones as before. They keep their place in the playlist,
and everything that the library knows about them.

## Red and yellow names

- **A red file has an error**, and then no file can be renamed. It gets no name, for example because
  the tags for it are missing, another file has that name or would get it, or the file cannot be
  changed.
- **A yellow file can be renamed, but something stays behind**, such as a cover, or a playlist
  that keeps an old name.

Select such a file, or point at it, to read what is wrong. The count at the bottom, such as
**4 files with errors**, goes from one of them to the next. To go on, give the red files the tags
that they lack, or rename the others without them.

## Take a rename back

**Undo Last Rename**, in the same window, gives the files their old names and folders back. It
also works after you have closed the app. Only the last rename can be undone, and only while no
other file has taken one of the old names.

## New files wait in the folder incoming

New files often need work before they belong in the collection. A folder named `incoming`, at the
top of a library folder, is the place where they can wait. The files in it are in the library
like any others, so you can play and tag them.

1. **Get the files into `incoming`.** [Ripping a CD](./ripping.md) puts the new songs there, and
   [converting](./converting.md) can. Put an album that you have bought or downloaded there
   yourself, in a folder of its own, and choose **Refresh**.
2. **Check the tags.** Choose `incoming` below its library folder in **Navigation** to see only
   what is new, and correct the tags with any of the ways from the pages before this one.
3. **Move the files into the collection.** Select them, choose **Rename Files** and the template
   **Albums**. The songs go to the folders of their artist and album, and their covers go along.

`incoming` itself stays when it is empty, ready for the next album. Files whose tags you trust do
not have to wait there. Rip or convert them into another folder.

## Characters that a name cannot have

A title can have characters that a file name cannot have, such as `?` or `:`. At first, each of
them becomes `_`. **Renaming Files** in **Settings** lists what is replaced and by what. The list
covers what Windows, macOS and Linux do not allow, so that you can copy your files anywhere. Turn
off what your systems allow, choose other replacements, or add texts of your own. What the system
that you use the app on does not allow is always replaced, which on Windows is nearly all of the
list.

## Your own templates

**New** starts a template with only a file name. **Edit** changes the chosen one, or a copy of it
if it came with the app.

- **What it does** is whether the files are only renamed, moved or copied, and where the folders
  of the template are made: in the library folder that each file is in, or always in one folder
  that you choose.
- **Folders and file** has a row for each folder and one for the file name. **Add Folder** adds a
  folder.
- **Each row is made of parts**, which are tags and texts. **Add Tag** and **Add Text** add one.

A tag in a name has options of its own. The ones that matter most:

- **Text before** and **Text after** are only written if the file has the tag. In
  `Artist - Title`, the hyphen belongs to the artist, so a file without an artist is named by its
  title alone.
- **Digits** fills up a number with zeros, so that `3` becomes `03`.
- **If it is missing** leaves the tag out, or writes a text or another tag in its place.
- **Use this part** can depend on a tag. That is how **Albums** writes the disc only for albums
  with more than one.

The other options:

- **Case** writes a text in sentence case, title case, uppercase or lowercase, and **Max length**
  cuts off a long value.
- **Between parts** and **Unknown digits** are for dates. A day whose month is unknown is written
  as in `2019.xx.12`, and parts without a known one after them are left out, as in `2019`.
- **Add Condition** makes a part depend on several tags. With **and** between them, a file needs
  all of them, and with **or**, one is enough.
- Besides tags, a name can have the name of the file, its format, its bitrate, its sample rate,
  its channels and its resolution, and `Lossless` or `Lossy`.
- A slash in a tag or a text is replaced, and never starts a new folder. A folder in which nothing
  is written is left out for that file.

Two options are for the whole template:

- **Correct file extensions** gives a file the usual ending for what it is, such as `.flac` for
  a FLAC file that is named `.mp3`. It is off at first.
- **Take the other files of a folder along** is on at first. Turn it off to leave covers and
  other files where they are.

To take a template to another computer, open the arrow beside **Edit** and choose **Export
Template**. **Import Template** in the same place reads the file there. If the other computer
already has a template with that name, the new one gets a number. Tags of your own are found by
their names: the app lists those that are missing, and leaves out the parts that use them. Add
the tags and import the template again to get all of it.

## Files that cannot be moved

Files on a disc, on a drive that can only be read, or in a folder that you may not change cannot
leave their place. A template that moves files into one folder copies them instead, with the
covers and the other files that go along. The line below the template and the button say so
before you start.

This needs all selected files to be in such a place. If some of them can be moved, the others
are red, and you rename the two groups separately.

## Discs in folders

A [DVD or Blu-ray disc that is a folder](./videos.md#dvds-and-blu-ray-discs) is renamed as one
file without an ending: the folder that has `VIDEO_TS` or `BDMV` in it gets the name that the
template makes, and everything in it goes along as it is.

- **Stop a disc before you rename it.** One that plays can stop at its next part.
- **A folder with more than the disc stays where it is**, and its row is yellow. That is a folder
  that also has other songs or videos, or a second disc.
- **The folder that a disc gets must not be there yet**, so that a disc is never mixed with what
  another folder has.
- **A disc that cannot leave its place can only be copied**, such as a disc in a drive, or a
  folder that is a library folder.

## Other drives, and a rename that was interrupted

On the same drive, a file only gets another path. To another drive, the app copies all files,
compares the copies with the originals, and only then deletes the originals. It checks the free
room before it starts, and **Stop** ends it without a change until all files have their new
names.

If the app or the computer stops in the middle of a rename, the app puts every file back when it
starts again. If it cannot, for example because a drive is not connected, **Library issues**
says so. Connect the drive and choose **Refresh**. If that still does not help, **Rename Files**
offers **Leave the Files as They Are**. Some files can then have names that start with
`~rename-`.

On Windows, a file cannot be renamed while another program uses it, and the app says so. The
file that the app plays itself can be renamed.

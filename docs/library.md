# The library and its folders

The library is what the app knows about your files. The
[quick guide](./quick-guide.md#add-your-music) added one folder to it. This page is about what
comes after that: more folders, files that change on your drive, drives that are not connected, and
folders that you only want to look into.

## Add more folders

**Add Folder** above **Navigation** (Ctrl+O) adds another folder, also one on another drive. Each
folder that you add has a row of its own under **My Library**. You can also drag folders from the
file manager of your system into the window.

The library lists the audio and video files of a folder and of all its subfolders. Covers, booklets
and other files stay where they are, and are not listed. Files that OneDrive or a similar service
keeps only in the cloud are [downloaded](./limits.md#windows) when the app reads their tags.

A folder cannot be in the library twice. If you add one that is inside a folder of the library, the
app shows it there instead.

From a terminal, the program takes a folder, as in `media-organizer ~/Music`. The app then shows
that folder, and adds it to the library first if it is in none of its folders. If the app is open
already, its window shows the folder. On Windows, the program is `media-organizer.exe` in the
folder `%LOCALAPPDATA%\Programs\Media Organizer\bin`. It does not open a single file, or several
folders at once.

A library folder is listed by the last part of its path. If two have the same name, the folder
above each follows in parentheses, as in `Music (old)` and `Music (new)`.

## When files change on your drive

Each time the app starts, it shows the library as it was and then looks through all its folders in
the background. It lists new files, reads the tags of files that have changed, and marks files that
are gone as missing.

While the app is open, it does not notice what other programs do in your folders. After you have
copied a new album into one, choose **Refresh** above **Navigation**, or press F5, and confirm with
**Refresh** or Enter. The window that opens lists your library folders, all of them checked, and
has two options:

- **Remove missing files** is turned on. The library forgets a file that is no longer in its
  folder. Turn it off to keep such files in the list, marked as missing. If another file has the
  name of a missing one by now, the missing one is listed with **(replaced)**.
- **Force refresh** is turned off. A refresh only reads the files whose size or time has changed.
  Turn it on to read every file again.

To refresh only one folder, right-click it in **Navigation** and choose **Refresh**. The window
then offers the same two options for that folder and its subfolders.

A file that you moved or renamed with another program is still the same file for the library after
a refresh, as long as it is in one of its folders. It keeps its place in the playlist.

This only works if the file did not change as well. Some tag editors save the tags and rename the
file in one step. The next refresh then adds it as a new file, and treats the old one like a file
that was deleted. The playlist still has the old one. If the old one has [values that only the
library knows](./library-only.md), it stays in the list with them, marked as missing. To avoid this,
rename such files in the app, or let the other program do one of the two, refresh, and then the
other.

## A drive that is not connected

Files on a USB drive or a network share stay in the library while the drive is away, and the list
still shows the tags that they had. Once the drive is back, the next refresh finds them again.

On Linux, there is one exception: a drive or share that you mount by hand, without an entry in
`/etc/fstab`. The folder where it was mounted is still there while it is away, so its files can look
deleted. Turn off **Remove missing files** each time you refresh then. Otherwise the library forgets
the files, and adds them as new ones once the drive is back. The refresh at the start of the app
never forgets files.

This happens with each such folder inside a library folder. If the drive is mounted at the library
folder itself, its files stay as long as the folder below is empty. A single hidden file in it, such
as `.directory`, makes them look deleted.

While there are such files, **Navigation** has the row **Unavailable files**, which lists them
together with the missing ones. If a drive is gone for good, select its files there, right-click
them and choose **Remove _n_ Files from Library**. The app asks before it does that.

## Take a folder out of the library

Right-click the folder in **Navigation** and choose **Remove Folder from Library**. The library
forgets the folder and its files. The files themselves stay on your drive.

## Look into a folder without adding it

**This device** in **Navigation** leads to every folder of your computer. Click its arrow for
**Home**, **File System** and your drives, or on Windows for **Home** and each drive with a letter.
Then go on to the folder that you want, and click it. On Windows, the folders in **Home** have the
names that Explorer shows in the language of Windows. Point to one to see its path.

The **Files** panel lists the audio and video files of that folder, and you can play them and edit
their tags as in the library. Nothing is added to the library by that. This is useful for a USB
drive, or for new music that you want to check first.

- A folder under **This device** lists only its own files. To list those of its subfolders too,
  turn on **Include subfolders under This device** on the page **Navigation** of **Settings**.
- To add such a folder to the library after all, right-click it and choose **Add to Library**.

## Several libraries

One library is enough for most collections. Make a second one for a part of your collection in which
clearly different columns matter. Classical music is the typical case: you look for the composer,
the work and the conductor there, while other music needs little more than the artist, the album and
the title. Each library has its own columns and its own sorting in the **Files** panel, so you do
not have to change them each time that you go from one to the other.

1. Right-click **Entire collection** or **My Library** in **Navigation**, and choose **New
   Library**.
2. Type a name, and confirm it.
3. Choose **Add Folder** in the middle of its empty list. To add more folders later, right-click the
   library.

Each library lists its own files, and **Entire collection** lists those of all libraries. The rows
for artists, albums and other tags also cover all of them.

Once you have two libraries, **First** marks the oldest one you still have. You can rename it, and
it stays the first even if you move it down the list. It is called **My Library**, in the language
of the app, until you give it a name. If you rename it and leave the name empty, it is called that
again. Only the other libraries have **Remove Library** on their menu. Removing a library leaves its
files on your drive. To put a folder in another library, right-click the folder and choose **Move to
Library**.

![Navigation with the first library selected. Its menu has Rename Library and no Remove Library.](./screenshots/libraries.png)

The first library, **Entire collection**, **This device** and the rows for tags share the same
[columns](./columns.md) in **Files**. They also share the same columns in **Edit Tags**, which you
can arrange independently of **Files**.

For each additional library and the folders in it, both tables remember which columns you show,
their order and their widths.

- **Files** starts with the columns you see when you create the library. It remembers the sorting
  for that library even after you close the app. The shared sorting lasts until you close the app.
- **Edit Tags** starts with a copy of its shared columns. Open a recording from **Classical**, for
  example, and you see the columns you chose for **Classical**. Open the same recording from
  **Entire collection** and you see the shared ones.

The **Playlist** has its own columns whichever library you choose. Your presets for columns, custom
tags and settings are the same for all libraries.

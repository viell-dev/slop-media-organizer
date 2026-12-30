# Problems with files, and deleting

## Files that the app cannot read

The button with the warning sign above the files reads **No issues** most of the time. When
something went wrong while the app read your folders, it lights up and counts, as in **1 issue**.
Click it for the window **Library issues**.

Each entry says what failed, with which file and in which folder, and why. These are the kinds:

- **Failed to read:** a file could not be read. **Not a recognized audio file** is a file that has
  the ending of a song and something else in it, or nothing at all. **Damaged tags or audio
  data** is a file that starts right, and whose tags or description of the sound then break off.
- **Failed to list:** a file or folder could not be looked at, mostly because you are not allowed
  to open it.
- **Check subtracks:** the songs that a [recording](./subtracks.md) lists do not fit it, or the CUE
  sheet beside it cannot be read.

A file that is only cut off later, such as half a download, is no issue here. The app reads the
start of each file, and not all of its sound. Such a song ends too early when you play it, or does
not play at all.

Select an entry and choose **Show in List**, or double-click it. The window closes, and the list
behind it selects the file, so that you can play it, open its folder with **Show in File
Manager** or **Show in Explorer**, or [delete it](#delete-files). Ctrl+C copies the selected
entries as text, with the full path of each file.

An issue goes away once a refresh finds it settled: after you have replaced the file with a good
copy, for example, or removed it.

The tag editor has the same button. There it opens **Tag editor issues**, which lists
[what a save would lose or could not write](./saving.md#look-before-you-save).

## Delete files

Right-click the selected files and choose **Delete _n_ Files**. The app counts first, and shows
how many files would go and how large they are. Then you choose:

- **Move to Trash** puts the files into the trash of your desktop, where your file manager can
  take them out again. On Windows, it is **Move to Recycle Bin**. The app only offers it if there
  is a trash for all of the files, which most network drives do not have.
- **Delete Permanently** deletes them at once, and nothing brings them back.
- **Cancel** leaves everything as it is, and so do Enter and Escape.

Only the files in the list go. Covers, lyrics and CUE sheets beside them stay. The files also
leave the library and the playlist.

There are two more commands that delete:

- **Delete Folder**, in the menu of a folder in **Navigation**, deletes the folder with everything
  in it. The window says how many of its files the app does not list, such as covers, and names
  one of them.
- **Delete Files from Disk**, in the menu of the playlist, deletes the selected files of the
  playlist. **Remove from Playlist** beside it only takes them out of the playlist.

A file that cannot be moved to the trash stays where it is. The app never deletes it permanently
in its place.

## What comes next

This is the last page about putting a collection in order. The next pages are for those who want
to decide what exactly is in their files. They start with
[what a save changes in a file](./metadata.md).

# Columns, presets and panels

The **Files** panel, the **Playlist** panel and the tag editor each show a table, and each table
has columns of its own. For each [additional library](./library.md#several-libraries) and its
folders, **Files** and **Edit Tags** each remember a separate set of columns. Everywhere else each
table uses the columns of the first library.

## Move a column, and make it wider

- Drag a heading to another place to move its column.
- Drag the right edge of a heading to make the column wider or narrower. A double-click on that
  edge makes the column as wide as its contents.

## Choose the columns

Right-click a heading and choose **Manage Columns**. The window lists every column that the table
can have, from the leftmost one down. Its title names the table that it is for. What you change
there changes in the table at once.

![The window "Manage Columns · Files". A list has a check box for each column. Artist to File name are checked, and the columns below them, from Total tracks on, are not. Above the list is the choice of a preset, which says "Files Simple".](./screenshots/columns.png)

- **Show or hide a column** with its check box.
- **Move a column** by dragging its row, or select it and use **Move Up** and **Move Down**. To
  move several at once, select them with Shift or Ctrl.

There is a column for every tag, and there are columns for what the file itself is like: **File
name**, **Folder**, **File format**, **Duration**, **Bitrate**, **Sample rate**, **Channels**,
**Resolution** and **Size**.

**Reset Columns**, in the same menu as **Manage Columns**, brings back the columns that the table
started with, their widths, or both.

## Presets

A preset is a choice of columns in an order. Choose one under **Preset** at the top of **Manage
Columns**. The app comes with these:

- **Files Simple** has the artist, title, duration, track, disc, album, release year, album artist,
  genre, favorite, rating, folder and file name. The **Files** panel starts with it.
- **Files Advanced** has more tags, such as the totals of tracks and discs, the release type, the
  label and the catalog number.
- **Playlist Simple** has the artist, title, duration, album, release year, genre, favorite and
  rating. The **Playlist** panel starts with it.
- **Tag Editor Simple** has the track, disc, artist, title, album artist, album, release date and
  genre. The tag editor starts with it.
- **Tag Editor Advanced** has many more tags, among them the sort orders, the label and the lyrics.

Every preset can be chosen for every table. To keep columns that you have put together, choose
**Save** and give them a name. Your presets are listed below those of the app.

A preset does not change how wide the columns are.

## A column that puts tags together

A computed column shows several tags of a file as one text. **Full title** comes with the app. It
shows the title with the subtitle and the version, as in `Slow Tide - Reprise (Live)`, and leaves
out what a file does not have. Check it at the end of the list in **Manage Columns**. An **ƒ**
marks such columns in the list and in their headings.

To make one of your own:

1. Choose **New Column** in **Manage Columns**.
2. Type a **Name**.
3. Put the column together under **What it shows**, from tags and texts, in the same way as
   [a template for file names](./renaming.md#your-own-templates). A tag can have text before and
   after it that is only shown if the file has the tag.
4. Look at the **Preview**, which shows what the files in the list would get, and choose **Save**.

**Edit** changes the selected computed column, and **Delete** removes it. You can sort by such a
column, and a preset can have it. It has nothing to edit, so the tag editor does not show it, and
a search does not look at it.

## Show, hide and resize the panels

- **Show and hide:** the three buttons at the end of the toolbar above the files are for
  **Navigation**, **Playlist** and **Now Playing**. The × in the heading of a panel hides it too.
- **Resize:** drag the edge between two panels.

The app remembers which panels are shown and how large they are, as it remembers the size of the
window. If the window gets too small for all of them, the **Files** panel gives up room first, and
gets it back when the window grows.

## Light and dark

The app follows your desktop: it is dark when the desktop is. To choose yourself, open **Settings**
above the files, go to the page **Appearance**, and set **Color mode** to **Light** or **Dark**.

![The window in the dark look, with the same panels as in the light one: Navigation on the left, the files and the playlist in the middle, Now Playing on the right and the player at the bottom.](./screenshots/window-dark.png){.light-only}
![The window in the light look, with the same panels as in the dark one: Navigation on the left, the files and the playlist in the middle, Now Playing on the right and the player at the bottom.](./screenshots/window.png){.dark-only}

The same page has **Panel colors**, which gives each panel one of five colors.

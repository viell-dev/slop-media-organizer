# Edit tags in the table

The [quick guide](./quick-guide.md#correct-its-tags) opened the tag editor and changed one title.
The editor is made for more than that: it changes a tag in a hundred files as easily as in one.
This page shows how. Nothing on it changes a file before you choose **Save**, which has
[a page of its own](./saving.md).

## Open the files that you want to change

Select the files in the **Files** panel and choose **Edit Tags** (Ctrl+E). If none is selected, the
editor opens all files in the list: choose an album in **Navigation**, for example, and then **Edit
Tags**. The editor has a row for each file. Open only the files that you mean to change, as a save
looks at all open files.

The editor has columns of its own. Right-click a heading and choose
[**Manage Columns**](./columns.md#choose-the-columns) to show other tags, or choose the preset
**Tag Editor Advanced** there. A heading in italics belongs to a column that cannot be edited, such
as **File name**. **Filepath** below the table shows where the file of the current row is.

## Move around and select

The table works like a spreadsheet.

- **Move** with the arrow keys and Tab. Ctrl with an arrow key jumps to the end of the data in
  that direction.
- **Select several cells** by dragging over them, or hold Shift while you move or click. Ctrl with
  a click starts another selection beside the first one.
- **Select whole rows and columns:** click the number of a row, or hold Shift and click a heading.
  Ctrl+A selects everything.

## Change a cell

Double-click a cell, or press F2 or Enter on it, and type. If you start typing without that, the
new text replaces the old one. Enter keeps the edit, Escape drops it, and Tab keeps it and goes to
the next cell.

Delete empties the selected cells. An empty cell means that the file has no such tag after the
save.

A red bar and a red line under a value mean that it cannot be stored, such as `Spring 2023` as a
date. Hold the pointer over the cell for the reason. The warning button beside **Info** counts
the files with such values, and its window leads to them. A save leaves these files as they are and
keeps your edits of them in the table, so that you can correct the value and save again.

## Give many files the same value

To set the album, the year or the genre of a whole album, there are three ways:

- **Fill Down** (Ctrl+D): type the value into the topmost cell, then select that cell and those
  below it, and press Ctrl+D. With only one cell selected, the value goes into all rows below it.
- **Fill with Value** under **More** asks for a text and puts it into all selected cells.
- **Paste:** copy one value, select the cells that are to get it, and press Ctrl+V.

**Fill Down**, **Copy** and **Cut** keep [several values](./several-values.md) when you give them to
another cell that takes them. A single genre called `Rock; Pop` stays one genre. If the cell you
copy has two genres, the other cells get two, even if they already show the same text. Pasting text
from another program works like typing it.

## Number the tracks

1. Put the rows into the order of the album. Click a heading to sort by it, or drag rows by their
   numbers. Alt+Up and Alt+Down move the selected rows too.
2. Click the first cell of the column **Track**.
3. Choose **More** → **Auto-number**.

The window shows which cells get a number before you apply it. From one cell, it numbers the
column down to its end, and from several selected cells only those. **Minimum digits** writes
`01` in place of `1`.

The order of the rows only lasts while the editor is open. It changes nothing in the files.

## Replace text and correct capitals

**Find and Replace** (Ctrl+H) under **More** works on the selected cells, or on the whole table.
With **Regular expression** turned on, the replacement can use parts of what was found, as `$1`.

**Uppercase**, **Lowercase**, **Title Case** and **Sentence Case** in the same menu change the
capitals of the selected cells.

These commands and **Find and Replace** work on each value separately. In a cell with two genres,
you can replace text in either genre. A search cannot match across the two.

## Copy and paste

Ctrl+C, Ctrl+X and Ctrl+V work on the selected cells, and they are in the menu of a right-click
too. Several cells are copied as a spreadsheet copies them, so you can paste them into one, change
them there, and paste them back. A paste starts at the current cell and ends at the edges of the
table.

## Several values in one tag

A song can have two genres or three composers. When you type several values, a semicolon and a space
separate them. Typing `Rock; Pop` gives you two genres and `Rock;Pop` gives you one. What separates
two values is lighter and in italics.

An artist such as _Ada Fern feat. Milo Reyes_ is one text, and it stays one artist unless you
split it.

**Split Cell** (F4) opens a window for all of these tags, in which you say where the names or values
are, and add, remove and reorder them. [Several values and artists](./several-values.md) has the
rest, such as how to split many cells at once.

## Listen while you edit

The four buttons in front of **Filepath** play the file of the current row, so that you can hear
what a song is before you name it. A ▶ beside the row number marks the row that plays. This is the
player of the main window, and the playlist stays as it is.

## Find the tempo

**BPM** under **More** fills the tag of that name, the beats per minute.

- **Tap BPM** is for the current song. Play it, and press Space on each beat.
- **Calculate BPM** measures every song that has a selected cell, and fills in the cells that are
  empty. Turn on **Replace existing BPM values** to change the others too. A calculated tempo can
  be wrong, often by half or by double, and **Halve BPM** and **Double BPM** correct that.
- **A ?** beside the number of a row marks a result that the app is unsure of, and **Select
  Unsure BPM** selects those songs together. Songs under 90 seconds always get the mark. So do
  songs over ten minutes, of which only the first ten minutes are measured.

## Take an edit back

**Undo** (Ctrl+Z) takes back the last edit, and a command that changed many cells counts as one.
**Redo** (Ctrl+Shift+Z) brings it back.

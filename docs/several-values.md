# Several values and several artists

A song can belong to two genres, and a song can be by two artists. If a file has `Rock/Pop` as its
genre, that is one genre with that name, and the song is neither under Rock nor under Pop in
**Navigation**. This page is about making such a text several values, and about artists, for
which the app is more careful.

[Edit tags in the table](./edit-tags.md#several-values-in-one-tag) has the short form: in the tag
editor, a semicolon with a space after it separates two values, and **Split Cell** (F4) shows the
values of a cell as a list.

## Split what the files have

Many files come with several values in one text, divided by a slash or another sign. To split
them:

1. Open the files in the tag editor and select the cells, or whole columns.
2. Choose **More** → **Split Multiple Values**.
3. Check the edits, which are marked as usual, and choose **Save**.

The command works on the tags that often have several values, such as **Genre**, **Mood**,
**Grouping**, **Keywords**, **Language** and **Label**, on the people such as **Composer** and
**Producer**, and on custom tags. It leaves titles, albums and comments alone, so a slash in a
title does no harm when whole rows are selected. One **Undo** takes all of it back.

**Multiple Values** in **Settings** decides where a text is divided:

- **Separate at each character** has `;`, `/` and `|` at first, and line breaks separate too.
  Spaces around these go away. A comma does not separate, as too many names have one.
- **Never split** lists names that stay whole, even among other values. At first these are
  `AC/DC`, `M/A/R/R/S` and `R&B/Hip-Hop`. Add your own.

## Files that hold one value

Not every file can store several values of a tag. FLAC, Ogg and M4A files can, and so can MP3
files with ID3v2.4 tags. An ID3v2.3 tag has room for one text in each tag, and so have the old
ID3v1 tag and the RIFF INFO of WAV files.

There, a save joins the values with a semicolon and a space, as in `Rock; Pop`. **Info** in the
tag editor shows that under **Values saved together**. For a file in your library, the app still
knows the values, and lists the song under each of them.

## Why artists are not split by the app

_Ada Fern feat. Milo Reyes_ looks like two artists, and so does _Ada Fern & The Quiet Hours_. But
_Simon & Garfunkel_ is one name, and so are _Earth, Wind & Fire_ and _AC/DC_. No rule tells
these apart, so the app never splits an artist by itself. The whole text is one artist until you
say otherwise, and the song is listed under that text.

## Say who the artists are

1. In the tag editor, go to the cell in the column **Artist** and press F4, or click the button
   at its right.
2. The window has a row for each name that the app has found, with the **Text before** it, such
   as ` feat. `. Correct the rows: **Join with Previous** makes one name of two, and **Add** and
   **Remove** change the list. **Afterwards** shows the cell as it will be.
3. Choose **Split**, and **Save** in the editor.

![The window that splits an artist, for "Northern Quay feat. Tin Lanterns". It has two rows. The first has the name "Northern Quay" and nothing before it. The second has the text " feat. " before the name "Tin Lanterns". The line "Afterwards" shows both names with "feat." in italics between them.](./screenshots/split-artist.png){width=610}

In the cell, the text between the names is then lighter and in italics. The library lists the
song under each artist, and **Now Playing** has a link for each.

**The file keeps the whole text in its tag**, so every other program shows the artist as before.
The names are stored beside it in a field of their own, `ARTISTS`, which some other programs
read too, where the file has room for several values. The split itself is in a field that only
this app reads.

- **For many songs at once**, select the cells and choose **More** → **Split Multiple Artists**.
  It takes the best guess for each cell and opens no window, so look at the result before you
  save.
- **Never Split** in the window keeps a name whole from then on, in every song.
- **Remove Split** makes the text one artist again.
- **Album artist** and the two sort orders can be split in the same way.

A split cell is safe from typing: a key press changes nothing in it, so that no split is lost by
accident. Press Enter or F2 for the window. Delete empties the cell with its split.

## The settings for artists

**Multiple Artists** in **Settings** has what the guess goes by:

- **Joiners** are the texts between two names at which a cell can be split, such as ` feat. `,
  ` & ` and ` and `. The page shows a space as `␣`, as the spaces count. You can add and remove
  joiners.
- **Replace with** gives a joiner another spelling, such as ` feat. ` for ` ft. `. With **Replace
  joiners when splitting** turned on, a split writes these spellings into the tag. It is off at
  first, and a split leaves the text as it is.
- **Never split** lists the names that stay whole.

## What other programs have stored

Some programs store the single artists beside the whole text, in the field `ARTISTS`. Names alone
do not say where they are in the text, so such a file is not split by that. The window offers
them: **Guessed from** says where its rows come from, and lets you choose if there are several
guesses.

A split that Helium Music Manager has stored, with bars around the names, says where the names
are. The app takes it as it is, if it still fits the text of the artist.

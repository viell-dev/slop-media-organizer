# Several values and several artists

A song can belong to two genres, and a song can be by two artists. If a file has `Rock/Pop` as its
genre, that is one genre with that name, and the song is neither under Rock nor under Pop in
**Navigation**. To have it under both, split the tag. That works in the same way for genres,
artists, composers and all other tags that can have several values.

Nothing is split before you ask for it, and you see the result before you save.

## Split a cell

1. In the tag editor, go to the cell and press F4, which is **Split Cell**, or click the button at
   its right.
2. The window has a row for each value that the app has found, with the **Text before** it. Correct
   the rows: **Join with Previous** makes one of two, and **Add** and **Remove** change the list.
   **Afterwards** shows the cell as it will be.
3. Choose **Split**, and **Save** in the editor.

![The window that splits an artist, for "Northern Quay feat. Tin Lanterns". It has two rows. The first has the name "Northern Quay" and nothing before it. The second has the text " feat. " before the name "Tin Lanterns". The line "Afterwards" shows both names with "feat." in italics between them.](./screenshots/split-artist.png)

- **Never Split** keeps a name whole from then on, in every song and every tag.
- **Remove Split** makes one value of the text again.
- **Guessed from** says where the rows come from, and lets you choose if there are several guesses.

The text between two artists says something, so you can change it: ` feat. `, ` & ` or any other. In
all other tags, there is always a semicolon and a space between two values.

![The same window for the genre "Post-Rock/Ambient". The first row has "Post-Rock", and the second one "Ambient" with a semicolon and a space before it, which cannot be changed. The line "Afterwards" shows "Post-Rock; Ambient" with the semicolon in lighter italics.](./screenshots/split-genre.png)

## Split many cells

1. Select the cells, or whole columns.
2. Choose **More** → **Split Selected Cells**.
3. Check the edits, which are marked as usual, and choose **Save**.

Each cell is split by the rules for its tag, and one **Undo** takes all of it back. Titles, albums
and comments stay as they are, so a slash in a title does no harm when whole rows are selected.
Artists are split by the best guess, so look at these before you save. To leave them alone, do not
select their columns.

## What a split looks like

In a split cell, the text between two values is lighter and in italics. So you can tell the two
genres _Rock_ and _Pop_ from a single one that is called `Rock; Pop`.

- **You can type several values**, such as `Rock; Pop` for two genres. A semicolon without a space
  after it is part of the value, and so is one in parentheses. An artist or a title that you type
  stays one text unless the file already has several values for that tag.
- **A split artist is safe from typing**, as a new text would not say where its names are. A key
  press changes nothing in it. Press Enter or F2 for the window. Delete empties the cell with its
  split.

## Choose where a text is divided

**Splitting** in **Settings** has what the guess goes by:

- **Joiners of artists** are the texts between two names, such as ` feat. `, ` & ` and ` and `. The
  page shows a space as `␣`, as the spaces count. You can add and remove joiners.
- **Replace with** gives a joiner another spelling, such as ` feat. ` for ` ft. `. With **Replace
  joiners when splitting** turned on, a split writes these spellings into the tag. It is off at
  first, and a split leaves the text as it is.
- **Separators of other tags** are `;`, `/` and `|` at first, and line breaks separate too. Spaces
  around these go away. A comma does not separate, as too many names have one.
- **Never split** lists names that stay whole, even among other values. It has many well-known
  artists at first, and `AC/DC`, `M/A/R/R/S` and `R&B/Hip-Hop`. Add your own.

## Why artists are not split by the app

_Ada Fern feat. Milo Reyes_ looks like two artists, and so does _Ada Fern & The Quiet Hours_. But
_Simon & Garfunkel_ is one name, and so are _Earth, Wind & Fire_ and _AC/DC_. No rule tells
these apart, so the app never splits an artist by itself. The whole text is one artist until you
say otherwise, and the song is listed under that text.

The library lists a song with a split under each artist, and **Now Playing** has a link for each.
**Album artist** and the two sort orders can be split in the same way.

## What a save writes

**For artists, the file keeps the whole text in its tag**, so every other program shows the artist
as before. The names are stored beside it in a field of their own, `ARTISTS`, which some other
programs read too, where the file has room for several values. The split itself is in a field that
only this app reads.

**In all other tags, each value is stored by itself**, such as two genres under `GENRE`. That is
where other programs look for them, so there is no other field.

## Files that hold one value

Not every file can store several values of a tag. FLAC, Ogg and M4A files can, and so can MP3 files
with ID3v2.4 tags. Most fields of ID3v2.3 hold one text, as do the old ID3v1 tag and the RIFF INFO
of WAV files. ID3v2.3 can still list several people in a role such as **Producer**.

Where only one text fits, a save joins the values with a semicolon and a space, as in `Rock; Pop`.
**Info** in the tag editor shows that under **Values saved together**. For a file in your library,
the app still knows the values and lists the song under each of them. Songs within a file, as on a
cue sheet, keep just one text per tag even in the library. In a new library or on another computer,
**Split Selected Cells** gets the values back from the text.

A file that is in no library has nothing that remembers the values, so there `Rock; Pop` is one
value again after a save.

## What other programs have stored

Some programs store the single artists beside the whole text, in the field `ARTISTS`. Names alone
do not say where they are in the text, so such a file is not split by that. The window offers
them under **Guessed from**.

A split that Helium Music Manager has stored, with bars around the names, says where the names
are. The app takes it as it is, if it still fits the text of the artist.

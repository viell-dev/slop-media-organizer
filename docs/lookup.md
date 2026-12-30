# Look up tags

For an album that was released, somebody has most likely typed its tags already. **Look Up Tags**
gets them from [MusicBrainz](https://musicbrainz.org/), a database of releases that volunteers
maintain, and the cover from the [Cover Art Archive](https://coverartarchive.org/). You need no
account for either.

## Look up an album

1. Open the files of one album in [the tag editor](./edit-tags.md), and choose **More** → **Look
   Up Tags**. In the wizard, the command is in the same menu.
2. Check **Album** and **Artist**, which the window takes from the files, and choose **Search**.
3. The list shows the releases that were found. One album often has several: another country,
   another year, more tracks. Compare the dates, labels and track counts, select the one that you
   have, and choose **Next**. **Open Website** shows the selected release at MusicBrainz.
4. The window now has each of your files beside the track that the app takes it for. Check them. A
   warning marks a file whose length differs much from that of its track. To correct a file, open
   the list of tracks beside it and choose another one, or **(none)** to leave the file out. If
   the files are in the order of the album, **Match in File Order** gives the first file the first
   track, the second file the second one, and so on.
5. In the table below, check the boxes of the tags that you want. They are for all files. Select a
   file to see what it has now and what it would get.
6. Choose **Apply**. The line beside it says how many cells would change.

The tags are then edits in the editor, and nothing is written yet. Look at them, and at **Info**.
One **Undo** takes back the whole lookup. **Save** writes it.

## Other ways to search

- **By barcode or catalog number:** type it into the field below **Album**. A link to a release at
  MusicBrainz works there too, and leads straight to that edition.
- **Search by Track Lengths** is for a complete CD whose files are in the order of its tracks. It
  needs no tags at all.

## What is replaced

**Overwrite existing values** decides what happens to tags that a file already has. Turned off, a
tag only gets a value if it is empty. Turned on, the values of the release replace yours. A tag
that the release has no value for is never emptied.

## The cover

Check **Front cover** to take the picture of the release too. The window shows its size before you
apply it. With **Overwrite existing values** turned off, a file that has a front cover keeps it.

## Find the same release again

Take **MusicBrainz release ID** and **MusicBrainz release track ID** among the tags. With them in
your files, the next lookup goes to the same edition and to the right tracks at once, also after
you have changed the titles.

## What is sent

Opening the window sends nothing. A search sends the words that you entered, or the lengths of the
tracks, and then the ID of the release that you choose. For the cover, that ID goes to the Cover
Art Archive. Each request names the app and its version. No file and no file name is sent.

The artists come as the release credits them, so _Ada Fern feat. Milo Reyes_ is one text. To have
it [divided into two artists](./edit-tags.md#several-values-in-one-tag), also check **Artist
split**.

# Tags from file names

Files often come without tags, and with all that is known about them in their names, as in
`01 - Hollow Pines - First Frost.mp3`. The tag editor can read the tags out of such names.

1. Open the files in [the tag editor](./edit-tags.md).
2. Choose **More** → **Tags from File Name**. With one cell selected, the command is for all files
   in the editor. With more selected, it is for the files of those cells.
3. Enter a pattern that describes the names, and look at the preview.
4. Choose **Apply**.

![The window Tags from File Name with the pattern "%track% - %artist% - %title%". The preview has three files. For each, it shows the name, "3 changes", the track number and the artist "Hollow Pines". The line below says "9 cells would change".](./screenshots/file-names.png)

The tags are then edits in the table. Check them there, and choose **Save** to write them.

## The pattern

The pattern is a file name without its ending, with a placeholder for each tag. A placeholder is
the name of the tag between percent signs.

| Pattern                        | File name                             | What is read                                          |
| ------------------------------ | ------------------------------------- | ----------------------------------------------------- |
| `%track% - %title%`            | `03 - Paper Lanterns.mp3`             | Track `3`, title `Paper Lanterns`                     |
| `%track% - %artist% - %title%` | `01 - Hollow Pines - First Frost.mp3` | Track `1`, artist `Hollow Pines`, title `First Frost` |
| `%artist% - %album% - %title%` | `Ada Fern - Live - Slow Tide.mp3`     | Artist `Ada Fern`, album `Live`, title `Slow Tide`    |

- **Common Patterns** has a few to choose from, and **Insert Tag** lists the placeholders of all
  tags.
- A placeholder is the name of the tag between percent signs, as in `%albumartist%`. Capitals and
  spaces do not matter in it. The totals of tracks and discs are `%tracktotal%` and
  `%disctotal%`, the release date is also `%date%`, and `%%` is a percent sign.
- Use each tag once. A placeholder takes the shortest text that lets the rest of the pattern fit.
- The pattern has to fit the whole name. Text between the placeholders, such as ` - `, has to be
  in the name exactly as in the pattern.
- A track or disc number loses its zeros at the front, so `03` becomes `3`.

## The options

- **Apply cleanup rules** tidies a name before the pattern reads it. At first, it replaces each
  `_` with a space, so `03_-_Paper_Lanterns.mp3` fits the first pattern above. The file keeps its
  name. The rules are in **Settings**.
- **Include parent folders** lets the pattern start with the folders that the file is in, with a
  slash after each: `%artist%/%album%/%track% - %title%`.
- **Overwrite existing values** replaces the tags that a file already has. It is turned off at
  first, and then only empty cells get a value.

## The preview

The preview has a row for each file, with its name, how many of its tags would change, and the
value that was read for each tag. `Old → New` means that a value is replaced, and a value in gray
changes nothing. A file whose name does not fit the pattern is skipped and keeps all its tags. The
line below the preview counts the cells that would change and the files that are skipped.

After **Apply**, one **Undo** takes the whole step back.

The other direction, from the tags to the names of the files, is
[Rename and sort files](./renaming.md).

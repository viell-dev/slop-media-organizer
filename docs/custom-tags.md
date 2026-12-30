# Tags of your own

The app has a tag for most things that people note about music. For what it lacks, such as the
occasion that a song fits, where you bought an album, or a field that only one of your programs
writes, you make a **custom tag**. It gets a column like any other tag, and you can edit, search
and sort by it, and use it in file names.

## Add a tag

1. Choose **Settings** and then **Tag Mapping** under **Advanced**.
2. Choose **Add Custom Tag**.
3. Type a **Name**, such as `Occasion`. It is the title of the column.
4. Look at the list **Fields, in the order they are tried**. It gets a field for each kind of
   metadata, named after the tag. Leave them, change them, or remove those that you do not want.
5. Choose **Save**, and **Apply** on the page.

The column is then at the end of the columns in the **Files** panel, the playlist and the tag
editor. [**Manage Columns**](./columns.md#choose-the-columns) moves and hides it.

Choose a name that no built-in tag has in English or in the language of the app. If two tags have
the same name after an update or a change of language, the app adds “(custom tag)” to yours in
headings and lists. The name you edit and the fields in your files stay the same.

## Where its values are stored

These are the fields that a new tag gets:

| In                                        | The field is                          | For the name `Occasion`          |
| ----------------------------------------- | ------------------------------------- | -------------------------------- |
| ID3v2, as in MP3 files                    | `TXXX:` and the name                  | `TXXX:Occasion`                  |
| Vorbis comments, as in FLAC and Ogg files | The name in capitals                  | `OCCASION`                       |
| APEv2, as in WavPack files                | The name                              | `Occasion`                       |
| MP4, as in M4A files                      | `----:com.apple.iTunes:` and the name | `----:com.apple.iTunes:Occasion` |
| Windows Media, as in WMA files            | The name                              | `Occasion`                       |
| Matroska, as in MKA and MKV files         | The name in capitals                  | `OCCASION`                       |

These are the places that other programs use for tags of their own, so most of them show the
value under the same name. The fields work as
[those of any tag](./tag-mapping.md#the-fields-of-a-tag): you can add a field, change what the app
does with it, and put the fields in another order.

- **To show what another program has written**, give the tag the field of that program. Select a
  file that has a value there before you choose **Add Custom Tag**. **Other fields of the sample
  file** then lists the field, and **Add** puts it into the list.
- **To keep a tag for yourself**, remove all its fields. The window then says **No field. Only
  the library keeps the values of this tag.** Nothing of it goes into your files, and
  [the library alone has it](./library-only.md).
- **To keep a field in your files** when a save
  [removes all unmapped fields](./metadata.md#nothing-in-the-files-that-the-app-has-no-tag-for),
  add it to a custom tag. A field without text, such as a block of data, comes in as **Ignore**,
  which leaves it alone.

A custom tag takes [several values](./several-values.md) where the other text tags of the same
file do.

## Change or remove a tag

Select the tag on the page **Tag Mapping**. Custom tags have rows of their own, outside the
groups.

- **Edit Tag** changes its fields and its name. The column keeps its place and its width.
- **Hidden** takes its column out of the app and leaves everything else as it is.
- **Remove Custom Tag** removes the tag and its column. The values stay in your files, in the
  fields that the tag had. What only the library has of it is lost, and the app says for how
  many files before it does that.

Custom tags are part of the library, and are the same for all library folders.

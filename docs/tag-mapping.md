# Where tags are stored

A **tag** is what you see and edit, such as **Artist**. A **field** is the place where a file
stores it. The artist is in the field `TPE1` of an MP3 file and in the field `ARTIST` of a FLAC
file. For the common tags, all programs use the same fields. For many others they do not, and
then one program does not show what another one has written.

The app comes with fields for every tag, chosen as most programs and files have them. The page
**Tag Mapping** shows them, and lets you change where each tag is read from and written to.

## The page Tag Mapping

Choose **Settings** and then **Tag Mapping** under **Advanced**. The page is
[locked the first time](./metadata.md#open-the-page).

The list has every tag of the app, many more than the columns show at first. Tags that belong
together are in a group, such as **ReplayGain**, which opens with its arrow.

- **Hidden** takes a tag out of the app: out of the menus for columns, the search, **Navigation**
  and **Now Playing**. That changes nothing in your files, and a save treats the tag as before.
  Press Space to hide or show the selected tags.
- **What a save does** sums up the fields of the tag: **Read and write** if a save writes at
  least one of them, or else what they have in common, such as **Read only**.
- **Fields** says **Default** while the app decides about all fields of the tag, and **Changed**
  once you have changed one.

**Move Up** and **Move Down** change the order in which lists of tags show them.

## The fields of a tag

Select a tag and choose **Edit Tag**, or double-click it.

![The window Edit Tag for the tag Title. A list has a row for each field, with its kind of metadata, such as "ID3v2" with the field "TIT2" and "Vorbis comment" with the field "TITLE". The first row shows "Harbor Bells" as the value in the sample file, an MP3 file. Each row has a choice under "What the app does", which is "Default", and beside it what that is: "Read and write" for most fields, and "Read and update" for some.](./screenshots/edit-tag.png)

The list has the fields of the tag in all [kinds of metadata](./metadata.md), in the order in
which the app tries them. **The first field with a value gives the tag its value.** The others
only count if that one is empty or missing.

- **In the sample file** shows what one of your files has in each field. It is a file that was
  selected, or one from the library that has the tag. **Choose File** takes another one, and
  **File format** shortens the list to the fields that one format has.
- **What the app does** is the choice for the field. **Default** leaves it to the app, and the
  column **Default** says what that is.
- **Other fields of the sample file**, below the list, shows what else the file has, and which
  tag uses it. A field that no tag uses has **Add**, which puts it into the list.
- **Find Sample with This Field**, in the menu of a right-click on a field, shows the next file
  of the library that has something in that field, and counts them, as in "3 of 128". That is
  how you see what your files have in a field before you decide about it.

The choices are the same six as for a [whole kind of metadata](./metadata.md#the-six-choices),
here for one field:

| Choice              | Does its value count? | What a save does with the field                          |
| ------------------- | --------------------- | -------------------------------------------------------- |
| **Read and write**  | Yes                   | Stores the value of the tag there, and adds the field    |
| **Read and update** | Yes                   | Stores the value of the tag there if the file has it     |
| **Read only**       | Yes                   | Leaves it as it is                                       |
| **Read and remove** | Yes                   | Takes it out, and the value goes to the fields that stay |
| **Remove**          | No                    | Takes it out                                             |
| **Ignore**          | No                    | Leaves it as it is                                       |

A save stores the value that you see in every field of the tag that is written or updated. So
the fields of one tag never contradict each other after a save.

**Save** closes the window, and **Apply** on the page keeps the change. From then on, the tag
shows the value of the chosen fields everywhere in the app. No file changes before its next save.

What **Metadata in Files** has for a whole kind of metadata comes first. A field in an ID3v1 tag
is not written while ID3v1 is on **Read only**, whatever its own choice is.

## Common aims

### Write a tag where another program looks for it

1. Find out which field the other program uses. Tag a file there, select it in the app, and open
   **Edit Tag** for the tag. **Other fields of the sample file** shows the field with your value.
2. If a tag of the app has the field already, it is in the list above. Set it to **Read and
   write**.
3. If no tag has it, choose **Add** beside it. To enter a field by hand, pick the kind of metadata
   beside **New field**, type the field, and choose **Add** there.
4. Move the field up with **Move Up** if its value is to count before the others.
5. Choose **Save**, and **Apply** on the page.

A field can belong to one tag only. If another tag has it, set it to **Ignore** there first.

### Store a tag that is read only at first

The tags for the music, the people and the release are written from the start. Those that other
programs keep for their own use start as **Read only**, such as **Play count**, or the tags in
the groups **iTunes Store IDs** and **AcoustID**: you see what your files have, a save leaves it
alone, and an edit stays in the library. To store such a tag in your files, open **Edit Tag** for
it and set the fields that you want to **Read and write**.

### Move a tag out of a field

Set the field to **Read and remove**. The next save of a file takes the field out, and the value
goes to the other fields of the tag. With **Remove**, the field goes with its value, and the
value does not count from the moment you apply the setting.

### No pictures in the files

1. Select **Pictures** in the list.
2. Choose **Set All Fields** and then **Remove**.
3. Choose **Apply**.

Each save then takes all pictures out of the files that are open. **Ignore** in the same menu
does the opposite: no edit changes the pictures of a file.

### A tag that stays in the library

Select the tag, choose **Set All Fields** and then **Ignore**, and choose **Apply**. The app no
longer looks at the fields of the tag, and files keep what they have there. What you enter is
[kept in the library](./library-only.md). [Favorites and
ratings](./favorites.md#keep-them-out-of-your-files) has this for the heart and
the stars.

### Many tags at once

Select several tags with Shift or Ctrl and a click, or all with Ctrl+A. Selecting a group selects
every tag in it. **Set All Fields** then sets all fields of these tags to **Default**, **Read
only**, **Read and remove**, **Remove** or **Ignore**. A choice that does not fit the selection is
gray, and says why.

## See it before you save

As with [the metadata](./metadata.md#see-it-before-you-save), the tag editor shows what a save
does with your choices. **Info** with **Show other changes** lists each field that gets another
value, such as `Label (ID3v2 · TXXX:LABEL)`, and the warning button counts what a save would
remove.

## Take a change back

- **Reset All** in **Edit Tag** puts all fields of the tag back on **Default** and in their usual
  order, and takes out the fields that you have added.
- **Reset Page** does that for every tag. It keeps your own tags, the order, and which tags are
  hidden.

Neither brings back what a save has taken out of a file.

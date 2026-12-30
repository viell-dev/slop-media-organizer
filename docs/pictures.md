# Pictures, lyrics and credits

Three things do not fit into a cell of the table: the pictures in a file, the words of a song, and
the list of people who made it. Each has a window of its own, which opens from
[the tag editor](./edit-tags.md) and from [the wizard](./wizard.md). What you do there is an edit
like any other: **Undo** takes it back, and only **Save** writes it.

## Give an album a cover

1. Select the files of the album in the **Files** panel and choose **Edit Tags**.
2. Press Ctrl+A, so that the next step is for all of them.
3. Choose **More** → **Edit Pictures**.
4. Choose **Add**, and pick the picture, a JPEG or PNG file. You can also drag the file from your
   file manager into the window, or copy a picture in a web browser and choose **Paste**.
5. Choose **Apply**, and then **Save** in the editor.

The picture is stored in each file as it is, without being made smaller or converted. It becomes
the front cover, and takes the place of a front cover that a file has. The list then marks the old
one as **Replaced by the new cover**. To keep it beside the new one, turn off **Replace the front
covers that the files have**.

## The pictures of a file

**Edit Pictures** is for the files that have a selected cell. Its list has each different picture
once, with its type, its format and its size, and says how many of the files have it.

- **Add** gives all these files a JPEG or PNG picture of up to 12 MB. It starts as the front
  cover, in the place of the front covers that the files have. To keep those beside it, turn off
  **Replace the front covers that the files have**. You can also drop picture files from your
  file manager on the list, or paste a picture with Ctrl+V.
- **Replace** puts another picture in the place of the selected one, with the same type.
- **Remove** takes the selected pictures out of all these files.
- **Type** says what a picture is, such as **Cover (front)**, **Cover (back)** or **Artist**, and
  **Description** is a text of your own.
- **Open** shows the picture in your image viewer, and **Save As** writes it to a file.

To see which files have pictures, show the column **Pictures** with
[**Manage Columns**](./columns.md#choose-the-columns). It names the first picture of each file,
and a click on it opens that picture.

To take the pictures out of many files, select the files, open **Edit Pictures**, press Ctrl+A in
its list and choose **Remove**. If you want no pictures in your files at all, a setting does that
with every save: select **Pictures** on the page **Tag Mapping** of **Settings**, and choose **Set
All Fields** → **Remove**.

The player also shows a picture that is a file in the folder of a song, such as `cover.jpg`. Such
a file is not in the song, so the column and this window do not list it.

Formats differ in what they can keep about a picture:

- **M4A and MP4 files** store no type and no description. Programs show the first picture as the
  cover, so that is the one that a new front cover replaces.
- **Matroska files** have pictures as attached files, and the name gives the type. A new front
  cover is called `cover.jpg` or `cover.png`. Small and wide covers, such as `small_cover.jpg`,
  stay, and are listed under **Other** with their names.
- **WebM files** are not meant to have pictures. You can open, save and remove the ones that are
  there, in rows marked **WebM · Remove only**. Adding or changing a picture skips these files.
- **An APE tag** has one picture of each type.
- **Subtracks** have the pictures of their recording. Select the row of the recording to edit
  them.

If **Damaged by Windows** stands beside a picture, the **Properties** window of Windows has
changed that MP3 file, and [most programs no longer show the picture](./limits.md#windows).
Nothing of it is lost. **Repair All** repairs such pictures in all selected files, and the next
save writes them. To look for them, select all files with Ctrl+A and open **Edit Pictures**.

## Lyrics

Show the column **Lyrics** with **Manage Columns**. A cell shows the first line. Double-click it,
or press Enter or F4 on it, for the window with the whole text. In the wizard, the lyrics are on a
tab of their own.

- **Open File** reads the text from a `.lrc` or `.txt` file.
- **Remove Times** takes out times such as `[01:23.45]`, for players that would show them as text.
- **OK**, or Ctrl+Enter, puts the text into the cell. Enter alone starts a new line.

With several files selected, they all get the text.

Lyrics with a time in front of each line are what [**Now Playing** follows](./playing.md#lyrics)
while the song plays. The times are part of the text and are saved with it.

## Credits

**Edit Credits** under **More** shows everybody who worked on a song in one list: the role, such
as **Composer**, **Producer** or **Performer**, the name, and for a performer what they play. In
the files, each role is a tag of its own. The window saves you from showing a column for each of
them.

- **Add** makes a row below the selected one, with the same role. Somebody who sings and plays the
  guitar has two rows.
- **Remove**, **Move Up** and **Move Down** change the list. The order counts among people with the
  same role.
- **Apply** puts everybody into the tag of their role.

With several files selected, the list has the people that all of them share. What you add goes to
all of these files, and the other people in them stay.

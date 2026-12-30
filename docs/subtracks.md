# Recordings with several songs in one file

A long file can have several songs in it: a concert, a mix, or an album in one piece. The app
shows the songs of such a recording as **subtracks**, which you can play, tag and find like files
of their own. The file itself stays one file, and its sound never changes.

## Where subtracks come from

The app shows subtracks when something says where the songs start:

- **A CUE sheet beside the file**, with the same name: `Harbor Sessions.cue` for
  `Harbor Sessions.mp3`. A CUE sheet is a small text file that lists the songs of a recording
  with their starts, titles and artists.
- **A CUE sheet in the tags** of the file.
- **Chapters** in the file, as audiobooks and podcasts have them.

For a recording with none of these, you can
[mark the songs yourself](#mark-the-songs-of-a-recording).

## See and play them

A file with subtracks has an arrow in front of it. Click the arrow, or press Right and Left on the
row, to show and hide its subtracks. **Expand All** and **Collapse All** in the menu of a
right-click do that for all files. The heading above the list counts both, as in **6 files, 3
subtracks**.

![The Files panel with the recording "Harbor Sessions" expanded. Below it are its three subtracks with the numbers 1.1, 1.2 and 1.3, each with its own title and length, and with the artist in a lighter color. The songs of an album follow as rows 2 to 6.](./screenshots/subtracks.png)

- **In a folder**, the subtracks are below their file. **Under an artist, a genre or another tag,
  and in a search**, each song is listed by itself.
- **A value in a lighter color comes from the file.** A subtrack that has no album of its own
  shows the album of its file. The title, the track number and the lyrics are always its own.
- **Play a subtrack** like a file, or add it to the playlist. One subtrack goes over into the next
  one of the same recording without a gap.
- **Add Subtracks to Playlist** in the menu of a file adds each of its songs by itself. Adding the
  file adds the whole recording as one entry.

## Edit their tags

Select the file and choose **Edit Tags**. In the editor, it has an arrow too, and Alt+Right shows
its subtracks. Subtracks that you select by themselves open without their file.

- Type into a cell to give a subtrack a value of its own.
- Empty the cell with Delete, and the subtrack has the value of its file again.

A save writes to the place that the subtracks come from: into the `.cue` file, or into the tags
of the audio file. A CUE sheet has room for the title, the artist and a few other tags of each
song. What it has no room for, such as a rating, stays in the library.

## Mark the songs of a recording

Right-click a file and choose **Edit Subtracks**. The window shows the file as a strip from its
start to its end, and below it a table with a row for each subtrack.

![The window "Edit Subtracks of Harbor Sessions.mp3". A strip shows three parts with the numbers and titles of the songs. The table below has the start, the end, the length, the title and the artist of each. At the bottom, "CUE file beside it" is checked under "Save in".](./screenshots/edit-subtracks.png)

To mark the songs of a recording that has none:

1. Choose **Play from Here**.
2. At the start of each song, choose **Split at Playback Position** (Ctrl+T). A click in the strip
   goes to another place in the file, so you do not have to listen to all of it.
3. Type the titles into the column **Title**. You can also paste a list of titles, with one in
   each line.
4. Choose where to store the list under **Save in**, and choose **Save**.

To correct what is there:

- **Move a start:** drag its border in the strip, or type another time in the column **Start**,
  such as `5:12.480`. The subtrack before it then ends there.
- **Join with Previous** makes one subtrack of the selected one and the one before it.
- **Split Evenly** divides the file into subtracks of the same length.
- **Open CUE Sheet** takes the subtracks from a `.cue` file that you pick.

**Save in** has two places, and you can check both so that every program finds one:

- **Tags of the audio file** keeps the list in the file itself, as chapters or as a CUE sheet,
  whichever the format has room for.
- **CUE file beside it** writes a `.cue` file with the name of the audio file.

The line below says what else the save does, such as removing a list from a place that you have
unchecked.

**Remove Subtracks** in the menu of a file takes its lists away. A window says what happens to
them before you agree.

## Make a file of each song

Select the subtracks, right-click them and choose **Convert _n_ Subtracks**. This is
[**Convert Files**](./converting.md), and it makes one file for each subtrack, with its own tags
and those that it shares with the others, such as the album. A new file is called after its
number and its title, as in `02 Salt Road.flac`.

## Renaming and deleting

**Rename Files** and **Delete** are for whole files. A rename takes the `.cue` file with the same
name along. A delete leaves it where it is.

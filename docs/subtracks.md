# Recordings with several songs in one file

A long file can have several songs in it: a concert, a mix, or an album in one piece. The app
shows the songs of such a recording as **subtracks**, which you can play, tag and find like files
of their own. The file itself stays one file, and its sound never changes.

## Where subtracks come from

The app shows subtracks when something says where the songs start:

- **A CUE sheet beside the file**, with the same name: `Harbor Sessions.cue` for
  `Harbor Sessions.mp3`. A CUE sheet is a small text file that lists the songs of a recording
  with their starts, titles and artists.
- **A CUE sheet in the tags** of the file, in `CUESHEET`.
- **Chapters** in the file, as audiobooks and podcasts have them.
- **An XML list** in `H2_SUBTRACKS` or [its equivalent](./tag-fields.md#subtracks). It has only
  whole seconds, so a song can start a little early or late.
- **Lists in fields you add** under [**Tag Mapping**](./tag-mapping.md#the-fields-of-a-tag), in
  the order you put them in.

If a file has several of these, the first one in this order counts. **Library issues** tells you if
they do not fit each other or the app cannot read a field. An empty field, a list of one song and a
CUE sheet for several files give no subtracks and no issue.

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
- **Keep Empty** in the menu of a right-click leaves a subtrack without a value although its
  file has one. Delete ends that too.

A save writes to the place that the subtracks come from: into the `.cue` file, or into the tags
of the audio file. What a list has no room for, such as a rating,
[stays in the library](./library-only.md):

| The list                            | Has room for                                                                       |
| ----------------------------------- | ---------------------------------------------------------------------------------- |
| A CUE sheet                         | Title, artist, writer, composer, genre, release date, ISRC, comment and ReplayGain |
| Chapters in MP3, WAV and AIFF files | Title, artist, album, genre, track numbers, ISRC and composer                      |
| Chapters in other files             | The title only                                                                     |
| An XML list in `H2_SUBTRACKS`       | Title, artist, genre, recording year, BPM, ISRC and disc numbers                   |

If a `.cue` file cannot be read, for example while another program has it open, the library keeps
the subtracks that it knows, and **Library issues** says why. Their edits can be saved once the
file can be read again.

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

- **Tags of the audio file** keeps the list in the file itself. FLAC, WavPack, Monkey's Audio,
  TAK, True Audio and Musepack files get a CUE sheet in their tags. MP3, WAV, AIFF, Ogg, Opus,
  Speex and M4A files get chapters, which other players show. Other formats have no place for a
  list, and get a CUE file.
- **CUE file beside it** writes a `.cue` file with the name of the audio file.

The line below says what else the save does, and what is lost with a list that goes because of
[your choices](#choose-what-happens-to-lists-in-the-tags). A list goes where you take its check
mark away: one in the tags is removed, and a `.cue` file is moved to the trash. A CUE sheet stores
starts in steps of 1/75 of a second, and chapters in steps of 1/1000. An XML list that the file
has [changes too](#choose-what-happens-to-lists-in-the-tags).

**Remove Subtracks** in the menu of a file takes its lists away. A window says what happens to
them before you agree.

## Choose what happens to lists in the tags

A CUE sheet in the tags and the XML list are fields of the tag **Subtracks**. So you decide
about them where you do it for every other field: in **Settings** under
[**Tag Mapping**](./tag-mapping.md#the-fields-of-a-tag). Select **Subtracks** there, choose **Edit
Tag**, and set each field to one of these:

- **Read and update** is how the built-in fields start. The app shows the subtracks, and a save
  stores what you change there if the file has the field. The XML list gets the nearest whole second
  of each start. It has no room for a recording whose first subtrack does not start at 0, with two
  starts in the same second, or with a last one that would start at the end. Then it stays as it
  was, and the line in **Edit Subtracks** says so.
- **Read only** is how a field you add starts. It shows the subtracks too, and a save leaves the
  field as it is. To copy the list elsewhere, open **Edit Subtracks** and choose where to save it.
- **Read and remove** moves the subtracks. The next save of the file takes the field out. The songs
  of an XML list then go where a new list goes in such a file, which you choose in the settings
  under [**Subtracks**](./settings.md#subtracks). A CUE sheet becomes the `.cue` file beside the
  file, with all of its text.
- **Remove** takes the field out with everything in it. Its subtracks do not count from the moment
  you apply the setting.
- **Ignore** leaves the field in the file, and its subtracks do not count.

Some programs read only ID3v2 if a WAV, RF64 or BW64 file has it. So if a save changes the file and
it has ID3v2 afterwards, the app also copies the XML list in `SBTR` to `TXXX:#Helium2 MixTag` if it
is missing there. Both fields must be set to **Read and update**. In the tag editor, **Info** with
**Show other changes** names both fields when a save will copy the list.

For a field you add, the app looks at the text in each file. It can read a CUE sheet or an XML list
in the format of `H2_SUBTRACKS`. Anything else stays as it is unless you choose **Remove**. With
**Read and remove**, the warning button tells you which field stays, even for a list of one song or
a CUE sheet for several files. To [ask for another
format](https://github.com/viell-dev/slop-media-organizer/issues/new), include an example file you
can share publicly.

Only a save in the tag editor or in **Edit Subtracks** moves or removes a list. The heart and the
stars of the player and **Calculate ReplayGain** leave it in the file.

The fields do not have **Read and write**, as you choose the places of a new list under **Save
in**. Chapters and the `.cue` file beside a file are not among the fields. They always count.

To convert all XML lists in your library, set their fields to **Read and remove**, choose
**Apply**, and [save the files](./saving.md) in the tag editor. They do not need an edit. Before
that, **Info** with **Show other changes** has each list that moves and where it goes, and the
warning button has what a list says that no other place has room for. If the subtracks of a file
have nowhere to go, its field stays, and the warning button says that too.

## Make a file of each song

Select the subtracks, right-click them and choose **Convert _n_ Subtracks**. This is
[**Convert Files**](./converting.md), and it makes one file for each subtrack, with its own tags
and those that it shares with the others, such as the album. A new file is called after its
number and its title, as in `02 Salt Road.flac`.

## Renaming and deleting

**Rename Files** and **Delete** are for whole files. A rename takes the `.cue` file with the same
name along. A delete leaves it where it is.

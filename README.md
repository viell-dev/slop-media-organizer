# Media Organizer

Media Organizer organizes, tags and plays your music and the video around it, on Linux and Windows.

- **Songs and videos together.** The songs of a single and its music video are in one list and one
  playlist, and all of them play. [DVDs and Blu-ray discs](#dvds-and-blu-ray-discs) play as well,
  and the app can [rip a music CD](#ripping-a-music-cd).
- **Two tag editors.** One is [a table](#the-tag-editor) for a whole album at once, the other [a
  wizard](#the-tag-wizard) that goes through files one at a time and shows all that a file has.
- **Files named after their tags.** [Templates of your own](#renaming-files) name files and sort
  them into folders, and you see all new names before anything happens.
- **Many formats.** The player is built on [mpv](https://mpv.io/) and FFmpeg, so [most kinds of
  audio and video files](#the-library) play. You can also [convert files](#converting-files).
- **Control over what is in your files.** You choose [where each tag is
  stored](#where-files-store-a-tag) and what goes, and [see what a save changes](#saving-edits)
  before you save.

Music and the video around it come first, such as tours on DVD, recorded live streams and music
videos. The goal is all audio and video that makes sense in a collection.

Agents write and maintain this project. No person reviews the code.

The [website](https://viell-dev.github.io/slop-media-organizer/) explains how to install the app and
start with it. The rest of its guide is still being written. Until then, this README has everything.

## Download

- **Windows 10 (22H2) and 11:**
  [Media_Organizer-x86_64-setup.exe](https://github.com/viell-dev/slop-media-organizer/releases/download/0.1.0-beta.1/Media_Organizer-x86_64-setup.exe),
  an installer. Edge and Windows may warn you about it. [What to do then](#windows).
- **Linux:**
  [Media_Organizer-x86_64.AppImage](https://github.com/viell-dev/slop-media-organizer/releases/download/0.1.0-beta.1/Media_Organizer-x86_64.AppImage),
  one file that runs on most desktops from 2024 or later. [How to start it](#the-appimage).

Both are for x86-64 processors, and update themselves. This is the test build `0.1.0-beta.1`, as
no stable version exists yet. [Installing a test build](#installing-a-test-build) has more on it,
and the [Releases page](https://github.com/viell-dev/slop-media-organizer/releases) has all builds.

This README describes `main`, including [unreleased changes](./CHANGELOG.md#unreleased). Each build
comes with its own README: in `~/.local/share/doc/media-organizer` on Linux, and in
`share\doc\media-organizer` in the folder of the app on Windows.

## Using the app

### The window

The **Navigation** panel is on the left, the **Files** panel is beside it with the **Playlist**
panel below it, [Now Playing](#now-playing) is on the right, and the player is at the bottom. The
three buttons at the end of the toolbar above the files show and hide the other three panels, as
does the × of each. The picture of a [video](#playing-videos) and the [visualizer](#visualizer) are
in a panel below **Now Playing**, which has its button in the player. Drag the edge between two
panels to resize them. In a window with too little room for all, the files get smaller first, and
each panel has the size that you chose again as soon as there is room for it. A toolbar that is too
narrow for its buttons goes on in a second line. The app remembers which panels are shown and how
large they are, as well as the size of the window and whether it is maximized. Where the window is
on the screen is up to the desktop.

### The library

The window opens on the library. Folders belong to a library, and every index starts with one
named **My Library**. Choose **Add Folder** (Ctrl+O) to add a folder to it, or drag one or more from
the file manager to the window. Files that are dragged with them are left out. You can also pass a
folder as in `cargo run --locked -- ~/Music`. While the library has no folders, the dialog of **Add
Folder** opens in your folder for music.

To start another library, right-click **Entire collection** or a library in **Navigation** and
choose **New Library**. The Menu key and Shift+F10 open the same menu. Give the library a name
of its own. It opens empty, ready for **Add Folder** in its menu. **Rename Library** changes
the name at any time.

When you have several libraries, new folders go to the selected library or the library of the
selected folder. From anywhere else, you choose a library by name. To change where a folder belongs,
right-click the library folder and choose **Move to Library**. This takes all its subfolders with
it, even on a disconnected drive. The files stay where they are. Their tags, including [values that
only the library has](#values-that-only-the-library-has), go with them without reading the files
again.

**Remove Library** in a library’s menu removes it and all its folders from the index. The files
stay on disk. Any values that only the library has are lost. To keep them, move the folders to
another library first. The last library can be renamed but cannot be removed.

The library lists the audio and video files in the folder and its subfolders:

- **Audio files** ending in `.aac`, `.aif`, `.aifc`, `.aiff`, `.ape`, `.bw64`, `.dff`, `.dsf`,
  `.flac`, `.m4a`, `.m4b`, `.mka`, `.mp+`, `.mp2`, `.mp3`, `.mp4`, `.mpc`, `.mpp`, `.oga`, `.ogg`,
  `.opus`, `.rf64`, `.spx`, `.tak`, `.tta`, `.wav`, `.webm`, `.wma` or `.wv`. It reads FLAC, Vorbis,
  Opus and Speex audio in `.oga` and `.ogg` files. `.dsf` and `.dff` files have [DSD](#dsd-files).
  Some `.wav` files are [long recordings](#long-wav-recordings). Some other formats have [notes of
  their own](#aac-musepack-and-speex-files) too.
- **Video files** ending in `.asf`, `.avi`, `.flv`, `.m2ts`, `.m4v`, `.mkv`, `.mov`, `.mp4`,
  `.mpeg`, `.mpg`, `.mts`, `.ogv`, `.ts`, `.vob`, `.webm` or `.wmv`.
- **DVDs and Blu-ray discs** that are copied to a folder or an `.iso` file. Each is [listed as one
  file](#dvds-and-blu-ray-discs).

A save writes the tags of videos into `.mp4`, `.m4v` and [`.mov`](#quicktime-and-avi-files) files
in the same fields as in M4A files, into `.mkv` and `.webm` files in [the fields that Matroska
has](./docs/tag-fields.md#matroska-files), and into [Windows Media files](#windows-media-files) in
the same fields as in WMA files. For [`.avi` files](#quicktime-and-avi-files), the app can
read or remove the tags. For other kinds of video files, it neither reads nor writes tags. In both
cases your edits, ratings and ReplayGain values stay in the library, as [values that
only the library has](#values-that-only-the-library-has). Many videos have no tags, and as long as a
file has no title, the column **Title** shows its file name, or the name of the folder for a disc.

The extension only decides whether a file is listed. What it is comes from its content, so an Ogg
file named `song.flac` plays and is saved as the Ogg file that it is, and an `.m4a` file with a
video is a video. The column **File format** shows the extension that a file should have, such as
`Ogg`, or `M4A` for an `.mp4` file with only sound. An audiobook ending in `.m4b` is an M4A file
too, and a save keeps its chapters. While it plays, marks above the position bar show where they
start. MP2 files have the same metadata as MP3 files. What this page says about MP3 files is also
true for them, and they follow the same settings.

An Ogg recording can have several streams in a row, each with its own tags. The library lists the
file once. If the streams are all FLAC, all Vorbis, all Opus or all Speex, **Duration** and
**Bitrate** cover the whole recording. If the format changes from one stream to the next, those
columns stay blank. The app reads and edits the Vorbis comments of the first stream only.

With some versions of FFmpeg, playback and [**Calculate ReplayGain**](#calculate-replaygain)
miss the last few milliseconds of a short Ogg Vorbis file whose sound fits on one Ogg page.
This can leave a file of exactly 400 milliseconds too short to get a gain. The file itself
still has all the sound.

The library shows FLAC in an Ogg file as **Ogg FLAC**. It has its own row in **Metadata in Files**.
The app reads the layout that the `flac` program and FFmpeg write, with the Vorbis comment right
after the stream information. In some recordings playback can skip or stop where two streams meet.

The scan skips macOS AppleDouble files (names starting with `._`), folders with deleted files (named
`.Trash` or `$RECYCLE.BIN`, or starting with `.Trash-`), and `System Volume Information`, which
Windows has on each drive. Other names starting with a dot are included. The scan follows links to
files and skips links to folders.

Library folders cannot overlap, in one library or across libraries. Adding a folder that is already
inside one shows it instead, once a refresh has found its files. The library runs once per session:
starting the app again brings its window forward and shows the folder given on the command line.

A library folder goes by the last part of its path. If several have the same name, the folder above
each follows in parentheses, as in `Music (old)` and `Music (new)`, or as much of the path as tells
them apart. **Navigation**, **Refresh** and the column **Folder** all use this name, and a search
finds it. It is only for display: the folder on disk keeps its name.

The library keeps an index of its files, their tags and file properties in
`$XDG_DATA_HOME/media-organizer/library.sqlite3`
(`~/.local/share/media-organizer/library.sqlite3` by default). On Windows, this and all other
files of the app are in `%LOCALAPPDATA%\media-organizer`, also those for which this page only
names the place on Linux. The library shows the stored index at once when it opens, then refreshes
in the background. A refresh lists new files while it still looks for others, and reads the tags of
the first ones. After that, it reads the other files that are new or have changed, tries again to
read those it could not, and marks files that are no longer there. Building the index never writes to
audio files.
Only **Save** in the tag editor, **Calculate and Save** for
[ReplayGain](#calculate-replaygain) and the [heart and the stars](#favorites-and-ratings) of the
player do. The index holds every text value of a file's metadata,
so a [custom tag](#more-tags-and-custom-tags) shows its values as soon as you define it.
The index gets smaller by itself, in the background, when a large part of it is no longer
needed, such as after you remove a library folder. A line below the files shows progress
while there is work.

In the **Navigation** panel, a library folder has a spinner at the end of its row while a refresh
looks through it or reads its files, and a clock while it waits for its turn. Point at one of them
to see how far it is. The row of a library has them while its folders are not in view. You can add
folders during a refresh. They are in the library at once, and get their files when it is their
turn.

**Refresh** (F5) above the **Navigation** panel runs a refresh again. It lists the libraries with
their folders, all of them checked. The check box of a library switches all its folders. Enter
starts the refresh as it is. There are two options:

- **Remove missing files** (on) makes the library forget files that are
  [missing](#files-that-are-not-found). Switched off, the refresh only marks them.
- **Force refresh** (off) reads every file again, also those that look unchanged. Those are the ones
  that still have the size and the time that they had.

To refresh one library folder or a folder in it, with its subfolders, right-click it in
the **Navigation** panel, or select it and press the Menu key or Shift+F10, and choose
**Refresh**. It has the same options.

#### Files that are not found

A file or folder that you moved or renamed outside the app stays the same one for the
library, also in another library folder, and what the playlist has of it stays there. The refresh
knows a file again on its drive, also when files have traded names, and on another drive by
its name, size and time. If it has changed as well, or several files could be the one, it is
a new file. The refresh of one folder looks through the others too if a file in it has been
moved or replaced, and before it removes a missing file.

A file that is not found keeps its last known values. Rest the pointer on its name to
see what is known about it:

- It is **missing** when its folder could be read and the file was not in it. It has been
  deleted, or moved out of the library. If the library has [values that the file could not
  hold](#values-that-only-the-library-has), a refresh asks before it removes the file. If
  another file has its name by now, it is listed with **(replaced)** and a number added to
  its name.
- It is **not reachable** when its folder could not be read, as with a disconnected drive
  or a network share while you are away from home. No refresh removes such a file. While a
  drive in `/etc/fstab` is not mounted, this goes for everything in its folder, whatever
  else is there. An empty library folder counts as one whose drive is not mounted. On Windows, the
  files are also not reachable while another drive has the letter of theirs.

Either returns to normal when a refresh finds it again. To take such files out of the library
yourself, select them, for example all of those under **Unavailable files**, and choose **Remove _n_
Files from Library** in their context menu. Selected files that are in their place stay. Nothing on
your drives changes. The app asks first, and says if the library has values that would get lost.
Files on a drive that is away come back with the next refresh once the drive is there, but without
these values.

If you replace a drive on Windows and give the new one the same letter, the library knows the files
that you have copied to it by their name, size and time. The others stay not reachable, as the app
cannot tell whether the old drive will be back, until you remove them like this. Other files on the
new drive can be renamed once the library was refreshed.

**Remove Folder from Library**, in the context menu of a library folder, forgets the folder with all
its files and leaves them on disk. **Delete Folder** [deletes them as
well](#deleting-files-and-folders).

#### Issues

The button with a warning sign above the files lights up when something went wrong and shows the
number of issues. Click it, or reach it with Tab and press Enter or Space, to list them in the
**Library issues** window. Each says what failed and with which file or folder, the two folders it
is in, the reason, and the full message where that says more. No issue is selected at first. Rest
the pointer on the folders for their full path. There are these kinds:

- **Failed to read**: a file could not be read, such as _Not a recognized audio file_ or
  _Damaged tags or audio data_, or a library folder could not.
- **Failed to list**: a file or folder in a library folder could not be listed.
- **Check subtracks**: the songs that a [recording](#recordings-with-subtracks) lists do not fit it,
  or the CUE sheet beside it could not be read.
- The library index could not be opened or updated.

While a folder under **This device** is chosen, its issues are listed too. Select issues with a
click, Ctrl+click or Shift+click, or the arrow keys, and choose **Show in List**, press Enter or
double-click, or use the context menu: the window closes and the list behind it selects their files
and scrolls to the first, so that you can inspect them or open them in the tag editor. If the list
in view does not have them all, **Entire collection** is shown instead. That has no files from
outside the library, so show issues under **This device** and in the library one after the other.
**Close** or Escape closes the window and leaves the library as it was. **Copy** in the context
menu, or Ctrl+C, copies the text of the selected issues with the full path of each file. Take out
what is private in the path before you report an issue. [**Show in File
Manager**](#files-in-the-file-manager) shows the file of the issue that you clicked. The window
shows the issues there were when it opened, and at most the first 1,000,000 of them. An issue goes
away once a refresh finds it settled.

The **Navigation** panel leads to the files in several ways. From the top:

- **Entire collection** lists every file of every library.
- Each library, such as **My Library**, lists all its files. Below it are its library folders,
  and under each of those its subfolders with audio or video files.
- **This device** reaches folders outside the library, as described below.
- **Unavailable files** lists the files that are missing or not reachable, and is there
  only while there are any. Below it are the folders they are in. A file leaves it when a
  refresh finds the file again.
- **Artist**, **Album artist**, **Album**, **Title**, **Genre**, **Release year**, **Recording
  year**, **Release type** and **Label** lead to the files of every library by their tags. Expand
  one and choose a row below it. These rows themselves list nothing, as **Entire collection** has
  every file.
- **Favorite** lists your [favorites](#favorites-and-ratings) of every library.
- **Rating** has a row for each half star, from 5 down to 0.5. A rating between two of them is in
  the lower one, so 3.7 is under **3.5**, and only full marks are under **5**.

Right-click a row that lists files for **Play** and **Add to Playlist**, which take [all files that
it lists](#the-playlist). [**Settings**](#settings) can hide these groups and put them in another
order.

Names are grouped under their first character: **0-9**, **A** to **Z** and **Other**,
which has names that start with anything else, such as a quotation mark or a letter of
another script. Accents and letter case make no difference. The groups are always there,
also without a name in them. Genres and release types are listed without groups, and years
are grouped by decade. Expand an artist, album artist or label for its albums, a genre for its
artists and their albums, and a year for the albums of that year. The albums of a release type
are grouped under their first character, with only the groups that have one.

An artist, album artist, album or title is placed by its sort order if the files have
one, so _The Beatles_ is under **B** where **Artist sort** says _Beatles, The_, and
under **T** where it is empty. The row shows the name itself. When files give a name
different sort orders, the one that most of them give it counts, so each name has one
place with all its files. The release year is the year of **Release date**, and the recording
year that of **Recording date**.

Choose a row to list its files. For a library folder, these include the files in its subfolders
unless you turn off **Include subfolders of library folders** in [**Settings**](#settings). The
heading above the list names the chosen row and counts its files and the selected ones. A list shows
at most 1,000,000 files. When a row stands for more, the list stays empty and the heading asks for a
row with fewer.

Names are listed as they are written in the files, so two spellings of a name are two
rows. A credit such as _A feat. B_ is an artist of its own, unless the file says [what the
names in it are](./docs/tag-fields.md#several-artists). It is listed under each of them
then, and so is a file with several values in a field. Files without a value are under a
last row such as **No Artist**. Files that have not been read yet or could not be read are
not listed by tag. The rows follow the files as they are read and edited. A file whose
new tags belong elsewhere stays in the list until you choose another row, so you can go
on editing it.

Release types start with a capital letter in the **Navigation** panel. The types that the tag editor
offers are one row in any letter case, so `album` and `Album` are both under **Album**, and `ep` is
under **EP**. A live album with the types `album` and `live` is under both.

Type in **Search these files**, above the list, to narrow the list to the files that
have every word you type. Ctrl+F goes there from the list. A word can be anywhere in the
file name, the folder as the list shows it, the title, the artist, the album artist or
the album. [**Settings**](#settings) can add other tags, such as the genre, and leave
these out, and the tooltip of the field says what is searched. Hiding a column changes
nothing. Letter case, accents and typographic quotes and dashes make no difference, so
`bjork` finds _Björk_ and `royksopp` finds _Röyksopp_. Enter or Down goes on to the
files found and selects the first one. The search holds while you choose another row,
also under **This device**, and the heading says how many of the files are found. Escape
or the clear button ends it and keeps the selected files selected. A file that you edit
under a search stays in the list until you change the search or choose something else,
even when its new tags no longer match. Adding a folder or showing a file from the
**Library issues** window ends a search that would hide it.

**This device** in the **Navigation** panel reaches folders outside the library. Expand it for
**Home**, **File System** and the drives the desktop knows, under the names it gives
them: connected drives, network shares and other drives in `/etc/fstab`. Mounted ones
need a local path to be listed. A mount the desktop does not announce is found through
**File System**. [Discs](#discs-in-a-drive) are among the drives.

A folder has a folder icon. The rows directly under **This device** have icons for **Home**, **File
System**, a hard disk, a network drive, a USB drive or an optical disc. CDs, DVDs and Blu-ray discs
share one icon. A drive whose kind the system does not report has the hard disk icon.

A drive that is not mounted is dimmed. Choose or expand it to open it. The desktop asks
for a password if the drive needs one, and a network share that the system mounts on
demand only has to be opened. This can take a while for a share that does not answer,
and you can go on working meanwhile. If the drive cannot be opened, the heading above
the list says why, and F5 tries again. The desktop tells drives without a device file
apart only by name. If several have the same name, open those that the system mounts on
demand through **File System**, or name them with `x-gvfs-name` in `/etc/fstab`.

On Windows, **This device** has **Home** and each drive with a letter, under the name that it has in
the Explorer. Drives without a disc or card are left out. Folders that Windows hides are not shown
in **Home**, and those that it keeps for itself are not shown anywhere. For music on a network share
without a letter, choose **Add Folder** and open the share there.

A folder shows its subfolders once you expand it, and the rows follow changes on disk.
On a network drive they do not: collapse and expand a folder there to see its subfolders
as they are now. Links to folders are shown and open like folders. Names starting with a
dot are shown, except directly in the home folder, where programs keep their settings.
Nothing on disk is read until you expand **This device**, and refreshing the library leaves
its rows as they are. A row whose folder changes its permissions or other properties on
disk may collapse.

Choose a folder under **This device** to list its files at once, with the tags filled in as they are
read. Nothing is added to the index. Selection and custom tags work as in the library.
Folders here list only their own files by default. To list the files in their subfolders
too, turn on **Include subfolders under This device** in [**Settings**](#settings). Choosing a drive
then searches the whole drive. Links to folders are skipped during the search. Choose the link
itself to list the files there. A listing of **File System** passes by `/proc`, `/sys` and `/dev`.
Choosing another item ends a listing, also while it is still looking for files. The heading above
the list counts the files and shows the progress. A folder that cannot be read, such as one without
permission, gives the reason there instead. When the chosen folder is deleted or its drive
unmounted, the folder above it is chosen and the heading says that it is no longer available. A
folder with more than 1,000,000 files lists none, as in the library. **This device** itself lists
nothing and asks you to choose a folder.

While a folder under **This device** is chosen, F5 lists it again and keeps the selected files it
still has, without refreshing the library. **Edit Tags** opens the same editor. When it closes, the
list reads the edited files again and keeps the selection. Edited files that are also in a library
are read into the index as well, if their path is the one the library has. A file reached another
way, such as through a link to its folder, is updated by the library's next refresh. **Add Folder**
works as elsewhere. To refresh the library, choose a row outside **This device** first, or use the
context menu of a library folder. Right-click a folder under **This device**, or select it and press
the Menu key or Shift+F10, for **Add to Library**. With several libraries, choose which one to add
the folder to. The folder opens there. If a library already has it, the command reads **Show in
Library**. Right-clicking a folder selects it first. File operations and remembering the last
folder between sessions are not part of **This device** yet.

The library selects whole files. Click a row to select it, Ctrl+click to add or remove one and
Shift+click or drag over rows to select a range. Up, Down, Page Up, Page Down, Home and End move
between rows, Shift extends the selection and Ctrl moves without changing it. Space selects the
focused row, Ctrl+Space adds or removes it and Shift+Space extends the selection to it. Ctrl+A
selects all files and Ctrl+Shift+A none. Clicking below the last row also clears the selection. Left
and Right scroll sideways. Sorting, moving, hiding and showing columns and refreshes keep the same
files selected. Choosing another folder or searching keeps the selected files that are listed and
drops the rest, so the selection never includes files you cannot see. Typing does not edit anything
in the library, and Enter and a double-click [play a file](#playing-files). Without a sort, files
are listed by their folder and then by their name, so the files of a folder are together before
those of its subfolders. Headings work as in the editor, except that
Shift+click adds a column to the sort like Ctrl+click. [Columns and presets](#columns-and-presets)
describes how to choose which columns show.

**Edit Tags** (Ctrl+E) opens the tag editor on the selected files, in the order shown. Right-click a
row or press the Menu key or Shift+F10 for **Edit Tags of _n_ Files**, [**Rename _n_
Files**](#renaming-files), [**Convert _n_ Files**](#converting-files), [**Calculate
ReplayGain**](#calculate-replaygain), **Add _n_ Files to Playlist**, **Play _n_ Files Next**,
[**Show in File Manager**](#files-in-the-file-manager), **Select All**, [**Remove _n_ Files from
Library**](#files-that-are-not-found) for files that are unavailable, [**Delete _n_
Files**](#deleting-files-and-folders) and the commands for [columns](#columns-and-presets).
Right-clicking a file outside the selection selects it first. Of the library commands, only
**Calculate ReplayGain** writes to audio files. Only **Rename Files** moves, copies and renames
files, and it updates [their names in CUE sheets](#other-files). **Convert Files** and **Rip
Songs**, which is there for the songs of a [CD](#ripping-a-music-cd), only make new ones. Only
**Delete _n_ Files** and **Delete Folder** delete any. The editor reads the files again and has its
own column layout. Close it to return to the library with the same selection. The library then reads
the edited files again: saved values appear and sort into place, and discarded edits never reach the
index.

#### Files in the file manager

**Show in File Manager** opens the folder of a file in the file manager of the system and selects
the file there. On Windows, the command is **Show in Explorer**. It is in the context menus of the
files, [the playlist](#the-playlist) and [the issues](#issues). With several of them selected, it
shows the one that you clicked. In the context menu of a folder in the **Navigation** panel, the
command opens that folder.

It is off for a file that is [missing](#files-that-are-not-found) and for a song of a music CD,
which is not in a folder. Some file managers cannot select a file and only open the folder.

#### One music folder on several computers

Several computers can have the same folder in their library, such as one on a NAS. The path to it
can be another one on each. Every computer has its own library, settings, playlist and templates.
What they have in common is in the files:

- Tags, pictures, favorites and ratings are the same on all computers once they are saved in the
  files. [Values that only the library has](#values-that-only-the-library-has) stay on the computer
  where you entered them.
- What was changed, moved, renamed or deleted from another computer shows after the next
  [refresh](#the-library), which also runs when the app starts. Only **Force refresh** finds a
  change that left the file with the same size and time.
- If you save tags on more than one computer, make the same choices in [**Metadata in Files** and
  **Tag Mapping**](#advanced-settings) on each, with the same custom tags. Otherwise, a file changes
  with the rules of whichever computer saved it last.
- If a computer is only for playing, the NAS can give it read-only access. The heart and the stars
  cannot save into the files then, unless you [keep them in the library](#favorites-and-ratings).

The app does not lock the folder, as other programs would not know about that. A tag editor, a
player or a program that synchronizes folders can change the files at any time as well. The app
therefore looks at the file itself: it refuses a save if any program on any computer [has changed
its tags](#saving-edits) since you opened it, and looks once more right before it replaces the file.
Only if two programs save the same file at the same moment can one undo what the other did. So let
one computer or program at a time save tags, calculate ReplayGain, or move, rename and delete in the
same folder, and refresh the library on the others before you go on there.

### Recordings with subtracks

A long file can have several songs in it, such as a concert, a mix or an album in one piece. The app
shows them as **subtracks** if something says where they start:

- **A CUE sheet beside the file** with the same name, such as `Harbor Sessions.cue` for `Harbor
  Sessions.flac`. This one always counts. A sheet that names several audio files belongs to an album
  that is split already, and changes nothing.
- **A CUE sheet in the tags** of the file, in the field `CUESHEET`.
- **Chapters** in an MP3, WAV, AIFF, Ogg, Opus, Speex, FLAC or M4A file, such as those of an
  audiobook or a podcast.
- **The list that Helium Music Manager stores** in the tags of a file. It has whole seconds only, so
  a song can start a little early or late.

Such a file has an arrow. Click it, or press Right and Left, to show and hide its subtracks.
**Expand All** and **Collapse All** in the context menu do that for all files. In folders and in
**Entire collection**, the subtracks are below their file, in the order in which they are heard.
Lists by artist, genre and so on, and the results of a search, have each song by itself, and the
file only if none of its songs belongs there. The line above the files counts both, such as **5
files, 4 subtracks**.

**Play them** like files, or add them to the playlist. One subtrack goes over into the next one of
the same recording without a gap. If you select a file together with some of its subtracks, only the
file is added, so that nothing plays twice. **Add Subtracks to Playlist** in the context menu of a
file adds each of its songs by itself instead. In the playlist file, a comment before the address
says which song is meant. Other players leave comments out and play the whole file.

While a whole recording plays, the player, **Now Playing** and the desktop's controls show the song
that is heard. The heart and the stars are still those of the file, which is what you play.

**A value that a subtrack does not have comes from its file** and is shown lighter, such as the
album. The title, the numbers of tracks, the lyrics, the rating and what else is about one song are
always its own. Artist and album artist can also come from the CUE sheet, which names those of the
whole recording.

**Edit them** with **Edit Tags**. A selected file opens with its subtracks below it, and Alt+Right
and Alt+Left show and hide them there. Selected subtracks open by themselves.

- Type something to give a subtrack a value of its own. Clear the cell with Delete, and it has the
  value of the file again.
- **Keep Empty** in the context menu of a cell leaves a subtrack without a value although its file
  has one, as does **None** in the choices for a tag such as **Medium**, or an empty list of
  values. Delete ends that too. This needs a file in your library, which has to remember it.
- A save writes to the place that the subtracks come from: into the `.cue` file, or into the tags of
  the audio file. The rest of the sheet stays as it is, also what this app does not know.
- If a recording has the same subtracks in several places, a save changes all of them, and **Info**
  names the others. A list with other titles, artists or starts stays as it is until you choose
  **Save** in [the Subtrack Editor](#the-subtrack-editor). One in tags that [**Metadata in
  Files**](#advanced-settings) keeps a save from also stays.
- A CUE sheet has room for the title, artist, writer, composer, genre, release date, ISRC, comment
  and ReplayGain of a track. The list of Helium has room for the title, artist, genre, recording
  year, BPM, ISRC and disc numbers. Chapters in MP3, WAV and AIFF files have room for the title,
  artist, album, genre, track numbers, ISRC and composer, and those of other formats for the title
  only. Everything else, such as a rating, [stays in the
  library](#values-that-only-the-library-has). Outside the library, those cells are read-only.
- A `.cue` file keeps its encoding if that has all the characters of the new text. It becomes UTF-8
  otherwise.
- The library finds its values for a subtrack again by the title and by where it starts and ends, so
  that you can change either one in another program.

**Make files of them** with [**Convert**](#converting-files), one for each subtrack that you select.

**Calculate ReplayGain** measures each subtrack that you select by itself, for a track gain of its
own, and those with the same album together. A selected file is measured as a whole. If you select
both, the sound of a recording counts once for its album. The values of a track go to where the
subtracks are listed. A CUE sheet has no place for the album gain of a single song, so only the
library has that one.

**Rename Files** and **Delete** are for whole files. **Rename Files** takes a `.cue` file with the
same name along, and **Delete _n_ Files** leaves it where it is. [**Library issues**](#issues)
lists files whose tags have other subtracks than the CUE sheet beside them, and those with subtracks
that start after their end.

**If a `.cue` file cannot be read**, such as while another program has it open, the library keeps the
subtracks that it knows, and [**Library issues**](#issues) says why. Edits of them cannot be saved
until the file can be read. Each refresh tries that again.

### The Subtrack Editor

The Subtrack Editor sets where the songs in a recording start. Open it with **Edit Subtracks** in
the context menu of a file or of its subtracks. It always shows the whole file: a strip from its
start to its end, and below it a table with a row for each subtrack. The sound of the file never
changes.

**To mark the songs of a recording**, choose **Play from Here** and press **Split at Playback
Position** (Ctrl+T) at the start of each song. Ctrl+P pauses and goes on. While the file plays or is
paused, a click in the strip goes to that place, and a line there moves along with what is heard. A
double-click plays from there, also if something else was playing.

**To correct a start**, drag its border in the strip, or type another one in the column **Start**,
such as `5:12.480` or `312.48`. The subtrack before it then ends there. With Shift, a border moves
20 times slower than the pointer. **End** and **Length** follow by themselves, as each subtrack goes
on until the next one starts, and the last one to the end of the file.

- **Join with Previous** has the subtrack before the selected one go on through it.
- **Titles and artists** can be typed or pasted here too, such as a list of titles with one in each
  line. A subtrack without an artist has that of the file, shown lighter. The [tag
  editor](#recordings-with-subtracks) has the other tags.
- **Open CUE Sheet** takes the subtracks from a `.cue` file anywhere, whatever audio file it is for,
  with their titles, artists and what else it has. Subtracks that the file had already keep the tags
  that this sheet has for none. The sheet stays as it is.
- **Split Evenly** divides the file into up to 99 subtracks of the same length. Those that there
  are keep their titles and artists, from the first one on.
- **Undo** and **Redo** (Ctrl+Z and Ctrl+Shift+Z) are for all of these.

**Save in** has the places for the list. Several can have it, so that each program finds one:

- **Tags of the audio file** stores a CUE sheet in the field `CUESHEET` of FLAC, WavPack, Monkey's
  Audio, TAK, True Audio and Musepack files. MP3, WAV, AIFF, Ogg, Opus, Speex and M4A files get
  chapters, which other players show. A file that has one of these keeps that kind, and if it has
  both, both change. When a CUE sheet becomes chapters, each gets what the sheet says about all
  songs, such as the performer, unless the file has a tag for it. Other formats have no place for a
  list and get a CUE file. The app does not replace the chapters of some files, such as those that
  QuickTime stores as a track, or a CUE sheet in the tags that is for several files. The check box
  says why when you point at it, and a CUE file comes before them.
- **CUE file beside it** stores one with the name of the audio file, such as `Harbor Sessions.cue`
  for `Harbor Sessions.flac`.
- **List of Helium, as it is** is only there for a file with one. Uncheck it to remove that list.
  The app does not write such lists, so it has the old starts after a change.

The line below says what else a save does. A list goes where its check mark is taken away: the CUE
sheet or the chapters in the tags are removed, and a `.cue` file is moved to the trash, which is the
Recycle Bin on Windows, or gets `.bak` at the end of its name on a drive without one. **Save**
(Ctrl+S) stores the starts in steps of 1/75 of a second in a CUE sheet, which has no smaller ones,
and of 1/1000 second in chapters. Starts that you do not change stay exact.

A save into the tags of a large file can take a while, and the window shows how far it is. **Stop**
in place of **Cancel** ends it, and the file stays as it was. This can take a while too once the
file is copied, until the drive has written the copy.

A list in a second place gets the starts, titles and other values of the one that counts. It keeps
what only this list has for a song, such as an ISRC. A song is the same in both if it has the same
title or place. A sheet with none of the songs is replaced. **Save** also does this if you changed
nothing and the lists differ. If only one of two places can be changed, a message says why, and the
window stays open so that you can try again.

New subtracks go into the tags at first, if the format has a place for them. **Subtracks** in
[**Settings**](#settings) chooses a CUE file instead. Files that have subtracks keep them where they
are until you change that in the editor.

**Remove Subtracks** in the context menu of a file takes its lists away, also for several files at
once. A window says what happens to them before you agree. Values that only the library had for the
subtracks come back if the same list does, such as from the trash.

### Playing files

Double-click a file in the library, or press Enter on the focused one, to play it. This works in
every list, including those of **This device**. The bar at the bottom shows the cover, the artist,
the title or else the file name, the album with its release year, the genre, the bitrate and the
format. A file that is played from the playlist has its place in front, such as **2/38**. In a
narrow window, whole fields are left out. With several files selected, Enter plays only the focused
one. Playing another file replaces the current one.

- **Play and pause** (Ctrl+P): after the end, the file or the playlist starts over.
- **Stop** (Ctrl+Shift+P): ends playing. The playlist then starts over the next time.
- **Repeat** (Ctrl+L): goes from off to the playlist, then to this file, and back. A file
  repeats until you turn that off or play another one, also if it is not in the playlist.
- **Crossfade**: the next song starts while the current one ends. It is off until you turn it
  on. [The playlist](#the-playlist) describes it.
- **Equalizer**: opens the window for [changing the sound](#equalizer). The button shows whether the
  equalizer is on.
- **Visualizer** or **Video**: opens and closes the panel below [Now Playing](#now-playing). It has
  the picture of a [video](#playing-videos) while one plays, and otherwise the
  [visualizer](#visualizer), a picture that moves with the song.
  The icon and the tooltip say which of the two the button is for now.

The position bar in the player shows how far the file is. Click or drag on it to go to another place
in the file. The player goes there when you let go. With the keyboard, focus the position bar and
use the arrow keys for 5 seconds or Page Up and Page Down for 30.

The cover is the front cover that is stored in the file, or else its first picture. PNG,
JPEG and TIFF pictures are shown.

To play several files after each other, add them to [the playlist](#the-playlist). **Play** in the
context menu of a folder, an artist or an album in **Navigation** does that and starts the first
one.

**ReplayGain** evens out how loud files are, by values in their tags, which [the app can
calculate](#calculate-replaygain). It is off until you choose it in [**Settings**](#settings).

The slider sets the volume from 0 to 100%, where 100% is the file's own level. The speaker beside it
(Ctrl+M) mutes the sound and keeps the volume, and moving the slider ends that. The volume belongs
to the app, beside the volume of your desktop. The volume, what is repeated and whether
**Crossfade**, the visualizer and the picture of videos are on are kept for the next start in
`$XDG_CONFIG_HOME/media-organizer/player.ini` (`~/.config/media-organizer/player.ini` by default).

Playing goes on while you browse, search, refresh or edit tags. You can save new tags to the file
that plays: it keeps playing, and the bar shows the new values once the library has read them. While
the tag editor is open, use the [buttons beside **Filepath**](#the-tag-editor) or [media
keys](#media-keys-and-the-desktops-player-controls). Closing the main window ends playing.

If a file cannot be played, the bar says why, such as that it was not found or that
there is no sound device. Files are played with mpv's library, without the settings you
may have for mpv. A playlist that has the name of an audio file is not played, so that
playing a file never opens another file or an address.

Some programs that split an MP3 without encoding it again leave extra sound before the cut and
mark how much to skip. When you start such a file directly, you may hear a short silence and miss
the first notes. [**Calculate ReplayGain**](#calculate-replaygain) can miss them too. Playing
through the cut from the preceding file in the playlist can avoid this.

### Equalizer

The equalizer makes low, middle or high tones louder or softer in everything that the app plays,
also in videos. It does not change your files. The button with the three sliders in the player opens
its window, which can stay open while you do something else.

- **Enabled** turns the equalizer on and off. It is off until you turn it on, and what you have set
  stays while it is off.
- **Preset** has settings for different kinds of music. Move the sliders for your own, and **Save**
  them under a name to have them in this list too. **Delete** removes one of your own presets.
- Each **slider** changes the tones around the frequency below it, from 31 Hz for the deepest bass
  to 16 kHz for the highest treble, by up to 12 dB in both directions. The arrow keys move a slider
  by 1 dB. The curve shows all of them together.
- **Preamp** changes how loud everything is. If a part is louder than the format allows, it is
  distorted. To prevent that, lower the preamp by as much as the highest slider is raised, and by a
  few more if the sliders beside it are raised too, as they add up. The presets do that.
- **Reset to Flat** sets everything to 0, which leaves the sound as it is in the file.

You hear each change at once. The equalizer works together with ReplayGain and **Crossfade**. What
is set is kept for the next start in `player.ini`, beside the volume, and your own presets are in
`equalizer-presets.ini` in the same folder.

### Visualizer

The button with the bars in the player opens a panel with a picture that moves with the music. The
button in the heading of the panel has the list of styles, which a right-click on the picture opens
too:

- **Bars**: one bar for each part of the sound, from the deepest bass on the left to the highest
  treble on the right. The line above a bar shows how loud that part was a moment ago.
- **Wave**: a glowing line with the shape of the sound.
- **Fire** and **Mist**: flames that grow from the tones, and the same slow and in cold colors.
- **Star**: the shape of the sound as rays around a circle.
- **Dots**: the tones of the last two seconds as a landscape that moves away from you.
- **Whirl**: the shape of the sound around a circle, which leaves traces that turn. Its colors
  change over time.

The bars follow the sound as fast as it changes. The other styles get brighter and darker slowly, so
that they do not flash with the beat. If your system is set to show fewer animations, they also move
at half the speed.

The panel is the one that [videos](#playing-videos) have, and it has the same buttons:

- **Theater mode**, in the heading of the panel, shows the picture in the whole window above the
  player.
- **Fullscreen** (F11, or a double-click on the picture) shows it on the whole screen, which stays
  on while a song plays.
- Escape goes back by one step, a click pauses the song, and the keys are the same as for videos.

While a video plays, it takes the place of the visualizer, which is back with the next song. The
button is then for the video. The visualizer is closed until you open it, and stays as you left it
for the next start with its style, whether you closed the picture of a video or not.

It shows the sound as it is in the file. The volume, ReplayGain and the equalizer do not change it,
and during a **Crossfade** it shows the song that begins. The app reads the file a second time for
this, but only while you can see the visualizer.

### Playing videos

A video is played like a song, also from the playlist and between songs. Its picture is in a panel
of its own below [Now Playing](#now-playing). The panel comes and goes with the video, and its size,
like that of the others, is yours to choose. Close it to only hear the sound, with its × or with the
button in the player, which opens it again. It stays closed for the videos after that until you open
it, also after the next start. Whether the [visualizer](#visualizer) is open does not change with
it.

- **Theater mode**, the button in the heading of the panel, shows the picture in the whole window
  above the player.
- **Fullscreen** (F11, or a double-click on the picture) shows it on the whole screen. The player
  appears there while you move the pointer.
- Escape goes back by one step, from the whole screen to where you were, and from the theater to the
  panel.
- A click on the picture pauses the video, and another one goes on.
- In the theater and on the whole screen, Space pauses, Left and Right go back and forward by 5
  seconds, and Page Up and Page Down go to the chapter before and the next one.

**Video menu**, the button beside **Theater mode**, has what the video offers: its chapters, its
audio tracks if there are several, and its subtitles, which can also be switched off. A right-click
on the picture opens the same menu. Marks above the position bar show where chapters start. Each video starts with the audio track and the subtitles that the file has as
its default.

Subtitles can also be in files of their own beside the video. They need its name, and can have a
language after it: `Concert.srt` and `Concert.sv.srt` belong to `Concert.mkv`. The menu lists them by
the end of their names. A video that has some starts with them switched on, in the language of your
desktop if there are several. `.ass`, `.smi`, `.srt`, `.ssa`, `.sub`, `.sup` and `.vtt` work, and
`.idx` with its `.sub`.

The screen stays on while a video plays and its picture is shown. The picture needs OpenGL. Without
it, the panel says so, and the sound still plays. Nothing goes over into a video or out of one by
**Crossfade**.

### DVDs and Blu-ray discs

A copy of a disc is one row in the library, with **DVD** or **Blu-ray** as its file format. It can
be:

- **A folder** that has the folder `VIDEO_TS` or `BDMV` of the disc in it. The row has the name of
  that folder, such as `Live in Lisbon` for `Live in Lisbon/VIDEO_TS`. The files of the disc are not
  listed by themselves. A folder that directly has the files of a `VIDEO_TS` works as well. On
  Linux, capitals matter: a disc only plays if the folder is called `VIDEO_TS`, `video_ts` or
  `BDMV`. The recordings of a camera can be in a folder `BDMV` too, and they are listed as videos.
- **An image** ending in `.iso`. Images with anything else, such as a program, are left out.

The player needs the UDF file system to open a DVD image. If the image has only ISO 9660, unpack it
and use **Add Folder** to open the `VIDEO_TS` folder.

A disc can have several videos, which are called titles, such as a concert and an interview. It
plays the main one, which is the longest, and that is also the one whose duration and resolution the
columns show. **Titles** in the [**Video menu**](#playing-videos) has the others, but
for those of less than 10 seconds, which are empty, or a logo or a warning. The menu needs a newer
mpv than 0.37, which Ubuntu 24.04 has. The column **Size** has the size of the whole disc.

To open the menu on the disc itself, right-click the picture and choose **Disc Menu**. It is also in
the **Video menu**. On a Blu-ray disc, **Disc Menu** starts the disc from the beginning,
even if it has no menu. There can be an introduction before the menu. While the player waits for
it, you can choose a video under **Titles** to play it directly. To bring up a menu over a playing
video, choose **Disc Menu** again. If the disc has no pop-up menu, the player tries the top menu.

- Click a button in the picture, or use the arrow keys and Enter. Some Blu-ray menus are made for a
  remote control and only take the keys. Backspace returns to the video or, on some discs, to the
  previous menu. Right-click, F11 and Escape still work as in other videos. On the whole screen, move
  the pointer to the bottom edge to show the player.
- When you go back to the menu from a video, some Blu-ray discs show a black picture for up to a
  minute before the menu appears. You can choose a video under **Titles** meanwhile.
- While the menu is open there is no time to jump to. When a video starts, the position bar,
  chapters, audio tracks and subtitles follow it.
- The disc decides what plays next and can return to its menu. To play a video straight through and
  then go on with the playlist, choose it under **Titles**. **Previous**, **Next** and **Stop**
  still work on the playlist. Starting the disc again plays the main video.

The AppImage and the Windows packages include **Disc Menu**. The [tarball](#the-tarball) uses the
mpv of your system and needs version 0.42 or later with support for the disc format. With the mpv
of Ubuntu 24.04, for example, the tarball plays titles but has no disc menus.

Blu-ray menus made with HDMV work without Java. BD-J menus are Java programs, and need a Java
runtime that you install yourself. Java 8, 11, 17 and 21 worked in tests. Java 25 did not.

- On Linux, Java needs its graphics libraries, so install the whole runtime, such as
  `openjdk-21-jre` on Debian 13. With only a headless runtime, whose name ends in `-jre-headless`,
  the player can wait for the menu indefinitely.
- On Windows, Java has to be a 64-bit one. libbluray only finds it by the variable `JAVA_HOME` or by
  the registry keys that Oracle uses, and some installers set neither unless you ask for it. In the
  one of [Eclipse Temurin](https://adoptium.net/), turn on **Set or override JAVA_HOME variable**.
- libbluray also needs two files of its own version. The AppImage and the Windows packages have
  them. For the tarball, install those of your distribution. In Debian and Ubuntu, their package is
  `libbluray-bdj`. It can bring just the headless runtime with it, so install the whole one as well.

If libbluray still cannot find Java, set `JAVA_HOME` to the folder of its installation before you
start the app. If the tarball does not find the files, also set `LIBBLURAY_CP` to the path of
`libbluray-j2se-<version>.jar`.

Most discs that you can buy are copy-protected. The app has nothing to undo that, and uses these
libraries if they are on your system. A copy that was made without the protection needs none of
them.

- **DVDs** need `libdvdcss`. If a DVD seems to need it and it is not there, the player says so. A
  drive gives out the keys of a DVD only if it is set to the region of the DVD, and a new drive is
  set to none. `libdvdcss` then works the keys out by itself. That can take half a minute for a
  title, and can fail for parts of a disc, whose picture is broken then. On Windows,
  `libdvdcss-2.dll` has to be in the folder `bin` of the app.
- **Blu-ray discs** need `libaacs` and a file with keys, `KEYDB.cfg`, in the folder
  `~/.config/aacs`. Both cost nothing, and most Linux distributions have the library. This plays the
  discs whose keys are in the file. Some discs have a second protection, BD+, and need `libbdplus`
  with its own data as well. If a disc cannot be opened, the player says what is missing.
- **MakeMKV** is the other way for Blu-ray discs, also for those whose keys are in no file. It is a
  program that you have to buy, or that needs a free key which expires. If it is there, the app uses
  it for the discs that `libaacs` cannot open. It takes about a quarter of a minute to open a disc,
  or longer while the app still reads how long its videos are.
  On Linux, it only finds a drive when the kernel module `sg` is loaded, which not all distributions
  do. `sudo modprobe sg` loads it until the next restart, and a file `/etc/modules-load.d/sg.conf`
  with the line `sg` at every start.

So far, only MakeMKV on Linux has been tried with the app, and no UHD discs (4K), which also need a
drive that can read them. On Windows, the folder for the keys is `%APPDATA%\aacs`, and
`libaacs.dll`, `libgcrypt-20.dll` and `libgpg-error-0.dll` have to be in the folder `bin` of the
app. [What Blu-ray discs need](https://github.com/viell-dev/slop-media-organizer/issues/366) has the
details.

Discs can be rated, tagged and put in the playlist like other videos, and all that you enter for
them stays [in the library](#values-that-only-the-library-has). **Rename Files** renames an image
like any other file, and [a disc in a folder by that folder](#discs-in-folders), with everything in
it. ReplayGain cannot be calculated for discs yet. A refresh reads a folder with a disc again when
its file `VIDEO_TS.IFO` or `index.bdmv` has changed. Use **Force refresh** if only others have.

### Discs in a drive

A disc in a drive of this computer is under [**This device**](#the-library), with the name that it
has or that the desktop gives it. Choose it to open it, which can take some seconds, and to list
what is on it. The player says **Opening…** while it waits for the drive:

- **A DVD or Blu-ray disc** is one row, and plays like [one in a folder](#dvds-and-blu-ray-discs).
  If it is copy-protected, it needs the same libraries.
- **A disc with files** works like any other drive. To list the files in all its folders, turn on
  **Include subfolders under This device** in [**Settings**](#settings).
- **A music CD** has each song as a row, with **CD** as the file format. Some CDs have the names of
  the album, the artists and the songs on them. The others only have numbers, such as `Track 1.wav`,
  or `Track01.cda` on Windows. A CD that has files as well shows as two discs, one with the songs and
  one with the files. On Windows, it is one disc with both.

Nothing can be saved on a disc. [**Rip _n_ Songs**](#ripping-a-music-cd) in the context menu makes
FLAC or MP3 files of the songs of a CD, with tags. **Rename Files** can copy the songs of any disc
into a [folder](#files-that-cannot-be-moved). For a CD, these are WAV files without tags, and only on
Linux. It copies a DVD or Blu-ray disc [as a whole](#discs-in-folders), as it is on the disc. The
copy of a disc that is copy-protected still is.

The app knows a song of a CD only by its number. That is why a CD cannot be added to the library,
and why the playlist plays the song of another CD once you have changed them.

If a CD is scratched, the player can be silent for a moment on Windows, and goes on after that. A
song whose start cannot be read does not play, and an ejected disc ends the song.

On Linux, this needs the program gvfs, which GNOME and many other desktops have. Music CDs need two
parts of it that some distributions have in packages of their own, such as `gvfs-backends` and
`gvfs-fuse` in Debian and Ubuntu. Without gvfs, the app only knows the discs that another program
has opened, and no music CDs.

### DSD files

DSD is the sound of Super Audio CDs. It is in `.dsf` files, and in `.dff` files, whose format is
called DSDIFF. They play, get tags and are renamed like all other songs. What differs:

- **Playing** converts the sound to ordinary samples. The app cannot send DSD itself to a device.
- **ReplayGain** is measured at 48,000 samples per second. DSD has loud noise far above what people
  can hear, and with it, a quiet song would count as much louder than it is.
- **Tags** are in an ID3v2 tag, as in MP3 files. In `.dff` files that is not a part of the format,
  but usual. These can also have the title and the artist in fields of DSDIFF itself, which are all
  that some players read. A save updates them in files that have them. Under
  [**Metadata in Files**](#the-metadata-of-a-file), **DSDIFF text** adds them to all files with
  **Read and write**, or takes them out with **Remove**.
- **Dates by `sacd_extract`**, a program that copies discs, have the month where ID3v2.3 has the
  day. The app reads them right if the other order is no date, as with December 31. May 6 shows as
  June 5, so check the release dates of such files in the tag editor.
- **An album in one `.dff` file** can have an ID3v2 tag for each song. The app does not show these,
  as they are not about the whole file, and does not write an ID3v2 tag into it. **Read and write**
  for **DSDIFF text**, with **Ignore** for **ID3v2**, saves its title and artist.
- **A damaged or incomplete file** plays as far as possible, but without a tag that is cut off. A
  save leaves it as it is and says so. So does a save that would have to move compressed sound
  (DST), if the file has an index of it.

### AAC, Musepack and Speex files

These play, get tags and are renamed like all other songs. What to know about them:

- **`.aac` files** have the sound alone, without the MP4 file around it that `.m4a` files have. Many
  are recordings of radio stations. They have the same metadata as MP3 files, and a save adds an
  ID3v2 tag. Such a file does not say how long it is, and many players show a wrong length. The app
  goes through the whole file once to find out, which takes a moment for long recordings on a slow
  network share. What a station has sent between the sound, such as the time, stays as it is, and
  the app does not show it.
- **`.mpc`, `.mp+` and `.mpp` files** are Musepack, with an APE tag. Those from before version 7,
  which came out in 2001, are listed as files that the app cannot read. For ReplayGain, the app only
  looks at tags, not at the values that programs for Musepack store in front of the sound.
  **Calculate ReplayGain** adds the tags. After a jump into the first 7 seconds of a version 8 file,
  the sound can be up to 2 seconds ahead of what the position shows. Programs that use FFmpeg to
  convert or play files add a short noise at the end of a version 8 file that has an ID3v1 tag
  behind its APE tag. The app does not play it. To take such ID3v1 tags out, choose **Remove** for
  them in [**Metadata in Files**](#advanced-settings) and save the file.
- **`.spx` files** are Speex, which was for recordings of speech before Opus. They have Vorbis
  comments, as Ogg Vorbis files do.

### Windows Media files

The app plays WMA 1 and 2, Pro, Lossless and Voice recordings. A Windows Media file (`.wma`, `.wmv`
or `.asf`) with a video track goes in the list of videos. One with sound alone goes in the list of
songs, even with a `.wmv` extension. Copy-protected files appear under **Issues** and cannot be
played or saved.

Choose what to do with the [Windows Media fields](./docs/tag-fields.md#windows-media-files)
separately for **Windows Media audio** and **Windows Media video** under [**Metadata in
Files**](#the-metadata-of-a-file). A save uses the free space in the header first. If it needs more,
it moves the recording in the copy. Markers stay at the same points in the recording. A save refuses
signed files, incomplete recordings and broadcasts.

### QuickTime and AVI files

A save writes the tags of QuickTime videos (`.mov`) in the [same fields as in MP4
files](./docs/tag-fields.md#fields-of-the-app). QuickTime and FFmpeg can also keep a few texts of
their own beside those, such as the title and the artist. The app shows these texts when the corresponding
fields are empty. The next save moves them into those fields, so players show them only once.
Phones and cameras note the place and time of a recording and the name of the device in another way.
The app does not show that, and a save leaves it as it is. Very old files with a compressed index
cannot be saved.

In AVI videos, the app reads the RIFF INFO fields but does not write any. Programs do not agree on
the encoding of these fields, so letters outside of English come out wrong in many of them. To take
the fields out of a file, choose **Remove** for **RIFF INFO** under **AVI** in [**Metadata in
Files**](#the-metadata-of-a-file) and save it. If you want tags in the file, repack the video as
`.mkv`, for example with MKVToolNix, which keeps the picture and the sound as they are.

### TAK files

The app reads TAK 2 recordings (`.tak`) with up to six channels and 8, 16 or 24 bits per sample. It
lists files made with the older TAK 1 codec under **Issues**.

A save writes an APEv2 tag at the end of the file. Some players miss this tag if an ID3v1 tag comes
after it. To take that tag out, choose **Remove** for ID3v1 under **TAK** in [**Metadata in
Files**](#the-metadata-of-a-file) and save the file.

### True Audio files

True Audio (`.tta`) stores sound without loss. The next refresh finds these files in your library
folders. The app cannot open password-protected recordings.

A save adds an ID3v2 tag and updates fields that are already in APEv2 and ID3v1 tags. To write only
APEv2, choose **Read and write** for it and **Remove** for the others under **True Audio** in
[**Metadata in Files**](#the-metadata-of-a-file).

### Long WAV recordings

RF64 and BW64 are WAV files that can grow beyond 4 GB. Most end in `.wav`. The library also finds
`.rf64` and `.bw64` files. **Format** and the player show which kind you have.

The app reads uncompressed recordings, including floating-point samples. A save writes ID3v2 and
RIFF INFO. To use only one, choose **Remove** for the other under **RF64 and BW64** in [**Metadata
in Files**](#the-metadata-of-a-file). The choices apply to both formats. Broadcast metadata such as
the recording time stays in the file. As with other files, a save needs room for a copy of the
recording.

The app cannot open a recording with several audio chunks, several ID3 chunks or several RIFF INFO
lists, or one that needs a table of 64-bit sizes for other chunks.

### Favorites and ratings

The heart in the player makes the current file a favorite, or not any more. The stars rate it from
0.5 to 5: click on the left half of a star for half of it and on the right half for all of it. The
stars show what a click would do while the pointer is over them. Click just before the first star to
take the rating away. With the keyboard, focus the stars and use the arrow keys for half a star, End
for five and Home or Delete for none.

Both are saved in the file at once, also while it plays. This is a save like one in the tag editor,
which goes by [**Metadata in Files** and **Tag Mapping**](#advanced-settings) for all tags of the
file. If it fails, a message says why and the bar shows the old value again. This happens too if
another file has taken its place since the last [refresh](#the-library). While the
tag editor is open, the heart and the stars cannot be used, as it may have other edits of the same
file.

To keep them out of your files, select **Favorite** and **Rating** under [**Tag
Mapping**](#advanced-settings) and choose **Set All Fields** → **Ignore**. A click on the heart or
the stars then leaves the file alone, and [only the library has](#values-that-only-the-library-has)
the favorites and ratings. They cannot be changed for a file outside the library then.

The columns **Favorite** and **Rating** show a heart and stars in the files and the playlist. In the
[tag editor](#the-tag-editor), enter `1` for a favorite, and any number of stars from 0 to 5 with up
to three decimals for a rating, such as `3.7`. The stars and the **Navigation** panel round it down
to half a star, while the file and the list of values keep it as it is. An empty cell means that a
file is not rated, which is not the same as `0`.

Other programs do not agree on where a rating is and how it counts, so what they have stored starts
out as ignored and stays as it is. [Ratings of other
programs](./docs/tag-fields.md#favorites-and-ratings) says how to use it. On Windows, editing the
tags of an MP3 file in the Explorer [loses the rating](#editing-mp3-tags-in-windows-explorer).

### Now Playing

The panel on the right has the cover of the file that is played or was played last, its tags and its
lyrics. The artist, title, album, album artist, release year, genre and release type are links that
list every file of the library with the same value and choose its row in the **Navigation** panel,
which opens if it was closed. An artist that is [split](#songs-with-several-artists) has a link for
each name. For a file outside the library they are plain text. Hold the pointer over the title or
the album to see its subtitle and version too, as in `Title - Subtitle (Version)`. A tag without a
value says **(empty)**, and one that is hidden on **Tag Mapping** is left out.

If the lines of the lyrics have times, as in `[01:23.45]Harbor lights`, the line that is heard
stands out and the panel scrolls along. Click a line to go there. To read something else, scroll
away from it, and back to go on with the song. Drag over the text to select it. The times are not
shown, and an `[offset:…]` at the start counts. Other lyrics are shown as they are stored.

The app also looks for an LRC file with the name of the song, such as `02 Harbor Lights.lrc` for
`02 Harbor Lights.flac` in the same folder. The panel names the file if it shows its lyrics. They
are used if the song has none in its tags, or if only those of the file have times. To see none at
all, hide **Lyrics** on **Tag Mapping**.

### Media keys and the desktop's player controls

The play, pause, stop, previous and next keys of keyboards and headsets control the app, as
do the player controls that desktops show in their panel or on the lock screen. They see
the title, artists, album, length and cover, and can move within a file or change the volume,
shuffle and repeat. Use them as well while the tag editor is open, or on Linux with a tool such as
[`playerctl`](https://github.com/altdesktop/playerctl).

The previous and next keys start a file even if the player was paused, as its buttons do.

This works for as long as the window is open. On Linux, it goes through the
[MPRIS](https://specifications.freedesktop.org/mpris-spec/latest/) D-Bus interface. GNOME, KDE
Plasma and other desktops pass the keys to players that have it. On Windows, the app has a place in
the media controls that the system shows with its quick settings and on the lock screen. They do not
change the volume in the app, as Windows has a volume of its own for each app. If several players
are open, the desktop chooses which one gets the keys. The player shows an embedded cover when it
can read one. Otherwise, it looks in the file's folder for `cover.jpg`, `cover.jpeg`, `cover.png`,
`folder.jpg`, `folder.jpeg` or `folder.png`, with or without capital letters.

### The playlist

Select files and press Ctrl+Enter, or right-click them and choose **Add to Playlist**, to add them
at the end of the playlist. Ctrl+Shift+Enter, or **Play Next** in that menu, adds them after the
current file instead. The playlist is between the file list and the player bar. Drag its upper edge
to change its height. Adding files does not play them. A file can be in the playlist several times.

For a whole folder, artist, album or another row in **Navigation**, right-click the row. **Add to
Playlist** adds all files that the list shows for it at the end, in the order of the list. **Play**
adds them after the current file and starts the first one. The playlist loses nothing by that and
goes on with its other files after them, also while it is shuffled. If the search field has
something in it, both take only the files that it finds.

Double-click a file in the playlist, or press Enter on the focused one, to play from
there. The playlist goes on by itself and stops after its last file, unless it repeats.
The buttons beside play and pause go to the previous file (Ctrl+B) and the next one
(Ctrl+N). A ▶ beside its number marks the file the playlist is at. Each time a file starts,
the playlist selects it and scrolls to have it in the middle, also if the file is in the list
several times. Until the next one starts, the list stays where you scroll it, with the files that
you select.

The file list has a ▶ beside the file that is played as well. If the file is in the playlist, its
row also has the color that selected rows have in the playlist, or an outline if both lists use the
same color. It is not selected by that, so commands for the selected files leave it alone.

Playing a file from the library does not add it to the playlist and only interrupts it.
After that file, the playlist goes on with its next file from the start, not within the
file that was interrupted. If it has none left, playing stops. While the file plays, the
button for the previous file returns to the interrupted one, and the one for the next file
goes on with the playlist at once.

- **Order:** files play in the order you added them. Drag the selected ones to another place, or
  press Alt+Up and Alt+Down to move them by a row. A line shows where they will go, and Escape
  leaves them where they were. **Randomize Order** in the context menu puts all files in a new
  order.
- **Sorting:** click a column heading to sort the files, as in the library. This only changes how
  they are shown: the numbers still say in which order they play. The third click on the heading
  ends the sorting. If you move files while they are sorted, the order that you see becomes the one
  in which they play.
- **Remove:** Delete takes the selected files off the playlist. The files stay, and a file
  that is being played goes on to its end. **Clear Playlist** in the context menu removes
  all of them. **Delete Files from Disk** in that menu [deletes the
  files](#deleting-files-and-folders).
- **Columns:** the playlist can show the same columns as the library, with a [layout and
  presets](#columns-and-presets) of its own.

**Shuffle** (Ctrl+U) plays the files in a random order and leaves the playlist as it is.

- It starts with the current file and goes on with those below it. Without a current file,
  such as after **Stop**, it starts with any file and plays all of them.
- If the playlist repeats, the files above follow. Once each file was played, a new random
  order begins. Up to three of the last files, fewer in a short playlist, do not come among
  its first ones.
- A file that you double-click plays now, and the others that are left follow. The button
  for the previous file goes back through those that were played.
- Added files get random places among those that are left. Those added with **Play Next**
  come next.

A file that cannot be played gets a ⚠ in place of its number, and the playlist goes on
with the next one. Hover over its file name for the reason. After three such files in a
row it stops, as their drive may not be connected.

The playlist is there again when the app starts, with the file it was at and the random order it was
played in, and waits for you to play it. It is kept in
`$XDG_DATA_HOME/media-organizer/playlist.m3u8`
(`~/.local/share/media-organizer/playlist.m3u8` by default), which other players can open too.
If that file cannot be read, it is left as it is, and the panel says that changes to the playlist
are not saved.

One song follows the other without a gap, as live recordings and mixes need it. Nothing is
faded or mixed between them while **Crossfade** is off. Only when the next song has another
sample rate or number of channels, the sound device starts anew, which leaves about 20
milliseconds of silence.

With **Crossfade** in the bar turned on, the next song starts 5 seconds before the end of the
current one, which goes down in volume while the other one comes up. [**Settings**](#settings)
has the length. Songs that follow each other on an album still do so without a crossfade, unless
you choose it for them too. Which ones those are is told by the album, album artist, disc and
track number in their tags. Without a track number, two songs of the same album count as such.

What you start yourself, such as with **Next** or a double-click, starts at once. A song that
repeats has no crossfade. For short songs it takes at most a third of either one, and it falls
away if the next song cannot be opened in time. It goes by the length of the file. The length of
an MP3 file with a varying bitrate that does not store it is an estimate, so such a song can end
too early.

### Settings

**Settings** (Ctrl+Comma), above the files, has pages with settings, listed on the left. It is
available once the library has opened and while no tag editor is open. Changes on every page wait
for **Apply**, which uses them at once and keeps them for the next start in
`$XDG_CONFIG_HOME/media-organizer/settings.ini` (`~/.config/media-organizer/settings.ini`
by default). **Cancel** or Escape closes the window without them. **Reset Page** puts the settings
of the page in view back to their defaults, which then wait for **Apply** too. Applying settings
never changes your files. If the settings file has a line that the program
cannot read, the settings below it have their defaults, and a copy of the file is kept as
`settings.ini.damaged` the next time that the program writes it.

**Appearance** chooses how the app looks. You see a choice at once, in all its windows, and
**Cancel** takes it back:

- **Theme** is **Media Organizer** with the app's own colors, **GTK (built-in)** with the
  look that comes with GTK, or **System (desktop theme)** with the theme and style sheet that
  your desktop has for GTK apps. Windows has none, so that is the look of GTK there, unless you put
  a style sheet in `%LOCALAPPDATA%\gtk-4.0`. The app's icons are the same in all of them.
- **Color mode** is **Light**, **Dark** or **System (desktop preference)**, which follows your
  desktop, also when that changes by itself in the evening. On Linux, it asks the desktop's settings
  portal; without one, the app is light. On Windows, it follows the mode for apps in the system's
  settings.
- **Language** is **System language**, or one of the languages that the app has. It takes effect the
  next time the app starts. A copy that only has English does not show this setting.
- **Show window controls** is about the buttons at the end of the title bar, such as Close. They
  are off on Hyprland and on elsewhere until you choose.
- **Panel colors** gives each panel one of five colors for the **Media Organizer** theme. A color
  comes with the shades for stripes, selected rows and controls, in light and dark. The dialogs of
  a panel have them too, such as the tag editor those of the files. Several panels can have the same
  one. **Example** shows them together.

If the desktop asks for high contrast, as Windows does with a contrast theme, the **Media Organizer**
theme uses the high contrast colors of GTK instead.

**Navigation** arranges the [**Navigation** panel](#the-library):

- The check mark of a group shows or hides it. A hidden group keeps its place in the order.
  **Unavailable files** is always in this list, and in the panel only while there are such
  files.
- **Move Up** and **Move Down**, Alt+Up and Alt+Down, or dragging a group change the order.
- **Entire collection** or one library is always shown, as they lead to your files. The last one of
  them cannot be hidden.
- **Include subfolders of library folders** is on by default. It also applies to the folders under
  **Unavailable files**.
- **Include subfolders under This device** is off by default. Turn it on to search all the folders
  below the one you choose, even on a network drive.

When you apply changes, the list updates at once. The chosen row and the expanded rows stay, as do
the selected files that are still listed. If the chosen row was in a group that you hid, **Entire
collection** is shown instead, or else the first library. A command that leads to a hidden group,
such as **Add Folder** or **Show in List**, shows the group until you choose a row of another one.
**This device** is also shown while the library cannot be opened, as it works without.

**Search** chooses what the [search field](#the-library) looks at, both in the library and
under **This device**: the file name, the folder and each tag. **Select All** and **Select
None** check or clear all of them. A [custom tag](#more-tags-and-custom-tags) that you add
later is not searched until you check it here, unless **Also search custom tags that are
added later** is on. Renaming a custom tag keeps the choice. A search in view follows when
you apply changes.

**Tags** and **Tag Mapping** share one order. Drag a row, use **Move Up** and **Move Down**
or press Alt+Up and Alt+Down. A group moves as a whole. Open it to move a tag within it. The
Right and Left keys open and close a group. **Tags** leaves out tags hidden on **Tag
Mapping** under [**Advanced**](#advanced-settings).

**Search**, the placeholders for file names and the column **Only in the library** list tags
in this order. The columns of a table have an order of their own.

**Subtracks** chooses where [the Subtrack Editor](#the-subtrack-editor) saves the subtracks of a
file that had none: in its tags, or in a CUE file beside it.

**File Names** is about [reading tags from file names](#reading-tags-from-file-names). The
**cleanup rules** tidy a name up before its tags are read, from the top down:

- A rule replaces or removes a text wherever it is, or strips it from the start or the end
  of a name. The text is taken literally, and its case matters.
- **Add** puts a new rule at the end, and the fields below the list edit the selected one.
  What a field holds is also shown beside it, as in **1 space** or **nothing**.
- The check mark turns a rule on or off. **Move Up** and **Move Down**, Alt+Up and Alt+Down,
  or dragging a rule change the order.

The defaults below the rules are what the options of **Tags from File Name** start with.

**Renaming Files** has the [characters that are replaced](#characters-that-are-replaced) in the
names of files and folders when you rename files after their tags. The check mark turns a
replacement on or off. The fields below the list edit the selected one, and **Add** puts one for a
text of your own at the end.

**Converting Files** has the program that [converts files](#converting-files), the folder for
programs, and the formats that it can make.

**Multiple Artists** has the rules for splitting a credit such as _A feat. B_ into its
artists. Nothing is split before you [ask for it in the tag
editor](#songs-with-several-artists).

- **Joiners** are the texts between two artists. Their letter case does not matter, but
  their spaces do, so the lists and fields show spaces as `␣`. Where two joiners fit, the
  longer one counts. **Replace with** is what a split writes instead of a joiner, such as
  ` feat. ` for ` ft `, if **Replace joiners when splitting** is on. It starts off.
- **In sort orders** is whether a joiner also separates artists in **Artist sort** and
  **Album artist sort**. It is off for the comma, which is a part of _Vale, Nora_. A sort
  order is only split at joiners that also separate the artists themselves.
- **Never split** has names that stay whole although they have a joiner in them, such as
  _Earth, Wind & Fire_, in any letter case and also within a longer credit. The field below
  finds names in the list and adds new ones. Many well-known names come with the app.
  One that you remove does not come back with an update.

**Audio** has **ReplayGain**. **By track** makes all files about equally loud. **By album** changes
all songs of an album by the same amount, so that quiet ones among them stay quiet, and goes by the
song where a file has no value for its album. It starts **Off**, where every file plays at its own
level, as do files without such values. The values are those that the library shows, also where
[only the library has them](#values-that-only-the-library-has), as for most videos. A song that
would be distorted gets less gain. The playlist does not switch between the two by itself.
[**Calculate ReplayGain**](#calculate-replaygain) adds the values to your files. **Crossfade** has
its length, from 1 to 15 seconds, and whether songs that follow each other on an album also go over
into each other. The button in the player bar turns the crossfade on and off.

#### Advanced settings

The two pages under **Advanced** decide what a save writes to your files, what it removes, and
where it puts each tag. With a wrong choice, one save can delete tags from many files. So both
pages are locked at first. They say what they can do, and **Unlock Advanced Settings** shows
the settings once you confirm it. This unlocks both pages for good, without **Apply**, and
neither **Cancel** nor **Reset Page** locks them again. The app only asks again if its settings
file is lost.

**Metadata in Files** chooses [what the app reads and what a save
does](#the-metadata-of-a-file) with each kind of metadata in each file format, the version
of ID3v2 tags, and whether a save removes all fields that no tag has.

**Tag Mapping** lists every tag. Open a group such as **ReplayGain** to see its tags. Enter
or a double-click on a tag opens [**Edit Tag**](#where-files-store-a-tag). You can also add
and remove [custom tags](#more-tags-and-custom-tags).

- **Hidden** takes a tag out of column menus, **Search**, **Navigation**, **Tags**, **Tags from File
  Name**, the player and **Now Playing**. The player still names the file. Click the box to change
  it. A dash means some tags in the group are hidden. The group's box changes all the tags that can
  be shown. Space hides all the selected tags, or shows them if they are all hidden.
- **What a save does** says **Read and write** if any field can be written or updated.
  Otherwise it shows the choice the fields share, **Mixed** if they differ, or **No
  fields**.
- **Fields** says **Default** if the app decides about all fields of the tag, **Changed** if you
  have changed one, or **Custom tag**. **Reset Page** puts the fields of every tag on [their
  defaults](#where-files-store-a-tag), except those a custom tag uses. It keeps custom tags, the
  order and which tags are hidden.

Hiding a tag applies to every window and leaves it out of the sort. Showing it again
restores its column choices, sort priority and whether searches look at it. Its fields
still follow the same rules, playback still uses ReplayGain, and **Tag editor issues** still
names the tag when a save affects it.

### The tag editor

The editor lists the files it was opened on. Their tags and file properties fill in as background
threads read the files. The status line shows progress. Tag cells become editable once their file
has loaded. The window opens at 90% of the width and 80% of the height of the main window and can be
resized. **Filepath** below the table is the full path of the file that the cursor is on. You can
select and copy it.

Use the buttons to the left of **Filepath** to listen while you edit. **Play** starts the file or
subtrack under the cursor. A triangle marks the row you hear. **Previous** and **Next** play the row
above or below the mark, in the order shown, and leave the cell you are editing open. With no mark,
they start from the cursor. You can pause and resume the song or **Stop** it. Move the cursor to
another row to play that one instead.

This is the [player of the main window](#playing-files), with the same volume and equalizer. The
playlist stays as it is. Saving or closing the editor leaves the song playing.

In the bottom row, **Undo**, **Redo** and **More** are at the left, and **Cancel** and **Save** at
the right. Two buttons beside them light up when there is something to show.

- **Info** opens **Save Information**. Its tooltip counts each file once if it has edits in hidden
  columns, edited [pictures](#pictures), [values that only the library
  has](#values-that-only-the-library-has) or [values saved together](#tags-with-several-values), or if
  a save makes [other changes](#saving-edits). **Edits in hidden columns** lists the old and the new
  values of these tags. **Pictures** lists those that go and those that come. **Only in the library**
  lists the tags and their values, what the file has or gets instead and why, even for hidden columns.
- The warning button opens **Tag editor issues**. It lists files that could not be read or saved,
  files that a bulk edit skipped and what a save would remove for good.

Click a button, or press Ctrl+Tab to leave the grid, Tab to the button and Enter or Space to open
its list. Select entries and choose **Show in List** or press Enter to select their rows in the
editor. **Copy** in the context menu, or Ctrl+C, copies the text of the selected entries. Escape
closes the window without changing the selection.

File names, folders and file properties are read-only, and so are tag values containing NUL
characters, which are shown as `␀`. [Split Cell](#tags-with-several-values) can separate text at a
NUL character before you edit it. A cell with a mark in its top right corner has a [value that only
the library has](#values-that-only-the-library-has). Italic headings mark read-only columns. Hover
over a heading or open **Manage Columns** to see its full name and read-only status. Choose
**Cancel** or close the window to return to the library. The editor asks before discarding pending
edits. If you sign out or shut down meanwhile, your desktop says that there are unsaved changes, and
you can go back. Windows does that, but not every desktop on Linux. The grid shows at most 1,000,000
files.

Set `GRID_ROWS` to an integer from 0 to 1,000,000 to show that many synthetic rows
with 15 columns instead of a folder.

Use the arrows, Tab, Shift+Tab, Home, End, Page Up and Page Down to move between
cells. Ctrl+arrow jumps to the data edge in that direction. Ctrl+Home and
Ctrl+End jump to the first and last cell. Hold Shift with arrows, Home, End,
Page Up, Page Down, or a click to extend the active range, or drag over the cells. Ctrl+click keeps
that range and starts another at the clicked cell or row number. Click a row number to select its
row, and Shift+click a heading to select its column. Another Shift+click selects all columns up to
that one. Shift+Space expands the active range to whole rows and Ctrl+Space expands it to whole
columns. Ctrl+Tab and Ctrl+Shift+Tab move focus out of the grid.

Press F2 or Enter, or double-click a cell, to edit it. Typing on a cell replaces its text.
[Several artists](#songs-with-several-artists) and [lyrics](#lyrics) have their own windows.
In the lyrics window, Enter starts a new line and Ctrl+Enter accepts the text.

When editing directly in a cell, Enter commits the edit and Escape cancels it. Tab, Shift+Tab,
Up and Down commit and move to the neighbouring cell. Clicking elsewhere or moving focus out
of the editor also commits. A colored bar and tint mark unsaved edits. A red bar and
underline flag values that cannot be stored, such as `Spring 2023` as a date, and dates
that no calendar has, such as `2004-02-31`. Hover over the cell for the reason. Save checks the complete set of changes, including fields that depend on
each other.

Ctrl+D commits an open cell edit, then runs **Fill Down**. With one cell or one row
selected, it copies the selected values into every row below. With several rows
selected, it copies the top row of the active range into the rest of that range. It
skips read-only cells and any column whose top cell is read-only. Delete clears the
selected cells and Ctrl+A selects every cell. Scroll with the mouse wheel, touchpad,
touchscreen, or scrollbars. The headings and row numbers stay fixed.

A cell can be edited with up to 65,530 bytes of text, which is far more than most tags have. The
status line says so if a text is longer, and the cell keeps what it had. You can still paste such a
text without opening the cell, and change parts of it with **Find and Replace**.

Click a column heading to sort by its displayed text, again for descending order, and a third time
to return to the order from before. Ctrl+click adds another sort column for rows with equal values,
and numbers show which column comes first. Sorting compares numbers by value and ignores case, so
`9` sorts before `10`. Rows stay in place when an edit changes a sorted column. Its heading then
shows a hollow arrow, and the next click on it sorts again in the same direction if any row is out
of order.

Drag rows by their number to put them in another order, for example before you number their tracks
with **Auto-number**. All rows that are selected as a whole move together, and a line shows where
they will go. Escape leaves them where they were. **Move Rows Up** and **Move Rows Down** under
**More**, or Alt+Up and Alt+Down, move the rows of all selected cells by one. If you move rows while
they are sorted, the order that you see stays and the sort ends. A later sort returns to that order.
The order only lasts as long as the editor is open, and does not change the files.

Drag a heading to move its column, or press Escape to leave it where it was. Drag
the right edge of a heading to resize the column, or double-click the edge to fit
the column to its cell contents. Long headings can be clipped. Hover to read them.

The context menus of a heading and of a cell have **Manage Columns** and **Reset Columns**,
described [below](#columns-and-presets). That of a cell, which also opens with Shift+F10 or the Menu
key, has **Sort by Current Column** as well, which works like a click on the heading.

Hiding or showing a column starts a new selection at the cursor or the nearest visible
column. Grid navigation, bulk edits, copy and paste use visible columns. Hidden columns
keep their pending edits, which **Save** includes, and their place in the sort.

The grid follows the GTK font, the chosen [theme](#settings) and high contrast.
Row height adjusts to the font. Use the arrow keys to
move between cells and type or press F2 to open a native text entry. The grid exposes the visible
rows and keeps the cursor row available when it scrolls out of view. GTK 4.24's
AT-SPI backend lacks table navigation commands. Cell names and announcements give
the column, row and value. Announcements also report selection changes.

**More** has the commands that change several cells, and cutting, copying and pasting are in the
context menu of the cells. **Fill with Value** sets selected editable cells to one value. **Clear
Visible Tags of Selected Files** clears every tag that has a column, in each row with a selected
cell, and leaves hidden tags alone.

**Auto-number** starts at a single selected cell and continues to the bottom of its
column. Select the first cell to number the entire column. With multiple cells
selected, it numbers only the selected cells in the current column. Check the scope
in the dialog before applying. Numbering follows display order and skips read-only
cells. Set a minimum digit count to add leading zeros.

**Find and Replace** (Ctrl+H) works on the selection or the entire grid. Enable
regular expressions to use captures such as `$1` or `${name}` in the replacement.
The menu also offers upper, lower, title, and sentence case for selected cells.

Ctrl+C copies the active range as spreadsheet-compatible tab-separated text. Ctrl+X
copies it the same way and clears its editable cells, so Cut never clears cells it did
not copy. Ctrl+V pastes a block from the current cell, clipping it at the grid edges.
Right-click a cell, or press the Menu key or Shift+F10, for **Cut**, **Copy** and
**Paste**. Right-clicking a cell outside the selection selects it first. A single value
fills all selected ranges. Bulk operations skip read-only cells and report the number
of cells changed. Ctrl+Z undoes one pending edit command, including a whole bulk
operation. Ctrl+Shift+Z or Ctrl+Y redoes it.

### Tap or calculate BPM

Open **BPM** under **More** or in the menu of a cell in the tag editor. The number of beats per
minute is a tag like any other. Check the edits in **Info**, undo them with Ctrl+Z or keep them with
**Save**. The [tag wizard](#the-tag-wizard) has buttons for this beside the BPM of a song.

- **Tap BPM** is for the song at the cursor. Play it and press Space or click **Tap** on each beat.
  The number appears on the second tap and follows the average of your taps. **Reset** or a pause of
  more than three seconds starts a new count. **Apply** puts the number in the cell.
- **Calculate BPM** listens to each song with a selected cell, including individual subtracks. It
  fills in empty values. Turn on **Replace existing BPM values** to change the others too. **Stop**
  keeps the results of files already measured. If no beat was found, the old value stays.
- **Halve BPM** and **Double BPM** change the numbers for the selected songs in one step. For
  example, if you hear a beat on every other tap of a song marked 180 BPM, halve it to get 90.

**Calculated tempos can be wildly wrong.** **Consistent** means two ways of counting the beats agree
and three 30-second parts of the song give about the same tempo. They can all miss the beat. Check
by ear, especially when the tempo changes.

A **?** beside the row number and the BPM means **Unsure**. Use **Select Unsure BPM** to select
those songs together. Songs shorter than 90 seconds always get this mark if a beat is found. So do
songs over ten minutes, for which only the first ten minutes count. The mark stays in the editor.

### The tag wizard

The tag editor is a table for quick edits. **Edit Tags (wizard)** (Ctrl+Shift+E) is for going
through files one at a time: a form with nearly all tags of a file, on tabs. Open it with the button
beside **Edit Tags** or from the menu of the selected files. Subtracks come after their recording.

The files are at the left. Click one, choose **Previous** or **Next**, or press Page Up or Page
Down. You stay in the same tag, and its text is selected. So you can type a title, press Page Down
and type the next one. In a text with several lines these keys scroll, and Alt+P and Alt+N change
the file. An orange bar marks each changed tag, its tab and its file.

**Save** writes the changes to all files at once, and nothing before that. It works [as in the
table](#saving-edits), and so do **Undo**, **Redo**, **Info**, the list of issues and the
[buttons to listen](#the-tag-editor). Playing a song does not change which file you edit. A triangle
marks the one you hear.

**A closed lock gives all files the same value**, also those before the current one. Closing it
copies the value that you see to every file, and while it is closed, each change goes to all of
them. If the value is empty, it is emptied in all files, and subtracks do not show that of their
recording either. Opening it changes nothing. Then each file can get its own value again. Point at a
lock to read what closing it would replace, and press Ctrl+L to use it from the keyboard. One
**Undo** takes the change back in all files. A file that cannot take the value is skipped, and the
status line names it. **More** → **Unlock All** opens all locks.

**Split** beside a tag divides its text into [several artists](#songs-with-several-artists) or
[several genres, labels or people](#tags-with-several-values). **Choose** offers the choices for a
release type, a release status or a medium. F4 does the same for the tag that you are at. If the
lock is closed, all files get the result. [Lyrics](#lyrics) have a tab with **Open File** and
**Remove Times**.

Beside **BPM**, **Tap** and **Calculate** find [the tempo of the song](#tap-or-calculate-bpm). A
**?** there and in the list of files means that a calculated tempo is unsure. The context menu of
the field can halve or double the number. If the lock is closed, all files get the tempo that you
tap. **Calculate** then measures each file, and the lock opens if they differ. **More** →
**Calculate BPM** always measures all files.

**Edit Credits**, below the tags for people and under **More**, shows [everyone who worked on the
song](#credits) in one list. Tags with a closed lock get the same people in all files.

**Pictures**, on the tab **Album**, shows the first [picture](#pictures) of the file and says how
many more there are. **Edit**, or F4 there, adds, replaces and removes the pictures of this file.
To give a whole album the same cover, choose **Edit for All _n_ Files** beside it, or **More** →
**Edit Pictures**. There is no lock for this.

**More** has [**Tags from File Name**](#reading-tags-from-file-names) for all files,
**Auto-number** for the tracks, or for the discs or movements if you are at that tag, and the
commands for upper and lower case. These change the tag that you are at, in all files if its lock is
closed. [**Calculate ReplayGain**](#calculate-replaygain) measures all files.

A **template** says which tabs there are and which tags they have. The choice is at the right above
the tabs, and the app remembers it.

- **Default** has the tags that people edit by hand.
- **Advanced** has every tag, in smaller groups, with those for loudness. The IDs of online
  databases are there too, once you show them under [**Tag Mapping**](#where-files-store-a-tag).

Choose **Edit** beside the templates to make your own, starting from the one that you see. Give it
a name, add, rename or remove tabs, and use the buttons to move tags between the open tab and the
list of those in no tab. A double-click adds a tag too. Drag a tab or a tag to another place in its
list, or press Alt+Up or Alt+Down. **Other custom tags** stands for all custom tags that are in no
tab by themselves, also those that you add later. The two templates above stay as they are, and
**Edit** makes a copy of them. With one of your own, **Save** replaces it, **Save as New** keeps
the former one too, and **Delete** removes it. None of this changes your files.

The arrow beside **Edit** has **Export Template** and **Import Template** to [share one
template](#sharing-a-template) with another computer.

If a file has a value for a tag that the template leaves out, the last tab **Not in This Template**
shows it. [Custom tags](#more-tags-and-custom-tags) are on the tab **Custom**. Tags that you have
hidden under **Tag Mapping** are in no tab.

### Tags with several values

To list a song under both Rock and Pop when its **Genre** is `Rock/Pop`, choose **Split Cell** (F4)
under **More** or in the cell menu, or the button at the right of the cell. Each row in the window
is one value. Edit the rows, add or remove one, or move one up or down. **Apply** puts the list into
the cell. Even when the text looks the same, the colored bar shows that the values have changed.

**Split Multiple Values** does this for all selected cells without opening a window. It looks inside
each value the file already has. Check the edits before saving. Ctrl+Z undoes them together.

Both work on the tags that often have several values: **Genre**, **Grouping**, **Mood**, **Key**,
**Keywords**, **Language**, **Label**, **Catalog number** and the other tags of a release, all
people such as **Composer** or **Producer**, MusicBrainz IDs, and custom tags. Other tags stay as
they are, so a slash in a title does no harm when you select whole rows. For **Release type**,
**Release status** and **Medium**, the button and F4 offer their choices, and only the menu opens
the list. [Artists](#songs-with-several-artists) and their sort orders are split into names, with
joiners between them.

Choose the separators under **Settings → Multiple Values**. At first each semicolon, slash, vertical
bar, line break or NUL character separates values. Spaces around them go away. A comma stays in the
name, and so does what is in parentheses, as in `Nora Vale (guitar/bass)`. Add a name such as
`R&B/Hip-Hop` to **Never split** to keep it whole, even among other values. The list starts with
that name, `AC/DC` and `M/A/R/R/S`. Letter case makes no difference.

Where a tag holds just one value, **Save** joins the rows with a semicolon and a space. **Info**
shows the text under **Values saved together**. For a file in the library, the library can still
list the song under each value. See [how files store several
values](docs/tag-fields.md#several-values).

### Credits

**Edit Credits** shows everyone who worked on a song in one list, with their role, their name and
what they play. In the table, it is under **More** and in the cell menu, and the columns of these
tags can stay hidden. The [tag wizard](#the-tag-wizard) has a button for it.

**Add** makes a row below the selected one, with the same role. Someone who sings and plays the
guitar has two rows with the same name. **Remove**, **Move Up** and **Move Down** change the list,
in which the order counts among people with the same role. **Apply** puts all of them into the tags
of their roles, and one **Undo** takes that back.

With several files selected, the list has the people that all of them share. Your changes go to all
of these files, and everyone else in them stays. Nobody is added twice, so a file that already has
the person stays as it is. To give all files the very same people instead, use **Fill Down** in the
columns, or a closed lock in the [wizard](#the-tag-wizard).

The roles are the tags **Composer**, **Lyricist**, **Writer**, **Arranger**, **Conductor**,
**Ensemble**, **Performer**, **Producer**, **Engineer**, **Mixer**, **DJ mixer** and **Remixer**,
except for those that you have hidden under **Tag Mapping**. For another one, make a [custom
tag](#more-tags-and-custom-tags) and give it an ID3 field with that role, such as
`TIPL:executive producer`. **Performer** and custom tags with the field `TMCL` have instruments.
[Artists](#songs-with-several-artists) have a window of their own.

Where one text names several people, as in `Nora Vale; Tom Reed`, each has a row. Only a semicolon
followed by a space divides such a text, and not in parentheses. If your files have something else
there, such as a slash, [**Split Multiple Values**](#tags-with-several-values) divides these first.

### Songs with several artists

In the tag editor you can say that _Nora Vale ft. Tom Reed_ is by two artists. The library then
lists the song under each of them. The whole text is one artist unless you split it or the file
already has a split. **Artist**, **Album artist** and their sort orders can be split.
The file still has the whole text in the tag, so other programs show it as before.
[Several artists](docs/tag-fields.md#several-artists) says how files store the rest.

For **Artist**, a split stored with bars also counts. The fields are
`TXXX:#Helium Multiple Artists`, `TXXX:H2_MULTIPLE_ARTISTS`, `H2_MULTIPLE_ARTISTS`,
`H2_MultipleArtists`, `muar` and `MART`. The names and the text around them must match **Artist**
apart from whitespace. A single name or a list of names alone, such as `ARTISTS`, splits nothing.
A save also writes the split and names to the app's fields where the file can hold them.

The cell at the cursor and the one below the pointer have a button at their right that opens the
dialog for this. F4 and **Split Cell** under **More** do the same. In the dialog:

- The list has a row for each artist, with the **Text before** that name. Spaces in that text
  are shown as `␣`. All rows together are the text of the tag, and what you change there changes
  the tag. The first artist has nothing before the name, unless the tag starts with other text,
  such as a bracket. Text after the last artist has a row without a name.
- **Add** and **Remove** change the rows, and **Move Up** and **Move Down** exchange names, while
  the texts between them stay. To put another artist first, add a row and move it up. **Join
  with Previous** makes two rows a single name.
- **Never Split** keeps a name whole from now on, in every song. It adds the name to the
  **Multiple Artists** page of the [settings](#settings), which also has the texts to split at.
- **Replace joiners** writes the replacements from that page, such as ` feat. ` for ` ft. `. It
  starts as chosen there, and off for a cell that is already split.
- **Guessed from** says where the names are from: the texts of the settings, or a field in which
  another program has stored them, such as `ARTISTS`. With several guesses, you can choose one.
- If the tag has separate values, such as _Nora Vale; Tom Reed_, each has a row, and you enter
  what belongs between them. The tag then becomes one text.
- For a sort order, a gray column shows the artists to compare. The library only uses a sort
  order that has as many names as the tag it belongs to.
- **Remove Split** keeps the text, but as one artist. If you have changed the text since the last
  save, though, a semicolon followed by a space still separates two artists, as [anywhere in the
  editor](#saving-edits).

**Split Multiple Artists** under **More** splits all selected cells by the best guess for each,
without a dialog. It goes by the settings, and skips cells that are split already or have separate
values.

In a split cell, the texts between the names are in italics and a bit lighter. The library shows
them like any other text. What changes a split cell:

| Action                                                                                                                        | Result                                                 |
| ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Enter, F2 or a double-click                                                                                                   | Opens the dialog                                       |
| Typing                                                                                                                        | Changes nothing, so that no split is lost by accident  |
| **Clear Cells**, **Cut**, **Clear Visible Tags of Selected Files** and a blank **Fill with Value**                            | Clear the text with its split                          |
| **Paste** and **Fill Down** from a split cell                                                                                 | Replace the text with its split                        |
| **Paste** and **Fill Down** of other text or empty cells, and **Fill with Value** and **Tags from File Name** with other text | Skip the cell, and the status line says so             |
| **Find and Replace** and letter case                                                                                          | Change each name and each text between them on its own |

### Lyrics

Turn on **Lyrics** in **Manage Columns**, or choose the preset **Tag Editor Advanced**. Each cell
shows the first line, including its time if it has one. Click the button at the right of the cell,
double-click the cell or press F4, F2 or Enter to open the lyrics window. Its title names the song
or says how many files you are editing.

- **Open File** reads an `.lrc` or `.txt` file and leaves it as it is. It suggests the file with
  the name of the song.
- **Remove Times** takes out times such as `[01:23.45]` and lines at the start such as `[ar:Artist]`
  for players that show them as text.
- **OK** or Ctrl+Enter puts the text into the selected editable **Lyrics** cells. Ctrl+Z in the
  table undoes that change.

You can also paste lyrics into a cell. All lines go into that cell unless you copied several cells
from a spreadsheet or the tag editor.

**Save** writes the text to the [main field for lyrics](./docs/tag-fields.md#fields-of-the-app)
with the default settings. Line breaks, semicolons and times stay in the text. In ID3, an edit
changes the first language in the field and leaves the others. **Info** lists the fields that
change.

Other fields can hold another version, for example one without times. An edit leaves these
versions alone by default. To update one too, set its field to **Read and update** under
[**Tag Mapping**](#where-files-store-a-tag).

While a song plays, [**Now Playing**](#now-playing) follows the lines that have times. It can
also show lyrics from an `.lrc` file beside the song. **Save** only changes the tags in the song.

### Columns and presets

The files, the playlist and the tag editor each have their own columns, which the app remembers.
Right-click a heading for **Manage Columns** and **Reset Columns**, which are in the context menu of
the rows as well. The title of either window
names the table that it changes.

With one library, the **Files** table has one layout. When you add a second library, each
library starts with the columns, order, widths and sorting you see. From then on, each library
and its folders share a layout of their own. **Entire collection** (including **Unavailable
files**), **This device** and the tag rows as a group each have their own layout too. Search
keeps the layout of the view you search.

Each further library starts with the layout in view. Renaming a library keeps its layout.
If you remove all but one library, its layout becomes the one for all of **Files** again.
Presets, custom tags and other settings are shared.

**Manage Columns** lists the columns in order, from left to right. Changes apply at once, and
**Close** keeps them.

- Clear a check box to hide a column. At least one column stays visible.
- Click a row to select it, Shift+click to select a range and Ctrl+click to add or remove one.
- **Move Up**, **Move Down**, Alt+Up and Alt+Down move all selected columns. You can also drag them
  by anything but the check boxes. A line shows where they go, and Escape leaves them where they
  were.
- If a tag is missing from the list, clear **Hidden** on [**Tag Mapping**](#advanced-settings) and
  apply the change first.

A preset is a choice of columns and their order. You can choose any of them for the files, the
playlist and the tag editor, which each start with their own simple one:

- **Files Simple** shows the artist, title, duration, track, disc, album, release year, album artist,
  genre, favorite, rating, folder and file name.
- **Files Advanced** adds the total tracks and discs, the subtitles and versions of the track and the
  album, release type, catalog number, label and BPM. It has the whole release date in place of the
  year, and no duration.
- **Playlist Simple** shows the artist, title, duration, album, release year, genre, favorite and
  rating.
- **Tag Editor Simple** shows the track, disc, artist, title, album artist, album, release date and
  genre.
- **Tag Editor Advanced** adds the total tracks and discs, the subtitles and versions of the track
  and the album, the sort orders, release type, catalog number, label, BPM, gains and lyrics. It has
  the year, month and day of the release in place of the whole date.

The advanced presets show your custom tags too. The simple ones hide those that exist when you
choose the preset.

**Save** keeps your columns as a preset of your own, which you can choose for all three as well. The
list shows your presets below the ones that come with the app. After you change the columns, it
shows **Custom**, or the name of your own preset with **(changed)**. Choose a preset again to undo
the changes, or **Save** to overwrite your own preset or save a copy under another name. The names
of the presets that come with the app are reserved, and so is **Custom**. **Delete** removes a preset
of your own after asking. Neither changes the columns that you see anywhere.

Presets do not change how wide the columns are. A new column is 250 pixels wide. Durations, dates
and the numbers and totals of tracks and discs get the room that their values need.

**Reset Columns** restores the default preset of the table, the widths of all columns or both. Your
own presets stay, and so do your [computed columns](#computed-columns).

### Computed columns

A computed column puts several tags of a file together in one text, for the files and the playlist.
**Full title** comes with the app and is hidden at first: check it at the end of **Manage Columns**.
It shows `{Title} - {Subtitle} ({Version})`, such as `Slow Tide - Reprise (Live)`, and leaves out
what a file does not have. An **ƒ** marks these columns there and in their headings. Point at a
heading to see what is in the column.

**New Column** in **Manage Columns** makes one of your own, which is shown after the others. Its
parts are the same as in [your own templates](#your-own-templates) for file names, except for
`Lossless` or `Lossy`, so a part can have text around it, another tag in its place or a condition.
The window shows what up to 100 files of the list would have, mostly from the selected one on.
**Edit** changes the selected column, also **Full title**, and **Delete** removes it. All of this
counts for the files and the playlist at once, but each of them has its own choice of which columns
it shows, and where. A new column starts hidden in the other one.

You can sort by a computed column, and presets can have it. It has no values to edit, so the tag
editor does not have it, and a preset that you save there keeps those that it had. A search looks at
the tags that are chosen under **Settings → Search**, not at computed columns.

A tag that you hide on [**Tag Mapping**](#advanced-settings) keeps its place in a computed column.
If you delete a custom tag, its part is shown as **Removed tag** and counts as missing.

Computed columns are kept in `$XDG_CONFIG_HOME/media-organizer/computed-columns.ini`
(`~/.config/media-organizer/computed-columns.ini` by default).

### Pictures

Check **Pictures** in [**Manage Columns**](#columns-and-presets) to see which files have a picture
in them. The column shows the description of the first picture, or its type, such as **Cover
(front)**, or **Image** if neither is known. A number in parentheses tells how many more there are.
A file without a picture has a blank cell, even if the player shows a cover from its folder.

Click the icon or the link to open the picture in your usual image viewer. With the column shown,
you can also press Ctrl+I or choose **Open Picture** from the context menu. Click beside the link to
select the row or cell as usual. The viewer gets a private copy that the app removes when it closes.
Saving in the viewer leaves the song alone.

In Matroska and WebM files, the column shows the first attached picture. The next refresh reads
these files again to get the picture names. For other files already in the library, use **Force
refresh** if names are missing. Opening a picture reads it from the file even before that refresh.

In the tag editor, **Edit Pictures** adds, replaces and removes the pictures of the selected files.
It is under **More**, even while the column is hidden. In the column, press Enter, F2 or F4,
double-click a cell or use its context menu. The [tag wizard](#the-tag-wizard) shows the first
picture of each file, with buttons to edit those of one file or of all. The list has each different
picture once, with its type, format and size, and says how many of the files have it.

- **Add** gives all of these files a JPEG or PNG picture of up to 12 MB. It starts as the front
  cover and takes the place of the front covers that the files have. To keep those beside it, turn
  off **Replace the front covers that the files have**.
- You can also **drop** picture files from your file manager on the list. They are stored as they
  are, the same as with **Add**. If you drop several, the first one is the front cover, and the
  others start with the type **Other**.
- **Paste** or Ctrl+V adds picture files that you have copied in your file manager, or a picture
  that you have copied in a web browser or an image editor. Most programs copy a picture as PNG,
  which can be much larger than the JPEG file it came from. To keep that file as it is, save it and
  drop it on the list. Links to a picture are not downloaded.
- **Replace** puts another picture in the place of the selected one. It keeps the type and the
  description.
- **Remove** or Delete takes the selected pictures out of all of these files.
- **Type** and **Description** below the list are about the selected picture.
- **Open** shows the picture in your image viewer, and **Save As** writes it to a file of its own.

**Apply** changes the cells, and one **Undo** takes that back. The files get their pictures when you
save, and [**Info**](#the-tag-editor) lists them before that. Pictures that you have not edited keep
every byte, and a file that has a new picture already does not get it twice.

If you change a tag of an MP3 file in the **Properties** window of Windows, it can [damage the
pictures](#editing-mp3-tags-in-windows-explorer) in that file, so that most programs do not show
them. Nothing of the picture is lost, and this app shows it as before. **Edit Pictures** and the tag
wizard say **Damaged by Windows** beside such a picture. In **Edit Pictures**, **Repair All**
repairs those in all selected files, together with their descriptions. The next save writes them. To
look for such pictures, select many files, such as all with Ctrl+A, and open **Edit Pictures**.

To remove all pictures from many files, select the files, open **Edit Pictures**, press Ctrl+A and
choose **Remove**. If you never want pictures in your files, choose **Remove** for **Pictures**
under [**Tag Mapping**](#where-files-store-a-tag), and each save takes them out. **Clear Cells** and
**Clear Visible Tags of Selected Files** do not touch pictures.

Which pictures a file can have depends on its format:

- MP3, AAC, TTA, WAV, AIFF, DSF and DFF files have pictures in their ID3v2 tag, FLAC, Ogg, Opus and
  Speex files in their comments, and WavPack, Monkey's Audio, Musepack and TAK files in their APE
  tag. M4A, MP4 and Windows Media files can have them too.
- In [Matroska files](./docs/tag-fields.md#matroska-files), pictures are attached files. The name
  gives the type. A new front cover goes first, as `cover.jpg` or `cover.png`. Small and landscape
  covers such as `small_cover.jpg` and `cover_land.jpg` stay. They show under **Other** with their
  file names. **Replace** keeps the name apart from the ending. Changing **Type** gives the picture
  a new name. Removing a picture also removes tags that refer only to that picture.
- In WebM files you can open pictures, save copies and remove them. The [WebM
  guidelines](https://www.webmproject.org/docs/container/#attachment) do not support attachments, so
  adding or changing pictures skips these files, even in a selection with others. Their pictures
  have separate rows marked **WebM · Remove only**.
- In M4A and MP4 files, a picture has no type and no description. Programs show the first one as the
  cover, so that is the one that a new front cover replaces.
- An APE tag can only have one picture of each type. It stores the description as the name of an
  image file, such as **Tray.jpg**.
- In an ID3v2 tag, each picture needs a description of its own. If two have the same, the new one
  gets another, such as **Cover (front) (2)**.
- An MP3, AAC or TTA file can have pictures in an ID3v2 and an APE tag. A change goes to both, if
  both have that picture. A new front cover goes to the ID3v2 tag, and also replaces one in the APE
  tag. **Metadata in Files** on the [advanced settings](#advanced-settings) can change which tags a
  save writes, and [move the pictures](#pictures-in-two-tags) from one to the other.
- [Subtracks](#recordings-with-subtracks) have the pictures of their recording. Select the row of
  the recording to edit them.

The window says how many files are left out or keep what they have, and why. If another program
changes the pictures of a file before you save, that file stays as it is. Open the window again to
edit what the file has now.

#### Pictures in two tags

To have all pictures in one tag, choose **Read and remove** for the other one under [**Metadata in
Files**](#the-metadata-of-a-file). A save then moves its pictures to the one that is on **Read and
write**: from the APE tag of an MP3, AAC or TTA file to the ID3v2 tag or the other way round, and
from an ID3v2 tag that does not belong in its file to the tag that does, such as the comments of a
FLAC file. The pictures keep their bytes, type and description, except that an APE tag adds an
ending such as `.jpg` to the description. One that the other tag has already is not added again.

[**Info**](#the-tag-editor) lists the pictures that move, also in files without an edit. You can
change or remove them in **Edit Pictures** first, and a new front cover takes the place of an old
one in either tag.

A picture stays where it is, together with the rest of its tag, if:

- The other tag has another picture of this type, such as a front cover of its own.
- The other tag cannot hold it. An APE tag has one picture of each type, and an ID3v2 tag or a FLAC
  file has one of each of the two types for icons.
- No other metadata that can have pictures is on **Read and write**, or its fields for **Pictures**
  are on **Remove** or **Ignore** under [**Tag Mapping**](#where-files-store-a-tag).
- It has more than 12 MB, is only a link, or is in a format that the app does not know, or the app
  cannot read it.

FLAC, MP4 and many other files have only one kind of metadata for pictures. If that is on **Read and
remove**, a file keeps it as long as it has a picture in there. Choose **Remove** to take it out
anyway.

**Save leaves values** in the [issues of the tag editor](#saving-edits) names these pictures, each
with the reason. Until they are gone, an edit goes into the fields that both tags have, so that no
program shows the old values. An ID3v2 tag that does not belong in its file is the exception, as a
save can only remove all of it.

To finish such a file, open **Edit Pictures** and remove one of two front covers, or give it
another type. To let the pictures go instead, choose **Remove** for their fields in that tag under
**Tag Mapping**, or for all of the tag under **Metadata in Files**.

### More tags and custom tags

In **Manage Columns**, check a tag to show its column. Beyond the usual ones there are tags
for

- the people: **Original artist**, **Original lyricist**, **Conductor**, **Performer**,
  **Ensemble**, **Lyricist**, **Writer**, **Arranger**, **Remixer**, **DJ mixer**, **Mixer**,
  **Engineer** and **Producer**;
- the release: **Original album**, **Original date**, **Label**, **Label code**, **Catalog
  number**, **Barcode**, **Medium**, **Release type**, **Release status**, **Release country**,
  **Compilation**, **Album subtitle**, **Album version** and **Release series**;
- the track: **Recording date**, **Recording location**, **ISRC**, **BPM**, **Key**,
  **Mood**, **Language**, **Grouping**, **Subtitle**, **Version**, **Disc subtitle**,
  **Description** and **Keywords**;
- classical music: **Work**, **Movement**, **Movement number** and **Total movements**;
- rights and contacts: **Copyright**, **Recording copyright**, **License**, **Artist website**
  and **Contact**;
- links to the **Recording website**, **Source website**, **Label website**, **Radio station
  website**, **Purchase information** and **Payment website**;
- the file: **Encoded by**, **Encoder**, **Original file name**, **File owner** and **Radio
  station**.

There are also columns for [favorites and ratings](#favorites-and-ratings), and for [gain and peak
values, identifiers, lyrics and
more](./docs/tag-fields.md#fields-for-pictures-identifiers-ratings-and-lyrics). The
groups **Links & series**, **MP3Gain**, **iTunes playback**, **CD identifiers**, **iTunes Store IDs**
and **AcoustID** start hidden on **Tag Mapping**. When you update,
tags you already show as columns or search stay available. The app gathers each group at its
first tag and keeps the order within it.

Most text and numbers in these additional tags start as **Read only**. To store edits in your
files, choose the fields to write under **Tag Mapping**. **Favorite**, **Rating**,
[**Lyrics**](#lyrics) and the tags in **MusicBrainz** and **Links & series** already have fields for
edits.

**Release series** groups releases that belong together, even across labels. **Purchase
information** lists offers for a recording. **Payment website** is where you pay. In ID3, **Purchase
information** and **Artist website** can each have several addresses. Show the tags on **Tag
Mapping** to use them in **Rename Files** and the tag wizard. In **Advanced** the links are on
**Links & File** and the series is on **Release**. In **Default** the ones with a value appear on
**Not in This Template**.

The gains and peaks of **ReplayGain** are stored without a change of the settings, as the app [can
calculate them](#calculate-replaygain). **Track gain** and **Album gain** also show the R128 values
of Opus files in dB, and a save changes those where a file has them. To add them to more Opus files,
choose **Read and write** for `R128_TRACK_GAIN` and `R128_ALBUM_GAIN` in the lists of those tags.

[Where files store each tag](./docs/tag-fields.md) lists the field of every tag in each format.
Most are those that [MusicBrainz
Picard](https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html) uses, so
other programs read and write the same values. When a file has no value there, the column shows
the one that another program stored in another field that the page lists, such as `TOTALTRACKS` for
**Total tracks**. A save stores the value of the tag in its own field, and in most of the others that
the file has, so that they do not contradict it. The choice of fields is opinionated: it follows what
most programs and files do, so that the app works with them as it is. If your files differ, [choose
other fields](#where-files-store-a-tag) and what happens to each.

**License** also shows the link that MusicBrainz Picard stores in ID3. Editing other tags keeps a
license name and its link together. Entering words in **License** removes the old link.

**Release type** says what kind of release it is. A live EP, for example, has `ep` as its main type
and `live` as a further type. **Release status** says how official it is, such as `official` or
`bootleg`. **Medium** says what it came out on, such as `CD` or `Digital Media`.

In any of these three columns, click the button at the right of a cell, or press F4. To set a
whole album at once, select the cells first. The list then says how many cells a choice changes, and
a dash means that only some of them have the value.

- Use the arrow keys to move and Space or Enter to choose. Each choice takes effect at once and
  Ctrl+Z undoes it in one step after you close the list.
- Choose one main type or **None** and check as many further types as you like. Checking a mixed
  type adds it where missing. Uncheck it to remove it from all selected cells. Press Escape to close
  the list. Choosing a status or medium closes it for you.
- You can still type in the cell. The list also offers words from open files and the library, most
  used first.

The app reads [Helium release numbers](./docs/tag-fields.md#release-numbers) as words in the
appropriate tag. A save writes the words to its normal fields. **Compilation** takes `1` to group
tracks by different artists together in players, or `0` otherwise. A best-of album by one artist can
have `compilation` as a type and `0` for **Compilation**. What a file cannot store, [only the
library keeps](#values-that-only-the-library-has).

A custom tag is a column of your own for a value the list above lacks, such as an
occasion. Choose **Add Custom Tag** on the **Tag Mapping** page of the [advanced
settings](#advanced-settings), and give it a name. The dialog fills in a field for each kind
of file. Change it to match what another program writes, as [below](#where-files-store-a-tag),
or remove it to leave the tag out of those files. A tag without any field is one for you
alone, as [only the library keeps](#values-that-only-the-library-has) its values. These are
the fields for a new tag:

| Kind of file                         | Field                              | For the name `Occasion`          |
| ------------------------------------ | ---------------------------------- | -------------------------------- |
| ID3 in MP3, AAC, TTA, WAV, AIFF, DSD | `TXXX:` and a frame description    | `TXXX:Occasion`                  |
| Vorbis comment in FLAC, Ogg, Opus    | A field name, stored in upper case | `OCCASION`                       |
| APE in WavPack, Musepack and more    | An item key                        | `Occasion`                       |
| MP4 in M4A                           | `----:`, a namespace and a name    | `----:com.apple.iTunes:Occasion` |
| Windows Media in WMA, WMV and ASF    | An attribute name                  | `Occasion`                       |
| RIFF INFO in WAV                     | Four letters or digits             | Empty at first                   |

An ID3 field can also be the ID of a frame that holds plain text, a date or a web address, such as
`TRSO` for the owner of a radio station, or `TIPL:` and the role of people in the list of
credits, such as `TIPL:executive producer`. Such a tag is also a role in the [credits](#credits).
`TMCL` is the list of [musicians with their instruments](./docs/tag-fields.md#musicians-in-id3).

**Comment** shows the first ID3 comment without a description. To edit another one, make a
custom tag. In **Edit Tag**, find its field under **Other fields of the sample file**, such
as `COMM:Review`, and choose **Add**. Each description has its own field. An edit changes only
the first language in it, even when two languages have the same text. If you clear it, only the
library can keep the cell blank when another language takes its place. Set that field to
**Remove** on **Tag Mapping** to remove all its languages.

If a new standard tag uses a field that you already gave to a custom tag, the custom tag keeps
that field, its placeholder and any values that only the library has. For example, if your tag
uses `WPUB`, it still edits the label link in ID3. **Label website** can use its other fields.
If both tags have the same name, the standard tag gets a number in its placeholder.

A custom tag can also have a field without text, such as a `GEOB` frame in ID3v2. It comes
into the list as **Ignore**, which keeps it in your files when a save [removes all unmapped
fields](#the-metadata-of-a-file). Choose **Remove** to take it out.

A custom tag has its own row outside the groups. Unless you check **Hidden**, its column
appears after the others in the library, the playlist and the editor once you **Apply**.
**Manage Columns** can hide and move it, and a simple [preset](#columns-and-presets) hides it. A
custom tag accepts several values where the
standard text tags of that file do.

Select a custom tag on the same page to use **Edit Tag**, which can also rename it, or
**Remove Custom Tag**. Renaming a tag keeps its column's place, width and visibility, and
whether searches look at it. Removing a tag removes its column, and does not change a file: the
values stay in the files. A field that belongs to a standard tag again follows that tag's
choices. Other fields go when a save [removes all unmapped fields](#the-metadata-of-a-file).
Values that only the library has are lost. The app asks before that, and says for how many files.
Custom tags are kept with the library index and apply to every library folder.

### Release date and recording date

Most files have a plain date that does not say which date it is, such as `DATE` in a FLAC file or
`TDRC` in an MP3 file. The app takes it as the release date. That is an opinionated choice, and the
most common use: most programs write the release date there and show it as the year of the album.
**Release date** covers it together with the [fields named after the
release](./docs/tag-fields.md#release-date), such as `RELEASEDATE`.

A save stores the release date that you see in all of these that the file has, also without an edit.
If the plain date and a field for the release differ, the one for the release replaces the other.
**Info** in the tag editor [lists that before you save](#saving-edits).

**Recording date** has a field of its own, `RECORDINGDATE`, which few other programs read. If the
plain dates in your files are those of the recording, give them to that tag:

1. In **Settings**, open **Tag Mapping**, select **Release date** and choose **Edit Tag**. Set the
   plain date of each kind of metadata that you use to **Ignore**: `TDRC`, `DATE`, `©day`, `ICRD`,
   and `Year` in APE and ID3v1 tags. Then set the fields for the release that you want in your
   files, such as `TDRL` and `RELEASEDATE`, to **Read and write**. At first a save only updates
   those that a file has.
2. Choose **Edit Tag** for **Recording date** too, and add the fields that you have set to
   **Ignore**, as **Read and write**. If a file has different dates in two fields, the one higher in
   the list counts, and a save stores it in both. So move the plain dates above `RECORDINGDATE` if
   they are to come first.

To keep the plain date apart from both, make a [custom tag](#more-tags-and-custom-tags) with these
fields instead. To leave a field as it is, set it to **Read only**, or to **Ignore** if it is not to
count either.

### Where files store a tag

Programs do not agree on where a tag belongs. The app knows [many of their
fields](./docs/tag-fields.md), but not all, and you may want your edits in another one.
**Edit Tag** chooses which fields a tag is read from and written to, for the standard tags and
for custom ones. Select the tag on the **Tag Mapping** page of the [advanced
settings](#advanced-settings) first. The standard tags come with [default
fields](./docs/tag-fields.md), and the app decides what to do with each until you do.

The fields cover all kinds of metadata, such as ID3v2, APEv2 and Vorbis comments.
The first field with a value supplies the whole value. **Artist** and **Album artist** have
three lists, each with its own order of fields. **Text** holds the whole credit, **Names**
the artists alone and **Split** the names and the text between them. **Artist sort** and
**Album artist sort** have **Text** and **Split** only.

**What the app does** starts as **Default** for each field that comes with the app. The column
**Default** says which of these choices that is, also after you have picked another one. While a
field is on **Default**, it follows the app if a later version changes it.

| Choice          | Its value counts | What a save does with the field                             |
| --------------- | ---------------- | ----------------------------------------------------------- |
| Read and write  | Yes              | Stores the value of the tag, and adds a missing field       |
| Read and update | Yes              | Stores the value of the tag, but only if the field is there |
| Read only       | Yes              | Leaves it as it is                                          |
| Read and remove | Yes              | Moves the value to another field or the library             |
| Remove          | No               | Takes it out                                                |
| Ignore          | No               | Leaves it as it is                                          |

The fields of [**Pictures**](#pictures) have three of these choices. With **Read and write**, their
default, a save stores the pictures that you edit there and leaves all others as they are.
**Remove** takes every picture out, and **Ignore** lets no edit change them.

Choose **Read and remove** to move a tag out of a field that only some programs know, and
**Remove** for a field that you do not want in your files at all. What the **Metadata in Files**
page has for [a whole kind of metadata](#the-metadata-of-a-file) comes first: a field in an APE
tag that is only read is not written, whatever it says here.

To change several tags at once in **Tag Mapping**, Shift-click to select a range, Ctrl-click to add
or drop tags, or press Ctrl+A to select all. Selecting a group includes every tag in it, even when
closed. **Set All Fields** covers all lists of the selected tags. It offers **Default**, **Read
only**, **Read and remove**, **Remove** and **Ignore**. The menu says why a choice is disabled, such
as **Default** for a custom tag, which has none. To write or update values, use **Edit Tag** to
choose individual fields for each tag. **Apply** keeps the settings.

**Private frames**, **Unique file identifiers** and **CD identifier** have no column, so **Hidden**
stays checked. You can still use **Edit Tag**. [**Pictures**](#pictures), **Relative volume** and
**iTunes album ID** can have columns.

For ID3v2 frames with an owner, **Other fields of the sample file** lists each owner separately.
For example, add `PRIV:PeakValue` to a custom tag to see the peak in its column. **Read only**
leaves the frame in the file. **Read and remove** can move the value into a text field of the
same tag. If the frame has no readable value, that choice leaves it in the file.
The **MusicBrainz recording ID** has an owner field you can write, too. In ID3 it goes in
`UFID:http://musicbrainz.org`. Other owners keep their own identifiers.

`PRIV (any other)` in **Private frames** covers the owners that no tag lists. It stays last.
Taking a field that you added out of its tag puts that owner back under **any other**. The same rule
applies to `UFID`, `POPM` and `RVA2`. A colon with nothing after it, as in `POPM:`, means **no
owner**. For the remaining owners, raw data and tags without a column, choose **Ignore** to keep
the frames or **Remove** to delete them. Removing a whole kind of metadata takes out everything
in it.

The dialog shows what a sample file has in the fields: a selected file, or else one from the
library that has the tag. **Choose File** shows another one. **File format** limits the
lists to fields that files of one format have. The library skips the picture data when it scans
files. **Edit Tag** reads it for the sample file to show the type, format and size of each
picture. If that fails, the dialog still shows the other fields.

To see what your files have in one field, such as `TXXX:LABEL`, right-click it in the list or press
the Menu key or Shift+F10 and choose **Find Sample with This Field**. The dialog then shows the next
file of the library with something in that field, and which one it is, such as "3 of 128". Use the
command again for the next file. After the last comes the first. **File format** limits the search
too. If no file has the field, the dialog says so and keeps the sample.

- **In the sample file** has the values of the fields. Of each list, the first value from the top
  counts. One that does not count is gray, and its tooltip says why. Fields set to **Read only**
  come last.
- Select a field to choose its list beside **New field**, or choose the list there. Pick
  the kind of metadata, type a field and press Enter.
- **Other fields of the sample file** lists the rest of its text. **Tag** names the tag that
  uses a field. For a field without a tag, **Add** puts it in the chosen list.
- **Move Up** and **Move Down**, Alt+Up and Alt+Down, or dragging a field change its order
  within the list.
- **Remove** or Delete takes a field that you added out of the list, which leaves it alone in your
  files unless a save [removes all unmapped fields](#the-metadata-of-a-file). A field that comes
  with the app stays in the list. Choose **Ignore** for it to leave it alone, or **Remove** to take
  it out of your files.
- **Reset All** puts all fields of the tag on **Default** and back in their usual places, in every
  list, and takes out those that you added. **Cancel** still leaves everything as it was.

If a later version of the app has more fields for a tag, they come in as **Default**. If you have
changed anything about the tag, they come in as **Ignore** instead, so that the app does nothing in
your files that you have not chosen. Pick **Default** for those that you want. While **Remove all
unmapped fields** is on, they come in as **Remove**, as a save removed them before too.

A save stores the value of every tag in all its fields to read and write, and in those to read
and update that the file has, also where they had other values. If you clear a tag whose value
is in a field that is only read, the file keeps that value there, and [only the library
knows](#values-that-only-the-library-has) that the tag is empty.

You cannot remove a standard tag, but you can set all its fields to **Ignore** or **Remove**. The
app no longer looks at them, and only the library keeps the tag's values. With **Ignore**, files
keep what they have there. With **Remove**, the next save takes it out.

In FLAC, Ogg FLAC, Ogg Vorbis, Opus and Speex files, the field of a track or disc number can hold
the total too, as in `3/12`. A save puts each in its own field.

**Save** in this dialog refuses a name another tag has, a field that its kind of metadata cannot
store, and one that already stores another tag. It says what to correct and puts the focus
there. To give a field to another tag, choose **Ignore** for it in its own tag first, or take it out
there if you added it. This includes the other fields that the standard tags read, such as
`PUBLISHER` for the label. The field is then only in the list of the tag that uses it, until you
take it out there. In ID3, APE and MP4, a track or disc number and its total are always stored
together in the same field.

With **Apply**, the chosen fields count wherever the tag is shown: in the columns, the
**Navigation** panel, searches, the playlist, the player and the editor. The library takes the
values from its index without reading the files again. The files themselves change when you next
save them.

### The parts of a date

**Manage Columns** can show the columns **Release year**, **Release month** and **Release day**,
which show and edit the parts of **Release date**. Changing the month of `2004-06-05` to `9` makes
the date `2004-09-05`. The other dates have such columns too: **Original year** and **Recording
year**, each with its month and day. The library and the playlist start with **Release year**, and
the others start hidden. The cells of one date show the same unsaved value, so undo and **Save**
treat them as one.

- A date is a year, a year and month, or a whole date: `2004`, `2004-06` or `2004-06-05`.
  A time can follow a whole date. Other text that a file already has, such as `May 2004`, is
  shown until you change it, and the parts of such a date are read-only.
- Some programs write `2017/10/18`, `2017.10.18` or `20171018`. The app shows and takes such a date
  as `2017-10-18`, and a save writes it like that, also without an edit of the date. **Info** lists
  the change. The year has to come first: `10/11/2017` stays as it is, as it does not say which
  number is the month.
- A part can be missing while a later one is known, such as when you know the month of a song
  but not its year. Enter the parts in any order. The column of the whole date shows what is known
  from the year on: nothing without the year, and only the year without the month.
- Files cannot store a part without those before it, so [only the library keeps
  it](#values-that-only-the-library-has), and the file gets the rest. Once you fill in what is
  missing, the file gets the whole date. You can do that in the column of the whole date too. If you
  enter `2004` for a song with the month `05`, the date becomes `2004-05`.
- A time after the date stays, with a `T` before it: `2004-06-05 07:00` becomes `2004-06-05T07:00`.
  You can remove the day before it only together with it, in the whole date.
- With the whole date among the selected columns, a command such as **Find and Replace**
  changes that, and a part only if the date does not show it. If you paste parts beside the
  date, they go into the pasted one.
- If a month does not have the day, as in February 31, the cells are marked, and **Save** waits
  until you correct one of them.
- ID3v2.3 stores a year or a full date, but not a year with a month. If you have [chosen that
  version](#the-metadata-of-a-file), the file gets the year, and the library keeps the month.

### Reading tags from file names

Choose **Tags from File Name** under **More**. If a single cell is selected, it takes all files in
the editor. If more is selected, it takes only those files. Click a row number to select just one.
The pattern is the name of a file without its extension, with a placeholder for each tag. For
example, `%track% - %artist% - %title%` reads `01 - A - B - C.flac` as track `1`, artist `A` and
title `B - C`.

- **Common Patterns** has a few to choose from. The window starts with the pattern that you applied
  last, at first with `%track% - %title%`.
- **Insert Tag** lists the placeholders of all tags, also of [custom
  tags](#more-tags-and-custom-tags). A placeholder is the name of the tag, in which case and
  spaces do not matter, as in `%albumartist%`. Only the total tracks and total discs are
  `%tracktotal%` and `%disctotal%`, and the release date is also `%date%`. If a custom tag would have the placeholder of another
  tag, a number follows, as in `%albumartist2%`. A custom tag that predates a new built-in
  tag keeps its placeholder and the built-in tag gets the number. `%%` is a percent sign.
- The pattern has to match the whole name. Each placeholder takes the shortest text that
  lets the rest match, and at least one character. Use each tag once. Other text in the
  pattern is case sensitive.
- Track and disc numbers and totals lose leading zeros when all digits.

The options start as you have chosen in [**Settings**](#settings), and with parent folders if the
last pattern had some. A change here is for this run only:

- **Apply cleanup rules** tidies a name up before the pattern reads it, so write the pattern
  for the clean name. At first the only rule replaces `_` with a space. Then the example
  above also reads `01_-_A_-_B_-_C.flac`. The files keep their names.
- **Include parent folders** lets the pattern start with folders, with a slash after each, as
  in `%artist%/%album%/%track% - %title%`. The last folder in the pattern is the one that the
  file is in. The cleanup applies to the names of these folders too.
- **Overwrite existing values** replaces values. Otherwise only empty cells get one. A cell
  that you have cleared but not saved stays empty, and so does a date of which you know the
  month or day without the year.

The preview has a row for each file, with its name before and after the cleanup, and for each tag
the value that was read and what happens to it: `Old → New` replaces a value, and a value in gray
changes nothing. Files whose names do not match are skipped, and keep all their tags. The line below
it counts the cells that would change in all these files.

**Apply** changes the cells in the grid, which Ctrl+Z undoes in one step. Only **Save**
writes to files. The **Tag editor issues** window has the reason for each skipped file until
you edit that row, undo or redo a change to it, or run another conversion.

### Looking up tags

Open the files of one album and choose **More** → **Look Up Tags**. If a single cell is selected,
it takes all files in the editor. If more is selected, it takes only those files. Click a row number
to select just one. In the tag wizard it always takes all files. If a recording and songs in it are
among them, only those songs take part, each with its own length.

1. **Search** looks for a release in [MusicBrainz](https://musicbrainz.org/), a database maintained
   by volunteers. Check the album and artist first. If the album ends with a part in brackets, such
   as an edition, it is also searched for without that. You can also search by barcode or catalog
   number. A MusicBrainz release ID or a link to the release or one of its discs goes straight to
   that edition. For a complete CD in track order, try **Search by Track Lengths** instead.
2. Compare the dates, countries, labels and track counts. **Open Website** takes you to the selected
   release. Choose **Next** to see its tracks.
3. Check the track beside each file. The app goes by the MusicBrainz IDs, titles, numbers and
   lengths that the files have. If that is not enough for all of them, it takes the tracks in file
   order, as long as there are as many files as tracks, all lengths are known and differ by ten
   seconds or less, and no tag of a file points to another track, such as its disc number or title. A
   warning marks a larger difference. Open the track list and type any part of a title to find it.
   Choose another track to exchange two matches, or **(none)** to leave a file out. **Match in File
   Order** starts over with the tracks of the release or one disc in order.
4. Select a file to compare its tags. The check boxes apply to **all matched files**. The app
   remembers which tags you take. **Overwrite existing values** starts with the setting for [tags
   from file names](#reading-tags-from-file-names). With it off, a cell only gets a value if it is
   empty and you have not just cleared it. Missing answers never clear a tag.
5. **Apply** makes edits. Check **Info** to see what a save would write. **Undo** takes back the
   whole lookup in one step. Only **Save** writes to files.

Check **Front cover** to take the picture of the chosen release. The app asks the [Cover Art
Archive](https://coverartarchive.org/) for the 1,200-pixel version and shows its actual dimensions
and file size. The box starts unchecked. With **Overwrite existing values** off, files with a front
cover or a pending picture edit keep it. With it on, the picture replaces front covers as in [**Edit
Pictures**](#pictures). Subtracks use the cover of their recording. Select the recording itself to
give it a cover.

You can **Apply** the tags while the picture is loading or if there is no cover. A picture that
arrives later changes nothing.

Take **MusicBrainz release ID** and **MusicBrainz release track ID** to find the same edition and
match its tracks next time, even if you change the titles. The release ID fills in the search box.
The track ID tells two appearances of the same recording apart. The **MusicBrainz recording ID**
can also match it on another release where it appears just once.

The tags follow [**Tag Mapping**](#where-files-store-a-tag). Hidden tags stay out of the list. A
value marked **library only** has no place in the file. The artist names are as credited. To divide
a credit such as _Ada Fern feat. Tom Reed_ into two names, also check **Artist split**. Existing
splits stay unless you choose to replace them. See [the tag
details](docs/tag-fields.md#release-numbers).

Opening the window sends nothing. A search sends the terms you enter or the lengths in file order,
then the ID of the release you choose. For the cover the app sends that ID to the Cover Art Archive,
which can redirect it to the Internet Archive. Each request includes the name and version of the app
and the address of this repository. No files or file names go with it. MusicBrainz needs no account
or key. If it is busy, the app tries again for up to 30 seconds. **Stop** ends the wait. The window
keeps the MusicBrainz answers and the most recent cover until you close it.

### Renaming files

**Rename Files** (F2), above the files, names the selected files after their tags. It can also move
or copy them into folders that are named after tags. It works in the library and for the files of a
folder under **This device**.

The window shows the new names as a tree of folders and files, and nothing happens before you choose
**Rename**, **Move** or **Copy** at the bottom. Point at a file to see where it is now. What
**Template** says decides about the names:

| Template         | What it does                                       | Example                                                        |
| ---------------- | -------------------------------------------------- | -------------------------------------------------------------- |
| **Loose Tracks** | Only renames the files                             | `Ada Fern - Slow Tide.flac`                                    |
| **Albums**       | Moves and renames them inside their library folder | `Ada Fern/Paper Lanterns (2019)/02. Ada Fern - Slow Tide.flac` |

**Albums** writes the disc in front of the track if there is more than one, and `Unknown Artist` for
a missing album artist. The window starts with the template that you used last.

#### What is in the way

- A **red** file has an error, and then no file can be renamed: it gets no name, for example because
  the tags for it are missing, another file has the name or would get it, or the file or its folder
  cannot be changed. Names that only differ in capitals count as the same, as they do on Windows and
  macOS. Files can take each other's names. Once there are no errors, the button at the bottom says
  how many files it renames.
- A **yellow** file can be renamed, but something stays behind, such as a cover, or a CUE sheet or
  playlist keeps an old name in it.

Folders have the color of what is in them. Select a file with a color, or point at it, to see what
is wrong with it. The first red file is selected at the start. The numbers at the bottom lead from
one such file to the next.

#### Your own templates

**New** starts a template with only a file name. **Edit** changes the chosen one, or a copy of it
if it came with the app. **What it does** is whether files are only renamed, moved or copied, and
where the folders of the template go: into the library folder that each file is in, or always into
the same folder.

**Folders and file** has each folder and the file name in a row of its own. **Add Folder** adds a
folder right above the file. Drag a folder by its handle, or press Alt+Up or Alt+Down, to change the
order. A folder that is still empty when you save is left out.

Below the list are the parts of the selected row, which are tags and texts. **Add Tag** and **Add
Text** add one at the end. Double-click a part to open its window again, or select it and use the
buttons. A tag has these options:

- **Text before** and **Text after** are only written if the file has the tag. In
  `{Artist} - {Title}`, the hyphen belongs to the artist, so a file without one is named by its
  title alone.
- **Case** writes a text in sentence case, title case, uppercase or lowercase. **Digits** fills up a
  number with zeros. **Max length** cuts off a long value.
- **Between parts** and **Unknown digits** are for dates. A day whose month is unknown is written as
  in `2019.xx.12`. Parts without a known one after them are left out, as in `2019`.
- **If it is missing** leaves the tag out, or writes a text or another tag in its place.
- **Use this part** can depend on a tag, for example to write the disc only if **Total discs** is
  more than 1, or the artist only if it is not the album artist. **Add Condition** makes it depend
  on several: with **and** between them, a file needs all of them, and with **or** one of them is
  enough. The choice counts for all conditions of the part.

A folder in which nothing is written is skipped for that file. A slash in a tag or a text is
replaced, and never starts a new folder. Besides tags, a name can have the name of the file, its
format, its bitrate, sample rate, channels and resolution, and `Lossless` or `Lossy`.

**Correct file extensions** gives a file the usual extension for what it is, such as `.flac` for a
FLAC file that is named `.mp3`. An audiobook keeps `.m4b`. It is off until you choose it.

Templates are kept in `$XDG_CONFIG_HOME/media-organizer/rename.ini`
(`~/.config/media-organizer/rename.ini` by default).

#### Sharing a template

In **Rename Files** or [the tag wizard](#the-tag-wizard), open the arrow beside **Edit** and choose
**Export Template**. This saves the chosen template in one JSON file, such as `Albums.json`. If you
chose a destination folder in **Rename Files**, its path is in the file too.

On the other computer, open the same window and choose **Import Template** under that arrow. The
template becomes one of your own and is selected at once. If you already have **Albums**, the copy
is called **Albums 2**, and so on. Check the destination in **Edit** before moving or copying files.

The app matches custom tags by name. It lists any that are missing and leaves out the wizard entries
or parts of names that use them, even in conditions. If no tags or no file name would be left, the
import stops. To get the whole template, add the missing [custom tags](#more-tags-and-custom-tags)
and import it again. Your settings and **Tag Mapping** stay as they are.

#### Other files

- A file named like an audio or video file gets its new name and goes with it, such as
  `02 Slow Tide.lrc` or `02 Slow Tide.en.lrc` with `02 Slow Tide.flac`.
- The other files of a folder, such as covers and logs, go along once all audio and video files of
  the folder go to the same new folder. That includes its folders without any, such as `Scans`. If
  an album has a folder for each disc, the files beside those go along too. Turn **Take the other
  files of a folder along** off in a template to leave them.
- A CUE sheet gets the new names of the files that it names, also if it stays where it is.
- A playlist (`.m3u` or `.m3u8`) beside the songs gets their new names too. **Copy** changes only
  the copy of the playlist. **Undo Last Rename** puts the old names back.
- A folder that is empty afterwards is removed. Library folders stay, and so do their folders for
  [new files](#new-files-and-the-folder-incoming), the folder in view and folders such as **Music**
  and **Downloads**.

#### Playlists beside songs

The app looks for playlists up to 1 MiB in the folders of the selected files. If you select songs
from two or more disc folders of the same album, it also looks in their common album folder. This
works even with **Take the other files of a folder along** off.

Only entries that name a file being renamed change. A full path stays a full path. A relative path
starts from the folder where the playlist will be, even if the playlist stays and the songs move. A
path to another drive on Windows needs the drive letter. The app also updates local `file://`
addresses. The order, comments, line endings and links to the Internet stay as they are.

A `.m3u8` file needs to be UTF-8. For `.m3u`, the app reads UTF-16 with a byte order mark, then
tries UTF-8 and otherwise uses Windows-1252. It keeps the encoding. If a new name has a character
that the playlist cannot store, the entry keeps its old name. The playlist is yellow in the preview,
as is a `.m3u8` file that the app cannot read as UTF-8. If the app guesses Windows-1252 and cannot
find a name with non-ASCII characters in the playlist's own folder, it warns that the encoding may
be wrong. It only checks names without a folder for this warning.

#### Discs in folders

A DVD or Blu-ray disc that is a folder is renamed like one file without an extension. The folder
that has `VIDEO_TS` or `BDMV` in it gets the name that the template makes, and goes into the folders
of the template. So does a folder that directly has the files of a DVD. Everything in the folder
goes along and stays as it is: the files of the disc, a cover, an `.nfo` file and folders such as
`Extras`, also those without files. The preview has one row with a disc for it, and it counts as one
file. **Undo Last Rename** brings it back.

The folders of **Albums** can be the ones that the disc is in now. A disc in
`Ada Fern/Paper Lanterns (2019)/VIDEO_TS` then goes one folder deeper, to
`Ada Fern/Paper Lanterns (2019)/Ada Fern - Live in Lisbon/VIDEO_TS`, like a file of that album.

- **The name** follows the rules for folders, such as no period at the end on Windows. There is
  no extension, so **Correct file extensions** does nothing, and **File name** in a template is the
  name of the folder. A disc whose tags make no name is red, like any file. A disc has no title
  until you give it one: what the column **Title** shows before that is the name of its folder. The
  longest path in the disc counts for the limit of the system.
- **What is beside the folder stays**, such as a cover for several discs, unless songs there take it
  along. A playlist beside the folder gets the new path of the disc if it names its `VIDEO_TS.IFO`
  or `index.bdmv`.
- **A folder with more than the disc stays as it is**, and its row is yellow. That is one with other
  audio or video files, which are files of the library by themselves, or with a second disc. Only
  the folder `VIDEO_TS` or `BDMV` is the disc alone: a song in `AUDIO_TS` or `Extras` is such a
  file. It is also a folder with a link in it, with another drive or a folder that cannot be read in
  it, or with more than 20,000 files and folders. A file of a disc that you select by itself, such
  as one `.vob`, never leaves its disc.
- **The folder that a disc gets must not be there yet**, so that a disc never becomes one with what
  another folder has. The folder that another disc of the same rename leaves is free. The other
  files of an album do not go into the new folder of a disc either. They stay, with a warning.
- **A disc that cannot leave its place can only be copied**, like other
  [files that cannot be moved](#files-that-cannot-be-moved): a disc in a drive, a folder that is a
  library folder or has one in it, the folder in view, and folders such as **Music**. The same goes
  if you are not allowed to change the folder, the one that it is in, or a folder in it. Folders
  that were copied from a disc can be read-only on Linux, until you allow changes to them in the
  file manager.
- **Stop a disc before you rename it.** One that plays can stop at its next part. On Windows, the
  app can say that a file of it is in use, and then nothing is renamed.

Each file of the disc gets its new path by itself, [as other files do](#how-files-are-moved): on
the same drive only another path, and to another drive a copy that is compared before the original
is deleted. Either the whole disc has its new place or nothing has changed, also after a crash or a
power cut. The folders of the disc are made anew, so they do not keep their own dates and
permissions. The files keep theirs.

The app lists the files of a disc for the preview. Right before it renames, it looks again. If a
file has come or gone since, another folder has the path of the disc, or something has taken the
new place, nothing is renamed, and the preview is made again. **Undo Last Rename** takes a disc back
as a whole too. It does not put a disc back into a folder that has other files by now. The copy of
a disc is deleted only if all of it is as it was copied, the original as well. If you have changed
its title or its rating in the library since, or a file of the copy, all of the copy stays.

#### Files that cannot be moved

Files on a disc, or on another drive or share that can only be read, cannot leave their folder. The
same goes for a folder that you are not allowed to change. A template that moves files into one
folder copies them instead, and so do covers and the other files that go along. The line below the
template and the button say so before you start. A [disc in a folder](#discs-in-folders) is copied
with everything in it.

This needs all selected files to be in such a place. If some of them can be moved, the others are
red, and you rename the two separately. A template that only renames, or that moves files inside
their library folder, has no other place for them.

#### Characters that are replaced

A tag can have characters that a file name cannot have. **Renaming Files** in
[**Settings**](#settings) lists what is replaced when you rename files, at first always with `_`.
The list covers what Windows, macOS and Linux do not allow, so that you can copy your files
anywhere. Turn off what your systems allow, change what takes its place, or add texts of your own.
On Linux, only `/` is always replaced. On Windows, that goes for everything that it does not allow.

#### How files are moved

On the same drive, a file only gets another path. To another drive, the app first copies all files
and compares the copies with the originals, and only then deletes the originals. It checks the free
space before it starts, and shows how far it is. **Stop** ends it without a change, until all files
have their new names.

Either all files get their new names or none. If something goes wrong halfway, the app puts
everything back. After a crash or a power cut, it does so when it starts again. If it cannot, for
example because a drive is not connected, this is in the list of [issues](#issues). Connect the
drive again and choose **Refresh**. The app also tries again when it starts and when you open
**Rename Files**. If it still cannot, that window offers **Leave the Files as They Are**. After
that, some of them can have names that start with `~rename-`, or with `.rename-` from an earlier
version, which are hidden on Linux.

On Windows, a file cannot be renamed while another program uses it and does not allow that. The app
says so. The file that it plays itself can be renamed. If only the capital letters of a folder are
to change, it keeps the old ones while a file in it is used, also by the app.

A copy on another drive keeps the permission bits and the `user.*` attributes of the file on Linux.
If the file is on a disc or another drive that can only be read, you can still change the copy. On
Windows, it keeps the attributes, the other streams and the time when the file was made. A drive
that cannot store these things, such as one with exFAT, only gets the file. Who may open a copy on
Windows, and whether it is compressed there, is up to its new folder, as with the Explorer. A file
that Windows encrypts does not go to a place where it would not be encrypted.

The files stay the same ones for the library, with the [values that only the library
has](#values-that-only-the-library-has), and stay in the playlist. Copies get those
values too. Files that you move or copy into a library folder are in that library afterwards, and
files that you move out of all library folders leave it. The line below the template says so before.

**Undo Last Rename**, in the same window, gives the files their old names and folders back, also
after you have closed the app. After copying, it deletes the copies. A copy stays if it or its
original has changed since, also if only the library has the changes to the copy, or if the original
is gone. Only the last rename can be undone, and only while nothing else has one of the old names.

On Linux, if you opened a share in the file manager, connect to that share again before undoing a
rename on it. If the app starts while the share is away, it keeps the notes of an interrupted
rename and tries again when you choose **Refresh** or open **Rename Files**, and at the next start.
For drives that mount on demand, the app opens the drive itself.

### New files and the folder incoming

New files can wait in one folder until you have checked them: `incoming`, at the top of a library
folder. They are in the library there like any others, so you can find, play and tag them.

1. **Get the files into `incoming`.** [**Rip Songs**](#ripping-a-music-cd) puts new songs there at
   first, and [**Convert Files**](#converting-files) does if you choose it. Put an album that you
   have bought or downloaded there yourself, in a folder of its own, so that its cover stays with
   it. Then [refresh](#the-library) the library folder, which lists the new files.
2. **Check and correct the tags.** Choose `incoming` below its library folder in **Navigation** to
   see only what is new.
3. **Move the files into the collection.** Select them, and use [**Rename Files**](#renaming-files)
   (F2) with a template that moves files inside their library folder, such as **Albums**. Covers and
   other files of an album go along.

`incoming` itself stays when it is empty, ready for the next album. The app makes it when it is
needed first. If there is a folder with other capitals, such as `Incoming`, it uses that one. The
name is the same in every language, as you can use a collection on several computers. It cannot be a
link to another folder, as the library does not follow links. Files whose tags you trust already do
not need to wait: rip or convert them into another folder, such as the library folder itself.

Builds up to `0.1.0-alpha.46` put converted files into a folder named `converted`. Such a folder
stays as it is with its files, and you can sort those in the same way.

### Deleting files and folders

Right-click the selected files and choose **Delete _n_ Files**, or right-click a folder in
**Navigation** and choose **Delete Folder**. For the selected files of the playlist, it is **Delete
Files from Disk**. This works in the library and under **This device**.

The app counts first and shows how much would go. Then you choose:

- **Move to Trash** lets you take the files out again with the file manager of your desktop. The app
  only offers it if there is a trash for all of them, which most network drives do not have. On
  Windows, it is **Move to Recycle Bin**. USB sticks have no Recycle Bin either, and one that you have
  turned off for a drive counts as none.
- **Delete Permanently** deletes them at once, and nothing brings them back.
- **Cancel**, Enter and Escape leave everything as it is.

What goes with them:

- **Delete _n_ Files** deletes the listed files and nothing else. Covers, lyrics and CUE sheets
  beside them stay. Files that are unavailable are left out, and stay in the library until you
  [remove them from it](#files-that-are-not-found). Files that another program has replaced since
  the last [refresh](#the-library) are left out too. A DVD or Blu-ray disc in a folder goes with its
  folder, unless something else is in there. Then only the disc goes.
- **Delete Folder** deletes everything in the folder. The dialog says how many files the app does
  not list, with the name of one of them. If the folder is a library folder, it also leaves the
  library.
- Of a link, only the link goes. What it leads to stays. But if you open a linked folder, you delete
  the files that are in it.
- Files that are gone leave the library, with [the values that only it
  has](#values-that-only-the-library-has), and the playlist. If one of them was being played, the
  playlist goes on with the next file that is left.

The app protects your home folder and the folders where it keeps its settings and library index. You
cannot delete any of these folders or a folder that contains one of them. You also cannot delete a
folder with a drive mounted in it. **Home**, **File System** and the drives under **This device** do
not have the command.

**Delete Permanently** only deletes what was counted: a file that comes into the folder after that
stays, with the folders it is in, and so does one that was changed or replaced. If a file cannot
be deleted, the others go anyway, and the dialog lists what is left and why. A file that cannot be
moved to the trash stays where it is: the app never deletes it permanently instead. This also goes
for a file that is too large for the Recycle Bin of its drive, which has its size in its properties.
**Stop** ends it after the current file.

### Converting files

**Convert _n_ Files** in the context menu makes copies of the selected files in another format, such
as MP3 for a player in the car, or FLAC from WAV. The files that are there stay as they are, and no
file is ever replaced.

- **Format** has FLAC and MP3 so far. FLAC keeps the sound exactly as it is, with the bits and the
  sample rate of the file. MP3 files get the best variable quality (V0).
- Only formats that make sense for the selected files are in the list. FLAC is not there if one of
  them is lossy, as that would only make it larger, and neither is a format that all of them have
  already. **Show all formats** offers these too. If the list says **No useful format**, as for
  files that are all MP3, this is the way to convert them anyway.
- A warning says if the sound gets worse, for example because a lossy file gets another lossy
  format, or because surround sound is mixed into two channels for MP3.
- **Save** puts the new files next to the existing ones, into the folder
  [`incoming`](#new-files-and-the-folder-incoming) at the top of the library folder that each file
  is in, or into a folder that you choose. In the last two, they are in the same folders as the
  originals, so that two files named `01 Intro` do not meet. New files in a library folder are in
  the library at once.

The table shows the new names, about how large the files get, and what changes about the sound, such
as **FLAC, 96 kHz, 24 bit → 48 kHz**. A file is left out if there is one with its new name already,
or if it has the format already while others do not. The table then says so. If two files would get
the same name, such as `Song.wav` and `Song.ogg`, the lossless one is converted. A subtrack is also
left out if there is a CUE sheet with its new name, which would count for the new file.

**Select the subtracks of a recording to make a file of each**, such as the songs of a concert or
the chapters of an audiobook. The command is **Convert _n_ Subtracks** then. Each new file has the
sound of its subtrack from the first sample to the last, its own tags, and those that it shares with
the others, such as the album. It is called after its number and its title, as in `02 Low Tide.mp3`,
or `Concert 02.mp3` if it has no title. [Characters that a name cannot
have](#characters-that-are-replaced) are replaced. FLAC is offered for the subtracks of a FLAC file
too. A recording that is converted as a whole keeps its subtracks. If it is selected together with
some of them, only those are converted.

**Show Advanced Settings** has more to choose. The simple view never uses any of it, so the settings
above are always one click away.

- **For MP3:** a variable, constant or average bitrate and how high it is, how the two channels are
  stored, how much effort goes into it, the sample rate, and above which tone the sound is cut off.
- **For FLAC:** the level from 0 to 12, which only changes the size and the time that it takes, the
  bits of each sample, and the sample rate. **16, with dither** adds a very low noise, which hides
  that the other bits are missing. Not every player can play files of the levels 11 and 12.
- **More options** are others of the encoder, each with its value, such as `-reservoir 0` for
  [MP3](https://ffmpeg.org/ffmpeg-codecs.html#libmp3lame) and `-lpc_type cholesky` for
  [FLAC](https://ffmpeg.org/ffmpeg-codecs.html#flac). The window lists them if you write another
  one. With `-af`, the sound goes through [filters of
  FFmpeg](https://ffmpeg.org/ffmpeg-filters.html), as in `-af "highpass=f=30, volume=-3dB"`. The
  table does not know what they do to the sound. If the new file is shorter afterward, the window
  says so.
- **Files** can leave out tags or pictures. If only some of the files have the format already, you
  can convert them again as well. **Add a number** makes `Song (2).mp3` if there is a `Song.mp3`.
  Without tags, there is no list of subtracks in the new file either, but a CUE sheet with its name
  beside it still counts.

**Convert** keeps what you have chosen for the format, and the window offers it again the next time.
It is in `$XDG_CONFIG_HOME/media-organizer/converting.ini`
(`~/.config/media-organizer/converting.ini` by default).

You can go on playing music while files are converted, but not edit or rename any. **Stop** keeps
the files that are done, and nothing of the others. A file that fails does not stop the others. The
window lists it with the reason, for example that a part of it cannot be read because it is damaged.
A damaged MP3 or other lossy file is converted as far as it goes, and the window says how much is
missing. Damage in a recording can also move the subtracks after it: those of a lossless recording
fail then, and sometimes the one before the damage. The last one is made if all of it can be
read. With others, the window says that they may start and end in the wrong places. After making a
FLAC file, the app reads it again and compares its sound with what went in.

**What the new files get:** all [tags](#where-files-store-a-tag), where [your
settings](#the-metadata-of-a-file) put them in the new format, also the values that [only the
library has](#values-that-only-the-library-has) if the new format can hold them. Pictures and
subtracks come along, as do texts that belong to no tag of the app, unless the settings remove
those. A CUE sheet beside a file goes with it into another folder. Tags about the old file itself do
not come along, such as its encoder. Neither do values for the loudness, such as ReplayGain, if the
channels are mixed or you use a filter. Those in a CUE sheet that also counts for the new file stay,
and the window says so. If something has no place in the new file, the window says what. Other files
beside the songs are not copied, such as lyrics, and neither is binary data in the tags.

Not everything fits into every format. DSD becomes FLAC with 24 bits and 88.2 kHz, and samples with
32 bits get 24. MP3 has at most 48 kHz. Lossy files become FLAC with 16 bits. The advanced settings
can choose other numbers for DSD and lossy files. Videos cannot be converted.

The program [FFmpeg](https://ffmpeg.org/) does the work. The gear opens the page **Converting
Files** of the [settings](#settings), which shows the one that is used and what it can make. It
comes with the Windows packages and the AppImage. For the tarball, install the package `ffmpeg`. The
app also finds an FFmpeg that you put into its folder for programs, which **Open Folder** opens, and
**This file** takes any other one.

### Ripping a music CD

Choose the CD under [**This device**](#discs-in-a-drive), select its songs, and choose **Rip _n_
Songs** in the context menu. The table shows the titles and lengths, and what the new files are
called.

- **Album** and **Artist** are those that the CD names, if it has any. You can type others. The
  artist is that of the album, and also that of each song that has no other one.
- [**Look Up Tags**](#looking-up-tags) finds the album in MusicBrainz, for all songs of the CD at
  once. **Search by Track Lengths** in it needs no name at all. The tags that you take replace those
  that the CD has, as these are often cut off or in capitals.
- **Format** has the same formats as [**Convert Files**](#converting-files), and **Show Advanced
  Settings** the same choices. FLAC keeps the sound exactly as it is on the CD.
- **Save** puts the files into the folder [`incoming`](#new-files-and-the-folder-incoming) of a
  library folder, where you can check them before you sort them into the collection. If you have
  several library folders, choose which one. **In another folder** takes any other one. That is your
  first library folder until you choose another, so that songs whose tags you trust go straight into
  the collection. Files in a library folder are in the library at once.
- **Names** has your templates of [**Rename Files**](#renaming-files). The folders of the template
  are made in the folder that you save to, as in `incoming/Ada Fern/Paper Lanterns (2019)`, also if
  the template has a folder of its own to move files to. In `incoming`, a template without folders,
  such as **Loose Tracks**, gets those of **Albums**, so that new albums do not get mixed up. An
  album only gets a folder of its own if it has a name, so look up the tags first: with **Albums**,
  the songs of all CDs without album and artist go to `Unknown Artist`. A song without a title is
  called after its number, such as `Track 02`.
- **Read each song until two readings are the same** is on at first. A CD does not tell if its
  sound was read correctly, so a drive can give wrong sound at a scratch without any error. The app
  reads each part twice, and up to five times where the readings differ. Without this, it reads
  everything once, in half the time.
- **Scratches** can often be repaired if the drive can mark the sound that it could not correct, as
  many can. The app reads such a place up to 20 times, and puts it together from the sound without a
  mark. There is nothing to set for that, and it also happens if each song is only read once. A
  drive can miss an error, though, so two readings that are the same are safer.

You can go on playing music while songs are ripped, but not edit or rename any files. **State** has
how it went:

- **Two readings are the same**, or **The same after 3 readings**, for example: the sound is right
  as far as reading it again can tell.
- **Read once**, or **Repaired with 3 readings** if the drive has marked something, for a song that
  does not have to be the same twice.
- **No two of 5 readings agree at 1:07**, or **Not certain after 20 readings at 1:07**, says
  where to listen. The file is made anyway, with the sound that is most likely right.
- **Silent at 1:07–1:12, as the CD could not be read there** is a gap in the song, which keeps
  its length. For both, cleaning the CD and ripping the song again can help, or another drive.
- A song that cannot be ripped has the reason, such as that the disc is no longer in the drive.

**Stop** keeps the songs that are done. No file is ever replaced: a song is left out if a file with
its new name is there, unless you choose **Add a number** in the advanced settings.

The app keeps where to save, the names, the format and how often to read for the next CD, in the
same file as the choices for converting. It does not compare the sound with that of other people's
CDs, and it leaves out songs that are hidden in front of the first one.

### Calculate ReplayGain

The app can measure how loud your files are and fill in the tags that **ReplayGain** needs to play
them equally loud. Select files in the library, right-click them and choose a command under
**Calculate ReplayGain**:

- **Tracks and Albums** measures every file on its own, for **Track gain** and **Track peak**, and
  the files of each album together, for **Album gain** and **Album peak**. With both, the player can
  go by either of them.
- **Tracks** and **Albums** do only one of these, and leave the tags of the other alone.

Files with the same **Album** and **Album artist** are one album. If they have no album artist, they
also have to be in the same folder. Only the selected files of an album count, so select all of it.
A file without an album only gets values as a track.

The app reads the files, and a dialog says how many files and albums there are. It also says if some
could not be read. An album gets no new values if the library knows that it has such a file, as they
would be wrong without it. Otherwise only its other files count.
**Calculate and Save** measures the files and saves the values in them, without the tag editor.
Values that the files had for the same purpose are replaced. Like any save, this also applies [your
choices](#the-metadata-of-a-file) for the metadata in files. If a file has no place for the values,
the dialog says so, and [only the library has them](#values-that-only-the-library-has).

**Stop** ends it after the album or the file that is being saved, and what was saved until then
stays. The dialog closes once all files have their values. If some do not, it says how many, and its
warning button lists the reasons.

To see the values before they are saved, use the same commands in the tag editor. They are in the
context menu of the cells and under **More**, and measure the files with a selected cell. The values
are edits like any other: **Undo** takes a calculation back in one step, and nothing is in your
files until you choose **Save**. Hidden columns stay hidden, and **Info** [lists the
edits](#the-tag-editor) in them. The editor has two more commands, for files that belong together in
another way:

- **Selection as One Track** measures the files together, and gives all of them the same **Track
  gain** and **Track peak**. Use it for songs that run into each other, such as an opening and the
  song that it leads into. Measured one by one, they would change the volume at the join.
- **Selection as One Album** does the same for **Album gain** and **Album peak**, whatever album the
  files have in their tags.

Select all the songs that run into each other at once. If you measure the first two as one track,
and then the second and the third, the second one gets the values that it has together with the
third, and the first one keeps the old ones.

While files are measured, the status line counts them and nothing else can be done in the editor.
**Stop** ends it, and keeps the values of the tracks and the albums that are done.

A file that is silent or shorter than 0.4 seconds has no loudness, so it only gets values together
with others. The app skips a file if it ends more than two seconds before its stated length. It can
tell in formats that store the length at the start, such as FLAC, Musepack and DSD, but not in MP3,
AAC, Ogg and WAV files. If one of the files that count as one cannot be read or measured, they get
no new values for what they have in common. The warning button lists the skipped files and why.

[**Settings**](#settings) has which gain the player uses.

The values are those of ReplayGain 2.0: the loudness is measured by EBU R128, the gain brings it to
-18 LUFS, and the peak is the highest sample. **Track range**, **Album range** and **Reference
loudness** are replaced in files that have them, and not added to others. The reference loudness
keeps its unit, as 89.0 dB and -18.00 LUFS say the same. The values of **MP3Gain**
and **iTunes playback** do not change. The player does not use them, but other programs can, so
clear them if they should not count any more.

### Saving edits

Once the files have loaded, choose **Save** (Ctrl+S) to commit the open cell and write
all pending edits. It writes them at once and asks nothing, so look at the marks in the
grid and at the [issues](#the-tag-editor) before. An empty cell clears the field. For fields
that accept multiple values, a semicolon followed by one space separates values. `A; B`
writes two values and `A;B` writes one. To keep a literal semicolon and space inside one value,
enter it in a single row of [Split Cell](#tags-with-several-values). When typing in the cell,
a trailing separator creates an empty value and fails validation.
Other whitespace stays intact. In [**Lyrics**](#lyrics) and custom tags that write to lyrics
fields, a semicolon and a space are always part of the text.

Single-value fields keep the text together. For example, `A; B` is one value in
ID3v2.3 text fields, ID3 comments, RIFF INFO and AIFF titles and artists. M4A stores
track and disc numbers and totals as whole numbers from 1 to 65535, without leading zeros. Use a
minimum digit count of one when auto-numbering these fields. M4A
also stores **BPM** as one whole number, from 1 to 32767. Dates have to be [written as
dates](#the-parts-of-a-date) in every format. For a file of the library, **Save** also takes
[values that the file cannot hold](#values-that-only-the-library-has).

**Save** also writes the open files without an edit in which [your
choices](#the-metadata-of-a-file) change something, such as an ID3v2.3 tag that becomes an
ID3v2.4 tag. A file in which nothing would change is not written. The bottom bar of the editor
says how many files that are, such as "A save changes 1 edited file and 212 others". To change only
some files, open only those.

To see what changes beyond the edits in the grid, open **Save Information** and turn on **Show other
changes**. The toggle starts off and remembers your choice. The number beside it counts files with
such changes, including files you edited. The list shows what metadata a save adds, removes or
converts, and the old and new values of fields that change. For example, if you edit **Artist**, a
field that gets exactly what you entered needs no entry, but you see what fits in ID3v1 if the name
is too long. For **Lyrics**, the list includes even the exact edit, as the cell shows only the
first line. A field without a tag has just its key. Values that the file loses are also listed in
**Tag editor issues**.

Editing pauses during a save, and any paste still waiting for clipboard text is
discarded. Up to four files are written at once, and those with edits come first. **Stop** in place
of **Cancel** ends the save, and files that are not done by then stay as they were. A large file can
take a while to stop once it is copied, until the drive has written the copy. Once all writes
succeed, the editor closes and the library rereads the files, keeping them selected. If a write
fails or you stop, the editor stays open, and its **Tag editor issues** window has the reason for
each file that failed. Correct the failed edits and save again. Editing the row clears the issue. A
file without an edit that could not be written is left alone by the next **Save**, unless you edit
it.

Writing tags needs space for a temporary copy beside the original, or for up to four of them at
once. Files of 256 MiB or more are written alone. The editor checks the selected tag’s fields on
the copy, then replaces the target, following symbolic links. If several rows lead to one file, edit
only one of them. The others get what was written.

If a save, conversion or CD rip is interrupted, it can leave an unfinished copy named
`~media-organizer-….tmp` and a matching `.lock` file. The lock file records the computer’s name and
the file numbers of both files. Refresh the folder in the library on that computer to remove them.
If the numbers have changed, the files stay. On Linux this happens each time you connect a FAT or
exFAT drive again. If either file stays, you can delete it by hand once Media Organizer is closed on
every computer using the folder.

For a video of many gigabytes, the copy needs as much space and takes a while, unless the file
system shares the content of copies, as Btrfs does. The bottom bar says how much of it is done. To
keep the tags and ratings of videos in the library only, choose **Read only** for **MP4 video**,
**QuickTime**, **Matroska**, **WebM** and **Windows Media video** under [**Metadata in
Files**](#the-metadata-of-a-file).

Tag writes refuse read-only files and files with several hard links.

- **On Linux**, they also refuse special mode bits and replacements that would change owner or
  group. The editor preserves Unix permission bits, POSIX access control lists and `user.*`
  extended attributes. It does not copy NFSv4 or SMB access control lists or other extended
  attributes.
- **On Windows**, the editor preserves the access control list, the attributes, the time when the
  file was made and its other streams, and whether Windows compresses or encrypts it. The file
  belongs to whoever saves it. A file that another program could write to at that moment is
  refused, and no other can write to it until right before the replacement. On a Samba share, it
  also refuses a hidden file that has other permissions than new files get, as the server would give
  the copy those of new files.

A file that changed in another program can fail to save. Both tag editors read it again if it
appears to be the same recording. You see the new values for tags you left alone. Your edits,
including fields you cleared, stay in place.

**Review Edits** appears after a failed save while you still have edits for a changed or
unavailable file. Select a file to see what happened and which edits are still pending, even in
hidden columns or on other tabs. Files that saved successfully stay saved.

- **Changed** means the editor read the file again. If both you and the other program changed a
  tag to different values, **Your edit** keeps yours. **In file** drops that edit and takes the
  value from the file. **(clear)** means you emptied the tag.
- **Missing**, **Cannot read** or **Different recording** means the editor could not read the
  original recording. Restore it or reconnect the drive and choose **Try Again**. To continue
  without that file, check **Discard edits for this file**. This includes all its pending edits,
  even pictures and values only the library keeps.
- **Apply** puts all your choices into the editor as one step you can **Undo**. **Cancel** or
  closing the window keeps your edits. Neither writes to the files.

Use the editor itself for splits, [pictures](#pictures), subtracks and values only the library
keeps. Pictures that changed in another program have to be edited again. You can also skip the
review and **Save** again. The editor checks the files again before writing.

Atomic replacement has been verified on local filesystems only: on Linux, and on NTFS on Windows.
On network shares, saves have been tested, but not whether each replacement is atomic. Do not let
two programs save the same file at the same moment.

On Windows, a network share does not let a file be replaced while it plays. A save then renames the
old file first, for example from `Song.flac` to `Song.flac~old-x7Kp2a`, puts the new one in its place
and removes the old one, whose name goes when the song ends. If the computer stops in between, the
old file can stay. If `Song.flac` is missing, give the old file its name back. If both are there,
check the new file before deleting the old one.

While you edit, the warning button lights up if a file would lose something that you cannot see in
the grid. The **Tag editor issues** window then has these entries:

- **Save removes values** lists what is [removed](#the-metadata-of-a-file) and nothing else in
  the file has, such as ReplayGain in an APE tag. It lists each picture and shows the size of
  other unreadable data. A value removed from the file is listed even if the library keeps it.
  For a file outside the library, it also lists a value that you have not edited
  and that the file no longer has in full, such as the month of a date in ID3v2.3.
- **Save leaves values** names values that **Read and remove** leaves in place because no
  other field can store them. For a file in the library, [the library keeps the
  text](#values-that-only-the-library-has). Binary data stays in its field even then. A picture
  [without another place](#pictures-in-two-tags) is here with the reason, also if there is nothing
  else to save in its file.
- **Save converts the tag** names files with an ID3v2.2 tag. It becomes an ID3v2.4 tag, or an
  ID3v2.3 one if you have chosen that, which can lose frames that the app cannot read.

The entries are about all open files, also those without an edit that a save writes. An entry of
an edited file goes away when you undo its edits. Values that only differ from what you
see are not listed, whether they are replaced or removed, and neither is what a file cannot hold
of an edit.

An edit goes into every field of the tag that a save [writes](#where-files-store-a-tag), in all
[metadata of the file](#the-metadata-of-a-file). The other tags of the file are stored in the
same way, except that a save does not copy an alternative version of [**Lyrics**](#lyrics) to
the main field by default.

In the ID3v2 tag of an MP3, AAC, TTA, WAV, AIFF or DSD file, a save replaces only the frames that
get another value, including the `TXXX` frame of a custom tag. By default, a save leaves pictures
that you have not edited, synchronized lyrics (`SYLT`) and the ratings of other programs as they
are. ID3v2.3 dates
are a year or a full date, and sort fields use the ID3v2.4 frames that other taggers also put in
ID3v2.3 tags. Genres stored as a number, such as `(17)`, show their name. The editor refuses to
change read-only frames or save a tag it could only keep in part. Only a conversion to ID3v2.3
shortens a read-only date, such as an original date with a month. [**Save removes
values**](#saving-edits) lists that, unless the library keeps the whole date. On Windows, [editing
an MP3 file in the Explorer](#editing-mp3-tags-in-windows-explorer) damages some of these frames.

An MP3 with a readable ID3v2 tag can still open when a trailing APE item has an invalid size.
Saving leaves the APE tag alone.

In most MP4 files, a tag that outgrows its space moves the sound and the picture, or their
positions. If the app cannot do that safely, it leaves the file unchanged, such as a fragmented file
with something in it that the app does not know. An edit that fits in the existing space can still
be saved. The app also refuses to rewrite QuickTime keyed metadata because it cannot read all the
fields. **Tag editor issues** lists the reason under **Failed to save**.

In Matroska and WebM files, the picture and the sound stay where they are. New tags go in the place
of the old ones, or to the end of the file, and the list of contents at its start leads to them. The
app leaves a file unchanged if it is damaged or not complete, or if there is no room for that list.
That can happen with recordings that a browser saved. [Values in other
languages](./docs/tag-fields.md#languages) are fields of their own.

For WAV files with RIFF INFO tags, the editor reads UTF-8 text as such and guesses
one legacy encoding, such as Big5, from all of a file's other text. A file with
little such text can still be guessed wrong. Saving writes edited values in UTF-8
and keeps the original bytes of every untouched item. An item's ID matches a tag in
upper or lower case. If a file has several items with the same ID, the tag shows every
different value, and an edit replaces them all.

The app reads [some binary fields](./docs/tag-fields.md#fields-for-pictures-identifiers-ratings-and-lyrics)
as numbers or text. It never writes them. Where a file stores raw data under a text field's key,
such as a binary MP4 freeform atom or a binary APE item, the editor refuses to replace it with text.
A description such as “Binary data, 1,308 bytes” is only for display. It never becomes a tag value.

### The metadata of a file

A file can have several kinds of metadata. MP3 and AAC files often end in an old ID3v1 tag, and some
have an APE tag as well. WAV files can have RIFF INFO, AIFF files text chunks, and DSDIFF files a
title and an artist, beside their ID3v2 tag. The app reads them all, and each tag shows the first of
[its fields](#where-files-store-a-tag) with a value, whichever kind it is in.

The **Metadata in Files** page of the [advanced settings](#advanced-settings) chooses for each kind
of metadata in each file format what the app reads, and what a save does with it. **MPEG audio** is
for MP3 and MP2 files, and **Raw AAC** for `.aac` files. **MP4 audio** and **MP4 video** each have a
choice of their own, and so do **Matroska audio**, for `.mka` files and `.webm` files without a
picture, and the videos in **QuickTime**, **Matroska** and **WebM** files. Each kind has the same
six choices as [a single field](#where-files-store-a-tag):

| Choice          | At first for                                                                                                                                                                                                       |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Read and write  | ID3v2 in MP3, AAC, TTA, AIFF, WAV and DSD files, RIFF INFO in WAV files, Vorbis comments, MP4, Matroska and Windows Media in songs and videos, APEv2 in WavPack, Monkey's Audio, Musepack and TAK files            |
| Read and update | APEv2 and ID3v1 in MP3, AAC and TTA files, the text chunks of AIFF files, and the text of DSDIFF files                                                                                                             |
| Read only       | Lyrics3 in MP3, AAC and TTA files, ID3v1 in WavPack, Monkey's Audio, Musepack and TAK files, RIFF INFO in AVI files, and all metadata that does not belong in its file format, such as an ID3v2 tag in a FLAC file |

[Attached pictures](#pictures) in Matroska and WebM files are separate from the tags. **Remove** and
**Read and remove** here leave them alone. To take them out on each save, choose **Remove** for
**Pictures** under [**Tag Mapping**](#where-files-store-a-tag).

- **Read and write** adds the metadata to files without it, with every tag that it has a field
  for.
- **Read and update** adds nothing, neither the metadata nor another tag in it. It can be there
  for one purpose, as many MP3 files have an APE tag with nothing but ReplayGain.
- **Remove** takes the metadata out, with everything that is in it. What can be in an APE tag
  alone is ReplayGain or a cover, or the engineer in RIFF INFO. Before you save, the
  [issues](#saving-edits) list what nothing else in the file has.
- **Read and remove** takes the metadata out too, but the tags keep the values that were there,
  and [the pictures move](#pictures-in-two-tags) to the metadata on **Read and write**. If a picture
  has nowhere else to go, the whole kind of metadata stays. Outside the library, a value without
  another place does the same. **Save leaves values** lists why. Choose **Remove** to take the
  metadata out anyway.
- Lyrics3, ID3v1 outside of MP3, AAC and TTA files, RIFF INFO in AVI files, and metadata that does
  not belong can only be read, removed or ignored. One choice is for all metadata that does not
  belong in its format.

Choose **Remove** for everything but one kind to have a single tag in each file, or **Read and
write** for ID3v1 tags if an old player or car radio needs them.

**Remove all unmapped fields** under **Unmapped fields** is off at first. With it, a save also
takes every field out of the metadata that it writes, if the field is not in the list of any tag.
It goes by the lists of all tags under **Tag Mapping**, whether their columns show or not.
The [default fields](./docs/tag-fields.md) cover the common fields for pictures, lyrics,
ratings and ReplayGain. Other spellings and descriptions can still be unmapped. To remove the
mapped fields too, select their tags under **Tag Mapping** and choose **Set All Fields** →
**Remove**.
To keep another field, add it to a [custom tag](#more-tags-and-custom-tags) and choose
**Ignore**. Metadata that is only read or ignored keeps all its fields. The
[issues](#saving-edits) list what a save takes out that nothing else in the file has, but the app
keeps no copy of it.

A save goes by these choices in every file that is open in the tag editor, also in those without
an edit, and for all their tags. So it can also change fields that you did not touch, such as an
artist in an ID3v1 tag that differs from the one you see. Opening or playing a file does not
change it, and neither does a change of the settings until the next save.

ID3v2 tags are written as ID3v2.4, which upgrades older ones. Under **Version that a save
writes**, choose **ID3v2.3** for players that cannot read the newer version. It stores a date as
a year or a full date, a single value in each field, and the musicians among the other credits.
With **The version that the file has**, only new tags and [ID3v2.2](#saving-edits) tags become
ID3v2.4.

A save also upgrades APEv1 tags to APEv2 and replaces the old MP4 genre number with its name.
These upgrades apply with **Read and write** or **Read and update**, even without an edit.

An ID3v1 tag has little room. It stores the title, artist, album and comment in up to 30
characters, or 28 for a comment beside a track number, and only the letters and signs of
Western European languages. It also has the release year, a track number up to 255 and a genre
from a fixed list. Text that is too long is cut, curly quotes and dashes become plain
ones, and a value that does not fit in any form, such as a title in Japanese, is left
empty. A file gets no new tag if none of its values fit. An APE tag has no place for a total
without its number.

**Save** does not ask about any of this. The editor reads back all metadata from the temporary
copy, and replaces the file only if that has what it was to get and the rest is as it was.

**Save** reports an error and leaves the file as it was when writing or removing metadata could
lose something. That is an APE tag that is damaged, read-only or at the start of the file, an
ID3v2 tag with a read-only frame that is to change, other than a date that a conversion to
ID3v2.3 shortens, RIFF INFO or text chunks that the file has twice, a text chunk with the wrong
number of comments, or Vorbis comments with a field that has no name or is not counted.
**Read only** for that kind of metadata lets you save the other tags of such a file. An APE tag
in which the app cannot read a single item counts as none, and stays.

Some programs add a tag without taking out the one that is there. An MP3, AAC or TTA file can have
two ID3v2 tags, or several ID3v1 tags, and a WAV, AIFF or DSDIFF file several ID3 chunks. The app
shows them as one, with the values that other programs show: those of the first ID3v2 tag and of the
last ID3v1 tag, and from the others only what that one lacks. A save that writes that kind of
metadata leaves only one of them, and one that removes it takes them all out.

Something else can be between the ID3v2 tag and the sound of an MP3 file, such as the header of a
WAV file that the MP3 was in, or a part of an old tag. The app looks for the sound up to 1 MiB
behind the tag, and a save leaves what is in between as it is.

If the ID3v2 tag of an MP3, AAC, TTA or DSD file is damaged, the app shows the fields it can read,
and a save leaves the others as they are in the file. Some old programs did not say how a text in an
ID3v2 tag is stored. The app reads such a text as Latin-1, the encoding for Western European
languages, and a save adds what is missing, so that other programs can read it too.

Vorbis comments, the tags of FLAC, Ogg, Opus and Speex files, are in UTF-8. Some old programs stored
text in the encoding of their system instead, and many players show such letters wrong. The app
guesses that encoding once from all such text of a file, and a save stores it in UTF-8. To see which
files that converts, open **Save Information** and turn on **Show other changes**, where it is listed
as “Vorbis comment (not UTF-8)”. With only a few such letters the guess can be wrong, so look at the
text in the grid before you save. Choose **Read only** for Vorbis comments under **Metadata in
Files** to leave the text as it is.

A Lyrics3 tag is only found in front of an ID3v1 tag, so it goes when that is removed. Where several
follow each other, they go together, and the app shows the values of the last one and from the
others only what it lacks. It can have lyrics, their author and other information, which the
[issues](#saving-edits) then list, and longer forms of the title, artist and album.

### Values that only the library has

A file does not have room for everything. ID3v2.3 cannot store `2004-06`, for example, M4A
stores **BPM** only as a whole number and `07` as `7`, and no file stores a [month without its
year](#the-parts-of-a-date).
You can enter such values anyway for the files in your library. The library keeps what the
file cannot hold, and shows, searches, sorts and groups by it like any other value.

- A mark in the top right corner of a cell shows that only the library has the value. In the
  tag editor, it is there as soon as you enter one, before you save. Of a date, the columns
  that show more than the file has get the mark. Rest the pointer on the cell for the reason.
  In **Manage Columns** you can also show the column **Only in the
  library**, which names the tags of each file that have such values. Sort by it to bring
  these files together.
- **Save** gives the file the part it can hold, such as `2004` or a rounded BPM. If there is
  none, the file loses the old value that you have replaced. No file stores a [custom
  tag](#more-tags-and-custom-tags) without any field, or a tag without a [field that is
  written](#where-files-store-a-tag) in its format.
- For videos other than MP4, QuickTime, Matroska, WebM and Windows Media files, such as `.avi`,
  `.mpg` and `.ts` files, all values stay in the library, as the app does not write into these files
  yet.
- A [subtrack](#recordings-with-subtracks) has its own values here if the place that lists it has no
  room for them.
- A mistake is still refused, such as `2004-13` as a date.
- If another program gives the file a value of its own for the tag, that one counts.
- If the file can hold the value by now, for example because you gave the tag
  [another field](#where-files-store-a-tag), the next save of an edit in that file writes it.
- Files under **This device** only take what they can hold, unless they are also in the
  library and you open them from there. There you also cannot clear a tag that would then show
  the value of a field set to read only.
- When a save moves a value between the file and the library, it puts the value in its new
  place before taking it out of the old one. If the app stops in between, both can have the
  value. If the file refuses a save, the app puts the previous values back in the library
  and keeps your edits in the editor. If the library refuses because another file was there
  when it last looked, refresh it and open the editor again.

Other programs do not see these values, and they are nowhere else. They stay with a file that you
move or rename, [in the app](#renaming-files) or [outside of it](#files-that-are-not-found). The app
asks before they are lost because a file is deleted, or an unavailable file, a library folder or a
custom tag is removed. To back them up, close the app and copy `library.sqlite3` with any files
beside it whose names start with it, in `~/.local/share/media-organizer` or its `$XDG_DATA_HOME`
equivalent.

## Installing a test build

Test builds use prerelease versions such as `0.1.0-beta.1`. Stable versions omit the suffix. There
are builds for [Windows](#windows), and for x86-64 Linux, where each one comes in two forms:

- The [AppImage](#the-appimage) is one file that has everything in it, and it can update itself. Use
  this one unless you have a reason not to.
- The [tarball](#the-tarball) has only the app, which then uses the GTK and the mpv of your system.

Both use the same library and settings, so you can change from one to the other at any time.

**Before updating from a build before `0.1.0-alpha.42`**, back up the index if you may want to go
back. The first start upgrades it, and those builds cannot open it afterwards. Close the app and
copy `library.sqlite3` and any files whose names start with `library.sqlite3` from the app’s data
folder. On Linux this is `~/.local/share/media-organizer` or `$XDG_DATA_HOME/media-organizer`. On
Windows it is `%LOCALAPPDATA%\media-organizer`.

To go back, close the app, move all files whose names start with `library.sqlite3` out of that
folder, and put your copies there before starting the older build.

### The AppImage

It needs a desktop with glibc 2.39 or newer, as Ubuntu 24.04, Debian 13, Fedora 43 and Arch Linux
have it. Download `Media_Organizer-x86_64.AppImage` from the [Releases
page](https://github.com/viell-dev/slop-media-organizer/releases) into a folder where it can stay,
such as `~/Applications`. Allow it to be run in your file manager's properties of the file, or with
this command, and then open it:

```sh
chmod +x ~/Applications/Media_Organizer-x86_64.AppImage
```

Do not run it as an administrator, or put it where only an administrator can write: it could not
update itself there. To check the download first, compare it with the `.sha256` file beside it on the
Releases page, as [below](#the-tarball) for the tarball.

An AppImage has no entry in the application menu by itself. **Show in the application menu**, under
**Application Menu** in **Settings**, adds one for you, with the icon of the app. The page only
shows in an AppImage. If you move the file, open it from its new place and turn that on again.

There is one entry for the app, whichever copy it opens. If the [tarball](#the-tarball) has added
it, or you have made one yourself, the page says what it opens, and turning the option on replaces
it. Extracting the tarball later puts the one of the tarball there again. [Gear
Lever](https://flathub.org/apps/it.mijorus.gearlever) and similar tools add entries of their own, so
use one or the other. If such a tool also offers to update AppImages, leave that to the app.

<a id="updates"></a>**Updates.** When the app starts, and once a day while it is open, it looks for a
newer version. If there is one, the title bar has an **Update** button, which shows what is new.
**Update** in that window downloads the new version, checks that it is complete and that it starts on
your system, and puts it in the place of the old file. If any of that fails, the old version stays.
The new one starts the next time you open the app, or at once with **Restart Now**. Test builds
update to the newest build of any kind, and stable versions only to stable ones. If a new version
ever has to be installed in another way, the window says where to download it.

**Updates** in **Settings** says which version you have. **Check for Updates** there looks for a
newer one at once, and **Check automatically** turns off that the app looks by itself. The app reads
the list of releases from GitHub, which sees your IP address and the version of the app, and nothing
else. GitHub answers 60 such requests an hour from one address, which a large network can use up.

To go back to an older version, download it from its release and put it in the place of the file. The
notes on [earlier versions](#the-tarball) say when older builds cannot open the library any more.

If it does not start and says that it cannot mount itself, your system has no `fusermount3`. Install
the package `fuse3`, or start the app with `--appimage-extract-and-run`, which takes longer.

If tooltips look stretched on Wayland, or a dialog does not fill its frame, your system has only the
older one of [two libraries](https://github.com/viell-dev/slop-media-organizer/issues/431) for NVIDIA
graphics cards. Install the newer one, `egl-wayland2`, or start the app with the environment variable
`GSK_RENDERER=vulkan`.

To remove it, turn off **Show in the application menu** if you have used that, and delete the file.

### The tarball

It needs GTK 4.14 or newer and glibc 2.39 or newer (Ubuntu 24.04's version). Ubuntu 24.04 and
Fedora 43 meet those requirements with their GTK 4 runtime installed.

From `0.1.0-alpha.6` on, you also need mpv's library, `libmpv.so.2`. The app does not start
without it. It is in the package `libmpv2` on Ubuntu, `mpv-libs` on Fedora and `mpv` on
Arch Linux.

To [convert files](#converting-files), you also need the program `ffmpeg`, which is in the package
of the same name. Everything else works without it.

Download the tarball and matching `.sha256` file. In your download directory, substitute the
version you downloaded and run:

```sh
version=0.1.0-beta.1
archive="Media_Organizer-$version-x86_64-linux.tar.gz"
sha256sum --check "$archive.sha256" &&
  mkdir -p "$HOME/.local" &&
  tar -xzf "$archive" -C "$HOME/.local"
```

Open **Media Organizer** from your application menu or run
`~/.local/bin/media-organizer`. The menu entry uses `media-organizer` from
your desktop session's `PATH`, which must include `~/.local/bin`.

To update, verify and extract the newer build over the existing installation. To go
back, verify and extract the older build into the same directory. Both operations keep
the settings, the column layouts and the volume in
`$XDG_CONFIG_HOME/media-organizer/` (`~/.config/media-organizer/` by default),
the library index and the playlist, and leave audio files in their original folders.
Builds before `0.1.0-alpha.3` have no library and ignore its index. Builds up to `0.1.0-alpha.26`
have [another name](#builds-with-the-former-name) and folders of their own.

From `0.1.0-alpha.14` on, the first start converts the library index and reads every file again in
the background. The conversion keeps the library folders, the custom tags with their fields and the
values that only the library has. Where a file has its own value for a tag in a field that the app
reads only now, that value counts, as after a change by another program, and the next save of the
file drops the one that only the library had. The standard tags get their built-in fields again, and
the choices of the former **Writing** page make way for [Metadata in
Files](#the-metadata-of-a-file). `0.1.0-alpha.13` and the builds before it cannot open the converted
index and say so. If you may want to go back to one of them or to those values, close the app before
you update and copy `library.sqlite3` with any files beside it whose names start with it, in
`~/.local/share/slop-media-organizer` or its `$XDG_DATA_HOME` equivalent. To go back, put the copy
in place of these files. Without a copy, delete them. This forgets the library folders, the custom
tags, the fields you have chosen and the [values that only the library
has](#values-that-only-the-library-has). It leaves audio files and column layouts alone.

From `0.1.0-alpha.16` on, the first start converts the index again. The two R128
columns go away. Their fields and library-only values move to the corresponding ReplayGain tags.
If both tags had values in the library, the ReplayGain values come first. The next refresh reads
every file again to find the values of binary fields and their owners. Your choices for whole
frames still apply to the individual owners included in those choices. Back up the index as
above before updating if you may want to go back. Older builds cannot open the converted index.

From `0.1.0-alpha.17` on, the first start shows the default columns, as it does not read
the column layouts of earlier builds. From `0.1.0-alpha.18` on, the column presets that you saved in
`0.1.0-alpha.17` are not offered.

From `0.1.0-alpha.22` on, the first start converts the index once more. **Date** and **Release date**
become [one tag](#release-date-and-recording-date), and ratings that only the library has become
stars. Back up the index as above before updating if you may want to go back, as older builds cannot
open the converted one.

From `0.1.0-alpha.23` on, the first start converts the index again, so that each field you have not
changed is on [**Default**](#where-files-store-a-tag). A tag that you had changed keeps its list.
The fields in it that are the same as those of the app are on **Default**, and those of the app that
it did not have come in as **Ignore**, or as **Remove** if a save removes all unmapped fields. Back
up the index as above before updating if you may want to go back, as older builds cannot open the
converted one.

From `0.1.0-alpha.26` on, the first start converts the index for the size of the picture of videos,
and the refresh after it adds the videos in your library folders. Back up the index as above before
updating if you may want to go back, as older builds cannot open the converted one.

From `0.1.0-alpha.27` on, the first start marks the index as one that can have DVDs and Blu-ray
discs, and the refresh after it adds those in your library folders. Back up the index as above
before updating if you may want to go back, as older builds cannot open it anymore. It also gives
the folders of the app [their new name](#builds-with-the-former-name).

From `0.1.0-alpha.28` on, the refresh after the first start reads `.mkv` and `.webm` files again for
their tags, and adds `.mka`, `.dsf` and `.dff` files. What you had entered for these videos stays in
the library, and goes into a file when you save its tags the next time. Back up the index as above
before updating if you may want to go back, as older builds cannot open it anymore.

From `0.1.0-alpha.29` on, the refresh after the first start adds the `.aac`, `.mpc`, `.mp+`, `.mpp`
and `.spx` files in your library folders. Back up the index as above before updating if you may want
to go back, as older builds cannot open it anymore.

From `0.1.0-alpha.30` on, the refresh after the first start adds the `.tta`, `.tak`, `.rf64` and
`.bw64` files in your library folders and tries again to read long WAV recordings and FLAC in Ogg
files. Back up the index as above before updating if you may want to go back, as older builds cannot
open it anymore.

From `0.1.0-alpha.31` on, the first refresh adds `.wma` files and reads the tags of `.asf` and
`.wmv` files already in the library. It also tries again to read FLAC, Ogg and MP3 files that
earlier builds listed as damaged. Your lists in **Tag Mapping** get the new Windows Media fields
as **Default**, including lists you have changed. Back up the index as above before updating if you
may want to go back, as older builds cannot open it anymore.

From `0.1.0-alpha.34` on, the first start upgrades the index. The next refresh reads the tags of
[QuickTime and AVI files](#quicktime-and-avi-files) already in the library. Your files, playlists,
column layouts and values that only the library has stay in place. Older builds cannot open the
upgraded index. If you may want to go back, [back it up before updating](#installing-a-test-build).

From `0.1.0-alpha.37` on, the first start upgrades the index for
[subtracks](#recordings-with-subtracks), and the next refresh finds the CUE sheets beside your
files. What stays in place is the same as with `0.1.0-alpha.34`. Older builds cannot open the
upgraded index.

From `0.1.0-alpha.38` on, the first start upgrades the index for chapters, and the next refresh
reads M4A files and other files with chapters again. The same as above stays in place, and older
builds cannot open this index either.

From `0.1.0-alpha.39` on, the same goes for the musicians in ID3 tags: the first start upgrades the
index, and the next refresh reads the files that list them again.

From `0.1.0-alpha.41` on, this also goes for links to the artist or to a shop in ID3 tags, as a tag
can have several of them. From `0.1.0-alpha.42` on, it goes for the pictures in Matroska and WebM
files.

If you update from `0.1.0-alpha.4`, use **Force refresh** once: the sort orders that later
builds find in M4A files show once those files are read again. After an update from
`0.1.0-alpha.3`, the library folders are in **My Library**, and the tag columns stay empty
until every file has been read again in the background, as a first refresh does. This writes
no audio file.

To remove the build, delete these installed files and its documentation directory. If an AppImage
has put its own entry in the application menu, leave out the second and third line, which are its
files:

```sh
rm -f ~/.local/bin/media-organizer \
  ~/.local/share/applications/io.github.viell_dev.MediaOrganizer.desktop \
  ~/.local/share/icons/hicolor/scalable/apps/io.github.viell_dev.MediaOrganizer.svg
rm -r ~/.local/share/doc/media-organizer
```

### Builds with the former name

Up to `0.1.0-alpha.26`, the program and its folders on Linux were called `slop-media-organizer`. The
first start of a newer build renames `~/.local/share/slop-media-organizer` and
`~/.config/slop-media-organizer`, or their `$XDG_DATA_HOME` and `$XDG_CONFIG_HOME` equivalents, to
`media-organizer`. The library, the playlist and the settings in them stay as they are. If both cannot
be renamed, for example because another program has a folder with the new name, neither is, and the
app goes on with the former ones.

If you use the tarball, the program and the menu entry of the older build are still there after an
update, and would open that one. Delete them:

```sh
rm -f ~/.local/bin/slop-media-organizer \
  ~/.local/share/applications/io.github.viell_dev.SlopMediaOrganizer.desktop \
  ~/.local/share/icons/hicolor/scalable/apps/io.github.viell_dev.SlopMediaOrganizer.svg
rm -rf ~/.local/share/doc/slop-media-organizer
```

Desktops know the app as `io.github.viell_dev.MediaOrganizer` now. If you had pinned it, or have a
shortcut or a rule for its window under the former name, set that up again.

If you start an older build after that, it makes new folders with the former name and an empty
library, which newer builds leave alone. If the folders were not renamed, it says that it cannot
open the library. To go back to it for good:

1. Close the app, with all of its versions.
2. If the library is in `~/.local/share/media-organizer`, give this folder and
   `~/.config/media-organizer` the former name again. If an older build has made new ones with that
   name since, move those away first.
3. Put the copy of the library index that you made before the update in place of the converted one.
4. Install the older build. Tarballs up to `0.1.0-alpha.26` are called
   `slop-media-organizer-$version-x86_64-linux.tar.gz`.

### Forgetting the library

To also forget the library, the playlist, the column layouts and the volume, close
the app and delete `~/.local/share/media-organizer` and `~/.config/media-organizer`, or their
`$XDG_DATA_HOME` and `$XDG_CONFIG_HOME` equivalents, unless they belong to another program. If there
are folders with [the former name](#builds-with-the-former-name), delete those as well, as the app
would use them again. This leaves audio files alone.

### Windows

You need Windows 11, or the last version of Windows 10 (22H2), on an x86-64 processor. The builds
are tested on Windows 11 and Windows Server 2025. They have all libraries that the app needs. There
is an installer and a `.zip`, with the same files and the same library and settings.

The builds are not signed, and few people have downloaded them, so there can be two warnings:

- **Edge** holds the download back. Point at it in the list of downloads and choose **⋯** → **Keep**,
  then the arrow beside **Delete** → **Keep anyway**.
- **Windows** says that it protected your PC when you start the file. Choose **More info** and **Run
  anyway**.

Windows 11 with **Smart App Control** turned on does not start them.

#### The installer

Download `Media_Organizer-x86_64-setup.exe` from the [Releases
page](https://github.com/viell-dev/slop-media-organizer/releases) and open it. It installs the app
for you alone, in `%LOCALAPPDATA%\Programs\Media Organizer` or a folder that you choose, and does
not need an administrator. It adds **Media Organizer** to the Start menu and changes nothing else in
Windows. To check the download first, compare it with the `.sha256` file beside it on the Releases
page, as [below](#the-zip) for the `.zip`.

<a id="updates-on-windows"></a>**Updates.** The app looks for newer versions and shows what is new
[as the AppImage does](#updates), and **Updates** in **Settings** checks at once or turns that off.
**Update** downloads the installer of the new version and checks that it is complete. The app has to
be closed to install it, so that waits until you choose **Restart Now**: the app closes, the
installer shows its progress and opens the app again. If you choose **Later**, **Restart to Update**
stays in the title bar. If you close the app without it, nothing is installed, and the app offers
the version again the next time.

Versions up to `0.1.0-alpha.28` do not look for newer ones. To update from those, or by hand at any
time, open the installer of the newer version. If the app is open, the installer closes it as its
own close button does. If the tag editor is open, or files are being saved or renamed, the app stays
open. The installer then says so, and changes nothing until you have finished and choose **Retry**.
If an update fails halfway, for example because the disk is full, open the installer again before
you start the app.

To go back, open the installer of the older version. The notes on [earlier versions](#the-tarball)
say when older builds cannot open the library any more. They are true for Windows as well.

To remove the app, use **Installed apps** in the Windows settings. This asks whether to delete [the
folder with your library](#your-library-on-windows), playlist and settings too, and keeps it unless
you say **Yes**. It leaves files in other places alone, such as your music.

To install without any questions, add `/VERYSILENT /SUPPRESSMSGBOXES` in a terminal. If the app
cannot be closed then, the exit code is 7 and nothing has changed. `/DIR="D:\Media Organizer"`
chooses the folder for the first installation. To move the app later, remove it first. Inno Setup,
which the installer is made with, has [more of these
options](https://jrsoftware.org/ishelp/topic_setupcmdline.htm).

#### The .zip

Download `Media_Organizer-<version>-x86_64-windows.zip` and the matching `.sha256` file from the
[Releases page](https://github.com/viell-dev/slop-media-organizer/releases). To check the download,
substitute the version in PowerShell. The last line says `True` if it is intact:

```powershell
$archive = "Media_Organizer-0.1.0-beta.1-x86_64-windows.zip"
(Get-FileHash $archive).Hash -eq (Get-Content "$archive.sha256").Split()[0]
```

Unpack the whole file to a folder that is to stay, and start `bin\media-organizer.exe` in the folder
that comes out of it. The app needs the other files beside it, so pin it to the Start menu or make a
shortcut instead of moving it. Windows shows the name of the app in its media controls only if you
use the installer.

The app offers newer versions [as an installed one does](#updates-on-windows), but only says where
to download them. To update, close the app, unpack the newer build and delete the folder of the old
one. A pinned app or a shortcut has to be made anew, as the folder has the version in its name. Do
not unpack one build over another, as old libraries would stay. To change to the installer, close
the app, install it and delete the folder. To remove the app, delete its folder.

#### Your library on Windows

The library, the playlist and all settings are in `%LOCALAPPDATA%\media-organizer`, and stay there
when you update. The notes above about what the first start of a newer build converts are true for
Windows as well. To forget the library, the playlist, the column layouts and the volume, delete that
folder while the app is closed. This leaves audio and video files alone.

Screen readers cannot read the app on Windows, as the GTK in the package was built without that.

#### Editing MP3 tags in Windows Explorer

Change the tags of MP3 files in this app or in another tag editor, and not in the **Properties**
window of Windows. If you change something there, such as the title or the stars, Windows also
writes the other tags again and [damages some of
them](https://github.com/viell-dev/slop-media-organizer/issues/427). That happens to the MP3 files
of every program:

- **Ratings of this app, ReplayGain and custom tags** lose their values, and so do other fields that
  start with `TXXX:`. **Tag Mapping** shows which tags have such fields.
- **People with a role**, such as producers, lose their names.
- **Comments and lyrics** become empty if they are stored as UTF-8, and Windows does not show those
  either. From `0.1.0-alpha.31` on, the app stores new and changed ones so that Windows shows and
  keeps them. Those from older versions and other programs stay as they are until you change them.
- **Pictures** get extra bytes at their start if their description is stored as UTF-8, even if it is
  empty, and most programs do not show them then. This app does, and [**Edit Pictures**](#pictures)
  can repair them. The app stores new pictures so that Windows keeps them. Only a description with
  letters such as `ä` or `é` is safe for just one change in Windows.

Looking at the properties changes nothing. FLAC, M4A and WMA files keep all their tags. Apart from
pictures, the app cannot bring lost values back. [Calculate ReplayGain](#calculate-replaygain)
again, and enter the rest again or copy the files from a backup.

## Development

Install [Rust through rustup](https://rustup.rs/) and your platform's native linker
and build tools. The repository pins Rust 1.100.1 with Clippy, rust-analyzer, and
rustfmt in `rust-toolchain.toml`; rustup installs them when you run Cargo here. The
crate uses edition 2024. Install `pkg-config`, GTK 4.14 or newer and the library of the
[mpv](https://mpv.io/) player, version 0.37 or newer, including their development
headers (`libgtk-4-dev` and `libmpv-dev` on Ubuntu). `Cargo.lock` is committed for
reproducible application builds.

```sh
git clone https://github.com/viell-dev/slop-media-organizer.git
cd slop-media-organizer
cargo run --locked
```

The root package is the GTK application. The Cargo workspace includes the tag library
and its companion crates under [`crates/`](./crates/README.md).

On Windows, GTK, mpv and the linker come from [MSYS2](https://www.msys2.org/). Install it, and then
these packages in its shell:

```sh
pacman -S --needed mingw-w64-clang-x86_64-{clang,lld,llvm-tools,librsvg,pkgconf,gtk4,mpv}
```

Rust needs the toolchain that links programs in the same way as MSYS2's CLANG64 environment. Do the
rest in PowerShell, not in the shell of MSYS2, which gives programs rights that an app does not have
otherwise:

```powershell
$env:PATH = "C:\msys64\clang64\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = "1.100.1-x86_64-pc-windows-gnullvm"
rustup toolchain install $env:RUSTUP_TOOLCHAIN --component clippy,rustfmt --force-non-host
cargo run --locked
```

### Verification

On Linux, install `acl` for `setfacl` and use storage with POSIX ACL and user attribute
support. Tests play files without a sound. The tag library's tests check written files
with `ffmpeg` and `ffprobe` (the `ffmpeg` package), and with `opusinfo` (`opus-tools`)
when it is installed. MSYS2 has these for Windows as `mingw-w64-clang-x86_64-ffmpeg` and
`mingw-w64-clang-x86_64-opus-tools`. Some tests make symbolic links, for which Windows needs its
Developer Mode turned on. Run the same checks as CI:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --all-features --locked
cargo test --doc -p media-organizer --locked
cargo doc --workspace --no-deps --all-features --locked
```

Run the GTK smoke test with Xvfb (requires `xvfb` and `xauth` on Ubuntu) or
on a GTK display using the same command without `xvfb-run -a`:

```sh
GTK_A11Y=test G_DEBUG=fatal-criticals dbus-run-session -- xvfb-run -a \
  cargo test --locked --bin media-organizer gtk_smoke -- --ignored
```

`dbus-run-session` (the `dbus-daemon` package) gives the test a session bus of its own, so
that your media keys and the desktop's player controls do not see it.

On Windows, it needs a session with a screen that is not too small, such as one with 1920 × 1080
pixels:

```powershell
$env:G_DEBUG = "fatal-criticals"
cargo test --locked --bin media-organizer gtk_smoke -- --ignored
```

The test has several parts, such as `library` and `playing`, which
[tests.rs](./src/ui/canvas/imp/tests.rs) lists. To run one alone, or all of them at the same time,
each on a display of its own, name it in `GTK_SMOKE_PART`.

CI checks the workspace on Linux and Windows, the target platforms for now, with Rust and
Rustdoc warnings treated as errors. It runs on Ubuntu 24.04, which has the oldest
supported GTK, and on GitHub's latest Ubuntu and Windows images. On Windows, it also makes the
package, and tests the window with only the libraries in there. Jobs of their own build the
[AppImage](./RELEASING.md#what-is-in-the-appimage) and start it on several distributions, and run
the tests with the libraries in it. The application enables Clippy's default and pedantic groups and
leaves the nursery and restriction groups disabled. The imported crates use their upstream lint
configuration.

To update a source checkout, use `git pull --rebase` and rerun the checks.
Remove the clone to remove a source checkout.

## Contributing and reporting problems

Read [CONTRIBUTING.md] for verification and contribution rules.
Report build problems through [GitHub issues](https://github.com/viell-dev/slop-media-organizer/issues),
including the revision, operating system, `rustc --version`, command, and output.
Use the [security policy] for security-sensitive reports.

<!-- The test builds have this file without those two. -->
[CONTRIBUTING.md]: https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md
[security policy]: https://github.com/viell-dev/slop-media-organizer/blob/main/SECURITY.md

## License

Licensed under the [GNU General Public License](./LICENSE), version 3 or (at your
option) any later version (`GPL-3.0-or-later`).

The modified Lofty crates use MIT OR Apache-2.0. See their
[provenance and licenses](./crates/README.md).

Test builds come with the license texts of all third-party code in the program:
`THIRD-PARTY-LICENSES.txt` for the crates and `RUST-LIBRARY-COPYRIGHT.html` for the Rust standard
library. The tarball installs them in `~/.local/share/doc/media-organizer`. The AppImage has
them in `usr/share/doc/media-organizer`, with those of each library inside in `libraries`, and
`--appimage-extract` unpacks it into a folder. The archive whose name ends in `-appimage-sources.tar`
beside it on the Releases page has the source code of those libraries whose licenses ask for it.

On Windows, the texts are beside the README, with `LIBRARIES.txt`, which lists the libraries in the
package, and their licenses in the folder `licenses`. The file ending in `-windows-sources.zip` in
the same release has the sources.

# Settings

Every setting of the app, page by page, with what it is at first. Open the window with
**Settings** above the files, or with Ctrl+Comma. It opens once the library has opened, and not
while a tag editor is open.

- **Apply** uses your changes at once and keeps them. **Cancel** or Escape closes the window
  without those that you have not applied.
- **Reset Page** puts the settings of the page in view back to what they were at first. That
  waits for **Apply** too.
- No setting changes a file. What the pages under **Advanced** say counts from the next save.

[Folders and files of the app](./app-files.md) says in which files the settings are.

## Views

### Appearance

A choice shows at once, in all windows, and **Cancel** takes it back.

| Setting                  | At first                                  | What it is                                                                                                                                                                                                                                                                            |
| ------------------------ | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Theme**                | **Media Organizer**                       | **Media Organizer** has the colors of the app, **GTK (built-in)** the look that comes with GTK, and **System (desktop theme)** the theme that your desktop has for GTK apps. On Windows, the last one is the look of GTK, unless you put a style sheet into `%LOCALAPPDATA%\gtk-4.0`. |
| **Color mode**           | **System (desktop preference)**           | **Light**, **Dark**, or what your desktop has, also when that changes in the evening                                                                                                                                                                                                  |
| **Language**             | **System language**                       | The language of the app. **Apply and Restart** closes the app and opens it again in the language that you chose. After **Apply**, it takes effect the next time the app starts. A copy that only has English does not show this setting.                                              |
| **Show window controls** | On, except on Hyprland                    | The buttons at the end of the title bar, such as the one that closes the window                                                                                                                                                                                                       |
| **Panel colors**         | A color of its own for each of the panels | One of five colors for each panel in the theme **Media Organizer**. The windows of a panel have its color too, as the tag editor has that of **Files**.                                                                                                                               |

If a language says **not checked yet**, agents have translated the app into it, and nobody has read
all of it so far. The app only uses such a language if you choose it, and stays in English with
**System language**. If something reads wrong, [report it](./reporting.md).

If your desktop asks for high contrast, the theme **Media Organizer** uses the high contrast
colors of GTK.

### Navigation

What the [**Navigation** panel](./browsing.md) shows.

| Setting                                   | At first      | What it is                                                                                                               |
| ----------------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------ |
| The list of groups                        | All are shown | The check mark shows or hides a group. **Move Up** and **Move Down**, Alt+Up and Alt+Down, or dragging change the order. |
| **Include subfolders of library folders** | On            | A folder in the panel also lists the files of the folders in it                                                          |
| **Include subfolders under This device**  | Off           | The same for folders that are in no library, which can take long on a network drive                                      |

The last entry that leads to your files cannot be hidden. **Unavailable files** is in the panel
only while there are such files.

### Search

What the [search field](./browsing.md#more-about-searching) looks at.

| Setting                                          | At first                                                                |
| ------------------------------------------------ | ----------------------------------------------------------------------- |
| **Files**                                        | **File name** and **Folder**                                            |
| **Tags**                                         | **Title**, **Artist**, **Album** and **Album artist**                   |
| **Also search custom tags that are added later** | Off: a new [custom tag](./custom-tags.md) is searched once you check it |

**Select All** and **Select None** check and clear every box.

## Tagging

### Tags

The order of the tags, as the search settings, the placeholders for file names and the column
**Only in the library** list them. It is the same order as on **Tag Mapping**. Move a tag or a
whole group with **Move Up** and **Move Down**, with Alt+Up and Alt+Down, or by dragging. Tags that
are hidden on **Tag Mapping** are not in this list. The columns of a table have an order of their
own.

### File Names

For [**Tags from File Name**](./file-names.md).

| Setting                       | At first                           | What it is                                                                                                                                        |
| ----------------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Cleanup rules**             | One rule: replace `_` with a space | What is replaced in a name, or taken from its start or end, before it is read. The rules count from the top down, and the case of a text matters. |
| **Apply cleanup rules**       | On                                 | What the option of the same name in the window starts with                                                                                        |
| **Include parent folders**    | Off                                | The same                                                                                                                                          |
| **Overwrite existing values** | Off                                | The same                                                                                                                                          |

### Renaming Files

The [characters that are replaced](./renaming.md#characters-that-a-name-cannot-have) in the names
of files and folders. At first, each character that Windows, macOS or Linux does not allow in a
name becomes `_`. The check mark turns a replacement on or off, except for those that your own
system needs, and **Add** makes one for a text of your own.

### Converting Files

For [**Convert Files**](./converting.md).

| Setting                 | At first                       | What it is                                                                    |
| ----------------------- | ------------------------------ | ----------------------------------------------------------------------------- |
| **FFmpeg**              | **The one that the app finds** | The program that converts, or **This file** for one that you choose           |
| **Folder for Programs** |                                | A folder of the app where it also looks for FFmpeg. **Open Folder** shows it. |
| **Formats**             |                                | The formats that the chosen program can make, to look at                      |

### Splitting

Where the tag editor [divides a text](./several-values.md#choose-where-a-text-is-divided) into names
or values. Nothing is split before you ask for it there.

| Setting                            | At first                                           | What it is                                                                                           |
| ---------------------------------- | -------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| **Joiners of artists**             | The usual texts, such as ` feat. `, ` & `, ` and ` | The texts between two artists. Spaces count and are shown as `␣`. The longer of two that fit counts. |
| **Replace with**                   |                                                    | Another spelling for a joiner                                                                        |
| **In sort orders**                 | On, but off for the comma                          | Whether the joiner also separates artists in **Artist sort** and **Album artist sort**               |
| **Replace joiners when splitting** | Off                                                | Whether a split writes the other spellings into the tag                                              |
| **Separate at each character**     | `;`, `/` and `\|`                                  | The characters between two values of other tags, such as **Genre**                                   |
| **Split at line breaks**           | On                                                 | Whether a line break is between two values, too                                                      |
| **Split at NUL characters**        | On                                                 | The same for a character that some programs put between values, shown as `␀`                         |
| **Never split**                    | Many well-known names                              | Names that stay whole in every tag, such as _Earth, Wind & Fire_ and _AC/DC_                         |

### Subtracks

**Where new subtracks are saved** is **In the tags of the audio file** at first. The other choice
is **In a CUE file beside it**. It counts for a file that has no
[subtracks](./subtracks.md#mark-the-songs-of-a-recording) yet, and the window for them can still
change it for one file. It also counts where a save [moves a list of
Helium](./subtracks.md#choose-what-happens-to-lists-in-the-tags).

## Playback

### Audio

| Setting                                                   | At first  | What it is                                                                                      |
| --------------------------------------------------------- | --------- | ----------------------------------------------------------------------------------------------- |
| **ReplayGain**                                            | **Off**   | **By track** or **By album** [plays songs equally loud](./sound.md#play-all-songs-equally-loud) |
| **Crossfade**, the length                                 | 5 seconds | How long two songs play [over each other](./sound.md#between-two-songs), from 1 to 15 seconds   |
| **Also between songs that follow each other on an album** | Off       | Whether an album that you play in its order is crossfaded too                                   |

The length does not turn the crossfade on. That is the button in the player bar, and it is off
at first.

## Advanced

Both pages are [locked the first time](./metadata.md#open-the-page). Unlocking them needs no
**Apply**, and neither **Cancel** nor **Reset Page** locks them again.

### Metadata in Files

[What a save changes in a file](./metadata.md) explains this page.

| Choice              | At first for                                                                                                                                                                                                       |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Read and write**  | ID3v2 in MP3, AAC, TTA, AIFF, WAV and DSD files, RIFF INFO in WAV files, Vorbis comments, MP4, Matroska and Windows Media in songs and videos, APEv2 in WavPack, Monkey's Audio, Musepack and TAK files            |
| **Read and update** | APEv2 and ID3v1 in MP3, AAC and TTA files, the text chunks of AIFF files, and the text of DSDIFF files                                                                                                             |
| **Read only**       | Lyrics3 in MP3, AAC and TTA files, ID3v1 in WavPack, Monkey's Audio, Musepack and TAK files, RIFF INFO in AVI files, and all metadata that does not belong in its file format, such as an ID3v2 tag in a FLAC file |

| Setting                        | At first    | What it is                                                                          |
| ------------------------------ | ----------- | ----------------------------------------------------------------------------------- |
| **Version that a save writes** | **ID3v2.4** | **ID3v2.3** for old players, or **The version that the file has**                   |
| **Remove all unmapped fields** | Off         | Whether a save deletes every field that no tag has from the metadata that it writes |

Lyrics3, ID3v1 outside of MP3, AAC and TTA files, RIFF INFO in AVI files and metadata that does
not belong can only be read, removed or ignored.

### Tag Mapping

[Where tags are stored](./tag-mapping.md) explains this page, and
[Fields of each tag](./tag-fields.md) lists what each tag has at first.

- These groups are **Hidden** at first: **Links & series**, **MP3Gain**, **iTunes playback**,
  **CD identifiers**, **iTunes Store IDs** and **AcoustID**.
- **Private frames** and **Unique file identifiers** are always hidden, as they have no value to
  show in a column.
- **Reset Page** puts the fields of every tag back, except those that a custom tag uses. It keeps
  custom tags, the order, and which tags are hidden.

## App

The first two pages are only there in the copies of the app that can use them. **About** is in
every copy.

### Application Menu

Only in the AppImage. **Show in the application menu** is off at first. It adds the app to the
menu of your desktop, for you alone. [Install](./install.md) has more about it.

### Updates

In every package except the archive for Linux. The page says which version you have, and **Check for
Updates** looks for a newer one at once. With the `.deb`, the `.rpm` or the `.zip`, the app links to
the [download](./packages.md).

**Check automatically** is on at first: the app then looks when it starts, and once a day while it
is open. It asks GitHub for the list of versions, and sends nothing about your library. A new
version is only installed if you choose that.

**Versions to offer** is on **Stable** at first. It says how finished a new version has to be:

| Choice                 | Offers                                                                        |
| ---------------------- | ----------------------------------------------------------------------------- |
| **Stable**             | Only finished versions                                                        |
| **Release candidates** | Also versions that become the next stable one if nobody finds a fault in them |
| **Betas**              | Also versions that have all that is planned, but still need testing           |
| **Alphas**             | All versions, as soon as they are there. Alphas have had the least testing    |

**Betas** and **Alphas** are only in the list once you have unlocked the advanced settings, on
[Metadata in Files](./metadata.md#open-the-page). Before you choose one of them, make [a
backup](./app-files.md#back-up-move-start-anew) of your library, and of the music that you edit with
the app.

If you have a test version that is less finished than your choice, the page says so. The app then
[offers newer ones of it](./packages.md#which-version-an-update-gets) until there is one of your
choice.

### About

The name and the version of the app, as text that you can select and copy, for example into a
report. **Open Guide** opens this guide in your browser, as F1 does in every window of the app.
**Report a Problem** opens [Problems and reports](./reporting.md). The last line names the license
of the app. The page has no settings, so **Reset Page** is gray there.

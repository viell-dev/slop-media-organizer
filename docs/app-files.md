# Folders and files of the app

The app keeps what it knows and what you have set apart from your music, in folders of its own.
This page says what is where, for a backup, for a move to another computer, or to start anew.

## The folders

| System  | Your library and your playlist                              | Your settings                                            |
| ------- | ----------------------------------------------------------- | -------------------------------------------------------- |
| Windows | `%LOCALAPPDATA%\media-organizer`                            | The same folder                                          |
| Linux   | `~/.local/share/media-organizer`, or under `$XDG_DATA_HOME` | `~/.config/media-organizer`, or under `$XDG_CONFIG_HOME` |

On Windows, type the path into the address bar of the Explorer to open the folder.

## The library and the playlist

| File or folder    | What it has                                                                                                                                                                                                                                                                                                  |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `library.sqlite3` | The library: your library folders, the files in them with their tags, [what only the library knows](./library-only.md), your custom tags, and your choices on the pages under **Advanced** in [**Settings**](./settings.md#advanced). Files beside it whose names start with `library.sqlite3` belong to it. |
| `library-before-update.sqlite3` | A copy of the library from before an update changed its form, with which you can [go back to an older version](./packages.md#go-back-to-an-older-version). The app deletes it after 30 days. |
| `playlist.m3u8`   | The playlist, in a format that other players open too                                                                                                                                                                                                                                                        |
| `programs`        | A folder where you can put an FFmpeg of your own, for [converting](./converting.md#the-program-that-converts)                                                                                                                                                                                                |

## The settings

All of these are text files. The app writes them, and reads them when it starts.

| File                    | What it has                                                                         |
| ----------------------- | ----------------------------------------------------------------------------------- |
| `settings.ini`          | Everything else in [**Settings**](./settings.md)                                    |
| `library-columns.ini`   | The columns of the **Files** panel                                                  |
| `playlist-columns.ini`  | The columns of the **Playlist** panel                                               |
| `columns.ini`           | The columns of the tag editor                                                       |
| `column-presets.ini`    | Your [presets](./columns.md) for columns                                            |
| `computed-columns.ini`  | The [columns that put tags together](./columns.md#a-column-that-puts-tags-together) |
| `panels.ini`            | Which panels are shown, and how large they are                                      |
| `player.ini`            | The volume, and what the buttons of the player and the equalizer are set to         |
| `equalizer-presets.ini` | Your presets for the equalizer                                                      |
| `rename.ini`            | Your templates for [**Rename Files**](./renaming.md#your-own-templates)             |
| `converting.ini`        | Your choices in **Convert Files**                                                   |
| `wizard.ini`            | Your templates for [editing one file at a time](./wizard.md)                        |

If `settings.ini` has a line that the app cannot read, the settings below that line are as they
were at first. The next time the app writes the file, it keeps a copy of the old one beside it as
`settings.ini.damaged`.

On Windows, a backup or another program can keep one of these files from the app for a moment. The
app waits up to three seconds for it. If that is not enough when the app starts, it uses the first
settings in place of those in the file, and leaves the file as it is until you start the app again.
If the library can only be read then, it can be changed again once the other program is done. If it
cannot even be read, the app says that it could not be opened. Start the app again in that case.

## Back up, move, start anew

Close the app before any of these.

- **A backup** is a copy of the folders. For the library alone, copy `library.sqlite3` with all
  files beside it whose names start with `library.sqlite3`. To bring a backup back, put the files
  in their place again.
- **On another computer**, the settings files work as they are. The library lists your files by
  where they are, so it only fits if the music is in the same folders there. Otherwise, add your
  music again, and the app reads the tags from the files. Your custom tags and your choices under
  **Advanced** are in the library, so make them again there too, before you save tags.
- **To start anew**, delete the folders. The app then opens as on the first day. Your music files
  stay as they are.

## Files that the app puts beside your music

- **A CUE file** beside a recording, if you save its
  [subtracks](./subtracks.md#mark-the-songs-of-a-recording) there.
- **The folder `incoming`** in a library folder, for
  [new files](./renaming.md#new-files-wait-in-the-folder-incoming).
- **A copy** named `~media-organizer-….tmp`, with a `.lock` file, if a save was interrupted, or
  another program had the copy open. [Known limits](./limits.md#editing-and-saving) says how they
  go, and when the copy is all there is of a file.

Everything else that the app changes in your music folders is what you ask for: a save, a rename,
a conversion, a rip or a delete.

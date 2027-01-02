# Known limits

What the app does not do, and the numbers where something ends. Each entry names the page that
has more. [Supported formats](./formats.md) has the limits of single file formats.

## The library

- **A list shows at most 1,000,000 files.** A folder or a tag with more lists none, and the
  heading asks you to choose something smaller.
- **A refresh does not see a change that left a file with the same size and time.** Turn on
  **Force refresh** for those, which reads every file again.
- **These are left out of a scan:** files whose names start with `._`, as macOS makes them,
  folders of deleted files such as `.Trash` and `$RECYCLE.BIN`, the folder
  `System Volume Information` of Windows, and links to folders. Links to files are followed. On a
  network drive, the folders `#recycle`, `#snapshot` and `@eaDir` of Synology, `@Recycle` and
  `@Recently-Snapshot` of QNAP, and `.recycle` of Samba are left out as well.
- **The library belongs to one computer.** There is no command that takes it to another one.
  [Folders and files of the app](./app-files.md#back-up-move-start-anew) says what a copy of it
  is good for.
- **A folder that several computers use is not locked.**
  [One music folder on several computers](./library-only.md#one-music-folder-on-several-computers)
  says how to work with that.

## Playing

- **The picture of a video needs OpenGL.** Without it, the **Video** panel says so, and the sound
  still plays.
- **The crossfade leaves videos out.** Nothing goes over into a video or out of one.
- **Discs from a shop are mostly copy-protected**, and the app has nothing to undo that.
  [What discs need](./videos.md#what-discs-need) lists what has to be on your system for them and
  for the menus of Blu-ray discs.
- **A music CD in the drive needs the program gvfs on Linux**, with the parts for CDs, which some
  systems have in packages of their own.

## Editing and saving

- **A save needs room for a copy of each file** that it writes, beside the file, and for up to
  four at once. Files of 256 MiB or more are written one at a time.
- **A save refuses a file that is read-only or has several hard links**, and one that
  [another program has changed](./saving.md#when-a-file-is-not-saved) since you opened it.
- **A cell takes up to 65,530 bytes of text.**
- **A picture can have up to 12 MB**, as a JPEG or a PNG file.
- **Videos cannot be converted**, and only FLAC and MP3 files are made.
- **Tags of your own and the choices on Tag Mapping are the same for all library folders.**

If a save, a conversion or a rip is interrupted, it can leave a copy named
`~media-organizer-….tmp` with a `.lock` file beside it. On Windows, they also stay while a scanner
for viruses or another program has the copy open. Refresh the folder in the library on the same
computer, and they go. An empty copy goes when it is a day old.

If the connection to a network drive breaks just when a save replaces a file that is open, such as
the song that plays, the save waits about ten seconds for the drive. If that takes longer, **the
file can be missing from its folder**. The copy has all of it then, with the new tags. It gets the
name of the file when the drive is there again, or with the next refresh of the folder in the
library on the same computer. If you delete or rename that file with another program before that, it
comes back once under its old name. If a file with that name is there by then, such as one from a
backup, that file stays and the copy goes.

On some network drives, Linux cannot replace a file that is open on your computer and on another
one, such as in the players of both. The save waits about ten seconds for them to close it, and then
fails. **The file can go once both have closed it**, and its copy then takes the place in the same
way.

If a copy stays, close the app on every computer that uses the folder. Open the `.lock` file as a
text: if the copy is complete, the name of its file is at the end. If that file is missing, give the
copy its name. If it is there, compare the two, as only the copy can have the tags of the last save.
Keep the one that you want under that name, and delete the other one and the `.lock` file.

## Windows

- **Screen readers cannot read the app**, as the GTK in the package was built without that.
- **Do not change the tags of MP3 files in the Properties window of Windows.** It writes the
  other tags of the file again and damages some: ratings, the values for equal loudness and tags
  of your own lose their values, people with a role lose their names, comments and lyrics that
  another program has stored can become empty, and pictures can stop showing in other programs.
  Looking at the properties changes nothing, and FLAC, M4A and WMA files keep all their tags.
  [**Edit Pictures**](./pictures.md#the-pictures-of-a-file) can repair the pictures. The rest has
  to be entered or calculated again.
- **A file on a network share cannot be replaced while it plays.** A save then gives the old file
  a name such as `Song.flac~old-x7Kp2a`, puts the new one in its place, and removes the old one
  when the song ends. If the computer stops in between and `Song.flac` is missing, refresh the
  folder in the library, and the new file gets that name. You can also give the old file its name
  back. If both are there, check the new file before you delete the old one.
- **The first refresh downloads files that are only in the cloud**, as OneDrive and similar services
  can keep them. The app has to read the tags of each file, so a large collection takes long and
  needs the space on the drive. Later, the files that have not changed can be only in the cloud
  again: the app still lists them, and only downloads one to play, save, convert or delete it. If
  the service is not running, a refresh lists the files that it cannot read, and a later one reads
  them.
- **Start the app again after you add a keyboard layout to Windows.** Until then, AltGr with a
  letter can run a shortcut in place of typing the letter.
- **The theme of the desktop** is the look of GTK there, as Windows has no theme for GTK apps.

## Linux

- **The archive uses the programs of your system**, so it needs FFmpeg for converting, and mpv
  0.42 or later for the menus of discs. The AppImage, `.deb` and `.rpm` have both.
  [Other packages](./install.md#other-packages) has more about the archive.
- **Without a settings portal, the app is light** when **Color mode** follows the system.

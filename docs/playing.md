# Playing music and the playlist

The [quick guide](./quick-guide.md#play-it) played one song, and put a few songs into the playlist
by hand. This page plays a whole album with its music video, and then shows what else the playlist
and the player do.

## Play an album, with its videos

Songs and videos can be in one folder, and they play in one playlist. The album _Paper Maps_ in
the pictures has four songs and, beside them, the music video of its first song.

1. In **Navigation**, right-click the folder of the album.
2. Choose **Play**.

All files of the folder are now in the **Playlist** panel, in the order of the list, and the first
one plays. The playlist goes on by itself from one file to the next, and stops after the last one.
A ▶ beside the number marks the file that it is at.

When the playlist comes to the video, the **Video** panel opens below **Now Playing** and shows its
picture. With the next song, the panel goes away again.
[Videos and discs](./videos.md) has more about it.

![The window while the album Paper Maps plays. The Playlist panel has its four songs and the music video, which is the fifth file and plays. The Video panel on the right shows its picture, and the player says "5/5 · Velvet Static · Signal Fires".](./screenshots/album.png)

**Play** is in the menu of every row of **Navigation** that lists files, so an artist, an album or
a genre plays in the same way. If the playlist already has files, **Play** puts the new ones after
the file that plays now, or in front of all others if nothing plays, and the rest follows after
them. **Add to Playlist** in the same menu adds the files at the end and does not start them.

## Add files from the list

You know Ctrl+Enter, which adds the selected files at the end of the playlist. Ctrl+Shift+Enter
adds them after the file that plays now, so that they come next. Both are also in the menu that a
right-click on the files opens, as **Add _n_ Files to Playlist** and **Play _n_ Files Next**.

The playlist can have any file that the app plays, also one outside the library, and the same file
more than once. It keeps a file that the library no longer has.

## Open files from Explorer or a file manager

Right-click a song or a video in Explorer, or in the file manager of your Linux desktop. Choose
**Open with** and then **Media Organizer**. The file plays in the app, which starts if it is not
open. It does not become a part of your library, and nothing in it changes.

If the playlist has files, the app asks whether to replace them:

- **Replace** takes them out and plays the opened files.
- **Keep** plays the opened files now and leaves the others after them.
- **Cancel** changes nothing.

To have a double-click open the app, make it the default for the files. It never does that by
itself, but some systems choose it for a type of files that has no default yet.

- **On Windows**, choose **Open with** and **Choose another app** for a file, then **Media
  Organizer** and **Always**. To do so for other types as well, open **Settings** of Windows, then
  **Apps**, **Default apps** and **Media Organizer**.
- **On Linux**, the properties of a file or the settings of your desktop have the default for its
  type.

Several files play in the order in which the file manager shows them.

On Windows, several files at once only open with the default app: select them and press Enter.
Explorer opens up to 100 files like that, and does nothing if there are more. If it does not sort
them by name, the one that you selected last plays first. For a whole folder, use **Play** in
**Navigation**.

A folder that you open with the app is added to your library and shown there.

Windows knows the app if you have [installed](./install.md#windows) it, and Linux desktops do if it
is in their [application menu](./install.md#linux).

## A song in between

A double-click on a file in the **Files** panel plays it at once, and does not add it to the
playlist. The playlist waits for it. After that file, it goes on with the file that follows the
interrupted one. To hear the interrupted file from its start instead, use the button for the
previous file while the other one still plays.

## The buttons of the player

The four large buttons have keys as well: Ctrl+B for the previous file, Ctrl+P for play and pause,
Ctrl+Shift+P for stop, and Ctrl+N for the next file. Space plays and pauses too, J and L go 10
seconds back and forward, and [I and K change the volume](./keyboard.md#the-player). Below the
buttons is a row of small ones. Hold the pointer over one to see what it is set to.

- **Shuffle** (Ctrl+U) plays the files of the playlist in a random order, each of them once. The
  playlist itself stays in its order.
- **Repeat** (Ctrl+L) goes from off to **the playlist**, which starts over after its last file,
  then to **this file**, and back to off.
- **Crossfade** and **Equalizer** change how the music sounds. They are described under
  [Sound](./sound.md).
- **Visualizer** opens a panel with a picture that moves with the music. While a video plays, the
  same button shows and hides the picture of the video.

## Change the playlist

- **Put files in another order:** drag the selected files to another place, or press Alt+Up and
  Alt+Down. **Randomize Order** in the menu of a right-click mixes all files for good, where
  **Shuffle** only plays them mixed.
- **Sort it:** a click on a column heading sorts the playlist as it sorts the files. This only
  changes what you see. The numbers at the start of the rows still say in which order the files
  play.
- **Take files out:** select them and press Delete. **Clear Playlist** in the menu of a
  right-click takes out all of them. Neither does anything to the files on your drive.

The playlist is kept when you close the app. At the next start it is there again, with the file
that it was at, and waits for you to play it.

## Lyrics

If a song has lyrics in its tags, the **Now Playing** panel shows them below the other tags. Where
the lyrics have a time for each line, the line that is sung stands out, and the panel moves along
with the song. Click a line to go to that place in the song. Of very long lyrics, the panel shows the
first 3,000 lines or 64 KB, and says below them that there is more. This changes nothing in the file,
and the tag editor shows all of the lyrics in its tags.

![The lyrics of the song Salt Road in the Now Playing panel, eight lines under the heading "Lyrics". The first line, which is sung at the moment, stands out from the others.](./screenshots/lyrics.png)

Lyrics can also be in a file beside the song that has its name and ends in `.lrc`, such as
`02 Salt Road.lrc` for `02 Salt Road.mp3`. The panel shows them if the song has no lyrics in its
tags, or if only those of the file have times, and names the file then.

## The visualizer

The **Visualizer** button opens a panel where the **Video** panel is for videos. The button in the
heading of that panel has the styles: **Bars**, **Wave**, **Fire**, **Mist**, **Star**, **Dots**
and **Whirl**. A right-click on the picture has them too.

## The keys of your keyboard and the controls of your desktop

The keys for play, pause, stop, previous and next on a keyboard or a headset control the app. So do
the player controls that Windows and many Linux desktops show in their panel and on the lock
screen, which also show the title, the artist and the cover. For a file without a cover of its
own, they show a picture named `cover` or `folder` in its folder, such as `cover.jpg`.

The music plays for as long as the main window is open. Closing it ends the music.

## When a file does not play

If the app cannot play a file of the playlist, the file gets a ⚠ in place of its number, and the
playlist goes on with the next one. Hold the pointer over its file name to see the reason. After
three such files in a row the playlist stops, as their drive may not be connected.

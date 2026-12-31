# Videos and discs

A video plays like a song: with a double-click, or from the playlist, where it can stand
[between songs](./playing.md#play-an-album-with-its-videos). This page is about its picture, about
chapters, audio tracks and subtitles, and about DVDs and Blu-ray discs.

## The picture

The **Video** panel opens below **Now Playing** when a video starts, and goes away when it ends.

- **Only hear a video:** close the panel with its ×. It then stays closed for the videos that
  follow, until you open it again with the **Video** button, the last of the small buttons in the
  player.
- **Theater mode**, the button with the frame in the heading of the panel, gives the picture the
  whole window above the player.
- **Fullscreen** gives it the whole screen. Press F11, or double-click the picture. The player
  appears there while you move the pointer.
- **Escape** goes back by one step: from the whole screen to where you were before, and from the
  theater to the panel.

![The window in the dark look and in theater mode. The picture of the music video fills the window from the heading "Video" down to the player.](./screenshots/theater.png)

A click on the picture pauses the video, and another click goes on. In the theater and on the whole
screen, Space pauses as well, and Left and Right go back and forward by 5 seconds.

## Chapters, audio tracks and subtitles

**Video menu**, the button with the list in the heading of the **Video** panel, has what the video
offers. A right-click on the picture opens the same menu.

- **Chapters** goes to a chapter. Marks above the position bar show where the chapters start, and
  in the theater and on the whole screen, Page Up and Page Down go to the chapter before and the
  next one.
- **Audio** is there if the video has several audio tracks, such as a second language.
- **Subtitles** chooses a language, or **Off**.

A video starts with the audio track and the subtitles that the file itself names as its default.

Subtitles can also be in a file of their own beside the video. It needs the name of the video, and
can have a language after it: `Concert.srt` and `Concert.sv.srt` both belong to `Concert.mkv`. A
video with such files starts with subtitles turned on.

## DVDs and Blu-ray discs

A copy of a disc on your drive is one file in the library, with **DVD** or **Blu-ray** in the
column **File format**. The app knows two kinds of copies:

- **An image**, which is one file that ends in `.iso`.
- **A folder** with the folder `VIDEO_TS` of a DVD or `BDMV` of a Blu-ray disc in it. The library
  shows it under the name of the outer folder, such as `Live in Lisbon` for
  `Live in Lisbon/VIDEO_TS`.

A disc cannot store tags. You can rate and tag it like any video, and the library keeps what you
enter.

### Play a disc

The collection in the pictures has _Live at the Lighthouse_, the copy of a DVD with a concert and
an interview.

1. Double-click the disc in the **Files** panel. It plays its main video, which is the longest one.
   Here, that is the concert.
2. Open the **Video menu** in the heading of the **Video** panel.

![The Video panel with its menu open. The menu has Disc Menu, Titles, Theater Mode and Fullscreen. Behind it, the picture shows the menu of the disc with the buttons Concert and Interview.](./screenshots/video-menu.png){width=350}

From here, there are two ways to the other videos of the disc:

- **Titles** lists them with their lengths. A title is one video of a disc. Choose one, and it
  plays from its start to its end. After that, the playlist goes on with its next file.
- **Disc Menu** opens the menu that is on the disc itself. Click one of its buttons in the picture,
  or go to it with the arrow keys and press Enter. Some menus of Blu-ray discs only take the keys.
  Backspace goes back to the video, or on some discs to the menu before.

While you use the menu of the disc, the disc decides what plays next, and it can come back to its
menu after a video. The buttons for the previous and the next file and for stop still belong to the
playlist. While a menu is shown, the position bar has nothing to show.

On a Blu-ray disc, **Disc Menu** starts the disc from its beginning, as a player for discs does. So
warnings and introductions can come before the menu, and many discs do not let you skip them. To
open a menu over a video that plays, choose **Disc Menu** again. On the way back to the main menu,
some discs show a black picture for up to a minute. You can choose a video under **Titles**
meanwhile.

### What discs need

- **Disc menus** come with both Windows packages and with the AppImage, `.deb` and `.rpm`.
  The archive for Linux uses the mpv of your system, which has to be version 0.42 or later for them.
  With an older one, discs still play, and **Disc Menu** is missing.
- **Many Blu-ray menus are programs written in Java.** They only work if Java is installed on your
  computer. Without it, play the videos through **Titles**.
- **Most discs from a shop are copy-protected.** The app cannot remove that. It plays such a disc
  or a copy of it if your system has the library for it: `libdvdcss` for DVDs, and `libaacs` with a
  file of keys, or the program MakeMKV, for Blu-ray discs. If something is missing, the player says
  what. A copy that was made without the protection needs none of these.

[What discs need](./discs.md) in the reference has the details: which Java works and how the app
finds it, where the libraries and the keys go, and what a disc in a drive needs on Linux.

## A disc in the drive

A disc in a drive of your computer is under
[**This device**](./library.md#look-into-a-folder-without-adding-it) in **Navigation**. Click it to
open it, which can take some seconds.

- **A DVD or Blu-ray disc** is one file, and plays like a copy of it.
- **A music CD** has a file for each song. Play them, or put them into the playlist, like other
  songs.
- **A disc with files** works like a folder.

Nothing can be saved on a disc. To get the songs of a CD into your collection, the app can copy
them to your drive as files with tags, which is called [ripping](./ripping.md).

# What discs need

[Videos and discs](./videos.md#dvds-and-blu-ray-discs) shows how to play a DVD or a Blu-ray disc,
and [Rip a CD](./ripping.md) how to copy a music CD. This page has what your system needs for
that, and what to know about a disc in a drive.

## The menu of a disc

**Disc Menu** comes with both Windows packages and with the AppImage, `.deb` and `.rpm`. The
[archive for Linux](./packages.md#the-archive-for-linux) uses the mpv of your system, which has to
be version 0.42 or later and has to know the format of the disc. With the mpv of Ubuntu 24.04, for
example, discs play through **Titles** and have no menus.

## Java for the menus of Blu-ray discs

A Blu-ray disc has one of two kinds of menus. The simpler kind works by itself. The other kind
is a program written in Java, and needs a Java runtime that you install yourself. Java 8, 11, 17
and 21 worked when they were tried. Java 25 did not.

- **On Linux**, install the whole runtime, such as `openjdk-21-jre` on Debian 13. Java needs its
  graphics libraries for a menu. With only a headless runtime, whose package ends in
  `-jre-headless`, the player can wait for the menu without an end.
- **On Windows**, Java has to be a 64-bit one. The app only finds it through the variable
  `JAVA_HOME`, or through the registry keys that Oracle uses, and some installers set neither
  unless you ask for it. In the installer of [Eclipse Temurin](https://adoptium.net/), turn on
  **Set or override JAVA_HOME variable**.
- **With the archive for Linux**, the library libbluray of your system also needs two files of its
  own for Java. In Debian and Ubuntu, they are in the package `libbluray-bdj`. That package can
  bring only the headless runtime with it, so install the whole one as well. The other packages
  have these files.

If Java is still not found, set `JAVA_HOME` to the folder where it is installed before you start
the app. If the archive does not find the two files, also set `LIBBLURAY_CP` to the path of
`libbluray-j2se-<version>.jar`.

Without Java, play the videos of such a disc through **Titles**.

## Copy protection

Most discs that you can buy are copy-protected. The app has nothing that undoes this. It uses
the following libraries if they are on your system, and the player says what is missing if a
disc cannot be opened. A copy that was made without the protection needs none of them.

- **DVDs** need the library `libdvdcss`. A drive only gives out the keys of a DVD if it is set to
  the region of that DVD, and a new drive is set to none. `libdvdcss` then works the keys out by
  itself. That can take half a minute for a title, and it can fail for parts of a disc, whose
  picture is broken then.
- **Blu-ray discs** need the library `libaacs` and a file with keys, `KEYDB.cfg`. Both cost
  nothing, and most Linux distributions have the library. This plays the discs whose keys are in
  the file. Some discs have a second protection, BD+, and need the library `libbdplus` with its
  own data as well.
- **MakeMKV** is the other way for Blu-ray discs, also for those whose keys are in no file. It is
  a program that you have to buy, or that needs a free key which expires. If it is installed, the
  app uses it for the discs that `libaacs` cannot open. Opening a disc takes about a quarter of a
  minute with it. On Linux, it only finds a drive when the kernel module `sg` is loaded:
  `sudo modprobe sg` loads it until the next restart, and a file `/etc/modules-load.d/sg.conf`
  with the line `sg` loads it at every start.

Where the files go:

|                      | Linux            | Windows                                                                        |
| -------------------- | ---------------- | ------------------------------------------------------------------------------ |
| `KEYDB.cfg`          | `~/.config/aacs` | `%APPDATA%\aacs`                                                               |
| The library for DVDs | Your system's    | `libdvdcss-2.dll` in the folder `bin` of the app                               |
| The library for keys | Your system's    | `libaacs.dll`, `libgcrypt-20.dll` and `libgpg-error-0.dll` in the folder `bin` |

On Windows, the libraries need exactly these names. MSYS2, for example, calls the one for keys
`libaacs-0.dll`, so rename it to `libaacs.dll`.

Of these, `libdvdcss` has been tried with the app on Linux and Windows, and MakeMKV on Linux. UHD
discs (4K), which also need a drive that can read them, have not been tried.

## A disc in the drive

A disc in a drive is under **This device** in **Navigation**, with the name that it has or that
your desktop gives it. While the app waits for the drive, the player says **Opening…**.

- **On Linux, this needs the program gvfs**, which GNOME and many other desktops have. Music CDs
  need two parts of it that some systems have in packages of their own, such as `gvfs-backends`
  and `gvfs-fuse` in Debian and Ubuntu. Without gvfs, the app only knows the discs that another
  program has opened, and no music CDs.
- **A music CD** has **CD** as its file format. Some CDs have the names of the album, the artists
  and the songs on them. The others only have numbers, such as `Track 1.wav`, or `Track01.cda`
  on Windows.
- **A CD cannot be added to the library**, as the app knows its songs only by their numbers. For
  the same reason, the playlist plays the song of another CD once you have changed the discs.
- **A CD that has files as well** shows as two discs on Linux, one with the songs and one with
  the files. On Windows, it is one disc with both.
- **A scratched CD** can make the player silent for a moment on Windows. It goes on after that.
  A song whose start cannot be read does not play.

**Rename Files** can copy what is on a disc into a folder, as
[files that cannot be moved](./renaming.md#files-that-cannot-be-moved) are copied. For a music CD,
that gives WAV files without tags, and only on Linux, so [rip the CD](./ripping.md) instead. A DVD
or a Blu-ray disc is copied as a whole, as it is on the disc. The copy of a disc that is
copy-protected still is.

## Discs in the library

- **On Linux, capitals matter in the name of the folder:** a disc only plays if its folder is
  called `VIDEO_TS`, `video_ts` or `BDMV`. A folder that has the files of a `VIDEO_TS` folder
  directly in it works as well.
- **A folder `BDMV` with the recordings of a camera** is not a disc, and its recordings are listed
  as videos.
- **An image with anything else than a disc**, such as a program, is not listed.
- **A DVD image that the player cannot open** was made without the file system UDF. Unpack it
  with another program, and add the folder that has `VIDEO_TS` in it.
- **The columns** show the length and the size of the picture of the main video, and **Size** is
  the size of the whole disc.
- **A refresh reads a disc in a folder again** when its file `VIDEO_TS.IFO` or `index.bdmv` has
  changed. If only other files of it have changed, turn on **Force refresh**.
- **A video of a disc that is shorter than 10 seconds** is not in the list under **Titles**. Those
  are empty, or a logo or a warning.
- **How loud a disc is cannot be calculated**, so ReplayGain does not work for discs.
- **Renaming a disc in a folder** renames that folder.
  [Discs in folders](./renaming.md#discs-in-folders) has the rules.

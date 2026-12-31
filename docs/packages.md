# Other packages and older versions

[Install it on Windows or Linux](./install.md) has the usual way: the installer and the AppImage.
This page is for the other packages, for checking a download, and for going back to an earlier
version. All files are on the [page of the
release](https://github.com/viell-dev/slop-media-organizer/releases/latest).

Every package uses the same [library and settings](./app-files.md), so you can change from one to
another at any time.

## Check a download

Each file of a release has a file beside it that ends in `.sha256`. Download both into one folder
to check that the download is complete.

On Linux, this says `OK` after the name of the file:

```sh
sha256sum --check Media_Organizer-x86_64.AppImage.sha256
```

On Windows, in PowerShell, this says `True`:

```powershell
$file = "Media_Organizer-x86_64-setup.exe"
(Get-FileHash $file).Hash -eq (Get-Content "$file.sha256").Split()[0]
```

## The .zip for Windows

It has the same files as the installer, and changes nothing in Windows.

1. Download the file that ends in `-x86_64-windows.zip`.
2. Unpack all of it into a folder where it can stay.
3. Start `bin\media-organizer.exe` in the folder that comes out of it.

The app needs the other files beside it. So make a shortcut to it, or pin it to the Start menu,
and do not move the program by itself.

- **To update**, close the app, unpack the newer version, and delete the folder of the old one.
  The app tells you about a newer version, but only says where to download it. Do not unpack one
  version over another. The folder has the version in its name, so a shortcut has to be made anew.
- **To change to the installer**, close the app, install it, and delete the folder.
- **To remove the app**, delete the folder.

Windows shows the name of the app in its media controls only if you use the installer, and only then
offers it for [songs and videos](./playing.md#open-files-from-explorer-or-a-file-manager).

## Debian, Ubuntu and Fedora

These packages install Media Organizer for everyone on an x86-64 computer. They include the same
GTK, mpv and FFmpeg as the AppImage. You need administrator rights to install them.

**If you used the AppImage**, turn off **Show in the application menu** in **Settings** under
**Application Menu** before switching. An entry you added for yourself hides the one for everyone.
If you used [the archive](#the-archive-for-linux), remove its copy of the app first. Close the app.
The new copy opens the same library.

Download the file for your system from GitHub. Open a terminal in the folder with the download.

- **Debian 13, Ubuntu 24.04 LTS and 26.04 LTS** use
  [Media_Organizer-x86_64.deb](https://github.com/viell-dev/slop-media-organizer/releases/latest/download/Media_Organizer-x86_64.deb).

  ```sh
  sudo apt install ./Media_Organizer-x86_64.deb
  ```

- **Fedora 44 and 45** use
  [Media_Organizer-x86_64.rpm](https://github.com/viell-dev/slop-media-organizer/releases/latest/download/Media_Organizer-x86_64.rpm).

  ```sh
  sudo dnf install ./Media_Organizer-x86_64.rpm
  ```

The packages are unsigned. You can [check the download](#check-a-download) with the `.sha256` file
beside it. Open **Media Organizer** from the application menu or run `/usr/bin/media-organizer`.

**To update**, close the app, download the new file and run the same install command. The app [tells
you about new versions](./install.md#updates) and links to the releases on GitHub. The updates of
your system do not include these packages. Install new versions to get fixes for the libraries in
them as well.

**To remove the app**, close it and run `sudo apt remove media-organizer` on Debian or Ubuntu, or
`sudo dnf remove media-organizer` on Fedora. Your music, library, playlist and settings stay.

## The archive for Linux

The archive has only the app, which then uses the GTK and the mpv of your system. It needs:

- **GTK 4.14 or later and glibc 2.39 or later**, as Ubuntu 24.04 and Fedora 43 have them.
- **The library of mpv**, `libmpv.so.2`. The app does not start without it. It is in the package
  `libmpv2` on Ubuntu, `mpv-libs` on Fedora and `mpv` on Arch Linux.
- **The program `ffmpeg`**, only for [converting files](./converting.md) and
  [ripping CDs](./ripping.md).
- **mpv 0.42 or later**, only for [the menus of discs](./discs.md).

Download the file that ends in `-x86_64-linux.tar.gz` and its `.sha256` file. In the folder with
both, this checks the archive and unpacks it into `~/.local`:

```sh
sha256sum --check Media_Organizer-*-x86_64-linux.tar.gz.sha256 &&
  mkdir -p ~/.local &&
  tar -xzf Media_Organizer-*-x86_64-linux.tar.gz -C ~/.local
```

Open **Media Organizer** from the application menu of your desktop, or run
`~/.local/bin/media-organizer`. The entry in the menu needs `~/.local/bin` in the `PATH` of your
desktop session.

- **To have the app offered for songs and videos** in your file manager, run
  `update-desktop-database ~/.local/share/applications`. Some desktops find it without that.
- **To update**, unpack the newer archive in the same way, over the files that are there. This
  copy of the app does not look for newer versions.
- **To remove the app**, delete its files:

  ```sh
  rm -f ~/.local/bin/media-organizer \
    ~/.local/share/applications/io.github.viell_dev.MediaOrganizer.desktop \
    ~/.local/share/icons/hicolor/scalable/apps/io.github.viell_dev.MediaOrganizer.svg
  rm -r ~/.local/share/doc/media-organizer
  ```

  If an AppImage has put its own entry into the application menu, leave out the second and the
  third line, which are its files.

## More about the AppImage

- **It needs glibc 2.39 or later**, as Ubuntu 24.04, Debian 13, Fedora 44 and Arch Linux have it.
- **There is one entry in the application menu**, whichever copy of the app it opens. If the
  archive has added it, the page **Application Menu** of **Settings** says what it opens, and
  turning the option on replaces it. Tools such as Gear Lever add entries of their own, so use
  one or the other. If such a tool offers to update the AppImage, leave that to the app.
- **If it cannot mount itself** and you cannot install `fuse3`, start it with
  `--appimage-extract-and-run`. That takes longer.
- **If tooltips look stretched on Wayland**, or a window does not fill its frame, your system has
  only the older of two libraries for NVIDIA graphics cards. Install the newer one,
  `egl-wayland2`, or start the app with the environment variable `GSK_RENDERER=vulkan`.

## More about the installer for Windows

- **To update by hand**, open the installer of the newer version. If the app is open, the
  installer closes it as its own close button does. While a tag editor is open, or files are
  being saved or renamed, the app stays open. The installer says so, and changes nothing until
  you have finished and choose **Retry**.
- **If the installer says that access to a file is denied**, the app was opened while its files
  were being replaced. Close the app, and then choose **Try again** in the installer.
- **If an update fails halfway**, for example because the drive is full, open the installer again
  before you start the app.
- **To install without questions**, add `/VERYSILENT /SUPPRESSMSGBOXES` in a terminal. If the app
  cannot be closed then, the exit code is 7 and nothing has changed.
  `/DIR="D:\Media Organizer"` chooses the folder for the first installation. To move the app
  later, remove it first. The installer is made with Inno Setup, which has
  [more of these options](https://jrsoftware.org/ishelp/topic_setupcmdline.htm).

## Which version an update gets

The app offers the newest version of the kind that you have chosen as [**Versions to
offer**](./settings.md#updates), or a more finished one. With **Betas**, for example, it offers
betas, release candidates and stable versions, whichever is the newest.

If you have a test version, you are never stuck on it. With **Stable** and the version
`1.1.0-alpha.2`, the app offers every newer version of `1.1.0`, so the later alphas, the betas and
the release candidates. Once `1.1.0` or another newer stable version is there, it only offers that
one, and then stable versions from there on.

Up to `0.1.0-beta.2`, there is no such choice: a test version offers the newest one of any kind.

If a new version ever has to be installed in another way, the window of the update says where to
download it.

GitHub answers 60 requests an hour for the list of versions from one address. On a large network,
others can have used those up, and a look for a newer version fails until the hour is over.

## Go back to an older version

A newer version can change the form of the [library](./app-files.md#the-library-and-the-playlist)
the first time it starts. An older version cannot open the library after that, and says so. The
[list of changes](https://github.com/viell-dev/slop-media-organizer/blob/main/CHANGELOG.md) names
the versions that do this.

Before such a change, the app makes a copy of the library, `library-before-update.sqlite3` in
[the folder of the app](./app-files.md#the-folders). There is only ever one: the next change of the
form replaces it, and the app deletes it once it is 30 days old. If the drive has no room for a new
copy, the update goes on without one, and an earlier copy stays. The date of the copy is the day of
the update that it was made for.

To go back:

1. Close the app.
2. Download the older version from its
   [release](https://github.com/viell-dev/slop-media-organizer/releases), and
   [install it](./install.md) as you did the first time, in place of the newer one. With the
   `.deb` or `.rpm`, remove the installed package first and then install the older file.
3. Open it. **If your library is there, you are done**, and nothing is lost. Leave the copy where it
   is.

If it says instead that it cannot open the library, which versions up to `0.1.0-beta.2` do with two
numbers of a “schema version”:

1. Close the app again.
2. Make a new folder anywhere, such as `newer library`. Move `library.sqlite3` into it, and every
   file beside it whose name starts with `library.sqlite3`. They belong together.
3. If there is a copy from the day of the update, rename `library-before-update.sqlite3` to
   `library.sqlite3`. Without one, the older version starts with an empty library: add your folders
   again.
4. Open the app, and look whether your library is there. Only then delete the folder of step 2. With
   the files in it, you can go forward again to where you were.

With the copy, the library is as it was before the update. Files that you have added or changed since
then are read again. What [only the library knew](./library-only.md) and you have changed since then
is lost, and without a copy, all of that is. The same goes for your custom tags and for what you have
set under [**Advanced**](./settings.md#advanced), which the library has too. All other settings stay.

To keep a copy for longer, or to go back further, [make a
backup](./app-files.md#back-up-move-start-anew) before you update.

## Builds up to 0.1.0-alpha.26 on Linux

These builds had another name for the program and its folders, `slop-media-organizer`. The first
start of a newer build gives the folders in `~/.local/share` and `~/.config` the name
`media-organizer`, and the library, the playlist and the settings in them stay as they are.

If you used the archive, the program and the menu entry of the old build are still there, and
would open that one. Delete them:

```sh
rm -f ~/.local/bin/slop-media-organizer \
  ~/.local/share/applications/io.github.viell_dev.SlopMediaOrganizer.desktop \
  ~/.local/share/icons/hicolor/scalable/apps/io.github.viell_dev.SlopMediaOrganizer.svg
rm -rf ~/.local/share/doc/slop-media-organizer
```

Your desktop knows the app as `io.github.viell_dev.MediaOrganizer` now. If you had pinned it, or
have a shortcut or a rule for its window under the former name, set that up again.

## The license texts

The app is under the
[GNU General Public License](https://github.com/viell-dev/slop-media-organizer/blob/main/LICENSE),
version 3 or later. Each package comes with the license texts of everything that is in it:

- **The installer and the `.zip`** have them in the folder `share\doc\media-organizer` of the
  app: `THIRD-PARTY-LICENSES.txt` for the code that the program is built from, `LIBRARIES.txt`
  with the libraries in the package, and their licenses in the folder `licenses`.
- **The AppImage** has them inside, in `usr/share/doc/media-organizer`. Start it with
  `--appimage-extract` to unpack it into a folder.
- **The `.deb` and `.rpm`** install them in `/usr/lib/media-organizer/usr/share/doc/media-organizer`.
- **The archive** installs them in `~/.local/share/doc/media-organizer`.

The release also has the source code of the libraries whose licenses ask for it, in the files
whose names end in `-appimage-sources.tar` and `-windows-sources.zip`.

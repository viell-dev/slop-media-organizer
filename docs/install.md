# Install it on Windows or Linux

::: warning This is a test version
Media Organizer has no stable version yet. Version {{ $frontmatter.version }} is a test build, and
details can still change from one build to the next. It can have defects that its tests have not
found, so keep a backup of the files that you let it change. If something goes wrong, please
[report it](https://github.com/viell-dev/slop-media-organizer/issues).
:::

## Windows

You need Windows 11, or Windows 10 in its last version (22H2).

1. Download
   [Media_Organizer-x86_64-setup.exe](https://github.com/viell-dev/slop-media-organizer/releases/latest/download/Media_Organizer-x86_64-setup.exe).
2. Open the file. The installer puts the app into a folder that you can change. It installs the app
   for you alone, so it does not need an administrator.
3. On its last page, choose **Finish**. The app opens, as **Launch Media Organizer** is turned on
   there. From then on, start it from the Start menu.

Then [add your music](./quick-guide.md#add-your-music).

The installer adds the app and its entry in the Start menu, and changes nothing else in Windows.

### If Windows warns you

The installer is not signed, and few people have downloaded it so far. Because of that, there can
be two warnings:

- **Edge** holds the download back. Point at it in the list of downloads and choose **⋯**, then
  **Keep**. Then choose the arrow beside **Delete**, and **Keep anyway**.
- **Windows** says that it protected your PC when you open the file. Choose **More info**, then
  **Run anyway**.

On Windows 11 with **Smart App Control** turned on, the app cannot be installed.

Screen readers cannot read the app on Windows.

## Linux

The app comes as an AppImage, which is one file with everything in it. It runs on desktops from
2024 or later, such as Ubuntu 24.04, Debian 13 and Fedora 43, and on Arch Linux.

1. Download
   [Media_Organizer-x86_64.AppImage](https://github.com/viell-dev/slop-media-organizer/releases/latest/download/Media_Organizer-x86_64.AppImage)
   into a folder where it can stay, such as `Applications` in your home folder.
2. Allow the file to be run. Your file manager has that in the properties of the file. In a
   terminal, it is this command:

   ```sh
   chmod +x ~/Applications/Media_Organizer-x86_64.AppImage
   ```

3. Open the file.

Then [add your music](./quick-guide.md#add-your-music).

To find the app in the application menu of your desktop, choose **Settings** in the app, then
**Application Menu**, and turn on **Show in the application menu**. If you move the file later,
open it from its new place and turn that on again.

Do not open the file as an administrator, and do not put it where only an administrator can write.
It could not update itself there.

If the app does not start and says that it cannot mount itself, install the package `fuse3`.

## Updates

The app looks for a newer version when it starts, and once a day while it is open. If there is one,
the title bar has an **Update** button. It opens a window that shows what is new.

**Update** in that window downloads the new version and checks that it is complete.

- **On Windows**, the app has to close for the update. **Restart Now** closes it, installs the new
  version and opens it again. With **Later**, the title bar has **Restart to Update** until you
  choose it.
- **On Linux**, the new file takes the place of the old one. It starts the next time you open the
  app, or at once with **Restart Now**.

Your library and your settings stay as they are.

To look for a version yourself, choose **Settings**, then **Updates**, and **Check for Updates**.
**Check automatically** on that page turns off that the app looks by itself. To look, the app reads
the list of releases from GitHub. GitHub sees your IP address and the version of the app, and
nothing else.

## Where the app keeps its own files

The app keeps your library, your playlist and your settings apart from your music:

- **On Windows**, in the folder `%LOCALAPPDATA%\media-organizer`.
- **On Linux**, in the folders `~/.local/share/media-organizer` and `~/.config/media-organizer`.

## Remove it

- **On Windows**, open **Installed apps** in the settings of Windows and remove **Media
  Organizer** there. You are asked whether the folder with your library, your playlist and your
  settings is to go as well. It stays unless you answer **Yes**.
- **On Linux**, turn off **Show in the application menu** if you have used it, and delete the
  file. To remove your library, your playlist and your settings too, delete the two folders named
  above.

Your music stays where it is in both cases.

## Other packages

There are two more packages for those who prefer them: a `.zip` for Windows that needs no
installer, and an archive for Linux that uses the GTK and the mpv of your system. Each file also
has a `.sha256` file beside it, to check that a download is complete. All of them are on the
[page of the release](https://github.com/viell-dev/slop-media-organizer/releases/latest), and the
[notes on installing](https://github.com/viell-dev/slop-media-organizer/blob/main/README.md#installing-a-test-build)
say how to use them.

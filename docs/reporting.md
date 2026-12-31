# Problems and reports

Where to look when something does not work, and how to report a defect.

## Look here first

| What happens                                   | Where it is explained                                                                                                                                           |
| ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows warns about the installer              | [If Windows warns you](./install.md#if-windows-warns-you)                                                                                                       |
| The AppImage does not start                    | [Install on Linux](./install.md#linux)                                                                                                                          |
| Files are missing from the list                | [When files change on your drive](./library.md#when-files-change-on-your-drive) and [A drive that is not connected](./library.md#a-drive-that-is-not-connected) |
| The button with the warning sign counts issues | [Files that the app cannot read](./problems.md#files-that-the-app-cannot-read)                                                                                  |
| A file does not play                           | [When a file does not play](./playing.md#when-a-file-does-not-play)                                                                                             |
| A disc does not play, or has no menu           | [What discs need](./videos.md#what-discs-need)                                                                                                                  |
| A save reports files that were not saved       | [When a file is not saved](./saving.md#when-a-file-is-not-saved)                                                                                                |
| A save changes more than you edited            | [What a save changes in a file](./metadata.md)                                                                                                                  |
| A value has a mark in the corner of its cell   | [What only the library knows](./library-only.md)                                                                                                                |
| Another program does not show a tag            | [Where tags are stored](./tag-mapping.md#write-a-tag-where-another-program-looks-for-it)                                                                        |
| Files could not be renamed or moved            | [Red and yellow names](./renaming.md#red-and-yellow-names)                                                                                                      |
| Something is not possible at all               | [Known limits](./limits.md) and [Supported formats](./formats.md)                                                                                               |

## Report a defect

Defects and wishes are collected as
[issues on GitHub](https://github.com/viell-dev/slop-media-organizer/issues). You need a GitHub
account to write one. Look through the open issues first, as yours may be there already.

A report that can be acted on says:

- **The version of the app.** It is on the page **About** of **Settings**, where you can select
  and copy it. The command `media-organizer --version` prints it too.
- **Your system**: Windows 10 or 11, or the Linux distribution with its version and desktop.
- **Which package** you use: the installer, the `.zip`, the AppImage, the `.deb`, the `.rpm` or the archive.
- **What you did**, step by step, what you expected, and what happened instead.
- **The words of a message**, as the app showed them. In **Library issues**, **Tag editor
  issues** and **Save Information**, select the entries and press Ctrl+C to copy their text.
- **The kind of file**, if it is about certain files: the format, and which program made or
  tagged them. A small file that shows the defect helps most. Attach only files that you may
  share.

Paths and file names can say something about you. Leave out or replace what you do not want to
be public, as everybody can read an issue.

## Report a security problem

Do not write a public issue about something that could harm other users. Use **Report a
vulnerability** on the
[Security page of the repository](https://github.com/viell-dev/slop-media-organizer/security),
which only the maintainers can read. The
[security policy](https://github.com/viell-dev/slop-media-organizer/blob/main/SECURITY.md) says
what to include.

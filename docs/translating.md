---
description: How to translate Media Organizer into a language, try the translation in the app, and get it into a release. No programming is needed.
---

# Translating the app

The texts of the app are written in American English. Each other language is one text file in the
repository, and you can translate it without knowing how to program. British English and Swedish
have a file, and both are drafts. This page is for whoever goes on with one of them, or starts
another language.

## The files

The files are in the folder
[`po/`](https://github.com/viell-dev/slop-media-organizer/tree/main/po) of the repository. Such a
file is called a catalog, and its format is that of GNU gettext, which many programs can edit.

| File                      | What it is                                                                         |
| ------------------------- | ---------------------------------------------------------------------------------- |
| `po/media-organizer.pot`  | The template: every text of the app in English. A script makes it from the code.   |
| `po/sv.po`, `po/en_GB.po` | One catalog for each language: the same texts, each with room for its translation. |
| `po/languages`            | The list of the languages, and who has signed each of them off.                    |
| `po/sv.md`                | The rules and the words of one language, where it has such a page.                 |

You only edit the catalog of your language, and its page with the words. The template is made
again from the code each time a text of the app changes, and that also brings the new texts into
every catalog.

## Which program to use

[Poedit](https://poedit.net/) is free, runs on Linux, Windows and macOS, and shows one text at a
time with its notes. Gtranslator and Lokalize do the same on Linux. A plain text editor works too,
as long as it saves the file as UTF-8.

The lines of the catalogs are not wrapped. Keep them like that, so that a change shows only what
you translated. Poedit does that as long as **Preserve formatting of existing files** in its
preferences is on, which it is at first.

## What a text looks like

In a text editor, each text of the app is a block like this one, with an empty line after it:

```po
#. Translators: {start} is where the chapter starts in the video, as in “4:05”.
#: src/ui/library/video/menu.rs
#, rust-format
msgid "Chapter {number} · {start}"
msgstr "Kapitel {number} · {start}"
```

- `msgid` is the English text. Never change it: the app finds your translation by it. If an
  English text is wrong or unclear, report that as an
  [issue](https://github.com/viell-dev/slop-media-organizer/issues) instead.
- `msgstr` is your translation. While it is empty, the app shows the English text.
- A line that starts with `#.` is a note for you from whoever wrote the text. It says where the
  text is shown, or what a part of it stands for. Poedit shows it as **Notes for translators**.
- The line that starts with `#:` names the file of the code that the text is in. Its name often
  tells which window the text belongs to.
- The line `#, rust-format` only says that the text can have parts in braces. Leave it.

### The same word with two meanings

Some English words need different translations in different places. Such a text has a line with
its context above it:

```po
msgctxt "tag"
msgid "Label"
msgstr "Skivbolag"
```

Here, **Label** is the tag with the company that released an album, and not the caption of a
control. Leave the line `msgctxt` as it is, and translate for the meaning that it names.

### Parts in braces

A name in braces, such as `{number}`, is a place where the app puts something in: a number, the
name of a file, a length. Your translation has to have every one of them, written exactly as in
English. Do not translate the name in the braces. You can move them to where your language wants
them.

Some come in pairs, for words that are shown in bold or as a link. The note says so then. Keep
the first of the pair before the second, around the words that they belong to.

### One and many

A text with a number in it has two English forms, and two translations:

```po
msgid "{count} file"
msgid_plural "{count} files"
msgstr[0] "{count} fil"
msgstr[1] "{count} filer"
```

`msgstr[0]` is for exactly one, and `msgstr[1]` for every other number, also for none. The app
knows only these two forms. If your language needs more of them, or divides the numbers in
another way, open an issue first, as the code has to learn that before the language can be added.

### The underlined letters

An underscore in a text, as in `_Language`, comes before the letter that is underlined in the
window. A user presses <kbd>Alt</kbd> and that letter to go to the control. Put one underscore
into your translation too, before a letter of your own word. It does not have to be the same
letter as in English, but no two controls in the same window should have the same one. A letter
without a tail or an accent is easier to see underlined. Two underscores, `__`, stand for one
underscore that is shown as it is.

### Texts that need another look

When an English text changes a little, its old translation is kept and marked:

```po
#, fuzzy
msgid "All {count} subtrack"
```

The app shows the English text for it until you have read the translation again, corrected it,
and removed the mark `fuzzy`. In Poedit, that is the button **Needs Work**. New texts can be
marked like that as well, with a translation taken from a similar text, which is only a guess.

## What stays as it is

- The name **Media Organizer**.
- Names of file formats and of the fields in files, such as FLAC, ID3v2 and `TPE1`, and names of
  other programs and services, such as FFmpeg and MusicBrainz.
- Names of files and folders that a note tells you to keep, such as `VIDEO_TS`.
- The names in braces, and the dots (·) between the parts of a line.

Some texts are not in the catalog, as they come from GTK, the toolkit that draws the window.
The window for choosing a file is one of them. They are in your language if GTK is translated
into it. What a file, a drive or another program reports is shown as it comes.

## The words of a language

The same thing has to have the same name in every window, and that takes a list. A language can
have a page beside its catalog for it, named after the language, such as `po/sv.md` for Swedish.
It has how the texts are written, for example how the user is addressed and where capitals go,
and a table of the words that come up again and again. Read it before you go on with a language,
and add what you decide. If you start a language, start its page with the first words that you
had to think about.

The English words themselves are explained in
[CONTRIBUTING.md](https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md):
what a tag, a field and a column are, and the difference between a file, a song and a track.
The guide on this site shows every window with its texts, which helps where a text alone does
not say enough.

## See your translation in the app

The betas of `0.1.0` offer the drafts as they were when that beta was published. To see your own
changes, you need a build of your own. [Building and checking](./building.md) says what to install.
Then build the app with drafts allowed. On Linux:

```sh
ALLOW_UNCHECKED_LANGUAGES=1 cargo run --locked
```

In PowerShell on Windows:

```powershell
$env:ALLOW_UNCHECKED_LANGUAGES = "1"
cargo run --locked
```

1. Open **Settings**, and there **Appearance**. While your library has no folder, the list with the
   languages is also in the middle of the main window.
2. Choose your language under **Language**. **System language** only follows your system into a
   language that is signed off.
3. Choose **Apply and Restart**. The app closes and opens again in your language.

Run the command again after each change to the catalog, as the translations are built into the
program.

If you cannot build the app, you can still translate. Send the catalog as it is, and say that
you have not seen it in the app.

## Check it

This runs the tests that read the catalogs:

```sh
cargo test --locked --lib translation
```

They fail if a translation lacks a part in braces or has one that the English text does not
have, and if a catalog does not have exactly the texts of the code. The same tests run for every
pull request.

What no test can see is yours to check in the app: that a text fits its place, that it is not cut
off in a narrow column or button, and that the words agree with those in the other windows.

## Start a new language

1. Find the code of the language as GTK has it: two letters such as `de`, or with a country
   where that matters, such as `pt_BR`.
2. Make its catalog from the template. In Poedit, choose **New from POT/PO File** in the menu
   **File** and open `po/media-organizer.pot`. Save the new file in `po/` under the code, with
   the ending `.po`, such as `po/de.po`.
3. Look at the start of the file in a text editor. It should have these two lines, with your
   code in the first one:

   ```po
   "Language: de\n"
   "Plural-Forms: nplurals=2; plural=(n != 1);\n"
   ```

4. Add a line for it to `po/languages`: the code, the name of the language in the language
   itself, and nothing after the second bar.

   ```text
   de|Deutsch|
   ```

5. Translate, try it in the app, and run the tests above.

A language does not have to be complete to be useful. Where a translation is missing, the app
shows the English text.

## Send it in

Open a pull request with the catalog and the page of the words, as
[CONTRIBUTING.md](https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md)
describes. If you do not use Git, open an
[issue](https://github.com/viell-dev/slop-media-organizer/issues) and attach the catalog to it.

## When a release has it

Every release has the languages that a maintainer of the project has signed off. Their name then
stands in the last place of the line in `po/languages`:

```text
sv|Svenska|Name of the maintainer
```

Until then the language is a draft. It is in the repository, and anyone can improve it. Which
releases offer it depends on their version:

- **The betas of `0.1.0`** offer every draft, with **not checked yet** beside its name. So whoever
  wants to can try it before the first stable version. The app only uses a draft if the user chooses
  it, whatever the language of the system is.
- **The release candidates of `0.1.0` and all later versions**, also their betas, only have what is
  signed off. If that is English alone, they do not show **Language** at all.

The file `po/drafts` has this rule. A build with `ALLOW_UNCHECKED_LANGUAGES=1` offers the drafts
whatever its version is, and one with `0` leaves them out. The Windows setup and the entry in the
application menu of Linux only have languages that are signed off, as they follow the system without
a choice.

## For programmers

A text of the code only reaches the template if it is marked. How to mark texts, write the notes
for translators and update the catalogs after a change is in
[Marking texts for translation](https://github.com/viell-dev/slop-media-organizer/blob/main/CONTRIBUTING.md#marking-texts-for-translation).

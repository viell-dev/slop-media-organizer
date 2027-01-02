# Edit tags one file at a time

The table is quick when many files get the same change. **Edit Tags (wizard)** is the other way
to edit: a form with nearly all tags of one file, which you fill in and then go on to the next
file. It suits a new album whose songs each need a look.

Select the files and choose **Edit Tags (wizard)** above the list (Ctrl+Shift+E). If none is
selected, it opens all files in the list.

## The window

- **The files** are listed at the left. The form shows the tags of the chosen one.
- **The tabs** group the tags: **Song**, **Album**, **People**, **Lyrics**, **Sort & Original** and
  **Other**. If a file has a tag that is on none of them, the last tab **Not in This Template**
  shows it.
- **The bottom row** is that of the table, with **Undo**, **Redo**, **More**, **Info**, the warning
  button, **Cancel** and **Save**, and the buttons to listen are above it.

![The wizard with four songs listed at the left and the tab "Song" of the first one. Each tag has a lock in front of it. The lock of "Genre" is closed and blue, and the line at the bottom says "Genre now goes to all files".](./screenshots/wizard.png)

As in the table, nothing is written before you choose **Save**, and
[a save does the same](./saving.md) here. A colored bar marks each tag that you have changed, and
also its tab and its file.

## Go through the files

**Next** and **Previous** above the form change the file, and so do Page Down and Page Up. You
stay at the same tag, and its text is selected. So the titles of an album are quick to enter:

1. Click into **Title**, and type the title of the first song.
2. Press Page Down, and type the next one.

In a tag with several lines, such as **Comment**, these two keys scroll. Alt+N and Alt+P change
the file there. They are the underlined letters of **Next** and **Previous**, so they can be others
if the app is not in English.

## One value for all files

Each tag has a small lock in front of it. It is open at first, and then what you type is for the
current file only.

**A closed lock gives all files the same value.** Click the lock of **Album**, for example, and
the album that you see goes to every file of the wizard, also to those before the current one.
While it is closed, each change of that tag goes to all of them.

- If the tag is empty when you close its lock, it is emptied in all files.
- Hold the pointer over a lock to read what closing it would replace.
- Opening a lock changes nothing. After that, each file can have its own value again.
- One **Undo** takes the change back in all files. **More** → **Unlock All** opens all locks.

## The buttons beside a tag

- **Split** divides a text into [several values](./several-values.md), such as two genres or two
  artists.
- **Tap** and **Calculate** beside **BPM** find
  [the tempo of the song](./edit-tags.md#find-the-tempo).
- **Edit Credits** on the tab **People**, and **Edit** beside the picture on the tab **Album**,
  open the windows that [Pictures, lyrics and credits](./pictures.md) describes. To give all files
  the same cover, choose **Edit for All _n_ Files** there.
- The stars and the heart are the [rating and the favorite](./favorites.md) of the file. Here they
  are edits like the others, and wait for **Save**.

**More** has the commands of the table that make sense here:
[**Tags from File Name**](./file-names.md) and [**Look Up Tags**](./lookup.md) for all files, and
**Auto-number** and the commands for capitals for the tag that you are at.

## Choose which tags the form has

**Template**, at the right above the tabs, decides which tabs there are and which tags they have.

- **Default** has the tags that people edit by hand.
- **Advanced** has every tag, in smaller groups.

To make a form of your own, choose **Edit** beside it. It starts from the template that you see.
Give it a name, add or remove tabs, and move tags between the open tab and the list of those that
are on no tab. The two templates of the app stay as they are, so **Edit** makes a copy of them.
With a template of your own, **Save** replaces it, **Save as New** keeps the former one too, and
**Delete** removes it. None of this changes a file.

**Other custom tags** in the list stands for all [tags of your own](./custom-tags.md) that are on
no tab by themselves, also for those that you add later. The arrow beside **Edit** has **Export
Template** and **Import Template**, which take a template
[to another computer](./renaming.md#your-own-templates).

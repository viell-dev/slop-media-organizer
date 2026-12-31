# Rip a CD

Ripping copies the songs of a music CD to your drive, as files with tags.

1. Put the CD into the drive. Expand **This device** in **Navigation** and
   [choose the CD](./videos.md#a-disc-in-the-drive). The list shows its songs.
2. Right-click the CD in **Navigation** and choose **Rip All Songs**. For only some of them, select
   those in the list, right-click them and choose **Rip _n_ Songs**.
3. Fill in **Album** and **Artist**, or choose **Look Up Tags**.
4. Choose the **Format**, where to **Save**, and the **Names**.
5. Choose **Rip _n_ Songs** at the bottom.

The table shows the title and the length of each song, and what its file will be called. While
the songs are ripped, you can go on playing music, but not edit or rename files.

## The tags

A CD names its album, artists and titles only sometimes, and then often cut off or in capitals.
**Look Up Tags** finds the album [at MusicBrainz](./lookup.md), for all songs of the CD at once.
**Search by Track Lengths** in it needs no name at all, as it knows a CD by the lengths of its
songs. The tags that you take there replace those of the CD.

Look up the tags before you rip. The names of the new files and folders come from them.

## The format, the place and the names

- **Format** has the formats of [**Convert Files**](./converting.md#the-formats), and **Show
  Advanced Settings** has the same choices. FLAC keeps the sound exactly as it is on the CD,
  except for [songs with pre-emphasis](#old-cds-with-pre-emphasis).
- **Save** puts the files into the folder
  [`incoming`](./renaming.md#new-files-wait-in-the-folder-incoming) of a library folder, where you
  can check them before you sort them into the collection. **In another folder** takes any other
  one. Files in a library folder are in the library at once.
- **Names** has your templates of [**Rename Files**](./renaming.md). The folders of the template
  are made in the folder that you save to, as in `incoming/Ada Fern/Paper Lanterns (2019)`. A song
  without a title is called after its number, such as `Track 02`.

The app remembers these choices for the next CD.

## Read each song twice

A CD does not tell whether its sound was read correctly. At a scratch, a drive can give wrong
sound without any error. So **Read each song until two readings are the same** is turned on at
first: the app reads everything twice, and again where the readings differ. Turned off, it reads
everything once, in half the time.

The column **State** says how it went for each song:

- **Two readings are the same** means that the sound is right, as far as reading it again can
  tell.
- **Read once** is what a song gets when the option is turned off.
- **No two of 5 readings agree at 1:07** names the place where you should listen. The file is made
  anyway, with the sound that is most likely right.
- **Not certain after 1 reading at 1:07** names such a place when the option is turned off.
- **Silent at 1:07–1:12, as the CD could not be read there** is a gap in the song, which keeps its
  length.

For the last three, it can help to clean the CD and rip the song again, or to use another drive.

**Stop** keeps the songs that are done. No file is ever replaced: a song is left out if a file
with its new name is there.

## Old CDs with pre-emphasis

The treble of some CDs, mostly from the 1980s, is louder on the disc than it should sound. This is
called pre-emphasis. The CD says so for each song, and a CD player turns the treble down again.

The app does the same when it plays such a song from the CD, and when it rips it, as a file has no
mark for this that players know. If you rip such songs, the window shows **Turn the raised treble of
this CD down**. Turn that off to get the sound exactly as it is on the CD. It then sounds too
bright, until another program turns the treble down. The app remembers your choice for the next CD.

A few CDs do not say so in their list of songs, and the app does not notice those.

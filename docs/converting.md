# Convert files

**Convert Files** makes copies of songs in another format, such as MP3 files for a player in the
car, or FLAC files from WAV files. The files that are there stay as they are, and no file is ever
replaced.

1. Select the songs in the **Files** panel, right-click them and choose **Convert _n_ Files**.
2. Choose the **Format**. The line below it says what the format is good for.
3. Choose where to **Save** the new files:
   - **Next to the existing files**.
   - **In the folder "incoming" of their library folder**, where
     [new files wait](./renaming.md#new-files-wait-in-the-folder-incoming) until you sort them.
   - **In another folder**, which you pick with **Choose**.
4. Look at the table. It has the sound of each file, the name of the new file, and about how large
   that gets.
5. Choose **Convert _n_ Files**. When the files are made, the window says how many were
   converted, and **Close** takes you back.

New files in a library folder are in the library at once.

## The formats

- **FLAC** keeps the sound exactly as it is. It is called lossless for that.
- **MP3** makes small files that play everywhere, and leaves out sound that is hard to hear. It is
  called lossy for that. The app uses the best variable quality (V0), often about 245 kbit/s.

The list only has formats that make sense for the selected files. FLAC is not offered for MP3
files, as the copies would be larger and sound no better. A format that all files already have is
not offered either. If nothing is left, the window says so. **Show all formats** offers every
format anyway.

A warning in the table says when the sound gets worse, for example because a lossy file gets
another lossy format.

## What the new files get

The new files get all tags and pictures of the old ones, stored where
[your settings](./saving.md#the-choices-and-where-to-change-them) put them in the new format.
Tags about the old file itself, such as the program that made it, do not come along. Files beside
the songs, such as lyrics in a `.lrc` file, are not copied.

When you convert a whole recording, its [subtracks](./subtracks.md) go where the new format stores
them. Other fields you added to **Subtracks** come along as text, even if the app cannot read the
list, unless you chose **Remove**. If the new file has no place for them, the window names them. A
song you save on its own gets no list of the songs in the recording.

A file is left out if there is one with its new name already, and the table says so before you
start.

## While files are converted

You can go on playing music, but not edit or rename files. **Stop** keeps the files that are
done. A file that fails does not stop the others, and the window lists it with the reason.

## More choices

**Show Advanced Settings** has what the simple view decides for you: for MP3, the kind of bitrate
and how high it is, the channels and the sample rate, and for FLAC, how much effort goes into
making the file small, and the bits of each sample. **Copy tags** and **Copy pictures** can be
turned off there, and you can choose what happens when a file with the new name is there:
**Add a number** makes `Song (2).mp3` if there is a `Song.mp3`.
**Use Simple Settings** goes back and uses none of that.

- **16, with dither**, among the bits for FLAC, adds a very low noise that hides that the other
  bits are missing.
- **More options** takes other options of the encoder, each with its value, as
  [FFmpeg](https://ffmpeg.org/ffmpeg-codecs.html) names them. With `-af`, the sound goes through
  [filters of FFmpeg](https://ffmpeg.org/ffmpeg-filters.html), as in
  `-af "highpass=f=30, volume=-3dB"`. The app does not know what such an option does to the
  sound. If a new file is shorter afterward, the window says so, and values for the loudness are
  not copied.

The window offers the format that you used last when you open it again.

## The program that converts

The program [FFmpeg](https://ffmpeg.org/) does the work. It comes with both Windows packages and
with the AppImage, `.deb` and `.rpm`. With the archive for Linux, install the package `ffmpeg` of
your system. The gear beside **Format** opens **Converting Files** in **Settings**, which shows the
FFmpeg that is used.

Videos cannot be converted.

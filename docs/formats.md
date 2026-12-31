# Supported formats

What the app lists, plays, tags, renames and converts, and what each format cannot hold.

## What the library lists

The library lists a file by the end of its name:

- **Songs**: `.aac`, `.aif`, `.aifc`, `.aiff`, `.ape`, `.bw64`, `.dff`, `.dsf`, `.flac`, `.m4a`,
  `.m4b`, `.mka`, `.mp+`, `.mp2`, `.mp3`, `.mp4`, `.mpc`, `.mpp`, `.oga`, `.ogg`, `.opus`,
  `.rf64`, `.spx`, `.tak`, `.tta`, `.wav`, `.webm`, `.wma` and `.wv`.
- **Videos**: `.asf`, `.avi`, `.flv`, `.m2ts`, `.m4v`, `.mkv`, `.mov`, `.mp4`, `.mpeg`, `.mpg`,
  `.mts`, `.ogv`, `.ts`, `.vob`, `.webm` and `.wmv`.
- **DVDs and Blu-ray discs** that are copied to a folder or to an `.iso` file. Each is
  [listed as one file](./videos.md#dvds-and-blu-ray-discs).

The end of the name only decides whether a file is listed. What it is comes from its content. An
Ogg file that is named `song.flac` plays and is saved as the Ogg file that it is, and an `.mp4`
file with a picture is a video. The column **File format** shows what a file is.

## Songs

All of these play, get tags, are renamed, and can be converted.

| Format                            | Ends in                         | A save writes                                    | To know                                                                                     |
| --------------------------------- | ------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------- |
| MP3, MP2                          | `.mp3`, `.mp2`                  | ID3v2, and ID3v1 and APEv2 where a file has them | [The kinds of metadata](./metadata.md) are explained with this format                       |
| FLAC                              | `.flac`                         | Vorbis comments                                  |                                                                                             |
| Ogg Vorbis, Opus, Speex, Ogg FLAC | `.ogg`, `.oga`, `.opus`, `.spx` | Vorbis comments                                  | Of several streams in a row, the tags are those of the first                                |
| M4A                               | `.m4a`, `.m4b`, `.mp4`          | MP4 tags                                         | A save keeps the chapters of an audiobook                                                   |
| AAC without a file around it      | `.aac`                          | ID3v2, as in MP3 files                           | The app reads the whole file once to find its length                                        |
| WAV                               | `.wav`, `.rf64`, `.bw64`        | ID3v2 and RIFF INFO                              | Uncompressed recordings, also those over 4 GB                                               |
| AIFF                              | `.aif`, `.aiff`, `.aifc`        | ID3v2, and its text chunks where a file has them |                                                                                             |
| WavPack                           | `.wv`                           | APEv2                                            |                                                                                             |
| Monkey's Audio                    | `.ape`                          | APEv2                                            |                                                                                             |
| Musepack                          | `.mpc`, `.mp+`, `.mpp`          | APEv2                                            | Files from before version 7 cannot be read                                                  |
| TAK                               | `.tak`                          | APEv2                                            | TAK 2 with up to six channels. Files of the older TAK 1 cannot be read.                     |
| True Audio                        | `.tta`                          | ID3v2, and APEv2 and ID3v1 where a file has them | Recordings with a password cannot be opened                                                 |
| DSD                               | `.dsf`, `.dff`                  | ID3v2                                            | The sound is converted for playing. The app cannot send DSD itself to a device.             |
| Windows Media                     | `.wma`                          | Windows Media fields                             | WMA 1 and 2, Pro, Lossless and Voice. Files with copy protection cannot be played or saved. |
| Matroska and WebM audio           | `.mka`, `.webm`                 | Matroska tags                                    |                                                                                             |

Each of these has its rows on [**Metadata in Files**](./settings.md#metadata-in-files), where you
choose what a save writes instead.

## Videos

All listed videos play and are renamed. Tags differ:

| Format            | Ends in                                         | Tags                                                                       |
| ----------------- | ----------------------------------------------- | -------------------------------------------------------------------------- |
| MP4 and QuickTime | `.mp4`, `.m4v`, `.mov`                          | Read and written, in the same fields as in M4A files                       |
| Matroska and WebM | `.mkv`, `.webm`                                 | Read and written, in [fields of their own](./tag-fields.md#matroska-files) |
| Windows Media     | `.wmv`, `.asf`                                  | Read and written, in the same fields as in WMA files                       |
| AVI               | `.avi`                                          | Read, and removed if you choose that. A save writes none.                  |
| All others        | `.mpg`, `.ts`, `.vob`, `.flv`, `.ogv` and so on | Neither read nor written                                                   |

For a video whose tags are not written, and for a disc, what you enter
[stays in the library](./library-only.md). While a video has no title, the column **Title** shows
the name of its file, or of the folder of a disc.

A save of a video writes a copy of the whole file, so it needs that much room and time.
[Files that a save does not touch](./metadata.md#files-that-a-save-does-not-touch) says how to
keep the tags of large videos in the library instead.

Videos cannot be converted.

[Subtitles in files of their own](./videos.md#chapters-audio-tracks-and-subtitles) can end in
`.ass`, `.smi`, `.srt`, `.ssa`, `.sub`, `.sup` or `.vtt`, or be an `.idx` file with its `.sub`
file.

## Converting and ripping

[**Convert Files**](./converting.md) and [ripping a CD](./ripping.md) make **FLAC** and **MP3**
files, with the program FFmpeg. Songs can be converted, and so can the
[subtracks](./subtracks.md#make-a-file-of-each-song) of a recording.

## What a kind of metadata cannot hold

What does not fit [stays in the library](./library-only.md) for the files in it.

| Kind of metadata | What it cannot hold                                                                                                           |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| ID3v2.4          | A part of a date without the ones before it, as every kind                                                                    |
| ID3v2.3          | A year with a month, and several values of a tag, which become one text. It has the musicians among the other credits.        |
| ID3v1            | More than seven tags, texts over 30 characters, and letters outside of Western European languages                             |
| APEv2            | A total without its number, such as the total of tracks without a track                                                       |
| MP4              | A tempo with decimals, a number as you wrote it, such as `07`, and the type of a picture: the first counts as the front cover |
| RIFF INFO        | Several values of a tag, and most tags                                                                                        |
| Windows Media    | Half stars in the field that Windows reads. The field of the app has them.                                                    |
| Matroska         | Pictures in the tags. They are attached files.                                                                                |

## Pictures in two kinds of metadata

An MP3, AAC or TTA file can have pictures in its ID3v2 tag and in its APEv2 tag. To have them in
one place, set the other kind to **Read and remove** on
[**Metadata in Files**](./metadata.md#one-set-of-tags-in-each-mp3-file). A save then moves its
pictures to the kind that is on **Read and write**, with their type and description. The same
happens with an ID3v2 tag in a file that should not have one, such as a FLAC file. **Info** lists
the pictures that move.

A picture stays where it is, with the rest of its metadata, if:

- The other kind has another picture of this type already, such as a front cover of its own.
- The other kind cannot hold it. An APEv2 tag has one picture of each type.
- The fields for **Pictures** are on **Remove** or **Ignore** there, on
  [**Tag Mapping**](./tag-mapping.md).
- It has more than 12 MB, is only a link to a picture, or cannot be read.

## Limits of single formats

- **`.dff` files** can have the title and the artist in fields of the format itself, which are
  all that some players read. A save updates them in files that have them. On **Metadata in
  Files**, **Read and write** for **DSDIFF text** adds them to all files, and **Remove** takes
  them out.
- **A `.dff` file with a whole album** can have a tag for each song. The app does not show those
  tags, and writes no ID3v2 tag into such a file. With **Read and write** for **DSDIFF text** and
  **Ignore** for **ID3v2**, a save stores its title and its artist.
- **`.aac` files** are often recordings of radio stations. What a station has sent between the
  sound, such as the time, stays as it is, and the app does not show it.
- **DSD files from the program `sacd_extract`** can have the day and the month of a date in each
  other's place. Check the release dates of such files in the tag editor.
- **Musepack**: for playing equally loud, the app only reads tags, and not the values that
  programs for Musepack store in front of the sound.
  [Calculate them](./sound.md#play-all-songs-equally-loud) to get the tags.
- **TAK and Musepack**: some players miss the APEv2 tag if an ID3v1 tag follows it. Set ID3v1 to
  **Remove** for that format on **Metadata in Files**, and save the files.
- **Windows Media**: a file with sound alone is listed as a song, also if its name ends in
  `.wmv`. A save refuses files that are signed, incomplete or a broadcast.
- **Long WAV recordings** (RF64 and BW64): what a broadcaster has noted in the file, such as the
  time of the recording, stays. The app cannot open a recording that has several parts with
  sound, several ID3v2 tags or several RIFF INFO lists.
- **QuickTime**: besides the usual fields, a `.mov` file can have a few texts of QuickTime's own,
  such as the title and the artist. The app shows them where the fields are empty, and the next
  save moves them into the fields. What phones and cameras note about the place, the time and
  the device is not shown, and a save leaves it as it is. Very old files with a compressed index
  cannot be saved.
- **AVI**: programs do not agree on how letters outside of English are stored there, so such
  letters often show wrong. To have tags in such a video, repack it as `.mkv` with another
  program.
- **Ogg files with several streams**: **Remove** for the Vorbis comments leaves the later streams
  as they are.
- **Unusual ID3v2 tags**: the app does not show chapters inside of other chapters, compressed texts
  in a chapter, and a compressed text or picture that would unpack to more than 64 MB or 32 times
  its size. A save keeps them as they are.
- **A damaged file** is listed under [**Library issues**](./problems.md) if the app cannot read
  it. A save [leaves a file alone](./metadata.md#when-a-save-leaves-a-file-alone) rather than lose
  something in it.

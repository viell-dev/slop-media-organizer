# Fields of each tag

This page lists every tag of the app: what it is for, and the field that each kind of metadata
has for it. Look a tag up to see where a save puts it, or a field to see which tag shows it.

The lists have what the app does before you change anything.
[Where tags are stored](./tag-mapping.md) explains tags and fields, and how to choose other
fields for your files. [What a save changes in a file](./metadata.md) is about whole kinds of
metadata.

A tag that is not in your columns is in [**Manage Columns**](./columns.md#choose-the-columns), if
it is not hidden on **Tag Mapping**.

## How to read the lists

Each tag has a line for every kind of metadata that has a field for it. A word before a field says
what the app does with it at first:

- **No word:** the field of the app, which starts as **Read and write**. A save stores the tag
  there, and adds the field if it is missing.
- **also:** a field of other programs, which starts as **Read and update**. The tag shows it where
  the first field has no value. A save stores the value of the tag there too if the file has the
  field. So none of them contradicts the tag, and clearing the tag clears them all.
- **read only:** the tag shows it where the others have no value, and a save leaves it as it is.
- **ignored:** the app does nothing with it, not even with **Remove all unmapped fields** on.

These are the kinds of metadata, and the files that have them:

- **ID3** is the ID3v2 tag of MP3, AAC, TTA, WAV, AIFF, DSF and DSDIFF files. `TXXX:` stands for a
  text field with that description, which is where programs put what ID3 has no field for.
  `TIPL:` stands for the people with that role in the field that lists them.
- **Vorbis comment** is for FLAC, Ogg FLAC, Ogg Vorbis, Opus and Speex files. In Ogg FLAC,
  **Pictures** includes separate FLAC picture blocks as well as pictures in the comments. If an Ogg
  file has several streams in a row, these fields belong to the first stream. Even **Remove** leaves
  the later streams intact.
- **APE** is for WavPack, Monkey's Audio, Musepack and TAK files, and for APE tags in MP3, AAC and
  TTA files.
- **MP4** is for M4A files and for videos in MP4 and QuickTime files. A field that is marked as an
  atom is one of the fixed fields of the format. The others are fields with a name of their own,
  of the kind that iTunes has for other programs, in the `com.apple.iTunes` namespace. QuickTime
  files can also keep their fields in a list with a separate table of keys. The app cannot read
  those fields or rewrite that list. In `.mov` files, it also reads the texts that QuickTime and
  FFmpeg store in the `udta` atom itself: `©nam`, `©ART`, `©alb`, `©day`, `©cmt`, `©gen` and
  `©wrt` like the atoms of the same name, `©cpy` for **Copyright** and `©des` for
  **Description**.
- **RIFF INFO** is for WAV files. The app also reads it in AVI files, but does not write it there.
- **Windows Media** is for [songs and videos](#windows-media-files) in WMA, WMV and ASF files.

MP2 files have the same metadata as MP3 files, and `.m4b`, `.mp4`, `.m4v` and `.mov` files the same
as M4A files. RF64 and BW64 files, which are long WAV recordings, use the ID3 and RIFF INFO fields
of WAV files. Matroska and WebM files have [a table of their own](#matroska-files), as their fields
can also have a level.

Four more kinds of metadata have a field for only a few tags:

- The text chunks of AIFF files have **Title** in `NAME`, **Artist** in `AUTH`, **Comment** in
  `ANNO` and **Copyright** in `(c)`.
- DSDIFF text has **Title** in `DITI` and **Artist** in `DIAR`.
- ID3v1 tags have **Title**, **Artist**, **Album**, **Release date**, **Comment**, **Track** and
  **Genre**.
- Lyrics3 tags have **Title** in `ETT`, **Artist** in `EAR`, **Album** in `EAL`, **Lyricist**
  in `AUT` and **Lyrics** in `LYR`. The app never writes them.

A tag shows the value of the first of its fields that has one. ID3v2 comes first, then Vorbis
comments, MP4, Windows Media, Matroska, APE, RIFF INFO, AIFF text, DSDIFF text and ID3v1, and within
each kind the field of the app before those of other programs. Fields that are only read come last.
[Dates](#which-date-counts) differ in this. What a file cannot store,
[only the library keeps](./library-only.md).

In the tag editor, [**Save Information**](./saving.md#look-before-you-save) names the tag, the kind
of metadata and the field for changes beyond the edits you see. For example, **Artist (ID3v2.4 ·
TPE1)** and **Artist (RIFF INFO · IART)** are two fields of the same tag in a WAV file.

If the file changed during an edit, **Review Edits** compares your edit with the value of the tag
read from the file. **In file** takes that value for the whole tag, including all its values when
there are several.

## The tags

### The song and its album

#### Title

The name of the song, or of the video.

- ID3: `TIT2`
- Vorbis comment: `TITLE`
- APE: `Title`
- MP4: `©nam` atom
- Windows Media: `Title`
- RIFF INFO: `INAM`

#### Artist

Who performs the song, as the cover credits it.

- ID3: `TPE1`
- Vorbis comment: `ARTIST`
- APE: `Artist`
- MP4: `©ART` atom
- Windows Media: `Author`
- RIFF INFO: `IART`

#### Album

The album that the song is on.

- ID3: `TALB`
- Vorbis comment: `ALBUM`
- APE: `Album`
- MP4: `©alb` atom
- Windows Media: `WM/AlbumTitle`
- RIFF INFO: `IPRD`

#### Album artist

The artist of the whole album, which keeps an album with guests together.

- ID3: `TPE2`; also `TXXX:ALBUM ARTIST`, `TXXX:ALBUMARTIST`, `TXXX:AlbumArtist`
- Vorbis comment: `ALBUMARTIST`; also `ALBUM ARTIST`, `ALBUM_ARTIST`
- APE: `Album Artist`; also `ALBUMARTIST`, `ALBUM_ARTIST`
- MP4: `aART` atom
- Windows Media: `WM/AlbumArtist`
- RIFF INFO: also `IAAR`

#### Track

The number of the song on its disc.

- ID3: `TRCK`
- Vorbis comment: `TRACKNUMBER`
- APE: `Track`
- MP4: `trkn` atom
- Windows Media: `WM/TrackNumber`; also `WM/Track`
- RIFF INFO: `ITRK`; also `IPRT`

#### Total tracks

How many songs the disc has.

- ID3: `TRCK`
- Vorbis comment: `TRACKTOTAL`; also `TOTALTRACKS`
- APE: `Track`
- MP4: `trkn` atom
- Windows Media: `TRACKTOTAL`

#### Disc

The number of the disc in a set.

- ID3: `TPOS`
- Vorbis comment: `DISCNUMBER`
- APE: `Disc`
- MP4: `disk` atom
- Windows Media: `WM/PartOfSet`

#### Total discs

How many discs the set has.

- ID3: `TPOS`
- Vorbis comment: `DISCTOTAL`; also `TOTALDISCS`
- APE: `Disc`
- MP4: `disk` atom
- Windows Media: `WM/PartOfSet`

#### Release date

When this release came out, as a year or a more exact date.

- ID3: `TDRC`; also `TDRL`, `TXXX:RELEASEDATE`, `TXXX:RELEASEYEAR`
- Vorbis comment: `DATE`; also `RELEASEDATE`, `RELEASE DATE`, `RELEASEYEAR`, `YEAR`
- APE: `Year`; also `Releasedate`, `Release Date`, `ReleaseYear`
- MP4: `©day` atom; also `RELEASEDATE`, `RELEASE DATE`
- Windows Media: `WM/Year`; also `date`
- RIFF INFO: `ICRD`

#### Genre

The kind of music.

- ID3: `TCON`
- Vorbis comment: `GENRE`
- APE: `Genre`
- MP4: `©gen` atom
- Windows Media: `WM/Genre`
- RIFF INFO: `IGNR`

#### Composer

Who wrote the music.

- ID3: `TCOM`
- Vorbis comment: `COMPOSER`
- APE: `Composer`
- MP4: `©wrt` atom
- Windows Media: `WM/Composer`
- RIFF INFO: `IMUS`

#### Comment

A free note.

- ID3: `COMM`
- Vorbis comment: `COMMENT`
- APE: `Comment`
- MP4: `©cmt` atom
- Windows Media: `Description`
- RIFF INFO: `ICMT`

#### Subtitle

A second line of the title, such as `Reprise`.

- ID3: `TIT3`
- Vorbis comment: `SUBTITLE`
- APE: `Subtitle`
- MP4: `SUBTITLE`
- Windows Media: `WM/SubTitle`

#### Version

Which version of the song it is, such as `Live` or `Radio Edit`.

- ID3: `TXXX:VERSION`
- Vorbis comment: `VERSION`
- APE: `Version`
- MP4: `VERSION`
- Windows Media: `VERSION`

#### Album subtitle

A second line of the album title.

- ID3: `TXXX:ALBUMSUBTITLE`
- Vorbis comment: `ALBUMSUBTITLE`
- APE: `AlbumSubtitle`
- MP4: `ALBUMSUBTITLE`
- Windows Media: `ALBUMSUBTITLE`

#### Album version

Which edition of the album it is, such as `Deluxe Edition`.

- ID3: `TXXX:ALBUMVERSION`; read only: `TXXX:MusicBrainz Album Comment`
- Vorbis comment: `ALBUMVERSION`; read only: `MUSICBRAINZ_ALBUMCOMMENT`
- APE: `AlbumVersion`; read only: `MUSICBRAINZ_ALBUMCOMMENT`
- MP4: `ALBUMVERSION`; read only: `MusicBrainz Album Comment`
- Windows Media: `ALBUMVERSION`

#### Disc subtitle

The name of one disc of a set.

- ID3: `TSST`
- Vorbis comment: `DISCSUBTITLE`; also `SETSUBTITLE`
- APE: `DiscSubtitle`
- MP4: `DISCSUBTITLE`
- Windows Media: `WM/SetSubTitle`

#### Description

A longer text about the song or the video.

- ID3: `TXXX:DESCRIPTION`
- Vorbis comment: `DESCRIPTION`
- APE: `Description`
- MP4: `desc` atom
- Windows Media: `WM/SubTitleDescription`

#### Keywords

Words to find the file by.

- ID3: `TXXX:KEYWORDS`
- Vorbis comment: `KEYWORDS`
- APE: `Keywords`
- MP4: `KEYWORDS`
- Windows Media: `KEYWORDS`
- RIFF INFO: `IKEY`

#### Grouping

A group of your own choice that songs belong to.

- ID3: `TIT1`; read only: `GRP1`
- Vorbis comment: `GROUPING`
- APE: `Grouping`
- MP4: `©grp` atom
- Windows Media: `WM/ContentGroupDescription`

#### Mood

The mood of the music, such as `Calm`.

- ID3: `TMOO`; also `TXXX:MOOD`, `TXXX:mood`
- Vorbis comment: `MOOD`
- APE: `Mood`
- MP4: `MOOD`
- Windows Media: `WM/Mood`

#### Language

The language that is sung or spoken.

- ID3: `TLAN`
- Vorbis comment: `LANGUAGE`
- APE: `Language`
- MP4: `LANGUAGE`
- Windows Media: `WM/Language`
- RIFF INFO: `ILNG`

#### BPM

The tempo, in beats per minute.

- ID3: `TBPM`
- Vorbis comment: `BPM`
- APE: `BPM`
- MP4: `tmpo` atom
- Windows Media: `WM/BeatsPerMinute`

#### Key

The musical key, such as `Am`.

- ID3: `TKEY`
- Vorbis comment: `KEY`; also `INITIALKEY`
- APE: `Key`; also `InitialKey`
- MP4: `initialkey`; also `KEY`
- Windows Media: `WM/InitialKey`

#### ISRC

The international code of the recording.

- ID3: `TSRC`
- Vorbis comment: `ISRC`
- APE: `ISRC`
- MP4: `ISRC`
- Windows Media: `WM/ISRC`

#### Lyrics

The words of the song.

- ID3: `USLT`; read only: `USLT:Unsynchronized Lyrics`, `TXXX:LYRICS`, `TXXX:UNSYNCEDLYRICS`;
  ignored: `SYLT`
- Vorbis comment: `LYRICS`; read only: `UNSYNCEDLYRICS`
- APE: `Lyrics`; read only: `UnsyncedLyrics`
- MP4: `©lyr` atom
- Windows Media: `WM/Lyrics`

#### Subtracks

[Where the songs of a recording start](./subtracks.md), with their titles and artists. It has no
column. A CUE sheet is in `CUESHEET`. Helium Music Manager stores its XML list in the last field
shown for each kind of metadata.

- ID3: also `TXXX:CUESHEET`, `TXXX:#Helium2 MixTag`
- Vorbis comment: also `CUESHEET`, `H2_SUBTRACKS`
- APE: also `CUESHEET`, `H2_Subtracks`
- MP4: also `CUESHEET`, `sutr` atom
- Windows Media: also `CUESHEET`, `H2/Subtracks`
- RIFF INFO: also `SBTR`

#### Pictures

The cover and other pictures in the file.

- ID3: `APIC`
- Vorbis comment: `METADATA_BLOCK_PICTURE`; ignored: `COVERARTMIME`
- APE: `Cover Art (…)`
- MP4: `covr` atom
- Windows Media: `WM/Picture`

#### Favorite

The heart.

- ID3: `TXXX:MO_FAVORITE`
- Vorbis comment: `MO_FAVORITE`
- APE: `MO_FAVORITE`
- MP4: `MO_FAVORITE`
- Windows Media: `MO_FAVORITE`

#### Rating

Up to five stars.

- ID3: `TXXX:FMPS_Rating`; also `TXXX:FMPS_RATING`; ignored: `TXXX:RATING`, `TXXX:Rating`,
  `TXXX:rating`, `POPM`
- Vorbis comment: `FMPS_RATING`; ignored: `RATING`
- APE: `FMPS_RATING`; ignored: `Rating`
- MP4: `FMPS_Rating`; also `FMPS_RATING`; ignored: `rate` atom, `RATING`, `Rating`
- Windows Media: `FMPS_RATING`, `WM/SharedUserRating`
- RIFF INFO: ignored: `IRTD`

### Sort orders

#### Title sort

The title as it is to be sorted, such as `Long Road, The`.

- ID3: `TSOT`
- Vorbis comment: `TITLESORT`; also `TITLESORTORDER`
- APE: `Titlesort`
- MP4: `sonm` atom
- Windows Media: `WM/TitleSortOrder`

#### Artist sort

The artist as it is to be sorted, such as `Fern, Ada`.

- ID3: `TSOP`
- Vorbis comment: `ARTISTSORT`; also `ARTISTSORTORDER`
- APE: `Artistsort`
- MP4: `soar` atom
- Windows Media: `WM/ArtistSortOrder`

#### Album sort

The album as it is to be sorted.

- ID3: `TSOA`
- Vorbis comment: `ALBUMSORT`; also `ALBUMSORTORDER`
- APE: `Albumsort`
- MP4: `soal` atom
- Windows Media: `WM/AlbumSortOrder`

#### Album artist sort

The album artist as it is to be sorted.

- ID3: `TSO2`; also `TXXX:ALBUMARTISTSORT`, `TXXX:#Helium Album Artist Sort Order`
- Vorbis comment: `ALBUMARTISTSORT`; also `ALBUMARTISTSORTORDER`
- APE: `Albumartistsort`
- MP4: `soaa` atom
- Windows Media: `WM/AlbumArtistSortOrder`

#### Composer sort

The composer as it is to be sorted.

- ID3: `TSOC`; also `TXXX:COMPOSERSORT`
- Vorbis comment: `COMPOSERSORT`; also `COMPOSERSORTORDER`
- APE: `Composersort`
- MP4: `soco` atom
- Windows Media: `WM/ComposerSortOrder`

### Artists one by one

These belong to the tags that they are named after. [Several artists](#several-artists)
explains them.

#### Artist split

The names in the text of **Artist**, and what is between them.

- ID3: `TXXX:MO_ARTIST`; read only: `TXXX:#Helium Multiple Artists`, `TXXX:H2_MULTIPLE_ARTISTS`
- Vorbis comment: `MO_ARTIST`; read only: `H2_MULTIPLE_ARTISTS`
- APE: `MO_ARTIST`; read only: `H2_MULTIPLE_ARTISTS`, `H2_MultipleArtists`
- MP4: `MO_ARTIST`; read only: `muar` atom
- Windows Media: `MO_ARTIST`
- RIFF INFO: read only: `MART`

#### Artist names

The names in **Artist** alone, as separate values.

- ID3: `TXXX:ARTISTS`; also `TXXX:Artists`
- Vorbis comment: `ARTISTS`
- APE: `Artists`
- MP4: `ARTISTS`
- Windows Media: `WM/ARTISTS`

#### Album artist split

The names in **Album artist**, and what is between them.

- ID3: `TXXX:MO_ALBUMARTIST`
- Vorbis comment: `MO_ALBUMARTIST`
- APE: `MO_ALBUMARTIST`
- MP4: `MO_ALBUMARTIST`
- Windows Media: `MO_ALBUMARTIST`

#### Album artist names

The names in **Album artist** alone, as separate values.

- ID3: `TXXX:ALBUMARTISTS`; also `TXXX:ALBUM_ARTISTS`, `TXXX:ALBUM ARTISTS`
- Vorbis comment: `ALBUMARTISTS`; also `ALBUM_ARTISTS`, `ALBUM ARTISTS`
- APE: `ALBUMARTISTS`; also `ALBUM_ARTISTS`, `ALBUM ARTISTS`
- MP4: `ALBUMARTISTS`; also `ALBUM_ARTISTS`, `ALBUM ARTISTS`
- Windows Media: `WM/ALBUMARTISTS`

#### Artist sort split

The names in **Artist sort**, and what is between them.

- ID3: `TXXX:MO_ARTISTSORT`
- Vorbis comment: `MO_ARTISTSORT`
- APE: `MO_ARTISTSORT`
- MP4: `MO_ARTISTSORT`
- Windows Media: `MO_ARTISTSORT`

#### Album artist sort split

The names in **Album artist sort**, and what is between them.

- ID3: `TXXX:MO_ALBUMARTISTSORT`
- Vorbis comment: `MO_ALBUMARTISTSORT`
- APE: `MO_ALBUMARTISTSORT`
- MP4: `MO_ALBUMARTISTSORT`
- Windows Media: `MO_ALBUMARTISTSORT`

### People

#### Performer

A musician, with the instrument in parentheses, as in `Nora Vale (guitar)`.

- ID3: `TXXX:PERFORMER`; also `TXXX:Performer`, `TMCL`
- Vorbis comment: `PERFORMER`
- APE: `Performer`
- MP4: `PERFORMER`; also `©prf` atom
- Windows Media: `PERFORMER`

#### Conductor

Who conducts.

- ID3: `TPE3`
- Vorbis comment: `CONDUCTOR`
- APE: `Conductor`
- MP4: `CONDUCTOR`; also `©con` atom
- Windows Media: `WM/Conductor`

#### Ensemble

The orchestra, the choir or the band that plays.

- ID3: `TXXX:ENSEMBLE`
- Vorbis comment: `ENSEMBLE`
- APE: `Ensemble`
- MP4: `ENSEMBLE`
- Windows Media: `ENSEMBLE`

#### Lyricist

Who wrote the words.

- ID3: `TEXT`
- Vorbis comment: `LYRICIST`
- APE: `Lyricist`
- MP4: `LYRICIST`
- Windows Media: `WM/Writer`

#### Writer

Who wrote the song, where music and words are not credited apart.

- ID3: `TXXX:Writer`; also `TXXX:WRITER`
- Vorbis comment: `WRITER`
- APE: `Writer`
- MP4: `WRITER`
- Windows Media: `WRITER`
- RIFF INFO: `IWRI`

#### Arranger

Who arranged the music.

- ID3: `TIPL:arranger`; also `TXXX:ARRANGER`
- Vorbis comment: `ARRANGER`
- APE: `Arranger`
- MP4: `ARRANGER`; also `©arg` atom
- Windows Media: `ARRANGER`

#### Remixer

Who made the remix.

- ID3: `TPE4`
- Vorbis comment: `REMIXER`; also `MIXARTIST`
- APE: `MixArtist`; also `Remixer`
- MP4: `REMIXER`
- Windows Media: `WM/ModifiedBy`

#### DJ mixer

Who mixed the songs of a DJ mix together.

- ID3: `TIPL:DJ-mix`; also `TXXX:DJMIXER`
- Vorbis comment: `DJMIXER`
- APE: `Djmixer`; also `DJ Mixer`
- MP4: `DJMIXER`
- Windows Media: `WM/DJMixer`

#### Mixer

Who mixed the recording.

- ID3: `TIPL:mix`; also `TXXX:MIXER`
- Vorbis comment: `MIXER`
- APE: `Mixer`
- MP4: `MIXER`
- Windows Media: `WM/Mixer`

#### Engineer

Who recorded it.

- ID3: `TIPL:engineer`; also `TXXX:ENGINEER`
- Vorbis comment: `ENGINEER`
- APE: `Engineer`
- MP4: `ENGINEER`; also `©sne` atom
- Windows Media: `WM/Engineer`
- RIFF INFO: `IENG`

#### Producer

Who produced it.

- ID3: `TIPL:producer`; also `TXXX:PRODUCER`
- Vorbis comment: `PRODUCER`
- APE: `Producer`
- MP4: `PRODUCER`; also `©prd` atom
- Windows Media: `WM/Producer`
- RIFF INFO: `IPRO`

#### Original artist

Who first performed a song that this is a cover of.

- ID3: `TOPE`
- Vorbis comment: `ORIGINALARTIST`; also `ORIGINAL ARTIST`
- APE: `Original Artist`; also `OriginalArtist`
- MP4: `ORIGINAL ARTIST`; also `ORIGINALARTIST`, `©ope` atom
- Windows Media: `WM/OriginalArtist`

#### Original lyricist

Who wrote the words of the original.

- ID3: `TOLY`
- Vorbis comment: `ORIGINAL LYRICIST`; also `ORIGINALLYRICIST`
- APE: `Original Lyricist`; also `OriginalLyricist`
- MP4: `ORIGINAL LYRICIST`; also `ORIGINALLYRICIST`
- Windows Media: `ORIGINAL LYRICIST`

### The release

#### Original album

The album that the song first came out on.

- ID3: `TOAL`
- Vorbis comment: `ORIGINALALBUM`; also `ORIGINAL ALBUM`
- APE: `Originalalbum`; also `Original Album`
- MP4: `ORIGINAL ALBUM`; also `ORIGINALALBUM`
- Windows Media: `WM/OriginalAlbumTitle`

#### Original date

When the music first came out, for an album that was released again.

- ID3: `TDOR`
- Vorbis comment: `ORIGINALDATE`; also `ORIGINALYEAR`
- APE: `Originaldate`; also `OriginalYear`
- MP4: `ORIGINALDATE`; also `ORIGINAL YEAR`, `ORIGINALYEAR`
- Windows Media: `WM/OriginalReleaseTime`; also `WM/OriginalReleaseYear`

#### Recording date

When the music was recorded.

- ID3: `TXXX:RECORDINGDATE`
- Vorbis comment: `RECORDINGDATE`
- APE: `Recordingdate`; also `Record Date`
- MP4: `RECORDINGDATE`
- Windows Media: `RECORDINGDATE`

#### Recording location

Where it was recorded.

- ID3: `TXXX:RECORDINGLOCATION`
- Vorbis comment: `LOCATION`; also `RECORDINGLOCATION`
- APE: `Record Location`; also `RecordingLocation`
- MP4: `RECORDINGLOCATION`
- Windows Media: `LOCATION`

#### Label

The company that released the album.

- ID3: `TPUB`
- Vorbis comment: `LABEL`; read only: `PUBLISHER`, `ORGANIZATION`
- APE: `Label`; read only: `Publisher`
- MP4: `LABEL`
- Windows Media: `WM/Publisher`

#### Label code

The code of the label, as printed on many European releases.

- ID3: `TXXX:LABELCODE`
- Vorbis comment: `LABELCODE`; also `LABEL_CODE`
- APE: `LC`; also `LABELCODE`
- MP4: `LABELCODE`
- Windows Media: `LABELCODE`

#### Catalog number

The number that the label gave the release.

- ID3: `TXXX:CATALOGNUMBER`
- Vorbis comment: `CATALOGNUMBER`; also `LABELNO`, `CATALOG NUMBER`
- APE: `CatalogNumber`; also `Catalog`
- MP4: `CATALOGNUMBER`
- Windows Media: `WM/CatalogNo`

#### Barcode

The barcode on the package.

- ID3: `TXXX:BARCODE`
- Vorbis comment: `BARCODE`; also `UPC`
- APE: `Barcode`; also `EAN/UPC`
- MP4: `BARCODE`
- Windows Media: `WM/Barcode`

#### Medium

What the release came out on, such as `CD` or `Digital Media`.

- ID3: `TMED`; read only: `TXXX:RELEASE_TYPE`, `TXXX:ReleaseType`
- Vorbis comment: `MEDIA`; read only: `RELEASE_TYPE`
- APE: `Media`; read only: `RELEASE_TYPE`
- MP4: `MEDIA`; read only: `RELEASE_TYPE`
- Windows Media: `WM/Media`
- RIFF INFO: `IMED`

#### Release type

What kind of release it is, such as `album`, `ep` or `live`.

- ID3: `TXXX:MusicBrainz Album Type`; also `TXXX:RELEASETYPE`; read only: `TXXX:RELEASE_TYPE`,
  `TXXX:ReleaseType`
- Vorbis comment: `RELEASETYPE`; also `MUSICBRAINZ_ALBUMTYPE`; read only: `RELEASE_TYPE`
- APE: `MUSICBRAINZ_ALBUMTYPE`; also `ReleaseType`; read only: `RELEASE_TYPE`
- MP4: `MusicBrainz Album Type`; read only: `RELEASE_TYPE`
- Windows Media: `RELEASETYPE`

#### Release status

How official it is, such as `official` or `bootleg`.

- ID3: `TXXX:MusicBrainz Album Status`; also `TXXX:RELEASESTATUS`; read only: `TXXX:RELEASE_TYPE`,
  `TXXX:ReleaseType`
- Vorbis comment: `RELEASESTATUS`; also `MUSICBRAINZ_ALBUMSTATUS`; read only: `RELEASE_TYPE`
- APE: `MUSICBRAINZ_ALBUMSTATUS`; also `ReleaseStatus`; read only: `RELEASE_TYPE`
- MP4: `MusicBrainz Album Status`; read only: `RELEASE_TYPE`
- Windows Media: `RELEASESTATUS`

#### Release country

The country that it was released in, as a code.

- ID3: `TXXX:MusicBrainz Album Release Country`; also `TXXX:RELEASECOUNTRY`
- Vorbis comment: `RELEASECOUNTRY`
- APE: `Releasecountry`
- MP4: `MusicBrainz Album Release Country`
- Windows Media: `RELEASECOUNTRY`

#### Compilation

`1` for an album with songs by different artists, so that players keep it whole.

- ID3: `TCMP`
- Vorbis comment: `COMPILATION`
- APE: `Compilation`
- MP4: `cpil` atom
- Windows Media: `WM/IsCompilation`

#### Release series

A series of releases that this one belongs to.

- ID3: `TXXX:SERIES`; also `TXXX:Series`
- Vorbis comment: `SERIES`
- APE: `Series`
- MP4: `SERIES`; also `Series`
- Windows Media: `SERIES`

### Classical music

#### Work

The whole piece that the track is a part of.

- ID3: `TXXX:WORK`; also `TXXX:Work`
- Vorbis comment: `WORK`
- APE: `Work`
- MP4: `©wrk` atom; also `WORK`
- Windows Media: `WM/Work`

#### Movement

The name of the movement.

- ID3: `MVNM`
- Vorbis comment: `MOVEMENTNAME`
- APE: `MOVEMENTNAME`
- MP4: `©mvn` atom
- Windows Media: `MOVEMENTNAME`

#### Movement number

The number of the movement in the work.

- ID3: `MVIN`
- Vorbis comment: `MOVEMENT`
- APE: `MOVEMENT`
- MP4: `©mvi` atom
- Windows Media: `MOVEMENT`

#### Total movements

How many movements the work has.

- ID3: `MVIN`
- Vorbis comment: `MOVEMENTTOTAL`
- APE: `MOVEMENTTOTAL`
- MP4: `©mvc` atom
- Windows Media: `MOVEMENTTOTAL`

### Rights, links and the file

#### Copyright

Who has the rights to the music.

- ID3: `TCOP`
- Vorbis comment: `COPYRIGHT`
- APE: `Copyright`
- MP4: `cprt` atom
- Windows Media: `Copyright`
- RIFF INFO: `ICOP`

#### Recording copyright

Who has the rights to the recording, the line with ℗.

- ID3: `TPRO`
- Vorbis comment: `PRODUCED_NOTICE`
- APE: `Publicationright`
- MP4: `©phg` atom
- Windows Media: `PRODUCED_NOTICE`

#### License

The license of the recording, as a name or a link.

- ID3: `TXXX:LICENSE`; also `WCOP`
- Vorbis comment: `LICENSE`
- APE: `License`
- MP4: `LICENSE`
- Windows Media: `LICENSE`

#### Artist website

The website of the artist.

- ID3: `WOAR`
- Vorbis comment: `WEBSITE`
- APE: `Weblink`
- MP4: `URL_OFFICIAL_ARTIST_SITE`; also `WEBSITE`
- Windows Media: `WM/AuthorURL`

#### Contact

How to reach the artist or the label.

- ID3: `TXXX:CONTACT`
- Vorbis comment: `CONTACT`
- APE: `Contact`
- MP4: `CONTACT`
- Windows Media: `CONTACT`

#### Recording website

A page about this recording.

- ID3: `WOAF`
- Vorbis comment: `WWWAUDIOFILE`
- APE: `WWWAudioFile`
- MP4: `WWWAUDIOFILE`
- Windows Media: `WM/AudioFileURL`

#### Source website

Where the file comes from.

- ID3: `WOAS`
- Vorbis comment: `WWWAUDIOSOURCE`
- APE: `WWWAudioSource`
- MP4: `WWWAUDIOSOURCE`
- Windows Media: `WM/AudioSourceURL`

#### Label website

The website of the label.

- ID3: `WPUB`
- Vorbis comment: `WWWPUBLISHER`
- APE: `WWWPublisher`
- MP4: `WWWPUBLISHER`
- Windows Media: `WWWPUBLISHER`

#### Radio station website

The website of a radio station.

- ID3: `WORS`
- Vorbis comment: `WWWRADIOPAGE`; also `WWWRADIO`
- APE: `WWWRadioPage`; also `WWWRadio`
- MP4: `WWWRADIOPAGE`; also `WWWRADIO`
- Windows Media: `WWWRADIOPAGE`; also `WWWRADIO`

#### Purchase information

Where the recording is offered.

- ID3: `WCOM`
- Vorbis comment: `WWWCOMMERCIALINFO`
- APE: `WWWCommercialInfo`
- MP4: `WWWCOMMERCIALINFO`
- Windows Media: `WM/PromotionURL`

#### Payment website

Where to pay for it.

- ID3: `WPAY`
- Vorbis comment: `WWWPAYMENT`
- APE: `WWWPayment`
- MP4: `WWWPAYMENT`
- Windows Media: `WWWPAYMENT`

#### Encoded by

The person or company that made the file.

- ID3: `TENC`
- Vorbis comment: `ENCODEDBY`; also `ENCODED-BY`, `ENCODED_BY`, `ENCODED BY`
- APE: `EncodedBy`
- MP4: `©enc` atom
- Windows Media: `WM/EncodedBy`
- RIFF INFO: `IENC`

#### Encoder

The software that made the file, with its settings.

- ID3: `TSSE`
- Vorbis comment: `ENCODERSETTINGS`; also `ENCODER`
- APE: `EncoderSettings`
- MP4: `©too` atom
- Windows Media: `WM/EncodingSettings`
- RIFF INFO: `ISFT`

#### Original file name

The name that the file had at first.

- ID3: `TOFN`
- Vorbis comment: `ORIGINALFILENAME`; also `ORIGINAL FILENAME`
- APE: `Originalfilename`; also `Original Filename`
- MP4: `ORIGINAL FILENAME`
- Windows Media: `WM/OriginalFilename`

#### File owner

Who owns or has licensed this copy.

- ID3: `TOWN`
- Vorbis comment: `OWNER`
- APE: `Owner`
- MP4: `ownr` atom
- Windows Media: `OWNER`

#### Radio station

The radio station that a recording is from.

- ID3: `TRSN`
- Vorbis comment: `RADIO_STATION`
- APE: `Radio Station`
- MP4: `RADIO_STATION`
- Windows Media: `RADIO_STATION`

### Loudness

The app [plays songs equally loud](./sound.md#play-all-songs-equally-loud) with the first four of
these, and can calculate them.

#### Track gain

How much louder or quieter the song is to play, in dB.

- ID3: `TXXX:REPLAYGAIN_TRACK_GAIN`; also `TXXX:replaygain_track_gain`, `TXXX:ReplayGain_Track_Gain`
- Vorbis comment: `REPLAYGAIN_TRACK_GAIN`; also `R128_TRACK_GAIN`
- APE: `REPLAYGAIN_TRACK_GAIN`
- MP4: `replaygain_track_gain`; also `REPLAYGAIN_TRACK_GAIN`
- Windows Media: `REPLAYGAIN_TRACK_GAIN`

#### Track peak

The loudest point of the song.

- ID3: `TXXX:REPLAYGAIN_TRACK_PEAK`; also `TXXX:replaygain_track_peak`, `TXXX:ReplayGain_Track_Peak`
- Vorbis comment: `REPLAYGAIN_TRACK_PEAK`
- APE: `REPLAYGAIN_TRACK_PEAK`
- MP4: `replaygain_track_peak`; also `REPLAYGAIN_TRACK_PEAK`
- Windows Media: `REPLAYGAIN_TRACK_PEAK`

#### Album gain

The same for the album as a whole, so that its quiet songs stay quiet.

- ID3: `TXXX:REPLAYGAIN_ALBUM_GAIN`; also `TXXX:replaygain_album_gain`, `TXXX:ReplayGain_Album_Gain`
- Vorbis comment: `REPLAYGAIN_ALBUM_GAIN`; also `R128_ALBUM_GAIN`
- APE: `REPLAYGAIN_ALBUM_GAIN`
- MP4: `replaygain_album_gain`; also `REPLAYGAIN_ALBUM_GAIN`
- Windows Media: `REPLAYGAIN_ALBUM_GAIN`

#### Album peak

The loudest point of the album.

- ID3: `TXXX:REPLAYGAIN_ALBUM_PEAK`; also `TXXX:replaygain_album_peak`, `TXXX:ReplayGain_Album_Peak`
- Vorbis comment: `REPLAYGAIN_ALBUM_PEAK`
- APE: `REPLAYGAIN_ALBUM_PEAK`
- MP4: `replaygain_album_peak`; also `REPLAYGAIN_ALBUM_PEAK`
- Windows Media: `REPLAYGAIN_ALBUM_PEAK`

#### Track range

How far the loud and the quiet parts of the song are apart.

- ID3: also `TXXX:REPLAYGAIN_TRACK_RANGE`, `TXXX:replaygain_track_range`,
  `TXXX:ReplayGain_Track_Range`
- Vorbis comment: also `REPLAYGAIN_TRACK_RANGE`
- APE: also `REPLAYGAIN_TRACK_RANGE`
- MP4: also `replaygain_track_range`, `REPLAYGAIN_TRACK_RANGE`
- Windows Media: also `REPLAYGAIN_TRACK_RANGE`

#### Album range

The same for the album.

- ID3: also `TXXX:REPLAYGAIN_ALBUM_RANGE`, `TXXX:replaygain_album_range`,
  `TXXX:ReplayGain_Album_Range`
- Vorbis comment: also `REPLAYGAIN_ALBUM_RANGE`
- APE: also `REPLAYGAIN_ALBUM_RANGE`
- MP4: also `replaygain_album_range`, `REPLAYGAIN_ALBUM_RANGE`
- Windows Media: also `REPLAYGAIN_ALBUM_RANGE`

#### Reference loudness

The loudness that the gains aim at.

- ID3: also `TXXX:REPLAYGAIN_REFERENCE_LOUDNESS`, `TXXX:replaygain_reference_loudness`,
  `TXXX:ReplayGain_Reference_Loudness`
- Vorbis comment: also `REPLAYGAIN_REFERENCE_LOUDNESS`
- APE: also `REPLAYGAIN_REFERENCE_LOUDNESS`
- MP4: also `replaygain_reference_loudness`, `REPLAYGAIN_REFERENCE_LOUDNESS`
- Windows Media: also `REPLAYGAIN_REFERENCE_LOUDNESS`

#### Relative volume

A change of the volume that an older program has stored.

- ID3: read only: `RVA2:track`, `RVA2:album`; ignored: `RVAD`, `RVA2`

#### MP3Gain undo

What the program MP3Gain needs to take its change back.

- ID3: read only: `TXXX:MP3GAIN_UNDO`
- Vorbis comment: read only: `MP3GAIN_UNDO`
- APE: read only: `MP3GAIN_UNDO`

#### MP3Gain track range

The quietest and the loudest point that MP3Gain found in the song.

- ID3: read only: `TXXX:MP3GAIN_MINMAX`
- Vorbis comment: read only: `MP3GAIN_MINMAX`
- APE: read only: `MP3GAIN_MINMAX`

#### MP3Gain album range

The same for the album.

- ID3: read only: `TXXX:MP3GAIN_ALBUM_MINMAX`
- Vorbis comment: read only: `MP3GAIN_ALBUM_MINMAX`
- APE: read only: `MP3GAIN_ALBUM_MINMAX`

#### iTunes Sound Check

The loudness values of iTunes.

- ID3: read only: `COMM:iTunNORM`
- MP4: read only: `iTunNORM`

#### iTunes gapless data

What iTunes needs to play songs without a gap.

- ID3: read only: `COMM:iTunSMPB`
- MP4: read only: `iTunSMPB`

#### iTunes gapless album

Whether iTunes plays the album without gaps, `1` or `0`.

- ID3: read only: `COMM:iTunPGAP`
- MP4: read only: `pgap` atom

### What programs keep for themselves

[Look Up Tags](./lookup.md) fills in the MusicBrainz IDs, and finds the same release again by
them.

#### Play count

How often another player has played the song.

- ID3: read only: `PCNT`, `TXXX:FMPS_Playcount`, `TXXX:FMPS_PlayCount`, `TXXX:FMPS_PLAYCOUNT`
- Vorbis comment: read only: `PLAYCOUNT`, `FMPS_PLAYCOUNT`
- APE: read only: `PlayCount`, `FMPS_PLAYCOUNT`
- MP4: read only: `FMPS_Playcount`, `FMPS_PlayCount`, `FMPS_PLAYCOUNT`

#### Private frames

Data that another program has put into an MP3 file for itself.

- ID3: ignored: `PRIV`

#### Unique file identifiers

A code by which a database knows the file.

- ID3: ignored: `UFID`

#### CD identifier

The layout of the CD that the song was ripped from.

- ID3: ignored: `MCDI`

#### CD table of contents

The same, as text.

- ID3: read only: `TXXX:CDTOC`
- Vorbis comment: read only: `CDTOC`
- APE: read only: `CDTOC`
- MP4: read only: `CDTOC`

#### Disc ID

The code of the CD in an online database of discs.

- ID3: read only: `TXXX:DISCID`, `COMM:CDDB Disc ID`, `TXXX:DiscID`
- Vorbis comment: read only: `DISCID`, `CDDB DISC ID`
- APE: read only: `DiscID`
- MP4: read only: `DISCID`, `DiscID`

#### AccurateRip disc ID

The code by which AccurateRip checks a rip.

- ID3: read only: `TXXX:ACCURATERIPDISCID`, `TXXX:AccurateRipDiscID`
- Vorbis comment: read only: `ACCURATERIPDISCID`
- APE: read only: `ACCURATERIPDISCID`
- MP4: read only: `ACCURATERIPDISCID`, `AccurateRipDiscID`

#### iTunes CDDB IDs

The codes with which iTunes looked the CD up.

- ID3: read only: `COMM:iTunes_CDDB_IDs`
- Vorbis comment: read only: `ITUNES_CDDB_IDS`
- MP4: read only: `iTunes_CDDB_IDs`

#### iTunes CDDB data

What iTunes got from that lookup.

- ID3: read only: `COMM:iTunes_CDDB_1`
- Vorbis comment: read only: `ITUNES_CDDB_1`
- MP4: read only: `iTunes_CDDB_1`

#### iTunes content ID

The number of the song in the iTunes Store.

- MP4: read only: `cnID` atom

#### iTunes artist ID

The number of the artist there.

- MP4: read only: `atID` atom

#### iTunes album ID

The number of the album there.

- MP4: read only: `plID` atom

#### iTunes composer ID

The number of the composer there.

- MP4: read only: `cmID` atom

#### iTunes genre ID

The number of the genre there.

- MP4: read only: `geID` atom

#### iTunes storefront ID

The country of the store that the song was bought in.

- MP4: read only: `sfID` atom

#### iTunes account ID

The account that bought it.

- MP4: read only: `apID` atom

#### MusicBrainz recording ID

The recording in the MusicBrainz database.

- ID3: `UFID:http://musicbrainz.org`; also `TXXX:MusicBrainz Track Id`
- Vorbis comment: `MUSICBRAINZ_TRACKID`
- APE: `MUSICBRAINZ_TRACKID`
- MP4: `MusicBrainz Track Id`
- Windows Media: `MusicBrainz/Track Id`

#### MusicBrainz release track ID

The track on one release there.

- ID3: `TXXX:MusicBrainz Release Track Id`
- Vorbis comment: `MUSICBRAINZ_RELEASETRACKID`
- APE: `MUSICBRAINZ_RELEASETRACKID`
- MP4: `MusicBrainz Release Track Id`
- Windows Media: `MusicBrainz/Release Track Id`

#### MusicBrainz release ID

The release, which is one edition of an album.

- ID3: `TXXX:MusicBrainz Album Id`
- Vorbis comment: `MUSICBRAINZ_ALBUMID`
- APE: `MUSICBRAINZ_ALBUMID`
- MP4: `MusicBrainz Album Id`
- Windows Media: `MusicBrainz/Album Id`

#### MusicBrainz release group ID

The album with all its editions.

- ID3: `TXXX:MusicBrainz Release Group Id`
- Vorbis comment: `MUSICBRAINZ_RELEASEGROUPID`
- APE: `MUSICBRAINZ_RELEASEGROUPID`
- MP4: `MusicBrainz Release Group Id`
- Windows Media: `MusicBrainz/Release Group Id`

#### MusicBrainz artist ID

The artist of the song.

- ID3: `TXXX:MusicBrainz Artist Id`
- Vorbis comment: `MUSICBRAINZ_ARTISTID`
- APE: `MUSICBRAINZ_ARTISTID`
- MP4: `MusicBrainz Artist Id`
- Windows Media: `MusicBrainz/Artist Id`

#### MusicBrainz release artist ID

The artist of the album.

- ID3: `TXXX:MusicBrainz Album Artist Id`
- Vorbis comment: `MUSICBRAINZ_ALBUMARTISTID`
- APE: `MUSICBRAINZ_ALBUMARTISTID`
- MP4: `MusicBrainz Album Artist Id`
- Windows Media: `MusicBrainz/Album Artist Id`

#### MusicBrainz work ID

The composition that is performed.

- ID3: `TXXX:MusicBrainz Work Id`
- Vorbis comment: `MUSICBRAINZ_WORKID`
- APE: `MUSICBRAINZ_WORKID`
- MP4: `MusicBrainz Work Id`
- Windows Media: `MusicBrainz/Work Id`

#### MusicBrainz disc ID

The CD by the layout of its tracks.

- ID3: `TXXX:MusicBrainz Disc Id`
- Vorbis comment: `MUSICBRAINZ_DISCID`
- APE: `MUSICBRAINZ_DISCID`
- MP4: `MusicBrainz Disc Id`
- Windows Media: `MusicBrainz/Disc Id`

#### MusicBrainz composer ID

The composer.

- ID3: `TXXX:MusicBrainz Composer Id`
- Vorbis comment: `MUSICBRAINZ_COMPOSERID`
- APE: `MUSICBRAINZ_COMPOSERID`
- MP4: `MusicBrainz Composer Id`
- Windows Media: `MusicBrainz/Composer Id`

#### MusicBrainz original artist ID

The artist of the original.

- ID3: `TXXX:MusicBrainz Original Artist Id`
- Vorbis comment: `MUSICBRAINZ_ORIGINALARTISTID`
- APE: `MUSICBRAINZ_ORIGINALARTISTID`
- MP4: `MusicBrainz Original Artist Id`
- Windows Media: `MusicBrainz/Original Artist Id`

#### MusicBrainz original release ID

The release of the original.

- ID3: `TXXX:MusicBrainz Original Album Id`
- Vorbis comment: `MUSICBRAINZ_ORIGINALALBUMID`
- APE: `MUSICBRAINZ_ORIGINALALBUMID`
- MP4: `MusicBrainz Original Album Id`
- Windows Media: `MusicBrainz/Original Album Id`

#### AcoustID

The song in the AcoustID database, which knows music by its sound.

- ID3: read only: `TXXX:Acoustid Id`
- Vorbis comment: read only: `ACOUSTID_ID`
- APE: read only: `Acoustid_Id`
- MP4: read only: `Acoustid Id`

#### AcoustID fingerprint

The fingerprint of the sound that the AcoustID was found with.

- ID3: read only: `TXXX:Acoustid Fingerprint`
- Vorbis comment: read only: `ACOUSTID_FINGERPRINT`
- APE: read only: `Acoustid_Fingerprint`
- MP4: read only: `Acoustid Fingerprint`

## More about some tags

Most fields of the app are those that [MusicBrainz
Picard](https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html) uses, so
other programs read and write the same values. Some tags need a remark:

- When a save writes APE or MP4 metadata, it upgrades APEv1 to APEv2 and stores **Genre** in `©gen`
  instead of the old `gnre` atom. If both are present, `©gen` takes precedence.
- **Movement number** and **Total movements** share a frame in ID3, as `2/4`, like tracks and discs.
- **Arranger**, **DJ mixer**, **Mixer**, **Engineer** and **Producer** are entries of one frame in
  ID3, which is `IPLS` in ID3v2.3. A save leaves the entries with other roles as they are. A custom
  tag can have any other role, such as `TIPL:executive producer`.
- **Performer** has the instrument in parentheses behind the name, as in `Nora Vale (guitar)`.
  ID3v2.4 also has a [list of musicians](#musicians-in-id3).
- **Compilation** is `1` to group tracks by different artists together, or else `0`.
- ID3 web addresses use ASCII. **Artist website** and **Purchase information** can have several
  addresses, each in its own frame in both ID3v2.3 and ID3v2.4. The other links hold one each.
  **Purchase information** is about offers for the recording. **Payment website** is where you pay.
- **Release series** names a series of albums or other releases. It has its own field, separate from
  **Label** and the name of a TV show.
- **Comment** uses the first ID3 comment without a description. To edit one with a description such
  as `Review`, add `COMM:Review` to a [custom tag](./custom-tags.md). An edit changes the first
  language of that description and keeps its language code. A new comment uses `XXX` for an
  unspecified language. The playback and disc data in `COMM` fields, such as `COMM:iTunNORM`, have
  one value.
- **Encoder** is the software, and **Encoded by** the person. Picard writes the person to the `©too`
  atom of M4A files, where most programs have the software.
- **Original date** is only the year in ID3v2.3, in `TORY`. Unlike Picard, the app writes **Mood**
  and **Disc subtitle** to ID3v2.3 too, like the sort tags.
- **Album version** is for text such as `Deluxe Edition`. No standard names a field for it, but
  several players read `ALBUMVERSION`. **Album subtitle** has a field named in the same way, which
  no other program is known to use.
- **Work** is in `TIT1` in files from Apple Music that use movements. The app shows that frame as
  **Grouping**.
- **BPM** holds the number of beats per minute. When you [tap or calculate the
  tempo](./edit-tags.md#find-the-tempo), only the number goes into the tag. The question mark for an
  unsure result stays in the editor. The `tmpo` atom holds only whole numbers.
- **Track gain**, **Track peak**, **Album gain** and **Album peak** are the values of ReplayGain,
  which [the app can calculate](./sound.md#play-all-songs-equally-loud). When the app skips a file
  that ends too early, that file keeps its track values and the whole album keeps its album values.

In ID3, **License** shows `TXXX:LICENSE` first, then `WCOP`. MusicBrainz Picard reads both as
separate values. If the file has a link in `WCOP` and the license is one ASCII web address, a save
updates that link and removes `TXXX:LICENSE`. Otherwise it writes `TXXX:LICENSE` and removes the
link only if you edited **License**. This keeps a license name and its link together.

**Track range**, **Album range** and **Reference loudness** have no field of the app, so a
save never adds them to a file.

Opus files often have R128 gains, in `R128_TRACK_GAIN` and `R128_ALBUM_GAIN`. To show one as
**Track gain** or **Album gain** in dB, the app divides the number by 256 and adds 5. It shows two
decimals and keeps the original number when the value stays the same. A save converts another value
back to the nearest whole number.

Some fields are only read for a reason. `PUBLISHER`, `ORGANIZATION` and `Publisher` can name another
company than the **Label**, as many files have both. `MusicBrainz Album Comment` tells a release
from others of the same name. That is mostly its version, but can also be a country, for example.
The [split fields with bars](#several-artists) are also read only, and `GRP1` is for the grouping in
iTunes alone.

### Musicians in ID3

ID3v2.4 has a list of musicians in the frame `TMCL`, with an instrument for each. **Performer**
shows it like the text of other files: `Nora Vale (guitar)` plays the guitar, and `Nora Vale` has no
instrument. MusicBrainz Picard writes the performers only to this list. In Mp3tag it is
**MUSICIANCREDITS**, while **PERFORMER** is the text field that the app writes.

- The list is set to **Read and update**. If the text field has other people than the list, the text
  field counts, and a save makes the list the same. **Info** shows that before you save.
- One text can name all of them, as in `Nora Vale (guitar); Tom Reed (bass)`. If the list has the
  same people, it stays as it is. Otherwise a save divides the text at each semicolon followed by a
  space, except in parentheses. In [Split Cell](./several-values.md) and [Edit
  Credits](./pictures.md#credits) each row is one musician, also if the name has a semicolon. Only a
  save that changes the tag to ID3v2.3 can divide such a name in the list of all people.
- To write the list to every file, set `TMCL` to **Read and write** under **Tag Mapping** →
  **Performer**. To have it apart from the text field, choose **Ignore** there and add `TMCL` to a
  custom tag.
- A save writes the text in the last parentheses as the instrument. A musician without one gets
  `performer`, as from Picard. Musicians that you do not change stay as they are, so a name that has
  parentheses itself, such as `Tom Reed (Junior)`, keeps them.
- ID3v2.3 has one list for musicians and all other roles, which does not say who plays an
  instrument. The app does not show the musicians in it as **Performer**. If a save changes a tag to
  ID3v2.3, the text field gets them, even where a save otherwise only updates the fields that are
  there. They also go into that list with their instruments as roles, unless a save [removes all
  unmapped fields](./metadata.md), as no tag has them there.
- If you set the text field to **Ignore** or remove it from **Performer**, a tag of ID3v2.3 has no
  place for the performers. They then only go into that list, and a later save that removes all
  unmapped fields takes them out. **Info** shows that beforehand.

### Which date counts

The formats have a plain date, such as `DATE` or `TDRC`, that does not say which date it is. Most
programs write the date of the release there, and most players show it as the year of the album. So
the app uses it for **Release date**, together with the fields that are named after the release.

- Within each kind of metadata, the fields that are named after the release come before the plain
  date, as their meaning is clear. These are all those of **Release date** except `YEAR`, which
  comes last.
- A more exact form of the same date counts instead, in whichever field it is. With `2004` in
  `RELEASEYEAR` and `2004-06-05` in `DATE`, the tag shows `2004-06-05`. The same goes for **Original
  date** and **Recording date**. A field that is only read has no part in this.
- A real date comes before other text, such as `0` or `unknown`.

A save stores the date that you see in the plain date and in each of the other fields that the file
has, also without an edit of the date. If they had different dates, only that one is left. [**Info**
lists the change](./saving.md) before you save.

`RELEASE DATE`, with a space, is what CUETools and CUERipper write, and Symfonium reads it. In ID3
they use `TDRL`, so there is no `TXXX:RELEASE DATE` in the list. You can add it in **Edit Tag** if
your files have it.

If you use the plain date for something else, such as the date of a recording, [move it to another
tag](./dates.md#which-date-a-file-means).

### Release numbers

[Look Up Tags](./lookup.md) takes the track position on the disc, even when the
sleeve says `A1`. A hidden track before the first and separate data tracks are available for
matching and stay out of **Total tracks**. **Release date** is the date of the edition you choose.
**Original date** is the first release date of the album. A year alone stays a year. **Release
country** gets a code, including `XE` for Europe and `XW` for Worldwide.

The lookup takes the artists as credited, with their join words. Sort names and splits start off.
Labels, catalog numbers, ISRCs and people can each have several values. Credits come from the
recording and the works it performs. A credit on the release counts for a song only if it names that
disc. The lookup offers **Compilation** with the value `1` only for the MusicBrainz album artist
_Various Artists_. For any other album artist it leaves that tag alone.

Existing MusicBrainz release track IDs take precedence when matching. A recording ID also identifies
a track if the recording appears only once on that release. Otherwise the app compares the disc,
track position, title and length. It leaves ties for you to decide.

**Look Up Tags** offers the IDs of the release, release group, release artists, release track,
recording, artists, works and composers. Choose them separately from the names. Several artists
can have separate IDs even when you keep the credit as one name. You can also edit the disc ID,
original artist ID and original release ID yourself. The selected track alone does not identify
the pressing or the original release.

**Release type** describes the kind of release, **Release status** how official it is and
**Medium** the format it came out on. **Compilation** tells players to group tracks by different
artists together. A best-of album by one artist can have `compilation` as a type and `0` for
**Compilation**.

The editor offers MusicBrainz [release types](https://musicbrainz.org/doc/Release_Group/Type),
[statuses](https://musicbrainz.org/doc/Style/Release#Status) and common
[media](https://musicbrainz.org/statistics/formats). As in Picard, types and statuses are lowercase
and media keep their capitalization. Choosing a type puts the main type first, then the further
types in list order, then any other words in their original order. Words you keep retain their
spelling. A choice that leaves the types the same leaves their order alone. The usual [rules for
multiple values](./saving.md) apply.

`RELEASE_TYPE` (including `TXXX:RELEASE_TYPE`) and `TXXX:ReleaseType` start as **Read only**.
A choice for one of them counts in all three tags. A save writes the words to the normal fields.
Choose **Read and remove** to take the old field out too. The app does not write numbers back.

The numbers are positions in Helium Music Manager's list of release types. Files confirmed
1, 2, 3, 6, 7, 8, 13 and 14, and the rest follow the order of the list. Other numbers give no
value. Text in the same fields is the release type as it stands.

## Pictures, identifiers and lyrics

What other programs keep for themselves starts as **Read only** if it is text or a number, and as
**Ignore** if it is binary data or [a rating](#favorites-and-ratings). A save leaves these fields as
they are, even with **Remove all unmapped fields** on. **Pictures** start as **Read and write**, and
a save leaves those that you have not edited as they are. To delete any of these fields, select
their tags in **Tag Mapping** and choose **Set All Fields** → **Remove**. To change individual
fields, use **Edit Tag**. Choose **Read and write** to put a value in a text field, or **Read and
update** if the field must already exist.

- **Pictures** includes FLAC picture blocks and the older Vorbis field `COVERART`, whose picture
  goes into `METADATA_BLOCK_PICTURE` with a save that changes the comments. In APE each picture type
  has a field of its own, such as `Cover Art (Front)` or `Cover Art (Back)`. The legacy
  `COVERARTMIME` only describes a picture, so you can choose **Ignore** or **Remove** for it. Where
  a kind of metadata is on **Read and remove**, a save
  [moves the pictures](./formats.md#pictures-in-two-kinds-of-metadata) in fields on **Read and
  write** to another kind, and the others go with their metadata.
- [**Look Up Tags**](./lookup.md) adds the **Front cover** through the same fields as **Edit
  Pictures**. A back cover alone leaves room for a front cover. In MP4 and M4A, pictures have no
  type, so the first counts as the front. **Overwrite existing values** lets a different front cover
  replace it, and repairs the same one if [Windows has damaged it](./limits.md#windows). A match
  with the same picture leaves its description alone.
- **Edit Tag** lists each ID3 owner separately. A frame ID alone, such as `PRIV`, covers the owners
  no tag lists. It stays last and offers **Ignore** and **Remove**. A trailing colon, as in `POPM:`,
  selects frames with no owner. In tags that can have a column, an owner field with a value also
  offers **Read only** and **Read and remove**. The latter leaves raw bytes in place when there is
  no value to take. Only the MusicBrainz owner of `UFID` can store edits.
- `PRIV:PeakValue` and `PRIV:AverageLevel` hold 32-bit little-endian numbers. Under `PRIV:WM/`,
  `MediaClassPrimaryID`, `MediaClassSecondaryID`, `WMContentID`, `WMCollectionID` and
  `WMCollectionGroupID` are UUIDs in Windows byte order. `Provider` and `UniqueFileIdentifier` hold
  UTF-16 text. Other private frames and `UFID` supply text only if every byte is printable ASCII.
  Picard's `UFID:http://musicbrainz.org` holds one **MusicBrainz recording ID** of up to 64
  printable ASCII characters. A save also updates `TXXX:MusicBrainz Track Id` where a file has it.
  If the two disagree, the identifier in `UFID` comes first.
- `PCNT` holds a play count. Some programs reversed the bytes, so for exactly four bytes the app
  uses the smaller of the two numbers. **Rating** ignores `POPM` by default and can [read
  it](#favorites-and-ratings) as stars. In a custom tag, `POPM:email` shows the number that is
  stored. **Edit Tag** shows the play count too. `RVA2` shows volume adjustments in dB.
- In MP4, `plID` holds the album ID and `pgap` the gapless album flag, 1 or 0. Neither these nor
  other numeric iTunes Store IDs can store edits.
- A scan keeps a label for each embedded picture. The [**Pictures** column](./pictures.md) shows the
  first in tag and field order. MP4 has no picture names. **Edit Tag** reads the sample file's
  pictures to show their type, format and size. Other binary data shows its size. A description
  never supplies a value for a tag or a search.
- The field of the app for [**Lyrics**](#lyrics) holds the text, including line breaks and any times
  at the start of lines. A save adds it for an edit, including one kept in the library. It does not
  copy another version of the lyrics there just because you saved another tag. The other fields may
  hold different versions. To keep them in
  step, choose **Read and update** for the ones you want to change together.
- In an MP3 file with both ID3 and APE, an edit also updates an existing APE `Lyrics` field.
  **Info** lists both changes. To edit only `USLT`, set APE `Lyrics` to **Read only**.
- ID3 stores a language and a description with the text. An edit changes the first language of the
  chosen field and keeps both its language and description. A new `USLT` has no description and uses
  `XXX` for an unspecified language. Each description is a separate field. Add one such as
  `USLT:Translation` to **Lyrics** or a custom tag to include it.
- Clearing a comment or **Lyrics** clears the language shown. If another language would take its
  place, only a file in the library can keep the cell empty. **Remove** takes out all languages of
  that description. `SYLT` stores timing separately and starts as **Ignore**. To remove a Lyrics3
  tag, choose **Remove** for the whole tag in **Metadata in Files**.
- The MP4 atom `rtng` marks explicit content. It is no rating.

## Favorites and ratings

**Favorite** has a field of its own, `MO_FAVORITE`, with `1` for a favorite. Other songs do not have
the field. Players that know favorites mostly keep them in their own database.

**Rating** counts up to 5 stars. The app stores it in the field `FMPS_RATING` of the [Free Media
Player Specifications](https://freedesktop.org/wiki/Specifications/free-media-player-specs/), as a
number up to 1. So `0.7` stands for 3.5 stars. A song with a 0 in this or another field for ratings
is not rated. The 0 stays in the file until you rate the song.

In Windows Media files a save also writes `WM/SharedUserRating`. Windows has whole stars from one to
five, stored as 1, 25, 50, 75 and 99. A rating in between goes to the nearest whole star, with half
a star rounding up. The app reads `FMPS_RATING` first, so that it can show the exact rating. If you
change stars in Windows and want to see those, put `WM/SharedUserRating` above `FMPS_RATING` in
**Edit Tag**. Then the app shows whole stars. The fixed field `Rating` can mean different things in
different files and has no part in the stars.

The other fields for ratings are ignored at first, as the same number can stand for different
ratings. To use one, select **Rating** under **Tag Mapping**, choose **Edit Tag** and change what
the app does with the field:

- **Read only** shows its rating if the file has no `FMPS_RATING`. The next save stores that in
  `FMPS_RATING` too, and the field stays as it is.
- **Read and update** also stores new ratings in it. A text field keeps the scale that it has. Only
  a `RATING` in percent changes to stars with a rating of a quarter star or less, as 5 or less would
  be read as stars.
- **Read and remove** moves the rating to `FMPS_RATING` with the next save.

| Field                         | How the app reads it                                                           |
| ----------------------------- | ------------------------------------------------------------------------------ |
| `RATING`, `Rating`, `rating`  | Up to 5 as stars, and more than that as percent, so that 80 stands for 4 stars |
| `rate` atom and `IRTD`        | As percent                                                                     |
| `POPM:` with the owner's name | By the numbers of Windows, MediaMonkey and MusicBee, as in the next table      |

A percentage of 5 or less in a `RATING` field would be read as stars. `POPM` is binary, so nothing
is stored in it. Each program puts its own name into it, such as
`POPM:Windows Media Player 9 Series`. Add that field in **Edit Tag** to read it.

| Stars  | 0.5 | 1   | 1.5 | 2   | 2.5 | 3   | 3.5 | 4   | 4.5 | 5   |
| ------ | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `POPM` | 13  | 1   | 54  | 64  | 118 | 128 | 186 | 196 | 242 | 255 |

Programs that spread the numbers evenly write 51, 102, 153 and 204 for one to four stars, which the
app reads as such. Any other number counts for whole stars: up to 31 for one, up to 95 for two, up
to 159 for three, up to 223 for four and more than that for five.

## Several values

[Split Cell](./several-values.md) lets you give a tag several values. For
example, **Label** can have `Pine Records` and `Birch Music` on separate rows. A FLAC file gets
two Vorbis comments for the label. With ID3v2.4 the two values go in the same `TPUB` frame.
With ID3v2.3 that frame holds one text, `Pine Records; Birch Music`. **Info** lists such edits
under **Values saved together**. The choice of fields in **Tag Mapping** and the version in
**Metadata in Files** determine what a file can hold.

## Several artists

**Artist**, **Album artist**, **Artist sort** and **Album artist sort** can have a split, which says
what the names in their text are. The tag itself always keeps the whole text, so other programs show
it as before. **Edit Tag** has a list of fields for each part.

- The **Split** fields have all names and the text between them, with the symbol `␟` around every
  name. `␟Nora Vale␟ feat. ␟Tom Reed␟` is the split of `Nora Vale feat. Tom Reed`. When another
  program has changed the text since, the split no longer fits and has no effect. Only this app
  reads these fields, and their names can still change before the first stable version.
- The **Names** fields have the names alone, as separate values. MusicBrainz Picard uses the same
  fields, so programs that know them can list a song under each artist. ID3v2.3, RIFF INFO, AIFF
  text and DSDIFF text have no separate values, and get no such field. A file that only has names is
  not split.

The **Artist split** fields of Helium Music Manager have bars around the names, as in
`|Nora Vale|feat.|Tom Reed|`. At least two names and all the text around them must match
**Artist** apart from whitespace. The spaces come from **Artist**. A save can copy the split to
the app's field and the names to `ARTISTS`. Choose **Read and remove** to take the old field out
as well, or **Ignore** to skip it. The app cannot write the form with bars.

An edit of the text removes a split that does not come with the new text, and names that are not
in it.

## Windows Media files

The fields are attributes of the whole file in the ASF header. The app reads the five fixed fields
`Title`, `Author`, `Copyright`, `Description` and `Rating` first. Then come the named fields in
Extended Content Description, Metadata and Metadata Library, in that order. The name can have
different capital letters. Some programs put a copy of a fixed field in Extended Content Description
as well. The app shows it once and replaces both together.

Windows stores the first artist in `Author` and each further artist in a separate `Author` in
Metadata Library. A save does the same. It puts a long text there too if it needs more than 65,535
bytes in UTF-16. Pictures are in `WM/Picture`. Even **Remove** for the whole kind of metadata leaves
fields for a particular stream or another language alone.

For track 3, `WM/TrackNumber` has 3 and the older `WM/Track` has 2. A save adds the first and
updates the second if the file has it. A number stays numeric where possible. Text such as `03`
keeps its leading zero. The total goes in `TRACKTOTAL`. The app also reads a total after a slash in
`WM/TrackNumber` and updates it there.

## Matroska files

Matroska and WebM files have fields with a name, as FLAC files do, such as `ARTIST`. The app writes
the ones that FFmpeg makes of the fields in a FLAC file, as most players expect these. The title is
`INFO:TITLE`, which is a part of the file outside of its tags, and the title that most players show.

A field can also have a level, which says what it is about: 30 for a song, 50 for an album, a film
or a concert, and 60 for a group of these. So `30:TITLE` is the title of a song and `50:TITLE` that
of its album. [The standard](https://www.matroska.org/technical/tagging.html) and programs such as
[Mp3tag](https://docs.mp3tag.de/mapping/) use levels. The app reads these fields, and a save updates
them in files that have them.

| Tag                             | Field                          | Other fields                                                                                                                |
| ------------------------------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| Title                           | `INFO:TITLE`                   | `TITLE`, `30:TITLE`                                                                                                         |
| Artist                          | `ARTIST`                       | `30:ARTIST`                                                                                                                 |
| Album                           | `ALBUM`                        | `30:ALBUM`                                                                                                                  |
| Album artist                    | `ALBUM_ARTIST`                 | `ALBUMARTIST`, `30:ALBUMARTIST`                                                                                             |
| Track                           | `PART_NUMBER`                  | `30:PART_NUMBER`, `TRACKNUMBER`, `TRACK`                                                                                    |
| Total tracks                    | `TRACKTOTAL`                   | `30:TOTAL_PARTS`, `TOTAL_PARTS`, `TOTALTRACKS`, `PART_NUMBER`, `30:PART_NUMBER`, `TRACKNUMBER`, `TRACK`                     |
| Disc                            | `DISC`                         | `50:PART_NUMBER`, `DISCNUMBER`                                                                                              |
| Total discs                     | `DISCTOTAL`                    | `50:TOTAL_PARTS`, `TOTALDISCS`, `DISC`, `50:PART_NUMBER`, `DISCNUMBER`                                                      |
| Release date                    | `DATE`                         | `50:DATE_RELEASED`, `DATE_RELEASED`, `30:DATE_RELEASED`, `30:DATE`, `50:DATE_RECORDED`, `30:DATE_RECORDED`, `DATE_RECORDED` |
| Genre                           | `GENRE`                        | `50:GENRE`, `30:GENRE`                                                                                                      |
| Composer                        | `COMPOSER`                     | `50:COMPOSER`, `30:COMPOSER`                                                                                                |
| Comment                         | `COMMENT`                      | `50:COMMENT`, `30:COMMENT`                                                                                                  |
| Title sort                      | `TITLESORT`                    | `30:TITLESORT`                                                                                                              |
| Artist sort                     | `ARTISTSORT`                   | `30:ARTISTSORT`                                                                                                             |
| Album sort                      | `ALBUMSORT`                    | `30:ALBUMSORT`                                                                                                              |
| Album artist sort               | `ALBUMARTISTSORT`              | `30:ALBUMARTISTSORT`                                                                                                        |
| Composer sort                   | `COMPOSERSORT`                 | `30:COMPOSERSORT`                                                                                                           |
| Original artist                 | `ORIGINALARTIST`               | `30:ORIGINALARTIST`, `30:ORIGARTIST`                                                                                        |
| Original lyricist               | `ORIGINAL_LYRICIST`            | `ORIGINALLYRICIST`, `30:ORIGINALLYRICIST`, `30:ORIGLYRICIST`                                                                |
| Original album                  | `ORIGINALALBUM`                | `30:ORIGINALALBUM`, `30:ORIGALBUM`                                                                                          |
| Original date                   | `ORIGINALDATE`                 | `30:ORIGINALDATE`, `30:ORIGYEAR`                                                                                            |
| Recording date                  | `RECORDINGDATE`                | `30:RECORDINGDATE`                                                                                                          |
| Conductor                       | `CONDUCTOR`                    | `50:CONDUCTOR`, `30:CONDUCTOR`                                                                                              |
| Performer                       | `LEAD_PERFORMER`               | `PERFORMER`, `50:LEAD_PERFORMER`, `30:LEAD_PERFORMER`, `30:PERFORMER`                                                       |
| Ensemble                        | `ENSEMBLE`                     | `30:ENSEMBLE`                                                                                                               |
| Lyricist                        | `LYRICIST`                     | `50:LYRICIST`, `30:LYRICIST`                                                                                                |
| Writer                          | `WRITER`                       | `WRITTEN_BY`, `50:WRITTEN_BY`, `30:WRITTEN_BY`, `30:WRITER`                                                                 |
| Arranger                        | `ARRANGER`                     | `30:ARRANGER`                                                                                                               |
| Remixer                         | `REMIXER`                      | `REMIXED_BY`, `30:REMIXED_BY`, `30:REMIXER`                                                                                 |
| DJ mixer                        | `DJMIXER`                      | `30:DJMIXER`                                                                                                                |
| Mixer                           | `MIXER`                        | `MIXED_BY`, `30:MIXED_BY`, `30:MIXER`                                                                                       |
| Engineer                        | `ENGINEER`                     | `SOUND_ENGINEER`, `30:SOUND_ENGINEER`, `30:ENGINEER`                                                                        |
| Producer                        | `PRODUCER`                     | `50:PRODUCER`, `30:PRODUCER`                                                                                                |
| Label                           | `LABEL`                        | `30:LABEL`, `PUBLISHER`, `50:PUBLISHER`, `30:PUBLISHER`                                                                     |
| Label code                      | `LABELCODE`                    | `LABEL_CODE`, `30:LABEL_CODE`, `30:LABELCODE`                                                                               |
| Catalog number                  | `CATALOGNUMBER`                | `CATALOG_NUMBER`, `30:CATALOG_NUMBER`, `30:CATALOGNUMBER`                                                                   |
| Barcode                         | `BARCODE`                      | `30:BARCODE`                                                                                                                |
| Medium                          | `MEDIA`                        | `ORIGINAL_MEDIA_TYPE`, `50:ORIGINAL_MEDIA_TYPE`, `30:ORIGINAL_MEDIA_TYPE`, `30:MEDIA`                                       |
| Release type                    | `RELEASETYPE`                  | `30:RELEASETYPE`                                                                                                            |
| Release status                  | `RELEASESTATUS`                | `30:RELEASESTATUS`                                                                                                          |
| Release country                 | `RELEASECOUNTRY`               | `30:RELEASECOUNTRY`                                                                                                         |
| Compilation                     | `COMPILATION`                  | `30:COMPILATION`                                                                                                            |
| ISRC                            | `ISRC`                         | `30:ISRC`                                                                                                                   |
| BPM                             | `BPM`                          | `30:BPM`                                                                                                                    |
| Key                             | `KEY`                          | `INITIAL_KEY`, `INITIALKEY`, `30:INITIAL_KEY`, `30:INITIALKEY`                                                              |
| Mood                            | `MOOD`                         | `30:MOOD`                                                                                                                   |
| Language                        | `LANGUAGE`                     | `30:LANGUAGE`                                                                                                               |
| Grouping                        | `GROUPING`                     | `30:GROUPING`                                                                                                               |
| Work                            | `WORK`                         | `30:WORK`                                                                                                                   |
| Movement                        | `MOVEMENTNAME`                 | `20:TITLE`, `30:MOVEMENTNAME`                                                                                               |
| Movement number                 | `MOVEMENT`                     | `20:PART_NUMBER`, `30:MOVEMENT`, `30:MOVEMENTNUMBER`                                                                        |
| Total movements                 | `MOVEMENTTOTAL`                | `30:MOVEMENTTOTAL`, `30:MOVEMENTCOUNT`, `MOVEMENT`, `20:PART_NUMBER`, `30:MOVEMENT`, `30:MOVEMENTNUMBER`                    |
| Subtitle                        | `SUBTITLE`                     | `30:SUBTITLE`                                                                                                               |
| Version                         | `VERSION`                      | `30:VERSION`                                                                                                                |
| Album subtitle                  | `ALBUMSUBTITLE`                | `30:ALBUMSUBTITLE`                                                                                                          |
| Album version                   | `ALBUMVERSION`                 | `30:ALBUMVERSION`                                                                                                           |
| Disc subtitle                   | `DISC_SUBTITLE`                | `DISCSUBTITLE`, `30:DISCSUBTITLE`                                                                                           |
| Description                     | `DESCRIPTION`                  | `50:DESCRIPTION`, `30:DESCRIPTION`                                                                                          |
| Keywords                        | `KEYWORDS`                     | `50:KEYWORDS`, `30:KEYWORDS`                                                                                                |
| Recording location              | `LOCATION`                     | `RECORDING_LOCATION`, `50:RECORDING_LOCATION`, `30:RECORDING_LOCATION`, `30:RECORDINGLOCATION`                              |
| Copyright                       | `COPYRIGHT`                    | `50:COPYRIGHT`, `30:COPYRIGHT`                                                                                              |
| Recording copyright             | `PRODUCED_NOTICE`              | `PRODUCTION_COPYRIGHT`, `50:PRODUCTION_COPYRIGHT`, `30:PRODUCTION_COPYRIGHT`                                                |
| License                         | `LICENSE`                      | `50:LICENSE`, `30:LICENSE`                                                                                                  |
| Artist website                  | `WEBSITE`                      | `30:WEBSITE`, `30:WWWARTIST`                                                                                                |
| Recording website               | `WWWAUDIOFILE`                 | `30:WWWAUDIOFILE`                                                                                                           |
| Source website                  | `WWWAUDIOSOURCE`               | `30:WWWAUDIOSOURCE`                                                                                                         |
| Label website                   | `WWWPUBLISHER`                 | `30:WWWPUBLISHER`                                                                                                           |
| Radio station website           | `WWWRADIOPAGE`                 | `30:WWWRADIOPAGE`, `WWWRADIO`                                                                                               |
| Purchase information            | `PURCHASE_INFO`                | `WWWCOMMERCIALINFO`                                                                                                         |
| Payment website                 | `PURCHASE_ITEM`                | `WWWPAYMENT`                                                                                                                |
| Release series                  | `SERIES`                       | `30:SERIES`                                                                                                                 |
| Contact                         | `CONTACT`                      | `30:CONTACT`                                                                                                                |
| Encoded by                      | `ENCODED_BY`                   | `ENCODEDBY`, `50:ENCODED_BY`, `30:ENCODED_BY`                                                                               |
| Encoder                         | `ENCODER`                      | `50:ENCODER`, `30:ENCODER`, `ENCODERSETTINGS`, `ENCODER_SETTINGS`, `50:ENCODER_SETTINGS`, `30:ENCODER_SETTINGS`             |
| Original file name              | `ORIGINALFILENAME`             | `30:ORIGINALFILENAME`, `30:ORIGFILENAME`                                                                                    |
| File owner                      | `OWNER`                        | `PURCHASE_OWNER`, `50:PURCHASE_OWNER`, `30:PURCHASE_OWNER`                                                                  |
| Radio station                   | `RADIO_STATION`                | `30:RADIO_STATION`, `30:NETRADIOSTATION`                                                                                    |
| Pictures                        |                                | Pictures                                                                                                                    |
| Artist split                    | `MO_ARTIST`                    | `30:MO_ARTIST`                                                                                                              |
| Album artist split              | `MO_ALBUMARTIST`               | `30:MO_ALBUMARTIST`                                                                                                         |
| Artist sort split               | `MO_ARTISTSORT`                | `30:MO_ARTISTSORT`                                                                                                          |
| Album artist sort split         | `MO_ALBUMARTISTSORT`           | `30:MO_ALBUMARTISTSORT`                                                                                                     |
| Artist names                    | `ARTISTS`                      | `30:ARTISTS`                                                                                                                |
| Album artist names              | `ALBUMARTISTS`                 | `30:ALBUMARTISTS`                                                                                                           |
| Track gain                      | `REPLAYGAIN_TRACK_GAIN`        | `30:REPLAYGAIN_GAIN`, `30:REPLAYGAIN_TRACK_GAIN`                                                                            |
| Track peak                      | `REPLAYGAIN_TRACK_PEAK`        | `30:REPLAYGAIN_PEAK`, `30:REPLAYGAIN_TRACK_PEAK`                                                                            |
| Track range                     |                                | `REPLAYGAIN_TRACK_RANGE`, `30:REPLAYGAIN_TRACK_RANGE`                                                                       |
| Album gain                      | `REPLAYGAIN_ALBUM_GAIN`        | `50:REPLAYGAIN_GAIN`, `30:REPLAYGAIN_ALBUM_GAIN`                                                                            |
| Album peak                      | `REPLAYGAIN_ALBUM_PEAK`        | `50:REPLAYGAIN_PEAK`, `30:REPLAYGAIN_ALBUM_PEAK`                                                                            |
| Album range                     |                                | `REPLAYGAIN_ALBUM_RANGE`, `30:REPLAYGAIN_ALBUM_RANGE`                                                                       |
| Reference loudness              |                                | `REPLAYGAIN_REFERENCE_LOUDNESS`, `30:REPLAYGAIN_REFERENCE_LOUDNESS`                                                         |
| Play count                      |                                | `PLAY_COUNTER`, `30:PLAY_COUNTER`                                                                                           |
| Favorite                        | `MO_FAVORITE`                  | `30:MO_FAVORITE`                                                                                                            |
| Rating                          | `RATING`                       | `50:RATING`, `30:RATING`, `FMPS_RATING`, `30:FMPS_RATING`                                                                   |
| Lyrics                          | `LYRICS`                       | `50:LYRICS`, `30:LYRICS`                                                                                                    |
| MusicBrainz recording ID        | `MUSICBRAINZ_TRACKID`          | `30:MUSICBRAINZ_TRACKID`                                                                                                    |
| MusicBrainz release track ID    | `MUSICBRAINZ_RELEASETRACKID`   | `30:MUSICBRAINZ_RELEASETRACKID`                                                                                             |
| MusicBrainz release ID          | `MUSICBRAINZ_ALBUMID`          | `50:MUSICBRAINZ_ALBUMID`, `30:MUSICBRAINZ_ALBUMID`                                                                          |
| MusicBrainz release group ID    | `MUSICBRAINZ_RELEASEGROUPID`   | `50:MUSICBRAINZ_RELEASEGROUPID`, `30:MUSICBRAINZ_RELEASEGROUPID`                                                            |
| MusicBrainz artist ID           | `MUSICBRAINZ_ARTISTID`         | `30:MUSICBRAINZ_ARTISTID`                                                                                                   |
| MusicBrainz release artist ID   | `MUSICBRAINZ_ALBUMARTISTID`    | `50:MUSICBRAINZ_ALBUMARTISTID`, `30:MUSICBRAINZ_ALBUMARTISTID`                                                              |
| MusicBrainz work ID             | `MUSICBRAINZ_WORKID`           | `30:MUSICBRAINZ_WORKID`                                                                                                     |
| MusicBrainz disc ID             | `MUSICBRAINZ_DISCID`           |                                                                                                                             |
| MusicBrainz composer ID         | `MUSICBRAINZ_COMPOSERID`       |                                                                                                                             |
| MusicBrainz original artist ID  | `MUSICBRAINZ_ORIGINALARTISTID` |                                                                                                                             |
| MusicBrainz original release ID | `MUSICBRAINZ_ORIGINALALBUMID`  |                                                                                                                             |
| AcoustID                        |                                | `ACOUSTID_ID`, `30:ACOUSTID_ID`                                                                                             |
| AcoustID fingerprint            |                                | `ACOUSTID_FINGERPRINT`, `30:ACOUSTID_FINGERPRINT`                                                                           |

- The dates of the recording are **Read only**. Mp3tag and TagLib have the year of the release
  there, so it shows as **Release date** if there is no other. In a video, it can be the date of a
  concert that was released years later.
- Fields that name another company than the label and the settings of an encoder are **Read only**
  as well. So are the fields of tags without one in the second column, but not the two ranges and
  **Reference loudness**: a save updates those in files that have them.
- **Rating** is a number of stars up to 5 in `RATING`, as in the standard, and not from 0 to 1.
- The numbers of a track, a disc and a movement can have the total after them, such as `3/12`.

The app does not show the tags of single audio tracks, chapters and attachments. Removing the
metadata leaves these tags in the file. When FFmpeg makes a Matroska file from an Ogg or Opus file,
it adds the tags to the audio track, so the app does not show them. Fields inside other fields do
not show either. An edit keeps them, and they go when the field that holds them is removed.

The [**Pictures** column](./pictures.md) counts attached files with a media type starting
with `image/`. A font or document named `cover.jpg` does not count. The first picture in the file
gives the column its label, even when the player prefers a later cover. The description comes from
`FileDescription`. Without one, the app goes by the name, such as `cover.jpg` for **Cover (front)**
or `back.png` for **Cover (back)**. An unrecognized name gives **Image**.

**Pictures** stands for all these attachments together. The main cover follows the [Matroska
convention](https://www.rfc-editor.org/rfc/rfc9559.html#section-21.1). For other types the app uses
the names of **Save As**. Players differ in which picture they show. The app puts a new primary
cover first and gives pictures with the same name a number, as in `cover-2.jpg`.

Replacing a picture keeps its number in the file (`FileUID`) and the tags about it. Replacing
several front covers at once keeps those of the first. Removing a picture takes its number out of
any tag about it. If that leaves the tag with no attachment to refer to, the tag goes too. **Info**
shows these changes before you save.

### Languages

A field can be there in several languages. A value in another language than the main one has its
code after the name, such as `TITLE@GER` or `TITLE@DE-AT`. These are fields of their own, which no
tag has at first. So an edit of the title does not change the title in another language. Under
[**Tag Mapping**](./tag-mapping.md), you decide what happens to them:

- To see and change one, add its field to a [custom tag](./custom-tags.md) as
  **Read and update**, or as **Read and write** to add it to more files. **Other fields of the
  sample file** lists those that a file has.
- To take one out of your files, choose **Remove** for it there. **Remove all unmapped fields**
  under [**Metadata in Files**](./metadata.md) takes out all that no tag has.

The value in the main language has the name alone, such as `TITLE`. That is the one without a
language, or marked as the default. If a field has neither, its first value without a mark counts as
the main one. This does not go for titles, as `INFO:TITLE` is the main title.

### Songs and films

A file with only audio is about a song, and a video about a film or a concert. On level 50, that is
the album of a song, but the film itself. So a few tags have different other fields. They are the
two kinds **Matroska audio** and **Matroska video** on [**Tag
Mapping**](./tag-mapping.md).

| Tag                  | Only in audio files | Only in videos     |
| -------------------- | ------------------- | ------------------ |
| Title                |                     | `50:TITLE`         |
| Artist               |                     | `50:ARTIST`        |
| Album                | `50:TITLE`          | `60:TITLE`         |
| Album artist         | `50:ARTIST`         | `60:ARTIST`        |
| Title sort           |                     | `50:TITLESORT`     |
| Artist sort          |                     | `50:ARTISTSORT`    |
| Album sort           | `50:TITLESORT`      | `60:TITLESORT`     |
| Album artist sort    | `50:ARTISTSORT`     | `60:ARTISTSORT`    |
| Subtitle             |                     | `50:SUBTITLE`      |
| Disc subtitle        | `50:SUBTITLE`       | `60:SUBTITLE`      |
| Purchase information | `30:PURCHASE_INFO`  | `50:PURCHASE_INFO` |
| Payment website      | `30:PURCHASE_ITEM`  | `50:PURCHASE_ITEM` |

In a video, `30:TITLE`, `30:ARTIST`, `30:TITLESORT`, `30:ARTISTSORT` and `30:SUBTITLE` are **Read
only**. They can be about one song in a concert.

If your videos are tagged like songs, with the song in `30:TITLE` and its album in `50:TITLE`,
change these fields of **Matroska video** on **Tag Mapping**:

1. For **Title**, set `50:TITLE` to **Ignore** and `30:TITLE` to **Read and update**.
2. For **Album**, set `60:TITLE` to **Ignore** and add `50:TITLE` as **Read and update**.
3. Do the same with `ARTIST` for **Artist** and **Album artist**.

### Fields with levels

If you use a program that needs the fields with levels, set them to **Read and write**, for example
`30:ARTIST` for **Artist**, and `50:TITLE` for **Album** in audio files. Every save then adds them.
Set the field in the second column of the table to **Read and update** if files should not have
both. Some players, such as mpv, join all fields of the same name, so they show the artist twice, or
the title with that of the album in front of it.

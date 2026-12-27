# Where files store each tag

Each kind of metadata has fields of its own for each tag. The tables list the default fields,
including those for [several artists](#several-artists) and tags hidden on **Tag Mapping**. Hiding a
tag leaves its fields in use. [**Edit Tag…**](../README.md#where-files-store-a-tag) shows what the
app does with each by default and changes it for any tag, and the **Metadata in Files** page of the
settings [chooses which kinds of metadata](../README.md#the-metadata-of-a-file) the app reads,
writes and removes.

MP2 files have the same metadata as MP3 files, and `.m4b`, `.mp4` and `.m4v` files the same as M4A
files.

- **ID3** is the ID3v2 tag of MP3, WAV and AIFF files. `TXXX:` stands for a user text frame with
  that description, and `TIPL:` for the people with that role in the frame that lists them.
- **Vorbis comment** is for FLAC, Ogg Vorbis and Opus files.
- **APE** is for WavPack and Monkey's Audio files, and for APE tags in MP3 files.
- **MP4** is for M4A files and for videos in MP4 files. Unless it is marked as an atom, the field is
  the name of a freeform atom in the `com.apple.iTunes` namespace. These fields use the iTunes
  layout. In QuickTime keyed metadata, numbers in the item list refer to a separate table of keys.
  The app cannot read those fields or rewrite that list.
- **RIFF INFO** is for WAV files.

Three more kinds of metadata have a field for only a few tags:

- The text chunks of AIFF files have **Title** in `NAME`, **Artist** in `AUTH`, **Comment** in
  `ANNO` and **Copyright** in `(c)`.
- ID3v1 tags have **Title**, **Artist**, **Album**, **Release date**, **Comment**, **Track** and
  **Genre**.
- Lyrics3 tags have **Title** in `ETT`, **Artist** in `EAR`, **Album** in `EAL`, **Lyricist**
  in `AUT` and **Lyrics** in `LYR`. The app never writes them.

A tag shows the value of the first of its fields that has one. ID3v2 comes first, then Vorbis
comments, MP4, APE, RIFF INFO, AIFF text and ID3v1, and within each kind the field of the app
before those of other programs. Fields that are only read come last. [Dates](#release-date) differ in
this. What a file cannot store, [only the library
keeps](../README.md#values-that-only-the-library-has).

In the tag editor, [**Save Information**](../README.md#saving-edits) names the tag, kind of metadata
and field for changes beyond the edits you see. For example, **Artist (ID3v2.4 · TPE1)** and
**Artist (RIFF INFO · IART)** are two fields of the same tag in a WAV file.

## Fields of the app

These fields are set to **Read and write**: a save stores the tag there, and adds the field if it
is missing.

| Tag                     | ID3                                      | Vorbis comment          | APE                       | MP4                                 | RIFF INFO |
| ----------------------- | ---------------------------------------- | ----------------------- | ------------------------- | ----------------------------------- | --------- |
| Title                   | `TIT2`                                   | `TITLE`                 | `Title`                   | `©nam` atom                         | `INAM`    |
| Artist                  | `TPE1`                                   | `ARTIST`                | `Artist`                  | `©ART` atom                         | `IART`    |
| Album                   | `TALB`                                   | `ALBUM`                 | `Album`                   | `©alb` atom                         | `IPRD`    |
| Album artist            | `TPE2`                                   | `ALBUMARTIST`           | `Album Artist`            | `aART` atom                         |           |
| Track                   | `TRCK`                                   | `TRACKNUMBER`           | `Track`                   | `trkn` atom                         | `ITRK`    |
| Total tracks            | `TRCK`                                   | `TRACKTOTAL`            | `Track`                   | `trkn` atom                         |           |
| Disc                    | `TPOS`                                   | `DISCNUMBER`            | `Disc`                    | `disk` atom                         |           |
| Total discs             | `TPOS`                                   | `DISCTOTAL`             | `Disc`                    | `disk` atom                         |           |
| Release date            | `TDRC`                                   | `DATE`                  | `Year`                    | `©day` atom                         | `ICRD`    |
| Genre                   | `TCON`                                   | `GENRE`                 | `Genre`                   | `©gen` atom                         | `IGNR`    |
| Composer                | `TCOM`                                   | `COMPOSER`              | `Composer`                | `©wrt` atom                         | `IMUS`    |
| Comment                 | `COMM`                                   | `COMMENT`               | `Comment`                 | `©cmt` atom                         | `ICMT`    |
| Title sort              | `TSOT`                                   | `TITLESORT`             | `Titlesort`               | `sonm` atom                         |           |
| Artist sort             | `TSOP`                                   | `ARTISTSORT`            | `Artistsort`              | `soar` atom                         |           |
| Album sort              | `TSOA`                                   | `ALBUMSORT`             | `Albumsort`               | `soal` atom                         |           |
| Album artist sort       | `TSO2`                                   | `ALBUMARTISTSORT`       | `Albumartistsort`         | `soaa` atom                         |           |
| Composer sort           | `TSOC`                                   | `COMPOSERSORT`          | `Composersort`            | `soco` atom                         |           |
| Original artist         | `TOPE`                                   | `ORIGINALARTIST`        | `Original Artist`         | `ORIGINAL ARTIST`                   |           |
| Original lyricist       | `TOLY`                                   | `ORIGINAL LYRICIST`     | `Original Lyricist`       | `ORIGINAL LYRICIST`                 |           |
| Original album          | `TOAL`                                   | `ORIGINALALBUM`         | `Originalalbum`           | `ORIGINAL ALBUM`                    |           |
| Original date           | `TDOR`                                   | `ORIGINALDATE`          | `Originaldate`            | `ORIGINALDATE`                      |           |
| Recording date          | `TXXX:RECORDINGDATE`                     | `RECORDINGDATE`         | `Recordingdate`           | `RECORDINGDATE`                     |           |
| Conductor               | `TPE3`                                   | `CONDUCTOR`             | `Conductor`               | `CONDUCTOR`                         |           |
| Performer               | `TXXX:PERFORMER`                         | `PERFORMER`             | `Performer`               | `PERFORMER`                         |           |
| Ensemble                | `TXXX:ENSEMBLE`                          | `ENSEMBLE`              | `Ensemble`                | `ENSEMBLE`                          |           |
| Lyricist                | `TEXT`                                   | `LYRICIST`              | `Lyricist`                | `LYRICIST`                          |           |
| Writer                  | `TXXX:Writer`                            | `WRITER`                | `Writer`                  | `WRITER`                            | `IWRI`    |
| Arranger                | `TIPL:arranger`                          | `ARRANGER`              | `Arranger`                | `ARRANGER`                          |           |
| Remixer                 | `TPE4`                                   | `REMIXER`               | `MixArtist`               | `REMIXER`                           |           |
| DJ mixer                | `TIPL:DJ-mix`                            | `DJMIXER`               | `Djmixer`                 | `DJMIXER`                           |           |
| Mixer                   | `TIPL:mix`                               | `MIXER`                 | `Mixer`                   | `MIXER`                             |           |
| Engineer                | `TIPL:engineer`                          | `ENGINEER`              | `Engineer`                | `ENGINEER`                          | `IENG`    |
| Producer                | `TIPL:producer`                          | `PRODUCER`              | `Producer`                | `PRODUCER`                          | `IPRO`    |
| Label                   | `TPUB`                                   | `LABEL`                 | `Label`                   | `LABEL`                             |           |
| Label code              | `TXXX:LABELCODE`                         | `LABELCODE`             | `LC`                      | `LABELCODE`                         |           |
| Catalog number          | `TXXX:CATALOGNUMBER`                     | `CATALOGNUMBER`         | `CatalogNumber`           | `CATALOGNUMBER`                     |           |
| Barcode                 | `TXXX:BARCODE`                           | `BARCODE`               | `Barcode`                 | `BARCODE`                           |           |
| Medium                  | `TMED`                                   | `MEDIA`                 | `Media`                   | `MEDIA`                             | `IMED`    |
| Release type            | `TXXX:MusicBrainz Album Type`            | `RELEASETYPE`           | `MUSICBRAINZ_ALBUMTYPE`   | `MusicBrainz Album Type`            |           |
| Release status          | `TXXX:MusicBrainz Album Status`          | `RELEASESTATUS`         | `MUSICBRAINZ_ALBUMSTATUS` | `MusicBrainz Album Status`          |           |
| Release country         | `TXXX:MusicBrainz Album Release Country` | `RELEASECOUNTRY`        | `Releasecountry`          | `MusicBrainz Album Release Country` |           |
| Compilation             | `TCMP`                                   | `COMPILATION`           | `Compilation`             | `cpil` atom                         |           |
| ISRC                    | `TSRC`                                   | `ISRC`                  | `ISRC`                    | `ISRC`                              |           |
| BPM                     | `TBPM`                                   | `BPM`                   | `BPM`                     | `tmpo` atom                         |           |
| Key                     | `TKEY`                                   | `KEY`                   | `Key`                     | `initialkey`                        |           |
| Mood                    | `TMOO`                                   | `MOOD`                  | `Mood`                    | `MOOD`                              |           |
| Language                | `TLAN`                                   | `LANGUAGE`              | `Language`                | `LANGUAGE`                          | `ILNG`    |
| Grouping                | `TIT1`                                   | `GROUPING`              | `Grouping`                | `©grp` atom                         |           |
| Work                    | `TXXX:WORK`                              | `WORK`                  | `Work`                    | `©wrk` atom                         |           |
| Movement                | `MVNM`                                   | `MOVEMENTNAME`          | `MOVEMENTNAME`            | `©mvn` atom                         |           |
| Movement number         | `MVIN`                                   | `MOVEMENT`              | `MOVEMENT`                | `©mvi` atom                         |           |
| Total movements         | `MVIN`                                   | `MOVEMENTTOTAL`         | `MOVEMENTTOTAL`           | `©mvc` atom                         |           |
| Subtitle                | `TIT3`                                   | `SUBTITLE`              | `Subtitle`                | `SUBTITLE`                          |           |
| Version                 | `TXXX:VERSION`                           | `VERSION`               | `Version`                 | `VERSION`                           |           |
| Album subtitle          | `TXXX:ALBUMSUBTITLE`                     | `ALBUMSUBTITLE`         | `AlbumSubtitle`           | `ALBUMSUBTITLE`                     |           |
| Album version           | `TXXX:ALBUMVERSION`                      | `ALBUMVERSION`          | `AlbumVersion`            | `ALBUMVERSION`                      |           |
| Disc subtitle           | `TSST`                                   | `DISCSUBTITLE`          | `DiscSubtitle`            | `DISCSUBTITLE`                      |           |
| Description             | `TXXX:DESCRIPTION`                       | `DESCRIPTION`           | `Description`             | `desc` atom                         |           |
| Keywords                | `TXXX:KEYWORDS`                          | `KEYWORDS`              | `Keywords`                | `KEYWORDS`                          | `IKEY`    |
| Recording location      | `TXXX:RECORDINGLOCATION`                 | `LOCATION`              | `Record Location`         | `RECORDINGLOCATION`                 |           |
| Copyright               | `TCOP`                                   | `COPYRIGHT`             | `Copyright`               | `cprt` atom                         | `ICOP`    |
| Recording copyright     | `TPRO`                                   | `PRODUCED_NOTICE`       | `Publicationright`        | `©phg` atom                         |           |
| License                 | `TXXX:LICENSE`                           | `LICENSE`               | `License`                 | `LICENSE`                           |           |
| Artist website          | `WOAR`                                   | `WEBSITE`               | `Weblink`                 | `URL_OFFICIAL_ARTIST_SITE`          |           |
| Contact                 | `TXXX:CONTACT`                           | `CONTACT`               | `Contact`                 | `CONTACT`                           |           |
| Encoded by              | `TENC`                                   | `ENCODEDBY`             | `EncodedBy`               | `©enc` atom                         | `IENC`    |
| Encoder                 | `TSSE`                                   | `ENCODERSETTINGS`       | `EncoderSettings`         | `©too` atom                         | `ISFT`    |
| Original file name      | `TOFN`                                   | `ORIGINALFILENAME`      | `Originalfilename`        | `ORIGINAL FILENAME`                 |           |
| File owner              | `TOWN`                                   | `OWNER`                 | `Owner`                   | `ownr` atom                         |           |
| Radio station           | `TRSN`                                   | `RADIO_STATION`         | `Radio Station`           | `RADIO_STATION`                     |           |
| Artist split            | `TXXX:MO_ARTIST`                         | `MO_ARTIST`             | `MO_ARTIST`               | `MO_ARTIST`                         |           |
| Album artist split      | `TXXX:MO_ALBUMARTIST`                    | `MO_ALBUMARTIST`        | `MO_ALBUMARTIST`          | `MO_ALBUMARTIST`                    |           |
| Artist sort split       | `TXXX:MO_ARTISTSORT`                     | `MO_ARTISTSORT`         | `MO_ARTISTSORT`           | `MO_ARTISTSORT`                     |           |
| Album artist sort split | `TXXX:MO_ALBUMARTISTSORT`                | `MO_ALBUMARTISTSORT`    | `MO_ALBUMARTISTSORT`      | `MO_ALBUMARTISTSORT`                |           |
| Artist names            | `TXXX:ARTISTS`                           | `ARTISTS`               | `Artists`                 | `ARTISTS`                           |           |
| Album artist names      | `TXXX:ALBUMARTISTS`                      | `ALBUMARTISTS`          | `ALBUMARTISTS`            | `ALBUMARTISTS`                      |           |
| Track gain              | `TXXX:REPLAYGAIN_TRACK_GAIN`             | `REPLAYGAIN_TRACK_GAIN` | `REPLAYGAIN_TRACK_GAIN`   | `replaygain_track_gain`             |           |
| Track peak              | `TXXX:REPLAYGAIN_TRACK_PEAK`             | `REPLAYGAIN_TRACK_PEAK` | `REPLAYGAIN_TRACK_PEAK`   | `replaygain_track_peak`             |           |
| Album gain              | `TXXX:REPLAYGAIN_ALBUM_GAIN`             | `REPLAYGAIN_ALBUM_GAIN` | `REPLAYGAIN_ALBUM_GAIN`   | `replaygain_album_gain`             |           |
| Album peak              | `TXXX:REPLAYGAIN_ALBUM_PEAK`             | `REPLAYGAIN_ALBUM_PEAK` | `REPLAYGAIN_ALBUM_PEAK`   | `replaygain_album_peak`             |           |
| Favorite                | `TXXX:MO_FAVORITE`                       | `MO_FAVORITE`           | `MO_FAVORITE`             | `MO_FAVORITE`                       |           |
| Rating                  | `TXXX:FMPS_Rating`                       | `FMPS_RATING`           | `FMPS_RATING`             | `FMPS_Rating`                       |           |

Most of them are those that [MusicBrainz
Picard](https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html) uses, so
other programs read and write the same values. Some need a remark:

- When a save writes APE or MP4 metadata, it upgrades APEv1 to APEv2 and stores **Genre** in
  `©gen` instead of the old `gnre` atom. If both are present, `©gen` takes precedence.
- **Movement number** and **Total movements** share a frame in ID3, as `2/4`, like tracks and
  discs.
- **Arranger**, **DJ mixer**, **Mixer**, **Engineer** and **Producer** are entries of one
  frame in ID3, which is `IPLS` in ID3v2.3. A save leaves the entries with other roles as they
  are. A custom tag can have any other role, such as `TIPL:executive producer`.
- **Performer** takes the text as it is, such as `Nora Vale (guitar)`. The list of musicians by
  instrument that ID3v2.4 has in `TMCL` is not shown.
- **Compilation** is `1` to group tracks by different artists together, or else `0`.
- **Artist website** has no accented characters in ID3.
- **Encoder** is the software, and **Encoded by** the person. Picard writes the person to the
  `©too` atom of M4A files, where most programs have the software.
- **Original date** is only the year in ID3v2.3, in `TORY`. Unlike Picard, the app writes
  **Mood** and **Disc subtitle** to ID3v2.3 too, like the sort tags.
- **Album version** is for text such as `Deluxe Edition`. No standard names a field for it, but
  several players read `ALBUMVERSION`. **Album subtitle** has a field named in the same way, which
  no other program is known to use.
- **Work** is in `TIT1` in files from Apple Music that use movements. The app shows that frame
  as **Grouping**.
- **Track gain**, **Track peak**, **Album gain** and **Album peak** are the values of ReplayGain,
  which [the app can calculate](../README.md#calculate-replaygain).

## Fields of other programs

These fields are set to **Read and update**: the tag shows them where the field above has no
value, and a save stores the value of the tag there too if the file has the field. So none of them
contradicts the tag, and clearing the tag clears them all.

| Tag                | ID3                                                                                                              | Vorbis comment                                       | APE                                          | MP4                                                              | RIFF INFO |
| ------------------ | ---------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------- | ---------------------------------------------------------------- | --------- |
| Album artist       | `TXXX:ALBUM ARTIST`, `TXXX:ALBUMARTIST`, `TXXX:AlbumArtist`                                                      | `ALBUM ARTIST`, `ALBUM_ARTIST`                       | `ALBUMARTIST`, `ALBUM_ARTIST`                |                                                                  | `IAAR`    |
| Track              |                                                                                                                  |                                                      |                                              |                                                                  | `IPRT`    |
| Total tracks       |                                                                                                                  | `TOTALTRACKS`                                        |                                              |                                                                  |           |
| Total discs        |                                                                                                                  | `TOTALDISCS`                                         |                                              |                                                                  |           |
| Title sort         |                                                                                                                  | `TITLESORTORDER`                                     |                                              |                                                                  |           |
| Artist sort        |                                                                                                                  | `ARTISTSORTORDER`                                    |                                              |                                                                  |           |
| Album sort         |                                                                                                                  | `ALBUMSORTORDER`                                     |                                              |                                                                  |           |
| Album artist sort  | `TXXX:ALBUMARTISTSORT`, `TXXX:#Helium Album Artist Sort Order`                                                   | `ALBUMARTISTSORTORDER`                               |                                              |                                                                  |           |
| Composer sort      | `TXXX:COMPOSERSORT`                                                                                              | `COMPOSERSORTORDER`                                  |                                              |                                                                  |           |
| Original artist    |                                                                                                                  | `ORIGINAL ARTIST`                                    | `OriginalArtist`                             | `ORIGINALARTIST`, `©ope` atom                                    |           |
| Original lyricist  |                                                                                                                  | `ORIGINALLYRICIST`                                   | `OriginalLyricist`                           | `ORIGINALLYRICIST`                                               |           |
| Original album     |                                                                                                                  | `ORIGINAL ALBUM`                                     | `Original Album`                             | `ORIGINALALBUM`                                                  |           |
| Original date      |                                                                                                                  | `ORIGINALYEAR`                                       | `OriginalYear`                               | `ORIGINAL YEAR`, `ORIGINALYEAR`                                  |           |
| Release date       | `TDRL`, `TXXX:RELEASEDATE`, `TXXX:RELEASEYEAR`                                                                   | `RELEASEDATE`, `RELEASE DATE`, `RELEASEYEAR`, `YEAR` | `Releasedate`, `Release Date`, `ReleaseYear` | `RELEASEDATE`, `RELEASE DATE`                                    |           |
| Recording date     |                                                                                                                  |                                                      | `Record Date`                                |                                                                  |           |
| Conductor          |                                                                                                                  |                                                      |                                              | `©con` atom                                                      |           |
| Performer          | `TXXX:Performer`                                                                                                 |                                                      |                                              | `©prf` atom                                                      |           |
| Writer             | `TXXX:WRITER`                                                                                                    |                                                      |                                              |                                                                  |           |
| Arranger           | `TXXX:ARRANGER`                                                                                                  |                                                      |                                              | `©arg` atom                                                      |           |
| Remixer            |                                                                                                                  | `MIXARTIST`                                          | `Remixer`                                    |                                                                  |           |
| DJ mixer           | `TXXX:DJMIXER`                                                                                                   |                                                      | `DJ Mixer`                                   |                                                                  |           |
| Mixer              | `TXXX:MIXER`                                                                                                     |                                                      |                                              |                                                                  |           |
| Engineer           | `TXXX:ENGINEER`                                                                                                  |                                                      |                                              | `©sne` atom                                                      |           |
| Producer           | `TXXX:PRODUCER`                                                                                                  |                                                      |                                              | `©prd` atom                                                      |           |
| Label              |                                                                                                                  | `PUBLISHER`, `ORGANIZATION`                          | `Publisher`                                  |                                                                  |           |
| Label code         |                                                                                                                  | `LABEL_CODE`                                         | `LABELCODE`                                  |                                                                  |           |
| Catalog number     |                                                                                                                  | `LABELNO`, `CATALOG NUMBER`                          | `Catalog`                                    |                                                                  |           |
| Barcode            |                                                                                                                  | `UPC`                                                | `EAN/UPC`                                    |                                                                  |           |
| Medium             | `TXXX:RELEASE_TYPE`, `TXXX:ReleaseType`                                                                          | `RELEASE_TYPE`                                       | `RELEASE_TYPE`                               | `RELEASE_TYPE`                                                   |           |
| Release type       | `TXXX:RELEASETYPE`, `TXXX:RELEASE_TYPE`, `TXXX:ReleaseType`                                                      | `MUSICBRAINZ_ALBUMTYPE`, `RELEASE_TYPE`              | `ReleaseType`, `RELEASE_TYPE`                | `RELEASE_TYPE`                                                   |           |
| Release status     | `TXXX:RELEASESTATUS`, `TXXX:RELEASE_TYPE`, `TXXX:ReleaseType`                                                    | `MUSICBRAINZ_ALBUMSTATUS`, `RELEASE_TYPE`            | `ReleaseStatus`, `RELEASE_TYPE`              | `RELEASE_TYPE`                                                   |           |
| Release country    | `TXXX:RELEASECOUNTRY`                                                                                            |                                                      |                                              |                                                                  |           |
| Key                |                                                                                                                  | `INITIALKEY`                                         | `InitialKey`                                 | `KEY`                                                            |           |
| Mood               | `TXXX:MOOD`, `TXXX:mood`                                                                                         |                                                      |                                              |                                                                  |           |
| Grouping           | `GRP1`                                                                                                           |                                                      |                                              |                                                                  |           |
| Work               | `TXXX:Work`                                                                                                      |                                                      |                                              | `WORK`                                                           |           |
| Album version      | `TXXX:MusicBrainz Album Comment`                                                                                 | `MUSICBRAINZ_ALBUMCOMMENT`                           | `MUSICBRAINZ_ALBUMCOMMENT`                   | `MusicBrainz Album Comment`                                      |           |
| Disc subtitle      |                                                                                                                  | `SETSUBTITLE`                                        |                                              |                                                                  |           |
| Recording location |                                                                                                                  | `RECORDINGLOCATION`                                  | `RecordingLocation`                          |                                                                  |           |
| Artist website     |                                                                                                                  |                                                      |                                              | `WEBSITE`                                                        |           |
| Encoded by         |                                                                                                                  | `ENCODED-BY`, `ENCODED_BY`, `ENCODED BY`             |                                              |                                                                  |           |
| Encoder            |                                                                                                                  | `ENCODER`                                            |                                              |                                                                  |           |
| Original file name |                                                                                                                  | `ORIGINAL FILENAME`                                  | `Original Filename`                          |                                                                  |           |
| Artist names       | `TXXX:Artists`                                                                                                   |                                                      |                                              |                                                                  |           |
| Artist split       | `TXXX:#Helium Multiple Artists`, `TXXX:H2_MULTIPLE_ARTISTS`                                                      | `H2_MULTIPLE_ARTISTS`                                | `H2_MULTIPLE_ARTISTS`, `H2_MultipleArtists`  | `muar` atom                                                      | `MART`    |
| Album artist names | `TXXX:ALBUM_ARTISTS`, `TXXX:ALBUM ARTISTS`                                                                       | `ALBUM_ARTISTS`, `ALBUM ARTISTS`                     | `ALBUM_ARTISTS`, `ALBUM ARTISTS`             | `ALBUM_ARTISTS`, `ALBUM ARTISTS`                                 |           |
| Track gain         | `TXXX:replaygain_track_gain`, `TXXX:ReplayGain_Track_Gain`                                                       | `R128_TRACK_GAIN`                                    |                                              | `REPLAYGAIN_TRACK_GAIN`                                          |           |
| Track peak         | `TXXX:replaygain_track_peak`, `TXXX:ReplayGain_Track_Peak`                                                       |                                                      |                                              | `REPLAYGAIN_TRACK_PEAK`                                          |           |
| Track range        | `TXXX:REPLAYGAIN_TRACK_RANGE`, `TXXX:replaygain_track_range`, `TXXX:ReplayGain_Track_Range`                      | `REPLAYGAIN_TRACK_RANGE`                             | `REPLAYGAIN_TRACK_RANGE`                     | `replaygain_track_range`, `REPLAYGAIN_TRACK_RANGE`               |           |
| Album gain         | `TXXX:replaygain_album_gain`, `TXXX:ReplayGain_Album_Gain`                                                       | `R128_ALBUM_GAIN`                                    |                                              | `REPLAYGAIN_ALBUM_GAIN`                                          |           |
| Album peak         | `TXXX:replaygain_album_peak`, `TXXX:ReplayGain_Album_Peak`                                                       |                                                      |                                              | `REPLAYGAIN_ALBUM_PEAK`                                          |           |
| Album range        | `TXXX:REPLAYGAIN_ALBUM_RANGE`, `TXXX:replaygain_album_range`, `TXXX:ReplayGain_Album_Range`                      | `REPLAYGAIN_ALBUM_RANGE`                             | `REPLAYGAIN_ALBUM_RANGE`                     | `replaygain_album_range`, `REPLAYGAIN_ALBUM_RANGE`               |           |
| Reference loudness | `TXXX:REPLAYGAIN_REFERENCE_LOUDNESS`, `TXXX:replaygain_reference_loudness`, `TXXX:ReplayGain_Reference_Loudness` | `REPLAYGAIN_REFERENCE_LOUDNESS`                      | `REPLAYGAIN_REFERENCE_LOUDNESS`              | `replaygain_reference_loudness`, `REPLAYGAIN_REFERENCE_LOUDNESS` |           |

**Track range**, **Album range** and **Reference loudness** have no field above, so a save never adds
them to a file.

Opus files often have R128 gains, in `R128_TRACK_GAIN` and `R128_ALBUM_GAIN`. To show one as
**Track gain** or **Album gain** in dB, the app divides the number by 256 and adds 5. It shows two
decimals and keeps the original number when the value stays the same. A save converts another value
back to the nearest whole number.

Some of the fields in the table are set to **Read only**, so a save leaves them as they are.
`PUBLISHER`,
`ORGANIZATION` and `Publisher` can name another company than the **Label**, as many files have
both. `MusicBrainz Album Comment` tells a release from others of the same name. That is mostly its
version, but can also be a country, for example. The [split fields with bars](#several-artists) are also read only, and `GRP1` is for the
grouping in iTunes alone.

### Release date

The formats have a plain date, such as `DATE` or `TDRC`, that does not say which date it is. Most
programs write the date of the release there, and most players show it as the year of the album. So
the app uses it for **Release date**, together with the fields that are named after the release.

- Within each kind of metadata, the fields that are named after the release come before the plain
  date, as their meaning is clear. These are all those of **Release date** in the table above except
  `YEAR`, which comes last.
- A more exact form of the same date counts instead, in whichever field it is. With `2004` in
  `RELEASEYEAR` and `2004-06-05` in `DATE`, the tag shows `2004-06-05`. The same goes for **Original
  date** and **Recording date**. A field that is only read has no part in this.
- A real date comes before other text, such as `0` or `unknown`.

A save stores the date that you see in the plain date and in each of the other fields that the file
has, also without an edit of the date. If they had different dates, only that one is left. [**Info**
lists the change](../README.md#saving-edits) before you save.

`RELEASE DATE`, with a space, is what CUETools and CUERipper write, and Symfonium reads it. In ID3
they use `TDRL`, so there is no `TXXX:RELEASE DATE` in the table. You can add it in **Edit Tag…** if
your files have it.

If you use the plain date for something else, such as the date of a recording, [move it to another
tag](../README.md#release-date-and-recording-date).

### Release numbers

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
multiple values](../README.md#saving-edits) apply.

`RELEASE_TYPE` (including `TXXX:RELEASE_TYPE`) and `TXXX:ReleaseType` start as **Read only**.
A choice for one of them counts in all three lists. A save writes the words to the normal fields.
Choose **Read and remove** to take the old field out too. The app does not write numbers back.

The numbers are positions in Helium Music Manager's list of release types. Files confirmed
1, 2, 3, 6, 7, 8, 13 and 14, and the rest follow the order of the list. Other numbers give no
value. Text in the same fields is the release type as it stands.

| Number  | Tag            | Value           |
| ------- | -------------- | --------------- |
| 1       | Release type   | `single`        |
| 2       | Release type   | `album`         |
| 3, 5, 8 | Release type   | `compilation`   |
| 4       | Release status | `bootleg`       |
| 6       | Release type   | `soundtrack`    |
| 7       | Release type   | `live`          |
| 9       | Release type   | `audiobook`     |
| 10      | Release type   | `sound effects` |
| 11      | Release type   | `video`         |
| 12      | Medium         | `DVD`           |
| 13      | Medium         | `Digital Media` |
| 14      | Release type   | `ep`            |

## Fields for pictures, identifiers, ratings and lyrics

These fields start as **Read only** for text and numbers, or **Ignore** for binary data and [the
ratings of other programs](#favorites-and-ratings).
A save leaves them as they are, even with **Remove all unmapped fields** on. To delete them,
select their tags in **Tag Mapping** and choose **Set All Fields** → **Remove**. To change
individual fields, use **Edit Tag…**. Choose **Read and write** to put a value in a text field,
or **Read and update** if the field must already exist.

| Tag                             | ID3                                                                                | Vorbis comment                           | APE                            | MP4                                                  | RIFF INFO |
| ------------------------------- | ---------------------------------------------------------------------------------- | ---------------------------------------- | ------------------------------ | ---------------------------------------------------- | --------- |
| MP3Gain undo                    | `TXXX:MP3GAIN_UNDO`                                                                | `MP3GAIN_UNDO`                           | `MP3GAIN_UNDO`                 |                                                      |           |
| MP3Gain track range             | `TXXX:MP3GAIN_MINMAX`                                                              | `MP3GAIN_MINMAX`                         | `MP3GAIN_MINMAX`               |                                                      |           |
| MP3Gain album range             | `TXXX:MP3GAIN_ALBUM_MINMAX`                                                        | `MP3GAIN_ALBUM_MINMAX`                   | `MP3GAIN_ALBUM_MINMAX`         |                                                      |           |
| iTunes Sound Check              | `COMM:iTunNORM`                                                                    |                                          |                                | `iTunNORM`                                           |           |
| iTunes gapless data             | `COMM:iTunSMPB`                                                                    |                                          |                                | `iTunSMPB`                                           |           |
| iTunes gapless album            | `COMM:iTunPGAP`                                                                    |                                          |                                | `pgap` atom                                          |           |
| Relative volume                 | `RVAD`, `RVA2:track`, `RVA2:album`, `RVA2`                                         |                                          |                                |                                                      |           |
| Pictures                        | `APIC`                                                                             | `METADATA_BLOCK_PICTURE`, `COVERARTMIME` | `Cover Art (…)`                | `covr` atom                                          |           |
| Private frames                  | `PRIV`                                                                             |                                          |                                |                                                      |           |
| Play count                      | `PCNT`, `TXXX:FMPS_Playcount`, `TXXX:FMPS_PlayCount`, `TXXX:FMPS_PLAYCOUNT`        | `PLAYCOUNT`, `FMPS_PLAYCOUNT`            | `PlayCount`, `FMPS_PLAYCOUNT`  | `FMPS_Playcount`, `FMPS_PlayCount`, `FMPS_PLAYCOUNT` |           |
| Rating                          | `TXXX:FMPS_RATING`, `TXXX:RATING`, `TXXX:Rating`, `TXXX:rating`, `POPM`            | `RATING`                                 | `Rating`                       | `FMPS_RATING`, `rate` atom, `RATING`, `Rating`       | `IRTD`    |
| Lyrics                          | `SYLT`, `USLT`, `USLT:Unsynchronized Lyrics`, `TXXX:LYRICS`, `TXXX:UNSYNCEDLYRICS` | `LYRICS`, `UNSYNCEDLYRICS`               | `Lyrics`, `UnsyncedLyrics`     | `©lyr` atom                                          |           |
| Unique file identifiers         | `UFID`                                                                             |                                          |                                |                                                      |           |
| CD identifier                   | `MCDI`                                                                             |                                          |                                |                                                      |           |
| CD table of contents            | `TXXX:CDTOC`                                                                       | `CDTOC`                                  | `CDTOC`                        | `CDTOC`                                              |           |
| Disc ID                         | `TXXX:DISCID`, `COMM:CDDB Disc ID`, `TXXX:DiscID`                                  | `DISCID`, `CDDB DISC ID`                 | `DiscID`                       | `DISCID`, `DiscID`                                   |           |
| AccurateRip disc ID             | `TXXX:ACCURATERIPDISCID`, `TXXX:AccurateRipDiscID`                                 | `ACCURATERIPDISCID`                      | `ACCURATERIPDISCID`            | `ACCURATERIPDISCID`, `AccurateRipDiscID`             |           |
| iTunes CDDB IDs                 | `COMM:iTunes_CDDB_IDs`                                                             | `ITUNES_CDDB_IDS`                        |                                | `iTunes_CDDB_IDs`                                    |           |
| iTunes CDDB data                | `COMM:iTunes_CDDB_1`                                                               | `ITUNES_CDDB_1`                          |                                | `iTunes_CDDB_1`                                      |           |
| iTunes content ID               |                                                                                    |                                          |                                | `cnID` atom                                          |           |
| iTunes artist ID                |                                                                                    |                                          |                                | `atID` atom                                          |           |
| iTunes album ID                 |                                                                                    |                                          |                                | `plID` atom                                          |           |
| iTunes composer ID              |                                                                                    |                                          |                                | `cmID` atom                                          |           |
| iTunes genre ID                 |                                                                                    |                                          |                                | `geID` atom                                          |           |
| iTunes storefront ID            |                                                                                    |                                          |                                | `sfID` atom                                          |           |
| iTunes account ID               |                                                                                    |                                          |                                | `apID` atom                                          |           |
| MusicBrainz recording ID        | `TXXX:MusicBrainz Track Id`, `UFID:http://musicbrainz.org`                         | `MUSICBRAINZ_TRACKID`                    | `MUSICBRAINZ_TRACKID`          | `MusicBrainz Track Id`                               |           |
| MusicBrainz release track ID    | `TXXX:MusicBrainz Release Track Id`                                                | `MUSICBRAINZ_RELEASETRACKID`             | `MUSICBRAINZ_RELEASETRACKID`   | `MusicBrainz Release Track Id`                       |           |
| MusicBrainz release ID          | `TXXX:MusicBrainz Album Id`                                                        | `MUSICBRAINZ_ALBUMID`                    | `MUSICBRAINZ_ALBUMID`          | `MusicBrainz Album Id`                               |           |
| MusicBrainz release group ID    | `TXXX:MusicBrainz Release Group Id`                                                | `MUSICBRAINZ_RELEASEGROUPID`             | `MUSICBRAINZ_RELEASEGROUPID`   | `MusicBrainz Release Group Id`                       |           |
| MusicBrainz artist ID           | `TXXX:MusicBrainz Artist Id`                                                       | `MUSICBRAINZ_ARTISTID`                   | `MUSICBRAINZ_ARTISTID`         | `MusicBrainz Artist Id`                              |           |
| MusicBrainz release artist ID   | `TXXX:MusicBrainz Album Artist Id`                                                 | `MUSICBRAINZ_ALBUMARTISTID`              | `MUSICBRAINZ_ALBUMARTISTID`    | `MusicBrainz Album Artist Id`                        |           |
| MusicBrainz work ID             | `TXXX:MusicBrainz Work Id`                                                         | `MUSICBRAINZ_WORKID`                     | `MUSICBRAINZ_WORKID`           | `MusicBrainz Work Id`                                |           |
| MusicBrainz disc ID             | `TXXX:MusicBrainz Disc Id`                                                         | `MUSICBRAINZ_DISCID`                     | `MUSICBRAINZ_DISCID`           | `MusicBrainz Disc Id`                                |           |
| MusicBrainz composer ID         | `TXXX:MusicBrainz Composer Id`                                                     | `MUSICBRAINZ_COMPOSERID`                 | `MUSICBRAINZ_COMPOSERID`       | `MusicBrainz Composer Id`                            |           |
| MusicBrainz original artist ID  | `TXXX:MusicBrainz Original Artist Id`                                              | `MUSICBRAINZ_ORIGINALARTISTID`           | `MUSICBRAINZ_ORIGINALARTISTID` | `MusicBrainz Original Artist Id`                     |           |
| MusicBrainz original release ID | `TXXX:MusicBrainz Original Album Id`                                               | `MUSICBRAINZ_ORIGINALALBUMID`            | `MUSICBRAINZ_ORIGINALALBUMID`  | `MusicBrainz Original Album Id`                      |           |
| AcoustID                        | `TXXX:Acoustid Id`                                                                 | `ACOUSTID_ID`                            | `Acoustid_Id`                  | `Acoustid Id`                                        |           |
| AcoustID fingerprint            | `TXXX:Acoustid Fingerprint`                                                        | `ACOUSTID_FINGERPRINT`                   | `Acoustid_Fingerprint`         | `Acoustid Fingerprint`                               |           |

- **Pictures** includes FLAC picture blocks and the older Vorbis field `COVERART`. In APE
  each picture type has a field of its own, such as `Cover Art (Front)` or `Cover Art (Back)`.
  The legacy `COVERARTMIME` describes a picture and follows the same rules as picture data.
- **Edit Tag…** lists each ID3 owner separately. A frame ID alone, such as `PRIV`, covers the
  owners no tag lists. It stays last and offers **Ignore** and **Remove**. A trailing colon,
  as in `POPM:`, selects frames with no owner. In tags that can have a column, an owner field
  with a value also offers **Read only** and **Read and remove**. The latter leaves raw bytes
  in place when there is no value to take. None of these frames can store edits.
- `PRIV:PeakValue` and `PRIV:AverageLevel` hold 32-bit little-endian numbers. Under `PRIV:WM/`,
  `MediaClassPrimaryID`, `MediaClassSecondaryID`, `WMContentID`, `WMCollectionID` and
  `WMCollectionGroupID` are UUIDs in Windows byte order. `Provider` and `UniqueFileIdentifier`
  hold UTF-16 text. Other private frames and `UFID` supply text only if every byte is printable
  ASCII. Picard's `UFID:http://musicbrainz.org` supplies **MusicBrainz recording ID**.
- `PCNT` holds a play count. Some programs reversed the bytes, so for exactly four bytes the
  app uses the smaller of the two numbers. **Rating** ignores `POPM` by default and can [read
  it](#favorites-and-ratings) as stars. In a custom tag, `POPM:email` shows the number that is
  stored. **Edit Tag…** shows the play count too. `RVA2` shows volume adjustments in dB.
- In MP4, `plID` holds the album ID and `pgap` the gapless album flag, 1 or 0. Neither these
  nor other numeric iTunes Store IDs can store edits.
- A scan lists each picture as **Picture**. **Edit Tag…** reads the sample file's pictures
  to show their type, format and size. Other binary data shows its size. A description never
  supplies a value for a tag, a column or a search.
- ID3 lyrics with another description have their own field, such as `USLT:Translation`.
  Add it to **Lyrics** if you want it included. Removing a Lyrics3 tag is a choice for the
  whole tag in **Metadata in Files**.
- The MP4 atom `rtng` marks explicit content. It is no rating.

## Favorites and ratings

**Favorite** has a field of its own, `MO_FAVORITE`, with `1` for a favorite. Other songs do not have
the field. Players that know favorites mostly keep them in their own database.

**Rating** counts stars from 0 to 5. The app stores it in the field `FMPS_RATING` of the [Free Media
Player Specifications](https://freedesktop.org/wiki/Specifications/free-media-player-specs/), as a
number from 0 to 1. So `0.7` stands for 3.5 stars. A file without the field is not rated.

The other fields for ratings are ignored at first, as the same number can stand for different
ratings. To use one, select **Rating** under **Tag Mapping**, choose **Edit Tag…** and change what the
app does with the field:

- **Read only** shows its rating if the file has no `FMPS_RATING`. The next save stores that in
  `FMPS_RATING` too, and the field stays as it is.
- **Read and update** also stores new ratings in it. A text field keeps the scale that it has. Only a
  `RATING` in percent changes to stars with a rating of a quarter star or less, as 5 or less would
  be read as stars.
- **Read and remove** moves the rating to `FMPS_RATING` with the next save.

| Field                         | How the app reads it                                                           |
| ----------------------------- | ------------------------------------------------------------------------------ |
| `RATING`, `Rating`, `rating`  | Up to 5 as stars, and more than that as percent, so that 80 stands for 4 stars |
| `rate` atom and `IRTD`        | As percent                                                                     |
| `POPM:` with the owner's name | By the numbers of Windows, MediaMonkey and MusicBee, as in the next table      |

A percentage of 5 or less in a `RATING` field would be read as stars. `POPM` is binary, so nothing is
stored in it. Each program puts its own name into it, such as `POPM:Windows Media Player 9 Series`.
Add that field in **Edit Tag…** to read it.

| Stars  | 0.5 | 1   | 1.5 | 2   | 2.5 | 3   | 3.5 | 4   | 4.5 | 5   |
| ------ | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `POPM` | 13  | 1   | 54  | 64  | 118 | 128 | 186 | 196 | 242 | 255 |

Programs that spread the numbers evenly write 51, 102, 153 and 204 for one to four stars, which the
app reads as such. Any other number counts for whole stars: up to 31 for one, up to 95 for two, up to
159 for three, up to 223 for four and more than that for five. 0 is not rated.

## Several artists

**Artist**, **Album artist**, **Artist sort** and **Album artist sort** can have a split, which says
what the names in their text are. The tag itself always keeps the whole text, so other programs show
it as before. **Edit Tag…** lists the fields for each part in its own panel. The rows below for
names and splits belong to the same tag as the text.

- The **Split** fields have all names and the text between them, with the symbol `␟` around every
  name. `␟Nora Vale␟ feat. ␟Tom Reed␟` is the split of `Nora Vale feat. Tom Reed`. When another
  program has changed the text since, the split no longer fits and has no effect. Only this app
  reads these fields, and their names can still change before the first stable version.
- The **Names** fields have the names alone, as separate values. MusicBrainz Picard uses the same
  fields, so programs that know them can list a song under each artist. ID3v2.3, RIFF INFO and AIFF
  text have no separate values, and get no such field. A file that only has names is not split.

The **Artist split** fields of Helium Music Manager have bars around the names, as in
`|Nora Vale|feat.|Tom Reed|`. At least two names and all the text around them must match
**Artist** apart from whitespace. The spaces come from **Artist**. A save can copy the split to
the app's field and the names to `ARTISTS`. Choose **Read and remove** to take the old field out
as well, or **Ignore** to skip it. The app cannot write the form with bars.

An edit of the text removes a split that does not come with the new text, and names that are not
in it.

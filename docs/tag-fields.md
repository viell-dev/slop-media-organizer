# Where files store each tag

Media Organizer can show and edit 69 tags, and has six more for [several
artists](#several-artists). Every kind of metadata has fields of its own for them. These are the
built-in ones. [**Edit Tag…**](../README.md#where-files-store-a-tag) changes them for any tag, and
the **Metadata in Files** page of the settings [chooses which kinds of
metadata](../README.md#the-metadata-of-a-file) the app reads, writes and removes.

- **ID3** is the ID3v2 tag of MP3, WAV and AIFF files. `TXXX:` stands for a user text frame with
  that description, and `TIPL:` for the people with that role in the frame that lists them.
- **Vorbis comment** is for FLAC, Ogg Vorbis and Opus files.
- **APE** is for WavPack and Monkey's Audio files, and for APE tags in MP3 files.
- **MP4** is for M4A files. Unless it is marked as an atom, the field is the name of a freeform
  atom in the `com.apple.iTunes` namespace.
- **RIFF INFO** is for WAV files.

Three more kinds of metadata have a field for only a few tags:

- The text chunks of AIFF files have **Title** in `NAME`, **Artist** in `AUTH`, **Comment** in
  `ANNO` and **Copyright** in `(c)`.
- ID3v1 tags have **Title**, **Artist**, **Album**, **Date**, **Comment**, **Track** and
  **Genre**.
- Lyrics3 tags have **Title** in `ETT`, **Artist** in `EAR`, **Album** in `EAL` and **Lyricist**
  in `AUT`. The app never writes them.

A tag shows the value of the first of its fields that has one. ID3v2 comes first, then Vorbis
comments, MP4, APE, RIFF INFO, AIFF text and ID3v1, and within each kind the field of the app
before those of other programs. Fields that are only read come last. What a file cannot store,
[only the library keeps](../README.md#values-that-only-the-library-has).

## Fields of the app

These fields are set to **Read and write**: a save stores the tag there, and adds the field if it
is missing.

| Tag                     | ID3                                      | Vorbis comment       | APE                       | MP4                                 | RIFF INFO |
| ----------------------- | ---------------------------------------- | -------------------- | ------------------------- | ----------------------------------- | --------- |
| Title                   | `TIT2`                                   | `TITLE`              | `Title`                   | `©nam` atom                         | `INAM`    |
| Artist                  | `TPE1`                                   | `ARTIST`             | `Artist`                  | `©ART` atom                         | `IART`    |
| Album                   | `TALB`                                   | `ALBUM`              | `Album`                   | `©alb` atom                         | `IPRD`    |
| Album artist            | `TPE2`                                   | `ALBUMARTIST`        | `Album Artist`            | `aART` atom                         |           |
| Track                   | `TRCK`                                   | `TRACKNUMBER`        | `Track`                   | `trkn` atom                         | `ITRK`    |
| Total tracks            | `TRCK`                                   | `TRACKTOTAL`         | `Track`                   | `trkn` atom                         |           |
| Disc                    | `TPOS`                                   | `DISCNUMBER`         | `Disc`                    | `disk` atom                         |           |
| Total discs             | `TPOS`                                   | `DISCTOTAL`          | `Disc`                    | `disk` atom                         |           |
| Date                    | `TDRC`                                   | `DATE`               | `Year`                    | `©day` atom                         | `ICRD`    |
| Genre                   | `TCON`                                   | `GENRE`              | `Genre`                   | `©gen` atom                         | `IGNR`    |
| Composer                | `TCOM`                                   | `COMPOSER`           | `Composer`                | `©wrt` atom                         | `IMUS`    |
| Comment                 | `COMM`                                   | `COMMENT`            | `Comment`                 | `©cmt` atom                         | `ICMT`    |
| Title sort              | `TSOT`                                   | `TITLESORT`          | `Titlesort`               | `sonm` atom                         |           |
| Artist sort             | `TSOP`                                   | `ARTISTSORT`         | `Artistsort`              | `soar` atom                         |           |
| Album sort              | `TSOA`                                   | `ALBUMSORT`          | `Albumsort`               | `soal` atom                         |           |
| Album artist sort       | `TSO2`                                   | `ALBUMARTISTSORT`    | `Albumartistsort`         | `soaa` atom                         |           |
| Composer sort           | `TSOC`                                   | `COMPOSERSORT`       | `Composersort`            | `soco` atom                         |           |
| Original artist         | `TOPE`                                   | `ORIGINALARTIST`     | `Original Artist`         | `ORIGINAL ARTIST`                   |           |
| Original lyricist       | `TOLY`                                   | `ORIGINAL LYRICIST`  | `Original Lyricist`       | `ORIGINAL LYRICIST`                 |           |
| Original album          | `TOAL`                                   | `ORIGINALALBUM`      | `Originalalbum`           | `ORIGINAL ALBUM`                    |           |
| Original date           | `TDOR`                                   | `ORIGINALDATE`       | `Originaldate`            | `ORIGINALDATE`                      |           |
| Release date            | `TDRL`                                   | `RELEASEDATE`        | `Releasedate`             | `RELEASEDATE`                       |           |
| Recording date          | `TXXX:RECORDINGDATE`                     | `RECORDINGDATE`      | `Recordingdate`           | `RECORDINGDATE`                     |           |
| Conductor               | `TPE3`                                   | `CONDUCTOR`          | `Conductor`               | `CONDUCTOR`                         |           |
| Performer               | `TXXX:PERFORMER`                         | `PERFORMER`          | `Performer`               | `PERFORMER`                         |           |
| Ensemble                | `TXXX:ENSEMBLE`                          | `ENSEMBLE`           | `Ensemble`                | `ENSEMBLE`                          |           |
| Lyricist                | `TEXT`                                   | `LYRICIST`           | `Lyricist`                | `LYRICIST`                          |           |
| Writer                  | `TXXX:Writer`                            | `WRITER`             | `Writer`                  | `WRITER`                            | `IWRI`    |
| Arranger                | `TIPL:arranger`                          | `ARRANGER`           | `Arranger`                | `ARRANGER`                          |           |
| Remixer                 | `TPE4`                                   | `REMIXER`            | `MixArtist`               | `REMIXER`                           |           |
| DJ mixer                | `TIPL:DJ-mix`                            | `DJMIXER`            | `Djmixer`                 | `DJMIXER`                           |           |
| Mixer                   | `TIPL:mix`                               | `MIXER`              | `Mixer`                   | `MIXER`                             |           |
| Engineer                | `TIPL:engineer`                          | `ENGINEER`           | `Engineer`                | `ENGINEER`                          | `IENG`    |
| Producer                | `TIPL:producer`                          | `PRODUCER`           | `Producer`                | `PRODUCER`                          | `IPRO`    |
| Label                   | `TPUB`                                   | `LABEL`              | `Label`                   | `LABEL`                             |           |
| Label code              | `TXXX:LABELCODE`                         | `LABELCODE`          | `LC`                      | `LABELCODE`                         |           |
| Catalog number          | `TXXX:CATALOGNUMBER`                     | `CATALOGNUMBER`      | `CatalogNumber`           | `CATALOGNUMBER`                     |           |
| Barcode                 | `TXXX:BARCODE`                           | `BARCODE`            | `Barcode`                 | `BARCODE`                           |           |
| Medium                  | `TMED`                                   | `MEDIA`              | `Media`                   | `MEDIA`                             | `IMED`    |
| Release type            | `TXXX:MusicBrainz Album Type`            | `RELEASETYPE`        | `MUSICBRAINZ_ALBUMTYPE`   | `MusicBrainz Album Type`            |           |
| Release status          | `TXXX:MusicBrainz Album Status`          | `RELEASESTATUS`      | `MUSICBRAINZ_ALBUMSTATUS` | `MusicBrainz Album Status`          |           |
| Release country         | `TXXX:MusicBrainz Album Release Country` | `RELEASECOUNTRY`     | `Releasecountry`          | `MusicBrainz Album Release Country` |           |
| Compilation             | `TCMP`                                   | `COMPILATION`        | `Compilation`             | `cpil` atom                         |           |
| ISRC                    | `TSRC`                                   | `ISRC`               | `ISRC`                    | `ISRC`                              |           |
| BPM                     | `TBPM`                                   | `BPM`                | `BPM`                     | `tmpo` atom                         |           |
| Key                     | `TKEY`                                   | `KEY`                | `Key`                     | `initialkey`                        |           |
| Mood                    | `TMOO`                                   | `MOOD`               | `Mood`                    | `MOOD`                              |           |
| Language                | `TLAN`                                   | `LANGUAGE`           | `Language`                | `LANGUAGE`                          | `ILNG`    |
| Grouping                | `TIT1`                                   | `GROUPING`           | `Grouping`                | `©grp` atom                         |           |
| Work                    | `TXXX:WORK`                              | `WORK`               | `Work`                    | `©wrk` atom                         |           |
| Movement                | `MVNM`                                   | `MOVEMENTNAME`       | `MOVEMENTNAME`            | `©mvn` atom                         |           |
| Movement number         | `MVIN`                                   | `MOVEMENT`           | `MOVEMENT`                | `©mvi` atom                         |           |
| Total movements         | `MVIN`                                   | `MOVEMENTTOTAL`      | `MOVEMENTTOTAL`           | `©mvc` atom                         |           |
| Subtitle                | `TIT3`                                   | `SUBTITLE`           | `Subtitle`                | `SUBTITLE`                          |           |
| Version                 | `TXXX:VERSION`                           | `VERSION`            | `Version`                 | `VERSION`                           |           |
| Disc subtitle           | `TSST`                                   | `DISCSUBTITLE`       | `DiscSubtitle`            | `DISCSUBTITLE`                      |           |
| Description             | `TXXX:DESCRIPTION`                       | `DESCRIPTION`        | `Description`             | `desc` atom                         |           |
| Keywords                | `TXXX:KEYWORDS`                          | `KEYWORDS`           | `Keywords`                | `KEYWORDS`                          | `IKEY`    |
| Recording location      | `TXXX:RECORDINGLOCATION`                 | `LOCATION`           | `Record Location`         | `RECORDINGLOCATION`                 |           |
| Copyright               | `TCOP`                                   | `COPYRIGHT`          | `Copyright`               | `cprt` atom                         | `ICOP`    |
| Recording copyright     | `TPRO`                                   | `PRODUCED_NOTICE`    | `Publicationright`        | `©phg` atom                         |           |
| License                 | `TXXX:LICENSE`                           | `LICENSE`            | `License`                 | `LICENSE`                           |           |
| Artist website          | `WOAR`                                   | `WEBSITE`            | `Weblink`                 | `URL_OFFICIAL_ARTIST_SITE`          |           |
| Contact                 | `TXXX:CONTACT`                           | `CONTACT`            | `Contact`                 | `CONTACT`                           |           |
| Encoded by              | `TENC`                                   | `ENCODEDBY`          | `EncodedBy`               | `©enc` atom                         | `IENC`    |
| Encoder                 | `TSSE`                                   | `ENCODERSETTINGS`    | `EncoderSettings`         | `©too` atom                         | `ISFT`    |
| Original file name      | `TOFN`                                   | `ORIGINALFILENAME`   | `Originalfilename`        | `ORIGINAL FILENAME`                 |           |
| File owner              | `TOWN`                                   | `OWNER`              | `Owner`                   | `ownr` atom                         |           |
| Radio station           | `TRSN`                                   | `RADIO_STATION`      | `Radio Station`           | `RADIO_STATION`                     |           |
| Artist split            | `TXXX:MO_ARTIST`                         | `MO_ARTIST`          | `MO_ARTIST`               | `MO_ARTIST`                         |           |
| Album artist split      | `TXXX:MO_ALBUMARTIST`                    | `MO_ALBUMARTIST`     | `MO_ALBUMARTIST`          | `MO_ALBUMARTIST`                    |           |
| Artist sort split       | `TXXX:MO_ARTISTSORT`                     | `MO_ARTISTSORT`      | `MO_ARTISTSORT`           | `MO_ARTISTSORT`                     |           |
| Album artist sort split | `TXXX:MO_ALBUMARTISTSORT`                | `MO_ALBUMARTISTSORT` | `MO_ALBUMARTISTSORT`      | `MO_ALBUMARTISTSORT`                |           |
| Artist names            | `TXXX:ARTISTS`                           | `ARTISTS`            | `Artists`                 | `ARTISTS`                           |           |
| Album artist names      | `TXXX:ALBUMARTISTS`                      | `ALBUMARTISTS`       | `ALBUMARTISTS`            | `ALBUMARTISTS`                      |           |

Most of them are those that [MusicBrainz
Picard](https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html) uses, so
other programs read and write the same values. Some need a remark:

- **Movement number** and **Total movements** share a frame in ID3, as `2/4`, like tracks and
  discs.
- **Arranger**, **DJ mixer**, **Mixer**, **Engineer** and **Producer** are entries of one
  frame in ID3, which is `IPLS` in ID3v2.3. A save leaves the entries with other roles as they
  are. A custom tag can have any other role, such as `TIPL:executive producer`.
- **Performer** takes the text as it is, such as `Nora Vale (guitar)`. The list of musicians by
  instrument that ID3v2.4 has in `TMCL` is not shown.
- **Compilation** is `1` for the tracks of a compilation, or else `0`.
- **Artist website** has no accented characters in ID3.
- **Encoder** is the software, and **Encoded by** the person. Picard writes the person to the
  `©too` atom of M4A files, where most programs have the software.
- **Original date** is only the year in ID3v2.3, in `TORY`. Unlike Picard, the app writes
  **Mood**, **Disc subtitle** and **Release date** to ID3v2.3 too, like the sort tags.
- **Work** is in `TIT1` in files from Apple Music that use movements. The app shows that frame
  as **Grouping**.

## Fields of other programs

These fields are set to **Read and update**: the tag shows them where the field above has no
value, and a save stores the value of the tag there too if the file has the field. So none of them
contradicts the tag, and clearing the tag clears them all.

| Tag                | ID3                                                            | Vorbis comment                           | APE                                         | MP4                              | RIFF INFO |
| ------------------ | -------------------------------------------------------------- | ---------------------------------------- | ------------------------------------------- | -------------------------------- | --------- |
| Album artist       | `TXXX:ALBUM ARTIST`, `TXXX:ALBUMARTIST`, `TXXX:AlbumArtist`    | `ALBUM ARTIST`, `ALBUM_ARTIST`           | `ALBUMARTIST`, `ALBUM_ARTIST`               |                                  | `IAAR`    |
| Track              |                                                                |                                          |                                             |                                  | `IPRT`    |
| Total tracks       |                                                                | `TOTALTRACKS`                            |                                             |                                  |           |
| Total discs        |                                                                | `TOTALDISCS`                             |                                             |                                  |           |
| Date               |                                                                | `YEAR`                                   |                                             |                                  |           |
| Title sort         |                                                                | `TITLESORTORDER`                         |                                             |                                  |           |
| Artist sort        |                                                                | `ARTISTSORTORDER`                        |                                             |                                  |           |
| Album sort         |                                                                | `ALBUMSORTORDER`                         |                                             |                                  |           |
| Album artist sort  | `TXXX:ALBUMARTISTSORT`, `TXXX:#Helium Album Artist Sort Order` | `ALBUMARTISTSORTORDER`                   |                                             |                                  |           |
| Composer sort      | `TXXX:COMPOSERSORT`                                            | `COMPOSERSORTORDER`                      |                                             |                                  |           |
| Original artist    |                                                                | `ORIGINAL ARTIST`                        | `OriginalArtist`                            | `ORIGINALARTIST`, `©ope` atom    |           |
| Original lyricist  |                                                                | `ORIGINALLYRICIST`                       | `OriginalLyricist`                          | `ORIGINALLYRICIST`               |           |
| Original album     |                                                                | `ORIGINAL ALBUM`                         | `Original Album`                            | `ORIGINALALBUM`                  |           |
| Original date      |                                                                | `ORIGINALYEAR`                           | `OriginalYear`                              | `ORIGINAL YEAR`, `ORIGINALYEAR`  |           |
| Release date       | `TXXX:RELEASEDATE`, `TXXX:RELEASEYEAR`                         | `RELEASEYEAR`                            | `ReleaseYear`                               |                                  |           |
| Recording date     |                                                                |                                          | `Record Date`                               |                                  |           |
| Conductor          |                                                                |                                          |                                             | `©con` atom                      |           |
| Performer          | `TXXX:Performer`                                               |                                          |                                             | `©prf` atom                      |           |
| Writer             | `TXXX:WRITER`                                                  |                                          |                                             |                                  |           |
| Arranger           | `TXXX:ARRANGER`                                                |                                          |                                             | `©arg` atom                      |           |
| Remixer            |                                                                | `MIXARTIST`                              | `Remixer`                                   |                                  |           |
| DJ mixer           | `TXXX:DJMIXER`                                                 |                                          | `DJ Mixer`                                  |                                  |           |
| Mixer              | `TXXX:MIXER`                                                   |                                          |                                             |                                  |           |
| Engineer           | `TXXX:ENGINEER`                                                |                                          |                                             | `©sne` atom                      |           |
| Producer           | `TXXX:PRODUCER`                                                |                                          |                                             | `©prd` atom                      |           |
| Label              |                                                                | `PUBLISHER`, `ORGANIZATION`              | `Publisher`                                 |                                  |           |
| Label code         |                                                                | `LABEL_CODE`                             | `LABELCODE`                                 |                                  |           |
| Catalog number     |                                                                | `LABELNO`, `CATALOG NUMBER`              | `Catalog`                                   |                                  |           |
| Barcode            |                                                                | `UPC`                                    | `EAN/UPC`                                   |                                  |           |
| Release type       | `TXXX:RELEASETYPE`                                             | `MUSICBRAINZ_ALBUMTYPE`                  | `ReleaseType`                               |                                  |           |
| Release status     | `TXXX:RELEASESTATUS`                                           | `MUSICBRAINZ_ALBUMSTATUS`                | `ReleaseStatus`                             |                                  |           |
| Release country    | `TXXX:RELEASECOUNTRY`                                          |                                          |                                             |                                  |           |
| Key                |                                                                | `INITIALKEY`                             | `InitialKey`                                | `KEY`                            |           |
| Mood               | `TXXX:MOOD`, `TXXX:mood`                                       |                                          |                                             |                                  |           |
| Grouping           | `GRP1`                                                         |                                          |                                             |                                  |           |
| Work               | `TXXX:Work`                                                    |                                          |                                             | `WORK`                           |           |
| Disc subtitle      |                                                                | `SETSUBTITLE`                            |                                             |                                  |           |
| Recording location |                                                                | `RECORDINGLOCATION`                      | `RecordingLocation`                         |                                  |           |
| Artist website     |                                                                |                                          |                                             | `WEBSITE`                        |           |
| Encoded by         |                                                                | `ENCODED-BY`, `ENCODED_BY`, `ENCODED BY` |                                             |                                  |           |
| Encoder            |                                                                | `ENCODER`                                |                                             |                                  |           |
| Original file name |                                                                | `ORIGINAL FILENAME`                      | `Original Filename`                         |                                  |           |
| Artist names       | `TXXX:Artists`, `TXXX:#Helium Multiple Artists`                | `H2_MULTIPLE_ARTISTS`                    | `H2_MULTIPLE_ARTISTS`, `H2_MultipleArtists` | `muar` atom                      | `MART`    |
| Album artist names | `TXXX:ALBUM_ARTISTS`, `TXXX:ALBUM ARTISTS`                     | `ALBUM_ARTISTS`, `ALBUM ARTISTS`         | `ALBUM_ARTISTS`, `ALBUM ARTISTS`            | `ALBUM_ARTISTS`, `ALBUM ARTISTS` |           |

Some of them are set to **Read only**, so a save leaves them as they are. `PUBLISHER`,
`ORGANIZATION` and `Publisher` can name another company than the **Label**, as many files have
both. The fields of Helium for **Artist names** also have the text between the names, and `GRP1`
is for the grouping in iTunes alone.

## Several artists

**Artist**, **Album artist**, **Artist sort** and **Album artist sort** can have a split, which
says what the names in their text are. The tag itself always keeps the whole text, so other
programs show it as before. Six tags without a column go along with these four:

- The ones called **split** have all names and the text between them, with the symbol `␟` around
  every name. `␟Nora Vale␟ feat. ␟Tom Reed␟` is the split of `Nora Vale feat. Tom Reed`. When
  another program has changed the text since, the split no longer fits and has no effect. Only
  this app reads these fields, and their names can still change before the first stable version.
- The ones called **names** have the names alone, as separate values. MusicBrainz Picard uses the
  same fields, so programs that know them can list a song under each artist. ID3v2.3, RIFF INFO
  and AIFF text have no separate values, and get no such field. A file that only has names is not
  split.

An edit of the text removes a split that does not come with the new text, and names that are not
in it.

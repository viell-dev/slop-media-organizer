# Tag library

This workspace contains a modified copy of [lofty-rs](https://github.com/Serial-ATA/lofty-rs)
maintained in this repository. The initial import used the following crates.io releases and their
corresponding upstream commits.

| Crate                      | Version | Upstream commit                            |
| -------------------------- | ------- | ------------------------------------------ |
| [lofty](./lofty)           | 0.26.0  | `bdd04c1ee9e89ed1972a8eb9bf6320746748f896` |
| [ogg_pager](./ogg_pager)   | 0.8.0   | `0c9c8222fb78d870b3b7068645197cc16c63560d` |
| [lofty_attr](./lofty_attr) | 0.14.0  | `2e7481b7d6fcea998e69be8e8d27ed9fab4910a9` |

Each crate retains its MIT and Apache-2.0 license texts under `LICENSE-MIT` and `LICENSE-APACHE`.
The library is available under either license. Test fixture notices are kept alongside the fixtures.

The workspace uses local path dependencies and disables publishing these crates. Lofty omits AAC
ADTS, Musepack, DSDIFF (DFF), DSF, and the optional Serde feature. MP4 with AAC audio and compressed
ID3v2 frames remain supported. The app reads AAC, Musepack, DSDIFF and DSF itself. The crates retain
the upstream lints and use the upstream formatting options accepted by stable rustfmt.

Local changes to Lofty include the following.

- The MP4 writer updates the absolute data offsets of all fragments that move together after `moov`,
  and the index in `mfra` at the end of the file, which says where fragments start. It refuses to
  move fragments in layouts it cannot update. It also refuses to rewrite
  an item list with a QuickTime `keys` table because the reader skips numeric item IDs.
- The MP4 reader and writer accept the files of QuickTime: without an `ftyp` atom, and with four
  zeros after the list in `udta`. In these files, the reader also takes the texts that QuickTime and
  FFmpeg store in `udta` itself, if the item list has no such item, and the writer makes them
  padding. It refuses a file with a compressed index (`cmov`), whose positions it would not update.
- The MP4 writer only reads the `moov` atom into memory, and moves what follows it in small pieces.
  Upstream loads the whole file, which can be a video of many gigabytes. It refuses to move media
  past 4 GiB if their positions have 32 bits, where upstream starts over at zero. It also refuses to
  move encrypted media if the index has positions of what decrypts them. A tag that grows
  in front of the media gets the preferred padding, so that they stay in place the next times, and
  the padding of a removed tag is used again. An atom that goes on to the end of the file has its
  whole size, which upstream takes for 8 bytes less.
- The MP4 writer refuses to move media if their list of positions says that it has more of them than
  fit in it. Upstream takes the bytes behind the list for positions too, and changes them.
- The MP4 reader gives no duration for a file with fragments. Upstream takes that of the part
  before them, which is often zero. The app asks the player.
- The MP4 writer stores `stik`, `rtng`, `akID`, `itnu` and `hdvd` in one byte, and `tmpo`, `©mvi`
  and `©mvc` in two, as iTunes does. Upstream always takes four, of which FFmpeg only reads the
  first one. A value of `hdvd` above 1 stays a number.
- The MP4 writer stores a text of the type UTF-16 in UTF-16. Upstream writes UTF-8 with that type.
- The ID3 reader accepts a `POPM` rating without a play count and distinguishes an absent
  count from a count of zero.
- The ID3 reader keeps separate `WCOM` and `WOAR` frames for each distinct address, also when a
  later tag in the same file has more of them.
- The ID3 reader keeps the text of a date frame if a timestamp would lose a part of its date or time,
  such as `2017/10/18` or `2004-6-5`. Upstream drops such a frame or the end of the date, or refuses
  the file in strict mode, as it does with an empty date or a whole date in `TYER`.
- The ID3 reader only takes `TDAT` and `TIME` for a part of the date if they have a possible day and
  time. A `TDAT` with the month first, as `sacd_extract` writes it, is read right if the other order
  is no date.
- In relaxed mode, which the app uses for MPEG audio and DSD, the ID3 reader skips a frame that it
  cannot read, and reads a text without a valid encoding as Latin-1. Upstream refuses the file in
  both cases. The editor uses `invalid_encoding` to repair such a text. That mode also accepts UTF-8
  in ID3v2.2.
- The ID3v2.3 encoder keeps frames introduced in ID3v2.4, including common sort fields. The ID3
  encoder clears flags for transformations it does not apply to plain data. The editor separately
  preserves unedited frames directly in MP3, WAV, AIFF, DSF and DSDIFF because parsed tags can omit
  duplicate or unreadable frames.
- The ID3 reader also keeps the content of a chapter or a table of contents as it was. The frames in
  it lack those that Lofty cannot read, and pictures if it skips them.
- The ID3 reader skips compressed frames that unpack to more than 64 MiB or 32 times their size. In a
  chapter or a table of contents, it skips compressed frames, and chapters and tables themselves. The
  editor unpacks pictures with the same `decompress`.
- `Id3v2Tag::set_original_version` marks a new tag as ID3v2.3, as if it had been read from such a
  file. The editor's own ID3 writer then writes it in that version.
- `Id3v2Tag::read_from` reads a tag from a place in a kind of file that Lofty does not know, and
  `Id3v2Tag::fill_in` adds what a second tag of the same file has. The app uses them for DSD files.
- `WavProperties::from_pcm` accepts 64-bit sizes and `RiffInfoList::read_from` reads the fields from
  a single list. The app locates these chunks in RF64 and BW64 files, and uses the same WAV readers
  for the audio properties and tags.
- Native RIFF INFO lists retain each original payload. For non-UTF-8 values, `chardetng` and
  `encoding_rs` allow a best-effort display of Big5 and other legacy encodings. A fixed Western
  fallback would garble Chinese text. The encoding is guessed once per list from all of its
  non-UTF-8 values, which one tagger wrote in one encoding: short values alone are often guessed
  wrong. Values written by an edit are UTF-8 and take no part. No guess determines the bytes
  written for an untouched item.
- `mpeg::are_frames` tells whether bytes start with three MPEG frames that go together. The app
  looks for the sound of an MP3 file with it.
- The reader of Vorbis comments guesses the encoding of fields that are not UTF-8 in the same way,
  in strict mode too, and reports that with `legacy_text`. A save stores them in UTF-8. Upstream
  refuses the file in strict mode, and otherwise drops the fields, which a save then takes out of
  the file. A vendor string in another encoding is kept as well.
- The reader reports APEv1 tags and MP4 genre numbers converted to names so a save can upgrade
  them even without an edit.
- Saving an APE tag refuses to replace one that the reader does not read in full: with a missing or
  different header, items that are not counted, several items with the same key, or a place at the
  start of the file. Upstream replaces all the bytes that the footer claims. The read-only flag of
  the tag is read and kept, as is that of its items. A tag read without pictures names those it
  has, and saving an empty tag to a file without one does not write the file.
  `ApeTag::save_to_format` saves to a file whose format the caller knows, as the probe gives up on
  long padding before MPEG audio.
- `ApeTag::read_at_end` reads the tag at the end of a kind of file that Lofty does not know, in
  front of ID3v1 and Lyrics3 tags, and says where it starts. The app uses it for AAC and Musepack
  files. The readers of WavPack, Monkey's Audio and MPEG files find a tag in the same place as the
  writer, also in front of several Lyrics3 tags.
- Saving Vorbis comments refuses to replace those in which a field has no name, or that are followed
  by something else than padding, as fields that are not counted are. The reader leaves them out, so
  upstream drops them.
- A Speex file with less than a millisecond of sound is read. Upstream divides by zero.
- Speex files with another stream beside the sound are refused. Their comments have no signature, so
  upstream takes the start of the other stream for them.
- Saving RIFF INFO or AIFF text chunks refuses a file that has several lists, or several chunks of a
  kind that the reader takes only one of, or more comments in a chunk than it counts.
- A file that ends in the footer of an APE tag has no ID3v1 tag, also if the text of the APE tag has
  `TAG` where one would start.
- Of two ID3v2 tags in a file, the first one counts, and the second only adds the frames that the
  first lacks. Upstream lets the second replace them.
- Several ID3v1 tags in a row are found as one range, with the values of the last. The tags before
  them are read, and writing an ID3v1 tag leaves one.
- A WavPack file can have an ID3v2 tag in front, like an APE or FLAC file.
- `OggFlacFile` reads [FLAC in Ogg](https://www.rfc-editor.org/rfc/rfc9639.html#section-10.1). The
  local `ogg_pager` can read through the last metadata packet even when the header count is unknown.
  The writer updates the size of the comment block and replaces a removed picture block with empty
  padding so the packet count stays the same.
- For chained Ogg FLAC, Vorbis, Opus or Speex, the reader adds the durations of the streams and
  measures the bitrate over the whole chain. Upstream takes the last sample position as if it
  belonged to the first stream. Saving edits only the first stream, where upstream renumbers the
  pages of later streams too. The local `ogg_pager` exposes the segment lengths to count audio bytes
  and stops at a stream boundary when reading a given number of packets.
- Saving an Ogg file keeps what follows its last page, such as an ID3v1 tag. Upstream drops it, and
  the rest of the stream after a damaged page.
- Saving an Ogg file keeps the checksum of a damaged page wrong, so that players still skip the
  page. Upstream gives it a right one. The pages up to the end of the comments are written anew, which
  repairs them. A save is refused if one of them is damaged and has the first sound or the start of
  another page in it.
- Saving a FLAC file uses the space of all `PADDING` blocks for tags that grow, and leaves what they
  do not need in one block at the end, so that the audio stays where it is. Upstream keeps such a
  block at its size and moves the audio with each change. If the tags outgrow the space, the file
  gets as much padding as it had, or the preferred one if that is more. If they would leave much more
  than that (1% of the file, but at least 64 KiB and at most 1 MiB), the file becomes shorter
  instead. The audio also moves if 1 to 3 bytes are left, as the header of a block takes 4, or more
  than one block can have (16 MiB). A `PADDING` block with anything but zeros is kept as it is: its
  size can be wrong, so that it has the start of the audio. Without a preferred padding, the file
  gets none.
- Saving an APE tag only writes the tag and what follows it. Upstream reads the whole file, empties
  it and writes it again.
- Saving the RIFF INFO list of a WAV file or the text chunks of an AIFF file only writes them and
  what has to move. Upstream reads the whole file, empties it and writes it again. What moves goes in
  steps of 1 MiB instead of 64 KiB, for all formats, as each step takes a request on a network share.
- An ID3v1 tag without a year does not keep WavPack and APE files from being read in strict mode.
- Relaxed MPEG reading can skip a trailing APE tag with an invalid item size when a readable ID3v2
  tag and a valid APE footer establish the metadata and audio boundary.
- When skipping pictures, the ID3v2, FLAC, Vorbis comment and APE readers keep their types or
  keys and any descriptions that fit in the first 4 KiB in `skipped_pictures`. The MP4 reader
  counts the `data` atoms of `covr` in the buffered metadata, as one atom can hold several pictures.
  Upstream gives no sign of skipped pictures. APE picture descriptions are read as UTF-8 both
  with and without the picture.
- Vorbis comments with an empty value, such as `GROUP=`, are written. Upstream drops them.
- The format of a picture is recognized from fewer than 8 bytes, as an old `COVERART` field can
  hold. Upstream panics.

At each release, review the [upstream
changelog](https://github.com/Serial-ATA/lofty-rs/blob/main/CHANGELOG.md) for fixes to port and
record the result in [issue #19](https://github.com/viell-dev/slop-media-organizer/issues/19).

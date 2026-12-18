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
ADTS, Musepack, Speex, DSDIFF (DFF), DSF, and the optional Serde feature. MP4 with AAC audio and
compressed ID3v2 frames remain supported. The crates retain the upstream lints and use the upstream
formatting options accepted by stable rustfmt.

Local changes to Lofty include the following.

- The ID3v2.3 encoder keeps frames introduced in ID3v2.4, including common sort fields. The ID3
  encoder clears flags for transformations it does not apply to plain data. The editor separately
  preserves unedited frames directly in MP3, WAV and AIFF because parsed tags can omit duplicate
  or unreadable frames.
- Native RIFF INFO lists retain each original payload. For non-UTF-8 values, `chardetng` and
  `encoding_rs` allow a best-effort display of Big5 and other legacy encodings. A fixed Western
  fallback would garble Chinese text. The encoding is guessed once per list from all of its
  non-UTF-8 values, which one tagger wrote in one encoding: short values alone are often guessed
  wrong. Values written by an edit are UTF-8 and take no part. No guess determines the bytes
  written for an untouched item.
- Relaxed MPEG reading can skip a trailing APE tag with an invalid item size when a readable ID3v2
  tag and a valid APE footer establish the metadata and audio boundary.

At each release, review the [upstream
changelog](https://github.com/Serial-ATA/lofty-rs/blob/main/CHANGELOG.md) for fixes to port and
record the result in [issue #19](https://github.com/viell-dev/slop-media-organizer/issues/19).

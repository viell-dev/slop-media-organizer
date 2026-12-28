# Windows Media test files

These are 0.07 seconds of the same 440 Hz tone as in [the other fixtures](../fixtures/generate.sh).
Windows 11 Media Foundation encoded them from 16-bit PCM. The [test file
notes](https://github.com/viell-dev/slop-media-organizer/issues/319#issuecomment-8133825005)
describe the encoders and how the Windows property system wrote the tags and four stars of
`tagged.wma`.

| File                 | Codec        | Input            |
| -------------------- | ------------ | ---------------- |
| `tagged.wma`         | WMA Standard | 8 kHz, mono      |
| `pro-short.wma`      | WMA Pro      | 32 kHz, stereo   |
| `lossless-short.wma` | WMA Lossless | 44.1 kHz, stereo |
| `voice-short.wma`    | WMA Voice    | 8 kHz, mono      |

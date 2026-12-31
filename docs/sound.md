# Sound

This page is about how the music sounds: how loud it is, what happens between two songs, and the
equalizer. None of these settings changes a file. Only the calculation for ReplayGain writes
something, and it says so before it starts.

## Volume

The slider at the right end of the player sets the volume, and the keys I and K turn it up and down
by 5%. The speaker beside the slider turns the sound off and on again (Ctrl+M). At 100%, a file is
as loud as it was made. This volume belongs to the app, and the volume of your computer stays as it
is.

## Play all songs equally loud

Albums are not all equally loud, and in a mixed playlist you notice that. ReplayGain evens it out.
It works with four tags that say how loud a song and its album are. The player reads them and turns
each song up or down by that much.

Many files do not have these tags yet. The app can measure your files and add them:

1. Select the files in the **Files** panel. Take whole albums, as the app measures an album from
   the songs that you selected.
2. Right-click them, go to **Calculate ReplayGain**, and choose **Tracks and Albums**.
3. A window says how many tracks and albums it is going to measure. Choose **Calculate and Save**.

The app now reads each file, which takes a while for many of them, and saves the four tags into it.
If a file had such tags already, they are replaced. **Stop** ends it after the current album, and
keeps what is saved by then.

Then tell the player to use the tags:

1. Choose **Settings** above the files, and go to the page **Audio**.
2. Under **ReplayGain**, choose **By track** or **By album**.
3. Choose **Apply**.

**By track** makes every song about equally loud, which suits a mixed playlist. **By album** turns
all songs of an album up or down together, so a quiet song between loud ones stays quiet, as it was
meant to be. A file without the tags plays as loud as it was made.

To see the values before they are in your files, use the same command in the tag editor instead.
There they are edits like any other, and wait for **Save**.

The same menu has more ways to measure:

- **Tracks** and **Albums** measure only the one or the other.
- **Selection as One Track** measures the files together and gives all of them the same values
  for the track. Use it for songs that run into each other, such as an opening and the song that
  it leads into. Measured one by one, they would change the volume where they join.
- **Selection as One Album** does the same for the values of the album, whatever album the files
  have in their tags.

## Between two songs

One song follows the other without a gap, so a live album or a mix plays through as it should.

**Crossfade**, the button with the two crossing lines in the player, makes songs go over into each
other instead: the next song starts while the current one gets quieter. It is turned off until you
turn it on.

- The songs overlap by 5 seconds. **Length in seconds** on the page **Audio** of **Settings**
  changes that, from 1 to 15.
- Songs that follow each other on an album still play without a crossfade. To have it there too,
  turn on **Also between songs that follow each other on an album** on the same page.
- A song that you start yourself starts at once, without a crossfade.

## Equalizer

The equalizer makes low, middle or high tones louder or quieter in everything that the app plays,
also in videos. The button with the three sliders in the player opens its window. The window can
stay open while you do other things, and you hear every change at once.

![The Equalizer window. It is enabled, and the preset Rock is chosen. Ten sliders from 31 Hz to 16 kHz are raised at both ends and lowered in the middle, and the slider Preamp on their left is at −8.](./screenshots/equalizer.png)

- **Enabled** turns the equalizer on and off. What you have set stays while it is off.
- **Preset** has settings for different kinds of music.
- **Each slider** changes the tones around the frequency that is written below it, from the deepest
  bass on the left to the highest treble on the right.
- **Preamp** makes everything louder or quieter. Raised tones can become too loud for a file to
  hold, and then they are distorted. To prevent that, lower the preamp by about as much as the
  highest slider is raised. The presets do that already.
- **Reset to Flat** puts all sliders back to 0, which is the sound of the file.

To keep sliders that you have set, choose **Save** and give them a name. They are in the list of
presets from then on.

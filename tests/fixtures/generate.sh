#!/usr/bin/env bash
# Run this script with Bash and FFmpeg 7+ (including libmp3lame, libvorbis
# and libopus) to replace the committed samples. Tests need no encoders.
# A short generated tone keeps PCM small and makes payload changes visible.
set -euo pipefail
directory=$(dirname "$(realpath "$0")")
encode() {
    ffmpeg -nostdin -loglevel error -y -f lavfi \
        -i "sine=frequency=440:sample_rate=44100:duration=${3:-0.07}" \
        -map_metadata -1 -c:a "$2" -fflags +bitexact -flags:a +bitexact "$directory/tone.$1"
}
encode mp3 libmp3lame
# mpv does not recognize such a file by fewer than four frames.
encode mp2 mp2 0.15
encode flac flac
encode ogg libvorbis
encode opus libopus
encode m4a aac
encode wav pcm_s16le
encode aiff pcm_s16be
encode wv wavpack
# A minute without a sound, for tests that play a file for longer. Other tests read this whole
# folder, so it has its own.
ffmpeg -nostdin -loglevel error -y -f lavfi -i anullsrc=r=8000:cl=mono -t 60 -map_metadata -1 \
    -c:a flac -fflags +bitexact -flags:a +bitexact "$directory/../playback/silence.flac"
# A small video, with sound and without.
video() {
    ffmpeg -nostdin -loglevel error -y -f lavfi -i testsrc2=size=128x72:rate=10:duration=3 "$@" \
        -map_metadata -1 -c:v libx264 -pix_fmt yuv420p -g 10 -c:a aac -b:a 32k \
        -fflags +bitexact -flags:v +bitexact -flags:a +bitexact
}
video -f lavfi -i anullsrc=r=44100:cl=mono -shortest "$directory/../playback/video.mp4"
video "$directory/../playback/silent.mp4"

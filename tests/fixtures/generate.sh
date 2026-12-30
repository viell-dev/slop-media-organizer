#!/usr/bin/env bash
# Run this script with Bash, Python 3 and FFmpeg 7+ (including libmp3lame, libvorbis, libopus
# and libspeex) to replace the committed samples. Tests need no encoders.
# A short generated tone keeps PCM small and makes payload changes visible.
set -euo pipefail
directory=$(dirname "$(realpath "$0")")
encode() {
    ffmpeg -nostdin -loglevel error -y -f lavfi \
        -i "sine=frequency=440:sample_rate=44100:duration=${3:-0.07}" \
        -map_metadata -1 -c:a "$2" "${@:4}" -fflags +bitexact -flags:a +bitexact "$directory/tone.$1"
}
encode mp3 libmp3lame
# mpv does not recognize such a file by fewer than four frames.
encode mp2 mp2 0.15
encode flac flac
encode oga flac
encode ogg libvorbis
encode opus libopus
encode spx libspeex 0.3 -ar 16000
encode m4a aac
encode wav pcm_s16le
encode aiff pcm_s16be
encode aac aac 0.3
encode tta tta
encode wv wavpack
encode wma wmav2 0.3
encode mka aac
encode webm libopus
python3 "$directory/dsd.py" "$directory/tone.dsf" "$directory/tone.dff"
# The other encoders are fdkaac, mpcenc (musepack-tools) and tak (tak-rs 0.1.0).
# The first makes HE-AAC, whose frames have half of the channels and of the sample rate.
sounds=$(mktemp -d)
tak encode "$directory/tone.wav" -o "$sounds/tone.tak"
mv "$sounds/tone.tak" "$directory/"
for seconds in 0.3 2; do
    ffmpeg -nostdin -loglevel error -y -f lavfi \
        -i "sine=frequency=440:sample_rate=44100:duration=$seconds" -map_metadata -1 \
        -af "pan=stereo|c0=c0|c1=c0" -fflags +bitexact "$sounds/$seconds.wav"
done
mpcenc --silent --overwrite "$sounds/0.3.wav" "$directory/tone.mpc"
fdkaac -S -p 29 -b 24000 -f 2 -o "$directory/../playback/radio.aac" "$sounds/2.wav"
rm -r -- "$sounds"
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
# A music video for the pictures of the documentation site, as long as a song. Its colors change
# slowly, so that it stays small.
ffmpeg -nostdin -loglevel error -y -f lavfi -i \
    "gradients=size=640x360:rate=1:duration=236:c0=0x101840:c1=0xd06030:c2=0x402060:c3=0x20a0a0:n=4:speed=0.02" \
    -f lavfi -i anullsrc=r=22050:cl=mono -shortest -map_metadata -1 -c:v libx264 -preset slow -crf 34 \
    -pix_fmt yuv420p -g 20 -c:a aac -b:a 8k -fflags +bitexact -flags:v +bitexact -flags:a +bitexact \
    "$directory/../playback/music-video.mp4"
# One with chapters, and with a choice of sound and subtitles.
work=$(mktemp -d)
trap 'rm -r -- "$work"' EXIT
{
    echo ";FFMETADATA1"
    for chapter in "0 1000 First_song" "1000 2500 Second song" "2500 3000 "; do
        read -r start end title <<<"$chapter"
        printf '[CHAPTER]\nTIMEBASE=1/1000\nSTART=%s\nEND=%s\ntitle=%s\n' "$start" "$end" "$title"
    done
} > "$work/chapters"
for text in "Words" "Worte"; do
    printf '1\n00:00:00,000 --> 00:00:03,000\n%s\n' "$text" > "$work/$text.srt"
done
ffmpeg -nostdin -loglevel error -y -f lavfi -i testsrc2=size=128x72:rate=10:duration=3 \
    -f lavfi -i anullsrc=r=44100:cl=stereo:d=3 -f lavfi -i anullsrc=r=48000:cl=5.1:d=3 \
    -i "$work/Words.srt" -i "$work/Worte.srt" -i "$work/chapters" \
    -map 0 -map 1 -map 2 -map 3 -map 4 -map_metadata 5 -map_chapters 5 \
    -metadata:s:a:0 language=eng -metadata:s:a:1 language=jpn -metadata:s:a:1 title=Hall \
    -metadata:s:s:0 language=eng -metadata:s:s:1 language=ger -disposition:s 0 \
    -c:v libx264 -pix_fmt yuv420p -g 10 -c:a:0 flac -c:a:1 ac3 -b:a:1 192k -c:s srt \
    -fflags +bitexact -flags:v +bitexact -flags:a +bitexact "$directory/../playback/concert.mkv"
# One with more chapters than a menu can show at once.
{
    echo ";FFMETADATA1"
    for number in {0..59}; do
        printf '[CHAPTER]\nTIMEBASE=1/10\nSTART=%s\nEND=%s\ntitle=Part %s\n' \
            "$number" $((number + 1)) $((number + 1))
    done
} > "$work/parts"
ffmpeg -nostdin -loglevel error -y -f lavfi -i testsrc2=size=64x48:rate=10:duration=6 \
    -f lavfi -i anullsrc=r=8000:cl=mono:d=6 -i "$work/parts" -map 0 -map 1 -map_metadata 2 \
    -map_chapters 2 -c:v libx264 -pix_fmt yuv420p -g 10 -c:a flac \
    -fflags +bitexact -flags:v +bitexact -flags:a +bitexact "$directory/../playback/chapters.mkv"
# A video of each kind, as short as possible.
mkdir -p "$directory/../videos"
kind() {
    ffmpeg -nostdin -loglevel error -y -f lavfi -i testsrc2=size=64x48:rate=25:duration=0.4 \
        -f lavfi -i "sine=frequency=440:sample_rate=44100:duration=0.4" -map_metadata -1 \
        -metadata title="A title" -metadata artist="An artist" -pix_fmt yuv420p \
        -c:v "$2" -c:a "$3" -b:v 60k -b:a 64k "${@:4}" \
        -fflags +bitexact -flags:v +bitexact -flags:a +bitexact "$directory/../videos/$1"
}
kind video.m4v libx264 aac
kind video.mp4 mpeg4 aac
kind video.mov libx264 aac
kind video.mkv libx264 aac
kind video.webm libvpx libopus -ar 48000
kind video.avi mpeg4 libmp3lame
kind video.ts mpeg2video mp2
kind video.m2ts mpeg2video mp2 -f mpegts -mpegts_m2ts_mode 1
kind video.mpg mpeg1video mp2
kind video.wmv wmv2 wmav2
kind video.flv flv libmp3lame
kind video.ogv libtheora libvorbis

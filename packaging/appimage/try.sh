#!/usr/bin/env bash
# Start the AppImage on this system, on a virtual display, and have it play a file. Then convert
# songs with the FFmpeg in it. This is for a container of a distribution, in which it installs only
# what every desktop has.
set -euo pipefail

# Wait until a command prints this.
until_prints() {
    for _ in {1..30}; do
        if grep -q -- "$1" <<<"$("${@:2}" 2>&1)"; then return; fi
        sleep 1
    done
    echo "This never printed $1: ${*:2}" >&2
    "${@:2}" >&2 || true
    return 1
}

player() {
    local app=org.mpris.MediaPlayer2.io.github.viell_dev.MediaOrganizer
    dbus-send --session --print-reply --dest="$app" /org/mpris/MediaPlayer2 "org.$1" "${@:2}"
}

# Say where each thread of the app is, as far as its libraries have names.
stacks() {
    if command -v apt-get >/dev/null; then
        apt-get install -qq --no-install-recommends gdb >/dev/null
    elif command -v dnf >/dev/null; then
        dnf install -q -y --setopt=install_weak_deps=False gdb-headless >/dev/null
    else
        pacman -S --noconfirm --needed gdb >/dev/null
    fi
    local process
    for process in /proc/[0-9]*; do
        if [[ $(readlink "$process/exe") == */usr/bin/media-organizer ]]; then
            gdb -p "${process#/proc/}" -batch -ex 'thread apply all bt 12'
        fi
    done
}

# Start a program in the way that the app opens folders and web pages. GLib has another one for that, and
# without AppRun would look for it where Debian has it.
start_another() {
    local process starter
    for process in /proc/[0-9]*; do
        if [[ $(readlink "$process/exe") == */usr/bin/media-organizer ]]; then
            starter=$(tr '\0' '\n' < "$process/environ" | sed -n 's/^GIO_LAUNCH_DESKTOP=//p')
            env -i "$starter" /usr/bin/env > "$HOME/started"
            grep -q ^GIO_LAUNCHED_DESKTOP_FILE_PID= "$HOME/started"
            return
        fi
    done
    return 1
}

# On a display and a session bus: open the window, and play what is in the playlist.
try() {
    "$@" > "$HOME/log" 2>&1 &
    local pid=$!
    local name=string:org.mpris.MediaPlayer2.Player get=freedesktop.DBus.Properties.Get
    until_prints '"Media Organizer"' xwininfo -root -tree
    until_prints 'boolean true' player "$get" "$name" string:CanPlay
    if [[ $1 == /AppImage && -x /usr/bin/media-organizer ]]; then
        # The second copy hands the request to the first, which keeps the library open.
        timeout 30 /usr/bin/media-organizer
        [[ $(xwininfo -root -tree | grep -c '"Media Organizer"') == 1 ]]
    fi
    # The silent device takes a whole song at once. Each time that it is played again it has the next
    # number, and it is not after an error. If it does not go on, all properties say what it does.
    player freedesktop.DBus.Properties.Set "$name" string:LoopStatus variant:string:Track >/dev/null
    player mpris.MediaPlayer2.Player.Play >/dev/null
    if ! until_prints '/played/.*/[0-9][0-9][0-9]*"' player "${get}All" "$name"; then
        # This happens to one start in hundreds. The app counts the position by itself between what
        # mpv reports. So this tells whether mpv stands still, or plays the song in its real time.
        stacks >&2 || true
        sleep 40
        echo "This is what it does after the length of the song:" >&2
        player "${get}All" "$name" >&2
        return 1
    fi
    if [[ -z ${OLDER:-} ]]; then start_another; fi
    # The app does not let others close it. This fails if it has ended by itself.
    kill "$pid"
}

# Run the FFmpeg in the AppImage as the app does, but without the variables that AppRun sets.
ffmpeg() {
    env -i "$bundle/usr/bin/ffmpeg" -nostdin -v error -xerror "$@"
}

convert() {
    local tone=$fixtures/tone before after
    ffmpeg -i "$tone.wav" -c:a flac "$folder/tone.flac"
    before=$(ffmpeg -i "$tone.wav" -f md5 -)
    after=$(ffmpeg -i "$folder/tone.flac" -f md5 -)
    if [[ $before != "$after" ]]; then
        echo "The FLAC file has other sound: $before, $after" >&2
        return 1
    fi
    ffmpeg -i "$tone.m4a" -c:a libmp3lame -ar 48000 "$folder/tone.mp3"
    ffmpeg -i "$folder/tone.mp3" -f null -
}

# Use the same session and audio checks for every way of starting it.
play() {
    if ! dbus-run-session -- xvfb-run -a "$0" --on-display "$@"; then
        echo "It does not work here. This is what it printed:" >&2
        cat "$HOME/log" >&2
        exit 1
    fi
    cat "$HOME/log"
}

if [[ $1 == --on-display ]]; then
    shift
    try "$@"
    exit
fi
if [[ $# != 2 && ${3:-} != --packages ]]; then
    echo "Usage as root in a container: $0 APPIMAGE SONG [--packages]" >&2
    exit 1
fi

program=$(realpath -- "$1")
song=$(realpath -- "$2")
here=$(dirname -- "$(realpath -- "$0")")
fixtures=$(realpath -- "$here/../../tests/fixtures")
folder=$(mktemp -d)
export HOME=$folder ALSA_CONFIG_PATH=$folder/asound.conf
# A sound device that takes everything and is silent.
printf 'pcm.!default { type null }\nctl.!default { type null }\n' > "$ALSA_CONFIG_PATH"
data=$HOME/.local/share/media-organizer
mkdir -p "$data" "$HOME/.config/media-organizer"
printf 'file://%s\n' "$song" > "$data/playlist.m3u8"
printf '[Appearance]\nlanguage=en_US\ncolor-mode=dark\n' > "$HOME/.config/media-organizer/settings.ini"

if [[ ${3:-} == --packages ]]; then
    source "$here/try-packages.sh"
    exit
fi

if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    # Without waiting for the disk, as the container goes afterwards.
    apt-get install -qq --no-install-recommends -o DPkg::Options::=--force-unsafe-io \
        dbus-bin dbus-daemon fontconfig-config fonts-dejavu-core libasound2t64 libegl1 \
        libfontconfig1 libfreetype6 libgl1 libgles2 libpipewire-0.3-0t64 libwayland-client0 \
        libx11-xcb1 x11-utils xauth xvfb >/dev/null
elif command -v dnf >/dev/null; then
    dnf install -q -y --setopt=install_weak_deps=False alsa-lib dbus-daemon dbus-tools \
        dejavu-sans-fonts fontconfig freetype libX11-xcb libglvnd-egl libglvnd-gles \
        libglvnd-glx libwayland-client pipewire-libs xauth xorg-x11-server-Xvfb xwininfo \
        zlib-ng-compat >/dev/null
else
    pacman -Syu --noconfirm --needed alsa-lib dbus fontconfig freetype2 libglvnd libpipewire \
        libx11 ttf-dejavu wayland xorg-server-xvfb xorg-xauth xorg-xwininfo zlib >/dev/null
fi

"$program" --appimage-extract-and-run --version
# This is how 0.1.0-alpha.26 asks an update for its name.
cp -- "$program" "$HOME/.media-organizer-1.new"
"$HOME/.media-organizer-1.new" --appimage-extract-and-run --version | grep -q ^slop-media-organizer
play "$program" --appimage-extract-and-run
(cd -- "$folder" && "$program" --appimage-extract >/dev/null)
bundle=$folder/squashfs-root
convert
echo "The window opens, it plays a file, and its FFmpeg converts songs."

#!/usr/bin/env bash
# Start the AppImage on this system, on a virtual display, and see whether its window opens. This is
# for a container of a distribution, in which it installs what every desktop has.
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage as root in a container: $0 APPIMAGE" >&2
    exit 1
fi

if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    # Ubuntu 24.04 has these names for two of them.
    apt-get install -qq --no-install-recommends dbus-daemon fonts-dejavu-core libasound2t64 \
        libegl1 libgl1 libpipewire-0.3-0t64 libwayland-client0 libx11-xcb1 procps x11-utils \
        xauth xvfb >/dev/null
elif command -v dnf >/dev/null; then
    dnf install -q -y --setopt=install_weak_deps=False alsa-lib dbus-daemon dejavu-sans-fonts \
        libX11-xcb libglvnd-egl libglvnd-glx libwayland-client pipewire-libs procps-ng xauth \
        xorg-x11-server-Xvfb xwininfo zlib-ng-compat >/dev/null
else
    pacman -Syu --noconfirm --needed alsa-lib libglvnd libpipewire libx11 procps-ng ttf-dejavu \
        wayland xorg-server-xvfb xorg-xauth xorg-xwininfo zlib >/dev/null
fi

program=$(realpath -- "$1")
folder=$(mktemp -d)
trap 'rm -rf -- "$folder"' EXIT
export HOME=$folder APPIMAGE_EXTRACT_AND_RUN=1
"$program" --version

# The app only ends when its window closes, so this ends it.
started() {
    "$1" > "$HOME/log" 2>&1 &
    for _ in {1..60}; do
        if xwininfo -root -tree | grep -q '"Media Organizer"'; then
            # A window with nothing in it would also be there if the app crashes a bit later.
            sleep 3
            kill -0 $! && kill $! && return
        fi
        sleep 1
    done
    return 1
}
export -f started
if ! dbus-run-session -- xvfb-run -a bash -c 'started "$1"' - "$program"; then
    cat "$HOME/log"
    echo "The window did not open" >&2
    exit 1
fi
cat "$HOME/log"

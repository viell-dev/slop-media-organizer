#!/usr/bin/env bash
# Take the pictures of the app for this site again: docs/screenshots.sh
#
# It runs the part of the window tests that makes a collection of songs that nobody has made,
# opens the app's windows on it and saves pictures of them into docs/screenshots. The windows are
# on a display of their own that nobody sees, at twice the size, so that the pictures are sharp
# on a high-density screen. Nothing is played aloud, and no file outside this checkout and the
# folder for temporary files is read or written.
#
# It needs what the window tests of the app need, with Xvfb (the packages xvfb and dbus-daemon on
# Ubuntu).
# The fonts are those of the system, so the pictures differ a little from one system to another.
set -eu
cd "$(dirname "$0")/.."
out=${1:-$PWD/docs/screenshots}
mkdir -p "$out"

# With PICTURES_DISPLAY, such as :120, the windows are on that X11 display, which has to be one of
# your own that nobody uses, with room for 2880 by 1800 pixels. Otherwise Xvfb starts one, with a
# number that is free. It is not left to choose one by itself with -displayfd, as it could take
# the place of a display that a desktop still uses.
display=${PICTURES_DISPLAY:-}
if [ -z "$display" ]; then
  command -v Xvfb >/dev/null || { echo "Xvfb is not installed" >&2; exit 1; }
  number=99
  while [ -e "/tmp/.X11-unix/X$number" ] || [ -e "/tmp/.X$number-lock" ]; do
    number=$((number + 1))
  done
  display=:$number
  Xvfb "$display" -screen 0 2880x1800x24 -nolisten tcp >/dev/null 2>&1 &
  server=$!
  trap 'kill "$server" 2>/dev/null || true' EXIT
  for _ in $(seq 100); do
    [ -e "/tmp/.X11-unix/X$number" ] && break
    sleep 0.1
  done
fi

# mpv finds no sound device with these, and the desktop's player controls do not see the test.
env -u WAYLAND_DISPLAY DISPLAY="$display" GDK_BACKEND=x11 GDK_SCALE=2 GTK_A11Y=none \
  ALSA_CONFIG_PATH=/dev/null PULSE_SERVER=unix:/nonexistent PIPEWIRE_REMOTE=/nonexistent \
  LIBGL_ALWAYS_SOFTWARE=1 GTK_SMOKE_PART=picturing SCREENSHOTS="$out" \
  dbus-run-session -- cargo test --locked --bin media-organizer gtk_smoke -- --ignored
ls -l "$out"

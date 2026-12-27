#!/usr/bin/env bash
# Build GTK from the source of Debian with the changes in patches/, and without what the app does not
# use, such as printing.
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage in the Dockerfile: $0 PATCHES PREFIX" >&2
    exit 1
fi

patches=$(realpath -- "$1")
prefix=$2
sources=$prefix/sources
mkdir -p -- "$sources"
cd -- "$sources"
apt-get source --only-source gtk4
cp -- "$patches"/gtk-*.patch .

cd -- "$sources"/gtk4-*/
cat ../gtk-*.patch | patch -p1
eval "$(DEB_CFLAGS_STRIP=-g dpkg-buildflags --export=sh)"
meson setup build --prefix="$prefix" --libdir=lib --buildtype=plain --wrap-mode=nodownload \
    -Dbuild-demos=false -Dbuild-examples=false -Dbuild-tests=false -Dbuild-testsuite=false \
    -Dintrospection=disabled -Dmedia-gstreamer=disabled -Dprint-cpdb=disabled \
    -Dprint-cups=disabled
meson install -C build

cd -- "$sources"
install -Dm644 -t "$prefix/share/doc/gtk4" gtk4-*/debian/copyright
rm -r -- gtk4-*/

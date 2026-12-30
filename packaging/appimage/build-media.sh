#!/usr/bin/env bash
# Build FFmpeg, libplacebo and mpv's library from the sources of Debian, with only
# what the app uses. The packages of Debian need more than 200 other libraries. One of them is
# libzvbi, which is in part under the GPL version 2 only and so cannot go with this app.
# The app converts songs with the program of FFmpeg, which is there with what it needs for that.
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage in the Dockerfile: $0 PREFIX" >&2
    exit 1
fi

prefix=$1
sources=$prefix/sources
mkdir -p -- "$sources"
cd -- "$sources"
# As Debian builds them, with protection against files that are made to exploit a defect.
eval "$(DEB_CFLAGS_STRIP=-g dpkg-buildflags --export=sh)"
# The files stay for the archive with the sources of the AppImage.
apt-get source --only-source ffmpeg
# The files with which libbluray runs the menus that are Java programs. Installing their package
# would install Java as well.
apt-get download libbluray-bdj
dpkg-deb --extract libbluray-bdj_*.deb "$prefix/bdj"
install -Dm644 -t "$prefix/share/java" "$prefix"/bdj/usr/share/java/libbluray-*.jar
rm -r -- libbluray-bdj_*.deb "$prefix/bdj"

# Disc menus need mpv 0.42, which in turn needs libplacebo 7.387. Take just their sources
# from a signed snapshot. All binary packages and the rest of the sources stay on Debian 13.
snapshot=https://snapshot.debian.org/archive/debian/20261229T000000Z/
echo "deb-src [check-valid-until=no] $snapshot forky main" > /etc/apt/sources.list.d/player.list
apt-get -o Dir::Etc::sourcelist=sources.list.d/player.list -o Dir::Etc::sourceparts=- \
    -o APT::Update::Error-Mode=any update
apt-get source --only-source mpv=0.42.0-3 libplacebo=7.387.0-2

cd -- "$sources"/ffmpeg-*/
# Sound without a format of its own, to compare two songs.
raw=pcm_s16le,pcm_s24le,pcm_s32le,pcm_f32le
./configure --prefix="$prefix" --extra-cflags="$CPPFLAGS $CFLAGS" \
    --extra-ldflags="$LDFLAGS" --disable-debug --enable-gpl --enable-shared --disable-static \
    --disable-autodetect --disable-programs --enable-ffmpeg --disable-doc --disable-network \
    --disable-avdevice --disable-encoders --enable-encoder="flac,libmp3lame,$raw" \
    --disable-muxers --enable-muxer="flac,mp3,wav,hash,md5,null,$raw" \
    --enable-bzlib --enable-iconv --enable-libdav1d --enable-libmp3lame --enable-lzma \
    --enable-zlib
make -j"$(nproc)"
make install

# The app renders through mpv's OpenGL interface.
cd -- "$sources"/libplacebo-*/
meson setup build --prefix="$prefix" --libdir=lib --buildtype=release --wrap-mode=nodownload \
    -Dauto_features=disabled -Ddemos=false -Dopengl=enabled -Dgl-proc-addr=enabled \
    -Dlcms=enabled -Ddovi=enabled
meson install -C build

cd -- "$sources"/mpv-*/
PKG_CONFIG_PATH=$prefix/lib/pkgconfig meson setup build --prefix="$prefix" --libdir=lib --wrap-mode=nodownload \
    --buildtype=release -Dauto_features=disabled -Dbuild-date=false -Dcplayer=false \
    -Dlibmpv=true -Dlua=disabled \
    -Dalsa=enabled -Ddvdnav=enabled -Dgl=enabled -Diconv=enabled -Dlcms2=enabled \
    -Dlibbluray=enabled -Dpipewire=enabled -Dplain-gl=enabled -Dpulse=enabled \
    -Duchardet=enabled -Dzimg=enabled -Dzlib=enabled
meson install -C build

cd -- "$sources"
for name in ffmpeg libplacebo mpv; do
    install -Dm644 -t "$prefix/share/doc/$name" "$name"-*/debian/copyright
    rm -r -- "$name"-*/
done

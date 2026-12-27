# What the AppImage is built and tested with: Debian 13, with an FFmpeg and an mpv that have only
# what the app uses. See RELEASING.md.
FROM debian:trixie@sha256:db311a288aef4e4e0a3c2c1de9a948150774c7a16ac449fc117c899faff8902c

RUN sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/debian.sources \
    && apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends \
        acl build-essential ca-certificates curl dbus-daemon dconf-gsettings-backend \
        desktop-file-utils dpkg-dev ffmpeg git libasound2-dev libass-dev libbluray-dev \
        libbz2-dev libdav1d-dev libdvdnav-dev libdvdread-dev libgtk-4-dev liblcms2-dev \
        liblzma-dev libpipewire-0.3-dev libplacebo-dev libpulse-dev libuchardet-dev libzimg-dev \
        meson nasm ninja-build opus-tools patchelf pkg-config python3 rustup squashfs-tools \
        webp-pixbuf-loader xauth xvfb zlib1g-dev

COPY packaging/appimage/media.sh /usr/local/bin/
RUN media.sh /opt/media
ENV PKG_CONFIG_PATH=/opt/media/lib/pkgconfig LD_LIBRARY_PATH=/opt/media/lib

ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
COPY rust-toolchain.toml /opt/
# This installs the toolchain that the file names, without the documentation.
RUN cd /opt && rustup set profile minimal && cargo --version

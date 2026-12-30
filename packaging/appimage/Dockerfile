# Builds the AppImage in Debian 13, with a GTK, FFmpeg and mpv that have only what the app uses, and
# runs the tests with them. package-appimage.sh uses this, and RELEASING.md explains it.
FROM debian:trixie@sha256:db311a288aef4e4e0a3c2c1de9a948150774c7a16ac449fc117c899faff8902c AS packages

# Another value installs the current packages, where Docker would use what it has built before.
ARG PACKAGES=
RUN sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/debian.sources \
    && apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends \
        acl build-essential ca-certificates curl dbus-daemon dconf-gsettings-backend \
        desktop-file-utils dpkg-dev ffmpeg gettext git glslc gvfs libasound2-dev libass-dev \
        libbluray-dev libbz2-dev libdav1d-dev libdrm-dev libdvdnav-dev libdvdread-dev \
        libglib2.0-data libgtk-4-dev liblcms2-dev liblzma-dev libmp3lame-dev libpipewire-0.3-dev \
        libpulse-dev libuchardet-dev libvulkan-dev libxml2-utils libzimg-dev \
        meson nasm ninja-build opus-tools patchelf pkg-config python3 python3-glad rustup sassc \
        squashfs-tools wayland-protocols webp-pixbuf-loader xauth xvfb zlib1g-dev

FROM packages AS gtk
COPY packaging/appimage/build-gtk.sh packaging/appimage/patches /build/
RUN /build/build-gtk.sh /build /opt/libraries

FROM packages AS media
COPY packaging/appimage/build-media.sh /build/
RUN /build/build-media.sh /opt/libraries

FROM packages AS tools
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo CARGO_TARGET_DIR=/target
COPY rust-toolchain.toml /opt/
# This installs the toolchain that the file names.
RUN cd /opt && cargo --version
COPY --from=gtk /opt/libraries /opt/libraries
COPY --from=media /opt/libraries /opt/libraries
ENV PKG_CONFIG_PATH=/opt/libraries/lib/pkgconfig LIBRARY_PATH=/opt/libraries/lib
ENV LD_LIBRARY_PATH=/opt/libraries/lib

FROM tools AS source
ARG ALLOW_UNCHECKED_LANGUAGES=0
COPY . /source
WORKDIR /source

FROM source AS tests
ENV GDK_BACKEND=x11 GTK_A11Y=test G_DEBUG=fatal-criticals
# There is no desktop here that knows drives.
ENV GIO_USE_VFS=local GIO_USE_VOLUME_MONITOR=unix
# The tests check files with these programs, which need the whole FFmpeg of Debian.
RUN for name in ffmpeg ffprobe; do \
        printf '#!/bin/sh\nunset LD_LIBRARY_PATH\nexec /usr/bin/%s "$@"\n' "$name" \
            > "/usr/local/bin/$name" && chmod +x "/usr/local/bin/$name"; \
    done
# Some of them make sure over and over that a file is on the disk, which can take long on a real one.
RUN --mount=type=tmpfs,target=/tmp \
    --mount=type=cache,sharing=locked,target=/target \
    --mount=type=cache,sharing=locked,target=/opt/cargo/registry \
    cargo test --locked --all-targets \
    && dbus-run-session -- xvfb-run -a \
        cargo test --locked --bin media-organizer gtk_smoke -- --ignored

FROM source AS build
RUN --mount=type=cache,sharing=locked,target=/target \
    --mount=type=cache,sharing=locked,target=/opt/cargo/registry \
    packaging/appimage/pack.sh /output

# Only the files for a release.
FROM scratch AS appimage
COPY --from=build /output /

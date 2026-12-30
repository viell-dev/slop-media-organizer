#!/usr/bin/env bash
# Build the app and pack it into an AppImage. The Dockerfile runs this.
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage in the Dockerfile: $0 OUTPUT_DIRECTORY" >&2
    exit 1
fi

mkdir -p -- "$1"
output=$(realpath -- "$1")
here=$(realpath -- "$(dirname -- "${BASH_SOURCE[0]}")")
cd -- "$here/../.."
app_id=io.github.viell_dev.MediaOrganizer
name=Media_Organizer-x86_64.AppImage
version=$(python3 packaging/release_version.py)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
root=$stage/AppDir
doc=$root/usr/share/doc/media-organizer

# Download a file into the current folder, which has to be the one with this SHA-256.
fetch() {
    curl -sSfL --retry 3 -o "$3" "$2"
    sha256sum --check --quiet <<<"$1  $3"
}

cargo build --release --locked
python3 packaging/appimage/bundle.py "$root" "$CARGO_TARGET_DIR/release/media-organizer" \
    "$doc/libraries" "$stage/sources.txt"

install -m755 "$here/AppRun" "$root/AppRun"
install -Dm644 -t "$root/usr/share/applications" "packaging/$app_id.desktop"
install -Dm644 -t "$root/usr/share/icons/hicolor/scalable/apps" "packaging/$app_id.svg"
# Programs that show or install AppImages look for these at the top.
ln -s "usr/share/applications/$app_id.desktop" "$root/"
ln -s "usr/share/icons/hicolor/scalable/apps/$app_id.svg" "$root/"
ln -s "$app_id.svg" "$root/.DirIcon"
desktop-file-validate "$root/$app_id.desktop"
install -Dm644 -t "$root/usr/share/glib-2.0/schemas" /opt/libraries/share/glib-2.0/schemas/*.xml
glib-compile-schemas --strict "$root/usr/share/glib-2.0/schemas"
python3 packaging/gtk_translations.py "$root/usr" /opt/libraries /usr
# Without a folder in its name, a module is looked for where the libraries are.
pixbuf=/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0
"$pixbuf"/gdk-pixbuf-query-loaders "$pixbuf"/2.10.0/loaders/libpixbufloader-{bmp,gif,webp}.so |
    sed 's|^"/.*/|"|' > "$root/usr/lib/loaders.cache"

install -m644 -t "$doc" README.md LICENSE CHANGELOG.md
python3 packaging/third_party_licenses.py x86_64-unknown-linux-gnu \
    "$doc/THIRD-PARTY-LICENSES.txt"
install -m644 "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" \
    "$doc/RUST-LIBRARY-COPYRIGHT.html"
for crate in lofty lofty_attr ogg_pager; do
    install -Dm644 -t "$doc/crates/$crate" \
        "crates/$crate/LICENSE-APACHE" "crates/$crate/LICENSE-MIT"
done

# The sources of the libraries inside, as the licenses ask for, with the scripts that build them. The
# licenses of musl, mimalloc, zstd and zlib, which are in the runtime, only ask for their notices.
sources=$stage/Media_Organizer-$version-appimage-sources
mkdir -p -- "$sources"/{debian,runtime}
cp -- /opt/libraries/sources/* "$sources/debian/"
cp -R -- "$here" "$sources/scripts"
(cd -- "$sources/debian" && xargs apt-get source --download-only --only-source) < "$stage/sources.txt"
runtime=20251108
cd -- "$sources/runtime"
fetch 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
    "https://github.com/AppImage/type2-runtime/releases/download/$runtime/runtime-x86_64" runtime
fetch 4c4f6df4647c9f01f871d7edd3716d8aeeffda9d22ffbebe3fccd95a6ab52c95 \
    "https://github.com/AppImage/type2-runtime/archive/refs/tags/$runtime.tar.gz" \
    "type2-runtime-$runtime.tar.gz"
fetch 70589cfd5e1cff7ccd6ac91c86c01be340b227285c5e200baa284e401eea2ca0 \
    https://github.com/libfuse/libfuse/releases/download/fuse-3.15.0/fuse-3.15.0.tar.xz \
    fuse-3.15.0.tar.xz
fetch db0238c5981dabbd80ee09ae15387f390091668ca060a7bc38047912491443d3 \
    https://github.com/vasi/squashfuse/archive/0.5.2.tar.gz squashfuse-0.5.2.tar.gz
install -Dm644 -t "$doc/libraries/runtime" "$here"/licenses/*
for package in libzstd1 zlib1g; do
    install -m644 "/usr/share/doc/$package/copyright" "$doc/libraries/runtime/$package"
done
tar -xOf "type2-runtime-$runtime.tar.gz" "type2-runtime-$runtime/LICENSE" > "$doc/libraries/runtime/LICENSE"
tar -xOf fuse-3.15.0.tar.xz fuse-3.15.0/LGPL2.txt > "$doc/libraries/runtime/LICENSE-libfuse"
tar -xOf squashfuse-0.5.2.tar.gz squashfuse-0.5.2/LICENSE > "$doc/libraries/runtime/LICENSE-squashfuse"

# An AppImage is a program that mounts what is behind it.
mksquashfs "$root" "$stage/files" -root-owned -noappend -comp zstd -Xcompression-level 19 -quiet
cat runtime "$stage/files" > "$output/$name"
chmod 755 "$output/$name"
rm runtime
tar -cf "$output/$(basename -- "$sources").tar" -C "$stage" "$(basename -- "$sources")"
cd -- "$output"
for file in "$name" "$(basename -- "$sources").tar"; do
    sha256sum -- "$file" > "$file.sha256"
done
du -h -- "$name" ./*-sources.tar

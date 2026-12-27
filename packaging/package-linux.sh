#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 || $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    echo "Usage on x86-64 Linux: $0 OUTPUT_DIRECTORY" >&2
    exit 1
fi

mkdir -p -- "$1"
output=$(realpath -- "$1")
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
version=$(python3 packaging/release_version.py)
archive="slop-media-organizer-$version-x86_64-linux.tar.gz"
target=x86_64-unknown-linux-gnu
app_id=io.github.viell_dev.SlopMediaOrganizer
desktop=$app_id.desktop

stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "packaging/$desktop"
fi
cargo build --release --locked --target "$target" --target-dir "$stage/target"
install -Dm755 "$stage/target/$target/release/slop-media-organizer" \
    "$stage/package/bin/slop-media-organizer"
install -Dm644 "packaging/$desktop" "$stage/package/share/applications/$desktop"
install -Dm644 -t "$stage/package/share/icons/hicolor/scalable/apps" "packaging/$app_id.svg"
doc="$stage/package/share/doc/slop-media-organizer"
install -Dm644 -t "$doc" README.md LICENSE CHANGELOG.md
install -Dm644 -t "$doc/docs" docs/tag-fields.md
python3 packaging/third_party_licenses.py "$target" "$doc/THIRD-PARTY-LICENSES.txt"
install -m644 "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" \
    "$doc/RUST-LIBRARY-COPYRIGHT.html"

for crate in lofty lofty_attr ogg_pager; do
    install -Dm644 -t "$doc/crates/$crate" \
        "crates/$crate/LICENSE-APACHE" "crates/$crate/LICENSE-MIT"
done
install -Dm644 crates/README.md "$doc/crates/README.md"

# Only files: with entries for directories, extracting would change the permissions of those that
# exist, such as ~/.local/share.
(cd -- "$stage/package" && find bin share -type f -print0 | sort -z) |
    tar -czf "$output/$archive" -C "$stage/package" --null -T -
(cd -- "$output" && sha256sum -- "$archive" > "$archive.sha256")
printf '%s\n' "$output/$archive" "$output/$archive.sha256"

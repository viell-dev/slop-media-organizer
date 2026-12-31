#!/usr/bin/env bash
# Try each format on each distribution in a fresh container. With no older packages, just try
# the AppImage. Arch uses the AppImage only.
set -euo pipefail

if [[ $# != 1 && $# != 2 ]]; then
    echo "Usage with Docker: $0 APPIMAGE [OLDER_DIRECTORY]" >&2
    exit 1
fi

file=$(realpath -- "$1")
older=
if [[ $# == 2 ]]; then older=$(realpath -- "$2"); fi
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
logs=$(mktemp -d)
trap 'rm -rf -- "$logs"' EXIT
images=(debian:trixie ubuntu:24.04 ubuntu:26.04 fedora:44 fedora:45 archlinux:latest)

check() {
    local image=$1
    # A debugger may look at the app if it hangs.
    local run=(docker run --rm --cap-add SYS_PTRACE -v "$file:/AppImage:ro" -v "$PWD:/source:ro")
    local test=(/source/packaging/appimage/try.sh /AppImage /source/tests/playback/silence.flac)
    "${run[@]}" "$image" "${test[@]}"
    if [[ -n $older && $image != archlinux:* ]]; then
        "${run[@]}" -v "$(dirname -- "$file"):/current:ro" -v "$older:/older:ro" \
            "$image" "${test[@]}" --packages
    fi
}

declare -A running
for image in "${images[@]}"; do
    check "$image" > "$logs/$image" 2>&1 &
    running[$image]=$!
done
failed=0
for image in "${images[@]}"; do
    if wait "${running[$image]}"; then
        echo "Passed on $image:"
    else
        echo "Failed on $image:"
        failed=1
    fi
    sed 's/^/    /' "$logs/$image"
done
exit "$failed"

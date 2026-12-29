#!/usr/bin/env bash
# Start the AppImage in a new container of each of these distributions, all at the same time.
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage with Docker: $0 APPIMAGE" >&2
    exit 1
fi

file=$(realpath -- "$1")
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
logs=$(mktemp -d)
trap 'rm -rf -- "$logs"' EXIT
images=(debian:trixie ubuntu:24.04 ubuntu:26.04 fedora:latest archlinux:latest)
declare -A running
for image in "${images[@]}"; do
    # A debugger may look at the app if it hangs.
    docker run --rm --cap-add SYS_PTRACE -v "$file:/AppImage:ro" -v "$PWD:/source:ro" "$image" \
        /source/packaging/appimage/try.sh /AppImage /source/tests/playback/silence.flac \
        > "$logs/$image" 2>&1 &
    running[$image]=$!
done
failed=0
for image in "${images[@]}"; do
    if wait "${running[$image]}"; then
        echo "It starts on $image:"
    else
        echo "It does not start on $image:"
        failed=1
    fi
    sed 's/^/    /' "$logs/$image"
done
exit "$failed"

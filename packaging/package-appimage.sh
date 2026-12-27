#!/usr/bin/env bash
# Build the AppImage, with an archive of the sources of what is inside, in a container. It builds the
# image for that first, unless IMAGE names one that is there.
set -euo pipefail

if [[ $# != [12] || $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    echo "Usage on x86-64 Linux with Docker: $0 OUTPUT_DIRECTORY [IMAGE]" >&2
    exit 1
fi

mkdir -p -- "$1"
output=$(realpath -- "$1")
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
image=${2:-slop-media-organizer-appimage}

if [[ $# == 1 ]]; then
    docker build -t "$image" -f packaging/appimage/Dockerfile .
fi
docker run --rm -v "$PWD:/source:ro" -v "$output:/output" "$image" \
    /source/packaging/appimage/pack.sh /output

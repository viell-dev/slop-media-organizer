#!/usr/bin/env bash
# Build the AppImage, with an archive of the sources of what is inside, in a container.
set -euo pipefail

if [[ $# != 1 || $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    echo "Usage on x86-64 Linux with Docker: $0 OUTPUT_DIRECTORY" >&2
    exit 1
fi

mkdir -p -- "$1"
output=$(realpath -- "$1")
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
docker buildx build --build-arg PACKAGES --build-arg ALLOW_UNCHECKED_LANGUAGES \
    -f packaging/appimage/Dockerfile --target appimage \
    --output "$output" .

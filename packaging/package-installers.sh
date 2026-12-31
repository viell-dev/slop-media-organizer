#!/usr/bin/env bash
# Package the very files in the AppImage. Only the launcher, menu entry and icon go outside
# the private folder. The system must never look there for libraries for other programs.
set -euo pipefail
umask 022

if [[ $# != 1 && $# != 2 ]] || [[ $(uname -m) != x86_64 ]]; then
    echo "Usage on x86-64 Ubuntu with rpm: $0 DIST_DIRECTORY [OLDER_DIRECTORY]" >&2
    exit 1
fi

dist=$(realpath -- "$1")
here=$(dirname -- "$(realpath -- "$0")")
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
name=Media_Organizer-x86_64
id=io.github.viell_dev.MediaOrganizer
maintainer='viell <viell-dev@users.noreply.github.com>'
homepage=https://github.com/viell-dev/slop-media-organizer
summary='Play and organize your media library'

# Both dpkg and RPM put a tilde before the end of the string, so 0.1.0 replaces 0.1.0~rc.1.
version() {
    if [[ ! $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+(-(alpha|beta|rc)\.[0-9]+)?$ ]]; then
        echo "How to order package versions like $1 is not defined" >&2
        return 1
    fi
    echo "${1/-/\~}"
}

# Check both native comparators, including the move from one numbered beta to the next.
before() {
    local first second
    first=$(version "$1")-1 || return 1
    second=$(version "$2")-1 || return 1
    dpkg --compare-versions "$first" lt "$second" &&
        [[ $(rpm --eval "%{lua:print(rpm.vercmp('$first','$second'))}") == -1 ]]
}

# A fix for a stable version can come out after a test version of the next one.
previous() {
    local tag
    while IFS= read -r tag; do
        if [[ -n $tag ]] && before "$tag" "$1"; then
            echo "$tag"
            return
        fi
    done
}

before 0.1.0-beta.3 0.1.0-beta.10
before 0.1.0-beta.10 0.1.0-rc.1
tags=$'0.2.0-alpha.1\n0.1.0\n0.1.0-rc.1'
[[ $(previous 0.1.1 <<< "$tags") == 0.1.0 ]]
[[ $(previous 0.1.0 <<< "$tags") == 0.1.0-rc.1 ]]
[[ -z $(previous 0.1.0-rc.1 <<< "$tags") ]]

deb() {
    local requires
    requires='libc6 (>= 2.39), libgcc-s1, libstdc++6, libx11-xcb1, libx11-6, libxcb1, zlib1g'
    requires+=', libwayland-client0, libfontconfig1, libfreetype6, libasound2t64, libpipewire-0.3-0t64'
    requires+=', libgl1, libegl1, libgles2'
    mkdir root/DEBIAN
    cat > root/DEBIAN/control <<EOF
Package: media-organizer
Version: $number-$revision
Architecture: amd64
Section: sound
Priority: optional
Maintainer: $maintainer
Homepage: $homepage
Installed-Size: $(du -sk root/usr | cut -f1)
Depends: $requires
Description: $summary
EOF
    dpkg-deb --root-owner-group -Zzstd -z15 --build root "$output/$name.deb"
}

rpm_package() {
    # Keep the checked binaries intact, without build ID links or automatic library provides.
    cat > package.spec <<EOF
%global __os_install_post %{nil}
%global _build_id_links none
%global debug_package %{nil}
%global _binary_payload w15.zstdio
Name: media-organizer
Version: $number
Release: $revision
Summary: $summary
License: GPL-3.0-or-later
Packager: $maintainer
URL: $homepage
AutoReqProv: no
Requires: glibc >= 2.39, libgcc, libstdc++, libX11-xcb, libX11, libxcb, libwayland-client
Requires: alsa-lib, fontconfig, freetype, pipewire-libs, zlib-ng-compat
Requires: libglvnd-egl, libglvnd-gles, libglvnd-glx

%description
$summary

%install
mkdir -p "%{buildroot}"
cp -a "$PWD/root/usr" "%{buildroot}/"

%files
%defattr(-,root,root,-)
/usr/bin/media-organizer
/usr/lib/media-organizer
/usr/share/applications/$id.desktop
/usr/share/icons/hicolor/scalable/apps/$id.svg
EOF
    rpmbuild -bb --define "_topdir $PWD/build" package.spec
    mv build/RPMS/x86_64/*.rpm "$output/$name.rpm"
    rpm -qp --provides "$output/$name.rpm" > provides
    if grep -vE '^media-organizer(\(x86-64\))? = ' provides; then
        echo "The package provides more than the app" >&2
        exit 1
    fi
}

# The container that tries an installation runs as root. Check what other users get as well.
permissions() {
    awk '
        /^d/ && $1 != "drwxr-xr-x" { bad = 1 }
        /^-/ && $1 !~ /^-r..r..r../ { bad = 1 }
        /\/(AppRun|bin\/[^/]+)$/ && $1 !~ /^-r.xr.xr.x/ { bad = 1 }
        bad { print "Unexpected permissions: " $0; exit 1 }
    ' >&2
}

package() (
    local output=$1 number revision=$3
    number=$(version "$2")
    cd -- "$(mktemp -d "$stage/build.XXXXXX")"
    "$output/$name.AppImage" --appimage-extract >/dev/null
    local private=root/usr/lib/media-organizer
    mkdir -p "$private" root/usr/bin
    mv squashfs-root/{AppRun,usr} "$private/"
    cat > root/usr/bin/media-organizer <<'EOF'
#!/bin/sh
unset APPIMAGE APPIMAGE_EXTRACT_AND_RUN APPDIR
exec /usr/lib/media-organizer/AppRun "$@"
EOF
    chmod 755 root/usr/bin/media-organizer
    mkdir root/usr/share
    cp -a "$private"/usr/share/{applications,icons} root/usr/share/
    sed -i 's|^Exec=media-organizer |Exec=/usr/bin/media-organizer |' \
        "root/usr/share/applications/$id.desktop"
    desktop-file-validate "root/usr/share/applications/$id.desktop"
    deb
    rpm_package
    cd -- "$output"
    dpkg-deb --contents "$name.deb" | permissions
    rpm -qlvp "$name.rpm" | permissions
    for file in "$name.deb" "$name.rpm"; do
        sha256sum -- "$file" > "$file.sha256"
    done
)

current=$(python3 "$here/release_version.py")
package "$dist" "$current" 1
if [[ $# == 1 ]]; then exit; fi

# A release tries the upgrade from the previous packages. For the first such release, and in
# pull requests where the version in Cargo.toml may not have changed, package beta.2 as revision 0.
mkdir -p -- "$2"
older=$(realpath -- "$2")
[[ $older != "$dist" ]]
tag=
if [[ ${GITHUB_REF_TYPE:-} == tag ]]; then
    tags=$(gh api --paginate "repos/$GITHUB_REPOSITORY/releases" \
        --jq '.[] | select(.draft == false and any(.assets[]; .name == "Media_Organizer-x86_64.deb")) | .tag_name')
    tag=$(previous "$current" <<< "$tags")
fi
if [[ -n $tag ]]; then
    gh release download "$tag" --repo "$GITHUB_REPOSITORY" -D "$older" \
        -p "$name.deb" -p "$name.rpm" -p "$name.deb.sha256" -p "$name.rpm.sha256"
    (cd -- "$older" && sha256sum --check -- "$name.deb.sha256" "$name.rpm.sha256")
else
    file="$older/$name.AppImage"
    curl -fsSL --retry 3 "$homepage/releases/download/0.1.0-beta.2/$name.AppImage" -o "$file"
    sha256sum --check <<<"b09ec94f022cef658ba053f6afb4fc0475d797c99c775f8a5d52e34fbaf41740  $file"
    chmod +x "$file"
    package "$older" 0.1.0-beta.2 0
fi

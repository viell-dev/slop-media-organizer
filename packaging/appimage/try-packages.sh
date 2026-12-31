# Sourced by try.sh inside a fresh container. Install only the test tools first. Everything
# the app itself needs must come from its package or the dependencies it declares.
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -qq --no-install-recommends -o DPkg::Options::=--force-unsafe-io \
        dbus-bin dbus-daemon fonts-dejavu-core x11-utils xauth xvfb >/dev/null
    install_package() { (cd "$1" && apt install -y ./Media_Organizer-x86_64.deb); }
    version() { dpkg-query -W -f='${Version}' media-organizer; }
    remove_package() { apt remove -y media-organizer; }
else
    dnf install -q -y --setopt=install_weak_deps=False dbus-daemon dbus-tools \
        dejavu-sans-fonts xauth xorg-x11-server-Xvfb xwininfo >/dev/null
    install_package() { (cd "$1" && dnf install -y ./Media_Organizer-x86_64.rpm); }
    version() { rpm -q --qf '%{VERSION}-%{RELEASE}' media-organizer; }
    remove_package() { dnf remove -y media-organizer; }
fi

id=io.github.viell_dev.MediaOrganizer
entry=/usr/share/applications/$id.desktop
icon=/usr/share/icons/hicolor/scalable/apps/$id.svg
bundle=/usr/lib/media-organizer
launcher=/usr/bin/media-organizer
user=$HOME/.local/share/applications/$id.desktop
mkdir -p "$(dirname "$user")"
# An entry that the AppImage has made takes precedence. It belongs to the user on every upgrade.
sed -e 's|^Exec=.*|Exec="/AppImage" --appimage-extract-and-run|' \
    -e '/^Exec=/a TryExec=/AppImage\nX-MediaOrganizer-AppImage=true' \
    "/source/packaging/$id.desktop" > "$user"
sha256sum "$user" > "$folder/user.sha256"

install_package /older
old=$(version)
# It is only here for what it leaves behind. Up to beta.3, it could not start other programs everywhere.
OLDER=1 play "$launcher"
keep=("$data/library.sqlite3" "$data/playlist.m3u8" "$HOME/.config/media-organizer/settings.ini")
for file in "${keep[@]}"; do test -s "$file"; done
sha256sum "${keep[@]}" > "$folder/data.sha256"

install_package /current
[[ $(version) != "$old" ]]
sha256sum --check "$folder"/{user,data}.sha256
grep -Fx "Exec=$launcher %F" "$entry"
test -s "$icon"
[[ $(media-organizer --version) == "$("$program" --appimage-extract-and-run --version)" ]]
play "$launcher"
convert
play "$program" --appimage-extract-and-run

sha256sum "${keep[@]}" > "$folder/data.sha256"
remove_package
for file in "$launcher" "$bundle" "$entry" "$icon"; do test ! -e "$file"; done
sha256sum --check "$folder"/{user,data}.sha256
echo "Installed, updated from $old, played, converted and removed. The user's files remain."

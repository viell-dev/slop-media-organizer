"""Install GTK and GLib's own catalogs for the languages that the app offers."""

import os
import shutil
import struct
import sys
from pathlib import Path

import release_version

PO = release_version.ROOT / "po"
# Keys for which the app's texts have another name than GTK, which shows them in the menus.
KEYS = {
    "sv": {
        "Return": "Enter",
        "KP_Enter": "Enter (knappsats)",
        "Space": "Mellanslag",
        "KP_Space": "Mellanslag (knappsats)",
    },
}


def lines(file):
    """Return the lines of a file without the comments."""
    text = file.read_text(encoding="utf-8").splitlines()
    return [line for line in text if not line.startswith("#")]


def languages(po, drafts):
    fields = [line.split("|") for line in lines(po / "languages")]
    return [key for key, _, checked_by in fields if drafts or checked_by.strip()]


def offered(version, po=PO):
    """Return the languages that build.rs puts into this version besides American English."""
    drafts = version.startswith(tuple(lines(po / "drafts")))
    allowed = os.environ.get("ALLOW_UNCHECKED_LANGUAGES")
    return languages(po, {"0": False, "1": True}.get(allowed, drafts))


def signed_off(po=PO):
    """Return the languages that the setup for Windows is in without being asked. For development,
    ALLOW_UNCHECKED_LANGUAGES=1 adds the others."""
    return languages(po, os.environ.get("ALLOW_UNCHECKED_LANGUAGES") == "1")


def rename_keys(file, names):
    """Give keys other names in a compiled catalog of GTK. The new names go to its end."""
    catalog = bytearray(file.read_bytes())
    count, originals, translations = struct.unpack_from("<3I", catalog, 8)
    for index in range(count):
        length, start = struct.unpack_from("<2I", catalog, originals + 8 * index)
        context, _, key = catalog[start : start + length].decode().partition("\x04")
        if context == "keyboard label" and key in names:
            name = names[key].encode()
            struct.pack_into("<2I", catalog, translations + 8 * index, len(name), len(catalog))
            catalog += name + b"\0"
    file.write_bytes(catalog)


def install(package, gtk, glib, version, po=PO):
    for key in offered(version, po):
        folder = Path("share/locale") / key / "LC_MESSAGES"
        (package / folder).mkdir(parents=True, exist_ok=True)
        for prefix, name in [(gtk, "gtk40.mo"), (glib, "glib20.mo")]:
            shutil.copyfile(prefix / folder / name, package / folder / name)
        if key in KEYS:
            rename_keys(package / folder / "gtk40.mo", KEYS[key])


if __name__ == "__main__":
    install(*map(Path, sys.argv[1:]), release_version.current())

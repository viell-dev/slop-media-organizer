"""Install GTK and GLib's own catalogs for the languages that the app offers."""

import os
import shutil
import sys
from pathlib import Path

import release_version

PO = release_version.ROOT / "po"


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


def install(package, gtk, glib, version, po=PO):
    for key in offered(version, po):
        folder = Path("share/locale") / key / "LC_MESSAGES"
        (package / folder).mkdir(parents=True, exist_ok=True)
        for prefix, name in [(gtk, "gtk40.mo"), (glib, "glib20.mo")]:
            shutil.copyfile(prefix / folder / name, package / folder / name)


if __name__ == "__main__":
    install(*map(Path, sys.argv[1:]), release_version.current())

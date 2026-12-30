"""Install GTK and GLib's own catalogs for the languages that build.rs offers."""

import os
import shutil
import sys
from pathlib import Path

LANGUAGES = Path(__file__).resolve().parents[1] / "po/languages"


def install(package, gtk, glib, languages=LANGUAGES):
    drafts = os.environ.get("ALLOW_UNCHECKED_LANGUAGES") == "1"
    for row in languages.read_text(encoding="utf-8").splitlines():
        if row.startswith("#"):
            continue
        key, _, checked_by = row.split("|")
        if not (drafts or checked_by.strip()):
            continue
        folder = Path("share/locale") / key / "LC_MESSAGES"
        (package / folder).mkdir(parents=True, exist_ok=True)
        for prefix, name in [(gtk, "gtk40.mo"), (glib, "glib20.mo")]:
            shutil.copyfile(prefix / folder / name, package / folder / name)


if __name__ == "__main__":
    install(*map(Path, sys.argv[1:]))

"""Install GTK and GLib's own catalogs for the languages that the app offers."""

import os
import shutil
import sys
from pathlib import Path

LANGUAGES = Path(__file__).resolve().parents[1] / "po/languages"


def offered(languages=LANGUAGES):
    """Return the languages that build.rs puts into the app besides American English."""
    drafts = os.environ.get("ALLOW_UNCHECKED_LANGUAGES") == "1"
    rows = languages.read_text(encoding="utf-8").splitlines()
    fields = [row.split("|") for row in rows if not row.startswith("#")]
    return [key for key, _, checked_by in fields if drafts or checked_by.strip()]


def install(package, gtk, glib, languages=LANGUAGES):
    for key in offered(languages):
        folder = Path("share/locale") / key / "LC_MESSAGES"
        (package / folder).mkdir(parents=True, exist_ok=True)
        for prefix, name in [(gtk, "gtk40.mo"), (glib, "glib20.mo")]:
            shutil.copyfile(prefix / folder / name, package / folder / name)


if __name__ == "__main__":
    install(*map(Path, sys.argv[1:]))

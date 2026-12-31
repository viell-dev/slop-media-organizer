"""Read the package version or validate a release tag and write its notes."""

import datetime
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOWNLOADS = "https://github.com/viell-dev/slop-media-organizer/releases/download"
NUMBER = r"(?:0|[1-9][0-9]*)"
PRERELEASE_ID = rf"(?:{NUMBER}|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
SEMVER = re.compile(
    rf"{NUMBER}\.{NUMBER}\.{NUMBER}"
    rf"(?:-(?P<prerelease>{PRERELEASE_ID}(?:\.{PRERELEASE_ID})*))?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?",
    re.ASCII,
)


def validate_tag(tag, version):
    match = SEMVER.fullmatch(tag)
    if not match or tag != version:
        raise ValueError(f"Expected a bare SemVer tag matching {version}, got {tag!r}")
    return match


def unwrapped(text):
    """Join the lines of each paragraph and list item, as GitHub shows every line break of notes."""
    lines = []
    for line in text.strip().splitlines():
        start = line.lstrip()
        continues = start and lines and lines[-1] and not lines[-1].startswith("#")
        if continues and not start.startswith(("- ", "#")):
            lines[-1] += f" {start}"
        else:
            lines.append(line)
    return "\n".join(lines)


def downloads(version):
    """The first line of the notes. The update window of the app leaves it out, by its first word."""
    files = f"{DOWNLOADS}/{version}/Media_Organizer-x86_64"
    windows, linux = f"[Installer]({files}-setup.exe)", f"[AppImage]({files}.AppImage)"
    deb = f"[.deb]({files}.deb)"
    rpm = f"[.rpm]({files}.rpm)"
    return f"**Download:** {windows} for Windows · {linux}, {deb} or {rpm} for Linux"


def release_notes(changelog, version):
    heading = rf"^## \[{re.escape(version)}\] - ([0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}})$"
    sections = re.split(r"(?m)(?=^## )", changelog)
    for section in sections:
        title, _, body = section.partition("\n")
        match = re.fullmatch(heading, title)
        if match and body.strip():
            datetime.date.fromisoformat(match[1])
            return unwrapped(body)
    raise ValueError(f"Expected dated, nonempty changelog notes for {version}")


def current():
    """Return the version of the package."""
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    validate_tag(version, version)
    return version


def main():
    version = current()
    if len(sys.argv) == 1:
        print(version)
    elif len(sys.argv) == 3:
        match = validate_tag(sys.argv[1], version)
        notes = release_notes((ROOT / "CHANGELOG.md").read_text(), version)
        Path(sys.argv[2]).write_text(f"{downloads(version)}\n\n{notes}\n")
        print("true" if match["prerelease"] else "false")
    else:
        raise ValueError("Usage: release_version.py [TAG NOTES_FILE]")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        sys.exit(str(error))

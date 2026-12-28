"""Write the license notices of the crates that a release binary contains."""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NOTICE = re.compile(r"licen[cs]e|copying|copyright|notice|unlicense", re.IGNORECASE)
RULE = "=" * 80
# The packages of these crates leave out the license text, which their repository has:
# https://github.com/RustAudio/dasp
LEFT_OUT = {
    "dasp_frame": "dasp-LICENSE-MIT",
    "dasp_sample": "dasp-LICENSE-MIT",
}
INTRODUCTION = """\
Third-party licenses

The program of Media Organizer contains the crates listed below. Their license
and copyright texts follow, each after the crates that ship it. Where a crate
offers a choice of licenses, every text it ships is included.

The source of each version is at the address after it.

SQLite, which libsqlite3-sys contains, is in the public domain.
RUST-LIBRARY-COPYRIGHT.html has the notices of the Rust standard library."""


def cargo(arguments):
    command = ["cargo", *arguments.split(), "--locked"]
    return subprocess.check_output(command, cwd=ROOT, text=True)


def linked_packages(target):
    """Return the metadata of each crate in the binary, without the application itself."""
    tree = cargo(
        f"tree --target {target} --edges normal,no-proc-macro"
        " --prefix none --no-dedupe --format {p}"
    )
    linked = {tuple(line.split()[:2]) for line in tree.splitlines()}
    metadata = json.loads(
        cargo(f"metadata --format-version 1 --filter-platform {target}")
    )
    packages = [
        package
        for package in metadata["packages"]
        if (package["name"], f"v{package['version']}") in linked
    ]
    if len(packages) != len(linked):
        raise ValueError("Expected one package for each crate in the dependency tree")
    application = metadata["resolve"]["root"]
    return [package for package in packages if package["id"] != application]


def notices(package):
    """Return the license and copyright texts that a crate ships, in order of file name."""
    crate = Path(package["manifest_path"]).parent
    # Data in the sources can have a license of its own, such as Unicode tables.
    files = [*crate.iterdir(), *(crate / "src").rglob("*")]
    files = [
        file
        for file in files
        if file.is_file() and NOTICE.match(file.name) and file.suffix != ".rs"
    ]
    # The Rust bindings declare GPLv3 but leave its text out of both packages.
    # Their sys crate ships the C library in a separate directory, with its own notices.
    if package["name"] == "bliss-audio-aubio-sys":
        files.extend([crate / "aubio/AUTHORS", crate / "aubio/COPYING"])
    if package["name"] == "bliss-audio-aubio-rs" and not files:
        files = [ROOT / "LICENSE"]
    if not files and package["name"] in LEFT_OUT:
        files = [ROOT / "packaging/licenses" / LEFT_OUT[package["name"]]]
    if not files:
        raise ValueError(f"{package['name']} {package['version']} ships no license text")
    return [tidy(file.read_text(encoding="utf-8")) for file in sorted(files)]


def tidy(text):
    """Remove differences in line endings and outer blank lines."""
    return "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")


def document(packages):
    """Return the notices of `packages`, with each text once."""
    crates = []
    users = {}
    for package in sorted(packages, key=lambda package: package["name"]):
        crate = f"{package['name']} {package['version']}"
        if package["source"]:
            source = f"https://crates.io/crates/{package['name']}/{package['version']}"
        else:
            source = "source in this project's repository"
        crates.append(f"{crate}: {package['license']}\n    {source}")
        for text in dict.fromkeys(notices(package)):
            users.setdefault(text, []).append(crate)
    sections = [INTRODUCTION, "\n".join(crates)]
    for text, names in users.items():
        sections += ["\n".join([RULE, *names, RULE]), text]
    return "\n\n".join(sections) + "\n"


def main():
    if len(sys.argv) != 3:
        raise ValueError("Usage: third_party_licenses.py TARGET OUTPUT_FILE")
    text = document(linked_packages(sys.argv[1]))
    Path(sys.argv[2]).write_text(text, encoding="utf-8")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        sys.exit(str(error))

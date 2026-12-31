"""Package the app for Windows with the libraries that it needs, from an MSYS2 CLANG64 on the PATH.

This makes a .zip and an installer, for which Inno Setup's compiler has to be on the PATH too. With
EXECUTABLE, package that one to try the package out. Otherwise build a release, and collect the
sources that have to be published with it as well.
"""

import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

import gtk_translations
import release_version
import third_party_licenses

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-gnullvm"
APP = "media-organizer"
SETUP = "Media_Organizer-x86_64-setup"
SYSTEM = Path(os.environ.get("SystemRoot", "C:/Windows")) / "System32"
SOURCES = "https://repo.msys2.org/mingw/sources"
LOADERS = "lib/gdk-pixbuf-2.0/2.10.0"
# The module for WebP. GTK reads all other usual formats of covers without one.
WEBP = "libpixbufloader-webp.dll"
# What GLib and GTK start or load without the app being linked to it, and the program that the app
# converts songs with.
STARTED = ["bin/gdbus.exe", f"{LOADERS}/loaders/{WEBP}", "bin/ffmpeg.exe"]
# This breaks the copy protection of DVDs, which some countries forbid to distribute. libdvdread
# also works without it, and looks for one that the user has.
UNWANTED = "libdvdcss-2.dll"
DVDREAD = "libdvdread-8.dll"
BLURAY = "libbluray-4.dll"
# Libraries under these licenses can be passed on without their source. Any other name, such as
# "custom", can stand for one that asks for it.
PERMISSIVE = {
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "ISC",
    "MIT",
    "Zlib",
}
# MSYS2 leaves out these texts of its packages. The app has the same license as some.
GPL3 = "../../LICENSE"
LEFT_OUT = {
    "ffmpeg": [GPL3],
    "fftw": ["GPL-2.0.txt"],
    "gmp": ["LGPL-3.0.txt", GPL3, "GPL-2.0.txt"],
    "gnutls": ["LGPL-2.1.txt", GPL3],
    "gst-plugins-bad-libs": ["LGPL-2.1.txt"],
    "gst-plugins-base": ["LGPL-2.1.txt"],
    "gstreamer": ["LGPL-2.1.txt"],
    "lame": ["LGPL-2.1.txt"],
    "libass": ["libass.txt"],
    # This is for ASM, which is in its Java files.
    "libbluray": ["asm.txt"],
    "libcaca": ["WTFPL.txt", "LGPL-2.1.txt"],
    "libcdio": [GPL3],
    "libcdio-paranoia": [GPL3, "LGPL-2.1.txt"],
    "libidn2": ["LGPL-3.0.txt", GPL3, "GPL-2.0.txt"],
    "libssh": ["LGPL-2.1.txt"],
    "libtheora": ["libtheora.txt"],
    "libva": ["libva.txt"],
    "libvorbis": ["libvorbis.txt"],
    "libvpx": ["libvpx.txt"],
    "libx264": ["GPL-2.0.txt"],
    "lz4": ["lz4.txt"],
    "mpv": ["GPL-2.0.txt", "LGPL-2.1.txt"],
    "nettle": ["LGPL-3.0.txt", GPL3, "GPL-2.0.txt"],
    "openal": ["LGPL-2.1.txt", "openal.txt"],
    "opencore-amr": ["Apache-2.0.txt"],
    "p11-kit": ["p11-kit.txt"],
    "rtmpdump": ["LGPL-2.1.txt", "GPL-2.0.txt"],
    "vid.stab": ["GPL-2.0.txt"],
    "webp-pixbuf-loader": ["LGPL-2.1.txt"],
    "x265": ["GPL-2.0.txt"],
    "xvidcore": ["GPL-2.0.txt"],
    "zimg": ["WTFPL.txt"],
}
INTRODUCTION = """\
Libraries of the Windows package

The app uses the libraries listed below, and the programs ffmpeg.exe of FFmpeg and
gdbus.exe of GLib. The MSYS2 project has built them from the sources of their
authors: https://www.msys2.org/. Their license texts are in the folder "licenses"
beside this file.

The sources of all libraries whose license asks for them, with MSYS2's recipes to
build them, are in this file:

    {sources}

It is among the files of the release that this package comes from:
https://github.com/viell-dev/slop-media-organizer/releases. For a time, MSYS2 also
has the sources of every library: {url}

libdvdread is built from MSYS2's sources with the option "-Dlibdvdcss=disabled", so
that this package does not contain libdvdcss. The files in "share/java" are built
from those of libbluray with the option "-Dbdj_jar=enabled"."""


def run(*command, **options):
    return subprocess.check_output([str(part) for part in command], text=True, **options)


def write(path, text):
    path.write_text(text, encoding="utf-8", newline="\n")


def copy(source, target):
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)


def sections(text):
    """Return the lines of each section in a file of pacman's database."""
    found = re.finditer(r"%(\w+)%\n(.*?)(?:\n\n|\n*\Z)", text, re.DOTALL)
    return {section[1]: section[2].split("\n") for section in found}


class Library:
    """A package of MSYS2."""

    def __init__(self, folder):
        about = sections((folder / "desc").read_text(encoding="utf-8"))
        self.name = re.sub("^mingw-w64-clang-x86_64-", "", about["NAME"][0])
        self.version = about["VERSION"][0]
        self.licenses = [name.removeprefix("spdx:") for name in about.get("LICENSE", [])]
        self.url = about.get("URL", [""])[0]
        self.source = f"{about['BASE'][0]}-{self.version}.src.tar.zst"
        self.files = sections((folder / "files").read_text(encoding="utf-8")).get("FILES", [])

    def asks_for_source(self):
        """Whether the library can only be passed on with its source, as far as is known."""
        names = " AND ".join(self.licenses).replace("(", " ").replace(")", " ")
        return not names or not all(
            any(name.strip() in PERMISSIVE for name in choice.split(" OR "))
            for choice in names.split(" AND ")
        )

    def notices(self, root):
        """Return the files with its license texts, by where they go in the package."""
        files = [file.partition("/share/licenses/")[2] for file in self.files]
        found = {
            to: root / file for to, file in zip(files, self.files) if to and to[-1] != "/"
        }
        for name in LEFT_OUT.get(self.name, []):
            file = (ROOT / "packaging/licenses" / name).resolve()
            found[f"{self.name}/{file.name}"] = file
        if not found:
            raise ValueError(f"{self.name} has no license text: add it to LEFT_OUT")
        return found


def libraries(root):
    """Return the library that each file of an MSYS2 installation belongs to."""
    folders = [path.parent for path in (root / "var/lib/pacman/local").glob("*/desc")]
    return {file: library for library in map(Library, folders) for file in library.files}


def imports(file):
    text = run("llvm-readobj", "--coff-imports", file)
    return {name.lower() for name in re.findall(r"^ +Name: (.+)$", text, re.MULTILINE)}


def closure(files, available, imports=imports):
    """Return the files with all libraries that they need, directly or not."""
    needed = dict.fromkeys(files)
    waiting = list(needed)
    while waiting:
        file = waiting.pop()
        for name in sorted(imports(file)):
            if library := available.get(name):
                if library not in needed:
                    needed[library] = None
                    waiting.append(library)
            elif not (SYSTEM / name).exists() and not name.startswith("api-ms-win-"):
                raise ValueError(f"{file.name} needs {name}, which is not there")
    return list(needed)


def download(folder, names):
    folder.mkdir()
    urls = [f"{SOURCES}/{name}" for name in names]
    options = ["--fail", "--silent", "--show-error", "--retry", "3", "--parallel"]
    run(SYSTEM / "curl.exe", *options, "--output-dir", folder, "--remote-name-all", *urls)


def build(root, library, stage, option, *targets):
    """Build a library with an option of ours, from the sources of the version that MSYS2 has.

    Return the folder with the results."""
    folder = stage / library.name
    download(folder, [library.source, f"{library.source}.sig"])
    # pacman checks the signatures of what it installs with the same keys. This path is within the
    # installation of MSYS2.
    keys = ["--keyring", "/etc/pacman.d/gnupg/pubring.gpg"]
    signed = [f"{library.source}.sig", library.source]
    run(root / "usr/bin/gpgv.exe", *keys, *signed, cwd=folder)
    run(SYSTEM / "tar.exe", "-xf", library.source, cwd=folder)
    [archive] = folder.glob(f"*/{library.name}-*.tar.*")
    run(SYSTEM / "tar.exe", "-xf", archive, cwd=folder)
    [source] = [path.parent for path in folder.glob("*/meson.build")]
    options = ["--buildtype=release", "--default-library=shared", "--wrap-mode=nodownload", option]
    environment = os.environ | {"CC": "clang"}
    run("meson", "setup", *options, folder / "build", source, env=environment)
    run("meson", "compile", "-C", folder / "build", *targets)
    return folder / "build/src"


def loaders(cache):
    """Return the part of gdk-pixbuf's list of modules that is about the packaged one."""
    entries = cache.split("\n\n")
    [entry] = [entry for entry in entries if WEBP in entry.strip().partition("\n")[0]]
    # gdk-pixbuf leaves out an entry without an empty line after it.
    return entry.strip() + "\n\n"


def about(used, archive):
    """Return the text about the libraries in the package."""
    lines = [INTRODUCTION.format(sources=archive, url=SOURCES)]
    for library in used:
        licenses = ", ".join(library.licenses)
        lines.append(f"{library.name} {library.version}: {licenses}\n    {library.url}")
        lines[-1] += f"\n    {library.source}"
    return "\n\n".join(lines) + "\n"


def documents(package, used, root, archive):
    """Add the documentation and all licenses."""
    folder = package / "share/doc" / APP
    names = ["README.md", "LICENSE", "CHANGELOG.md", "docs/tag-fields.md", "crates/README.md"]
    for crate in ["lofty", "lofty_attr", "ogg_pager"]:
        names += [f"crates/{crate}/LICENSE-APACHE", f"crates/{crate}/LICENSE-MIT"]
    for name in names:
        copy(ROOT / name, folder / name)
    crates = third_party_licenses.linked_packages(TARGET)
    write(folder / "THIRD-PARTY-LICENSES.txt", third_party_licenses.document(crates))
    rust = Path(run("rustc", "--print", "sysroot").strip()) / "share/doc/rust"
    copy(rust / "COPYRIGHT-library.html", folder / "RUST-LIBRARY-COPYRIGHT.html")
    write(folder / "LIBRARIES.txt", about(used, archive))
    for library in used:
        for name, notice in library.notices(root).items():
            copy(notice, folder / "licenses" / name)


def assemble(package, executable, stage, archive):
    """Fill the folder of the package and return the libraries in it."""
    found = shutil.which("gdbus")
    if not found:
        raise ValueError("The programs of MSYS2's CLANG64 are not on the PATH")
    prefix = Path(found).parents[1]
    root = prefix.parent
    owners = libraries(root)
    available = {file.name.lower(): file for file in (prefix / "bin").glob("*.dll")}
    del available[UNWANTED]
    library = owners[f"{prefix.name}/bin/{DVDREAD}"]
    own = build(root, library, stage, "-Dlibdvdcss=disabled") / DVDREAD
    available[DVDREAD] = own

    needed = closure([executable, *(prefix / file for file in STARTED)], available)
    copy(executable, package / "bin" / f"{APP}.exe")
    used = set()
    for file in needed[1:]:
        place = f"bin/{DVDREAD}" if file == own else file.relative_to(prefix).as_posix()
        copy(file, package / place)
        used.add(owners[f"{prefix.name}/{place}"])
    used = sorted(used, key=lambda library: library.name)
    # libbluray runs the menus of many Blu-ray discs with these, if the user has Java. It looks for
    # files of its own version there.
    library = owners[f"{prefix.name}/bin/{BLURAY}"]
    built = build(root, library, stage, "-Dbdj_jar=enabled", "bdj-jar") / "libbluray/bdj"
    for name in ["libbluray", "libbluray-awt"]:
        [file] = built.glob(f"{name}-j2se-*.jar")
        copy(file, package / "share/java" / file.name)

    cache = (prefix / LOADERS / "loaders.cache").read_text(encoding="utf-8")
    write(package / LOADERS / "loaders.cache", loaders(cache))
    schemas = "share/glib-2.0/schemas"
    for schema in (prefix / schemas).glob("org.gtk.gtk4.*.xml"):
        copy(schema, package / schemas / schema.name)
    run("glib-compile-schemas", package / schemas)
    gtk_translations.install(package, prefix, prefix, release_version.current())
    for schema in (package / schemas).glob("*.xml"):
        schema.unlink()
    documents(package, used, root, archive)
    return used


def checksum(file):
    with file.open("rb") as content:
        digest = hashlib.file_digest(content, "sha256").hexdigest()
    write(Path(f"{file}.sha256"), f"{digest}  {file.name}\n")


def icon(executable):
    """Return the icon that build.rs has made for a program."""
    # Where exactly Cargo keeps it depends on its version.
    found = list(executable.parent.glob(f"build/{APP}*/**/app.ico"))
    if not found:
        raise ValueError(f"{executable} is not where Cargo has built it, with its icon")
    return max(found, key=lambda file: file.stat().st_mtime)


def installer(output, package, executable, options):
    """Make the installer for the files in the package."""
    version = release_version.current()
    number = version.partition("-")[0]
    values = {"Files": package, "Icon": icon(executable), "Version": version, "Number": number}
    options = [*options, "--quiet", f"--output-dir={output}", f"--output-filename={SETUP}"]
    options += [f"-D{name}={value}" for name, value in values.items()]
    options += [f"-D{language}" for language in gtk_translations.signed_off()]
    # It says on its output what is wrong.
    subprocess.check_call(["iscc", *options, str(ROOT / "packaging/windows_setup.iss")])
    return output / f"{SETUP}.exe"


def main():
    if len(sys.argv) not in (2, 3):
        raise ValueError("Usage: package_windows.py OUTPUT_DIRECTORY [EXECUTABLE]")
    output = Path(sys.argv[1]).resolve()
    output.mkdir(parents=True, exist_ok=True)
    name = f"Media_Organizer-{release_version.current()}-x86_64-windows"
    archive = f"{name}-sources.zip"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as stage:
        stage = Path(stage).resolve()
        trying = len(sys.argv) == 3
        if trying:
            executable = Path(sys.argv[2]).resolve()
        else:
            build = ["build", "--release", "--locked", "--target", TARGET]
            run("cargo", *build, "--target-dir", stage / "target", cwd=ROOT)
            executable = stage / "target" / TARGET / f"release/{APP}.exe"
        package = stage / "package" / name
        used = assemble(package, executable, stage, archive)
        # Compressing takes minutes.
        setup = installer(output, package, executable, ["--no-compression"] if trying else [])
        checksum(setup)
        print(setup)
        archives = [(output / f"{name}.zip", package.parent, zipfile.ZIP_DEFLATED)]
        if not trying:
            wanted = {library.source for library in used if library.asks_for_source()}
            download(stage / "sources", sorted(wanted))
            # They are compressed already.
            archives.append((output / archive, stage / "sources", zipfile.ZIP_STORED))
        for file, folder, compression in archives:
            with zipfile.ZipFile(file, "w", compression) as content:
                for path in sorted(path for path in folder.rglob("*") if path.is_file()):
                    content.write(path, path.relative_to(folder))
            checksum(file)
            print(file)


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        sys.exit(str(error))

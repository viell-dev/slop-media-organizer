"""Copy the app, FFmpeg's program and the libraries that they need into the folder that becomes the
AppImage.

libraries.toml has the side of each one: inside or from the system. A library that is on neither,
or one that is not needed any more, is an error, so that nothing changes sides by accident.
"""

import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
# What the Dockerfile has built.
BUILT = Path("/opt/libraries")
SYSTEM = Path("/usr/lib/x86_64-linux-gnu")
FOLDERS = [BUILT / "lib", SYSTEM, SYSTEM / "pulseaudio", SYSTEM / "gvfs"]
LOADERS = SYSTEM / "gdk-pixbuf-2.0/2.10.0/loaders"
# What GLib and GdkPixbuf load by themselves: the settings of the desktop, its drives and what gvfs
# has on them, and kinds of pictures that GTK does not know. The first three ask programs of the
# system, whose versions can be others. GLib starts other programs through the last one. It would only
# look for that where Debian has it, so AppRun says where it is.
MODULES = {
    "gio/modules/libdconfsettings.so": SYSTEM / "gio/modules/libdconfsettings.so",
    "gio/modules/libgioremote-volume-monitor.so": SYSTEM
    / "gio/modules/libgioremote-volume-monitor.so",
    "gio/modules/libgvfsdbus.so": SYSTEM / "gio/modules/libgvfsdbus.so",
    "libpixbufloader-bmp.so": LOADERS / "libpixbufloader-bmp.so",
    "libpixbufloader-gif.so": LOADERS / "libpixbufloader-gif.so",
    "libpixbufloader-webp.so": LOADERS / "libpixbufloader-webp.so",
    "gio-launch-desktop": SYSTEM / "glib-2.0/gio-launch-desktop",
}


def output(*command):
    return subprocess.check_output(command, text=True)


def needed(file):
    return output("patchelf", "--print-needed", file).split()


def find(name):
    for folder in FOLDERS:
        if (folder / name).exists():
            return (folder / name).resolve()
    raise FileNotFoundError(f"{name} is not installed")


def closure(files, system, inside):
    """Return where each library is that goes inside, and the names that come from the system."""
    copied, left, unknown = {}, set(), {}
    pending = [Path(file) for file in files]
    while pending:
        file = pending.pop()
        for name in needed(file):
            if name in system:
                left.add(name)
            elif name not in inside:
                unknown.setdefault(name, file.name)
            elif name not in copied:
                copied[name] = find(name)
                pending.append(copied[name])
    unused = (system - left) | (inside - copied.keys())
    problems = [f"{name}, which {file} needs, is not listed" for name, file in unknown.items()]
    problems += [f"{name} is listed, but nothing needs it" for name in unused]
    if problems:
        raise SystemExit("libraries.toml does not fit:\n  " + "\n  ".join(sorted(problems)))
    return copied, left


def place(source, target, libraries):
    """Copy a program or library that finds others in the folder `libraries`."""
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    target.chmod(0o755)
    path = os.path.relpath(libraries, target.parent)
    origin = "$ORIGIN" if path == "." else f"$ORIGIN/{path}"
    subprocess.check_call(["patchelf", "--set-rpath", origin, target])


def package(file):
    """Return the Debian package that a file is from."""
    # The files of a merged /usr can be known by their paths before that.
    owners = output("dpkg-query", "--search", f"*{file.relative_to('/usr')}")
    return owners.split(":")[0]


def main():
    appdir, program, notices, sources = map(Path, sys.argv[1:])
    listed = tomllib.loads((HERE / "libraries.toml").read_text())
    system, inside = set(listed["system"]), set(listed["inside"])
    programs = [program, BUILT / "bin/ffmpeg"]
    copied, _ = closure([*programs, *MODULES.values()], system, inside)

    libraries = appdir / "usr/lib"
    for file in programs:
        place(file, appdir / "usr/bin" / file.name, libraries)
    for name, file in copied.items():
        place(file, libraries / name, libraries)
    for name, file in MODULES.items():
        place(file, libraries / name, libraries)
    # With these, libbluray runs the menus of many Blu-ray discs, if the system has Java. It looks
    # for them beside itself. They are from the same source package.
    for name in ["libbluray", "libbluray-awt"]:
        [file] = BUILT.glob(f"share/java/{name}-j2se-*.jar")
        shutil.copy(file, libraries)

    # The packages have the license texts, and lead to the sources.
    files = [*copied.values(), *MODULES.values()]
    packages = {package(file) for file in files if not file.is_relative_to(BUILT)}
    # libplacebo includes the OpenGL loader generated from this package.
    packages.add("python3-glad")
    for name in packages:
        notices.joinpath(name).mkdir(parents=True)
        shutil.copy(f"/usr/share/doc/{name}/copyright", notices / name)
    for file in BUILT.glob("share/doc/*/copyright"):
        notices.joinpath(file.parent.name).mkdir(parents=True)
        shutil.copy(file, notices / file.parent.name)
    shutil.copytree("/usr/share/common-licenses", notices / "common-licenses")
    form = "--showformat=${source:Package}=${source:Version}\n"
    lines = output("dpkg-query", "--show", form, *sorted(packages)).splitlines()
    sources.write_text("".join(f"{line}\n" for line in sorted(set(lines))))


if __name__ == "__main__":
    main()

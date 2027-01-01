import gettext
import shutil
import struct
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import gtk_translations as translations
import package_windows as packaging


class TranslationTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.po = Path(directory.name)
        languages = "# Test\none|One|Signer\ntwo|Two|\nthree|Three| \t\n"
        (self.po / "languages").write_text(languages, encoding="utf-8")
        shutil.copy(translations.PO / "drafts", self.po)

    # src/translation has the same rule for build.rs, with a test of its own.
    def test_only_the_betas_before_the_first_stable_version_have_drafts(self):
        everything = ["one", "two", "three"]
        for version, drafts in [
            ("0.1.0-beta.3", True),
            ("0.1.0-beta.12", True),
            ("0.1.0-rc.1", False),
            ("0.1.0", False),
            ("0.1.1", False),
            ("0.1.1-beta.1", False),
            ("0.2.0-alpha.1", False),
            ("0.2.0-beta.1", False),
            ("1.0.0", False),
        ]:
            for allowed, expected in [("", drafts), ("0", False), ("1", True)]:
                with patch.dict("os.environ", ALLOW_UNCHECKED_LANGUAGES=allowed):
                    offered = translations.offered(version, self.po)
                    self.assertEqual(offered, everything if expected else ["one"], version)

    def test_the_setup_only_follows_windows_into_what_is_signed_off(self):
        for allowed, expected in [("", 1), ("0", 1), ("1", 3)]:
            with patch.dict("os.environ", ALLOW_UNCHECKED_LANGUAGES=allowed):
                self.assertEqual(len(translations.signed_off(self.po)), expected)

    def test_only_the_languages_in_the_binary(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for key in ["one", "two", "three"]:
                for prefix, name in [("gtk", "gtk40.mo"), ("glib", "glib20.mo")]:
                    file = root / prefix / "share/locale" / key / "LC_MESSAGES" / name
                    file.parent.mkdir(parents=True)
                    file.write_bytes(name.encode())
            for drafts, keys in [("0", ["one"]), ("1", ["one", "three", "two"])]:
                package = root / drafts
                with patch.dict("os.environ", ALLOW_UNCHECKED_LANGUAGES=drafts):
                    prefixes = [root / "gtk", root / "glib"]
                    translations.install(package, *prefixes, "1.0.0", self.po)
                locale = package / "share/locale"
                self.assertEqual(sorted(folder.name for folder in locale.iterdir()), keys)
                for key in keys:
                    for name in ["gtk40.mo", "glib20.mo"]:
                        self.assertEqual((locale / key / "LC_MESSAGES" / name).read_bytes(), name.encode())

    def test_gtk_has_the_key_names_of_the_app(self):
        texts = [
            ("", "Content-Type: text/plain; charset=UTF-8\n"),
            ("Return", "Tillbaka"),
            ("keyboard label\4Return", "Retur"),
            ("keyboard label\4Space", "Blanksteg"),
            ("keyboard label\4Up", "Upp"),
        ]
        file = self.po / "gtk40.mo"
        file.write_bytes(catalog(texts))
        translations.rename_keys(file, translations.KEYS["sv"])
        with file.open("rb") as opened:
            renamed = gettext.GNUTranslations(opened)
        self.assertEqual(renamed.pgettext("keyboard label", "Return"), "Enter")
        self.assertEqual(renamed.pgettext("keyboard label", "Space"), "Mellanslag")
        self.assertEqual(renamed.pgettext("keyboard label", "Up"), "Upp")
        self.assertEqual(renamed.gettext("Return"), "Tillbaka")


def catalog(texts):
    """Return a compiled catalog, as msgfmt writes it."""
    columns = [[text.encode() for text in column] for column in zip(*texts)]
    header = 28
    data = header + 16 * len(texts)
    table, strings = b"", b""
    for column in columns:
        for text in column:
            table += struct.pack("<2I", len(text), data + len(strings))
            strings += text + b"\0"
    originals, translated = header, header + 8 * len(texts)
    start = struct.pack("<7I", 0x950412DE, 0, len(texts), originals, translated, 0, data)
    return start + table + strings


def package(root, name, licenses, files):
    folder = root / "var/lib/pacman/local" / name
    folder.mkdir(parents=True)
    name = f"mingw-w64-clang-x86_64-{name}"
    names = "\n".join(licenses)
    (folder / "desc").write_text(
        f"%NAME%\n{name}\n\n%VERSION%\n1.2-3\n\n%BASE%\nmingw-w64-base\n\n"
        f"%URL%\nhttps://example.org\n\n%LICENSE%\n{names}\n\n"
    )
    (folder / "files").write_text("%FILES%\n" + "\n".join(files) + "\n\n")


class PackageWindowsTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def library(self, name, licenses, files=()):
        package(self.root, name, licenses, [f"clang64/bin/{name}.dll", *files])
        return packaging.libraries(self.root)[f"clang64/bin/{name}.dll"]

    def test_what_a_library_needs_is_packaged_once(self):
        needs = {
            "app.exe": {"a.dll", "api-ms-win-crt-heap-l1-1-0.dll"},
            "a.dll": {"b.dll"},
            "b.dll": {"a.dll"},
        }
        available = {name: Path("bin", name) for name in ["a.dll", "b.dll", "c.dll"]}
        find = lambda file: needs[file.name]
        files = packaging.closure([Path("app.exe")], available, find)
        self.assertEqual([file.name for file in files], ["app.exe", "a.dll", "b.dll"])
        needs["b.dll"] = {"gone.dll"}
        with self.assertRaisesRegex(ValueError, "b.dll needs gone.dll"):
            packaging.closure([Path("app.exe")], available, find)

    def test_only_a_license_that_is_known_to_need_no_source_goes_without(self):
        for number, (licenses, asks) in enumerate(
            [
                (["spdx:MIT"], False),
                (["spdx:Apache-2.0 WITH LLVM-exception"], False),
                (["spdx:BSD-3-Clause OR GPL-2.0-or-later"], False),
                (["spdx:MIT AND (GPL-3.0-or-later OR LGPL-3.0-or-later)"], True),
                (["spdx:MIT", "GPL"], True),
                (["custom"], True),
                ([""], True),
            ]
        ):
            library = self.library(f"lib{number}", licenses)
            self.assertEqual(library.asks_for_source(), asks, licenses)

    def test_every_library_has_a_license_text(self):
        licenses = "clang64/share/licenses/"
        files = [licenses, licenses + "a/", licenses + "a/LICENSE", licenses + "a/b/LICENSE"]
        found = self.library("a", ["MIT"], files).notices(self.root)
        self.assertEqual(sorted(found), ["a/LICENSE", "a/b/LICENSE"])
        self.assertEqual(found["a/LICENSE"], self.root / licenses / "a/LICENSE")
        with self.assertRaisesRegex(ValueError, "b has no license text"):
            self.library("b", ["MIT"]).notices(self.root)
        # What MSYS2 has of a library is not always all of it.
        for name, texts in packaging.LEFT_OUT.items():
            found = self.library(name, [], files[2:3]).notices(self.root)
            self.assertEqual(len(found), 1 + len(texts))
            for file in list(found.values())[1:]:
                self.assertTrue(file.is_file(), file)

    def test_the_list_of_modules_only_has_the_packaged_one(self):
        entries = [
            f'"lib\\\\loaders\\\\{name}"\n"image" 5 "gdk-pixbuf"\n"RIFF" "" 100'
            for name in ["libpixbufloader-gif.dll", packaging.WEBP]
        ]
        cache = "# Modules\n#\n\n" + "\n\n".join(entries) + "\n\n"
        self.assertEqual(packaging.loaders(cache), entries[1] + "\n\n")

    def test_the_text_about_the_libraries_names_their_sources(self):
        text = packaging.about([self.library("a", ["spdx:MIT", "GPL"])], "sources.zip")
        self.assertIn("\n    sources.zip\n", text)
        source = "mingw-w64-base-1.2-3.src.tar.zst"
        self.assertIn(f"a 1.2-3: MIT, GPL\n    https://example.org\n    {source}\n", text)


if __name__ == "__main__":
    unittest.main()

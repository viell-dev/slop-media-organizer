import tempfile
import unittest
from pathlib import Path

import package_windows as packaging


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

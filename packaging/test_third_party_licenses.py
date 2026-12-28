import tempfile
import unittest
from pathlib import Path

import third_party_licenses as licenses


class ThirdPartyLicensesTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def package(self, name, files):
        for path, text in files.items():
            file = self.root / name / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(text.encode())
        return {
            "name": name,
            "version": "1.0.0",
            "license": "MIT",
            "source": "registry+https://github.com/rust-lang/crates.io-index",
            "manifest_path": str(self.root / name / "Cargo.toml"),
        }

    def test_each_text_appears_once_after_all_its_crates(self):
        text = licenses.document(
            [
                self.package("beta", {"LICENSE-MIT": "\nShared\n\ntext  \n"}),
                self.package(
                    "alpha",
                    {"COPYING": "Shared\r\n\r\ntext\r\n", "Notice.txt": "Alpha only"},
                ),
            ]
        )
        address = "https://crates.io/crates/alpha/1.0.0"
        self.assertIn(f"alpha 1.0.0: MIT\n    {address}\nbeta", text)
        rule = licenses.RULE
        self.assertIn(
            f"{rule}\nalpha 1.0.0\nbeta 1.0.0\n{rule}\n\nShared\n\ntext\n", text
        )
        self.assertIn(f"{rule}\nalpha 1.0.0\n{rule}\n\nAlpha only\n", text)
        self.assertEqual(text.count("Shared"), 1)

    def test_notices_for_data_in_the_sources_count(self):
        package = self.package(
            "tables",
            {
                "LICENSE": "Crate",
                "src/unicode/LICENSE-UNICODE": "Data",
                "src/license.rs": "code",
                "tests/LICENSE": "Fixture",
                "README.md": "Read me",
            },
        )
        self.assertEqual(licenses.notices(package), ["Crate", "Data"])

    def test_a_text_that_a_crate_leaves_out_comes_from_here(self):
        package = self.package("dasp_frame", {"README.md": "Read me"})
        [text] = licenses.notices(package)
        self.assertIn("Copyright (c) 2016 RustAudio Developers", text)
        # Its own one counts as soon as there is one.
        package = self.package("dasp_frame", {"LICENSE": "Own"})
        self.assertEqual(licenses.notices(package), ["Own"])

    def test_bindings_and_the_bundled_aubio_library(self):
        bindings = self.package("bliss-audio-aubio-rs", {"README.md": "Read me"})
        self.assertIn("GNU GENERAL PUBLIC LICENSE", licenses.notices(bindings)[0])
        library = self.package(
            "bliss-audio-aubio-sys",
            {"aubio/AUTHORS": "Authors", "aubio/COPYING": "Terms"},
        )
        self.assertCountEqual(licenses.notices(library), ["Authors", "Terms"])

    def test_a_crate_without_a_text_is_an_error(self):
        package = self.package("bare", {"README.md": "Read me"})
        with self.assertRaisesRegex(ValueError, "bare 1.0.0 ships no license text"):
            licenses.document([package])


if __name__ == "__main__":
    unittest.main()

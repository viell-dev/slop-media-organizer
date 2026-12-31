import unittest

import release_version as release


class ReleaseVersionTest(unittest.TestCase):
    def test_downloads(self):
        version = "0.1.0-beta.3"
        links = release.downloads(version)
        self.assertTrue(links.startswith("**Download:**"))
        for suffix in ("-setup.exe", ".AppImage", ".deb", ".rpm"):
            self.assertIn(f"/{version}/Media_Organizer-x86_64{suffix})", links)

    def test_exact_semver(self):
        for version, prerelease in (
            ("0.1.0-alpha.1", "alpha.1"),
            ("1.2.3", None),
            ("1.2.3+build-1", None),
        ):
            with self.subTest(version=version):
                self.assertEqual(
                    release.validate_tag(version, version)["prerelease"], prerelease
                )

    def test_invalid_or_mismatched_tag(self):
        for tag, version in (
            ("v0.1.0-alpha.1", "v0.1.0-alpha.1"),
            ("0.1.0-alpha.01", "0.1.0-alpha.01"),
            ("0.01.0", "0.01.0"),
            ("1.0.0-rc.2", "1.0.0-rc.1"),
        ):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                release.validate_tag(tag, version)

    def test_release_notes(self):
        changelog = (
            "## [Unreleased]\n\n## [0.1.0-alpha.1] - 2026-12-13\n"
            "\n### Added\n\n- Grid\n\n## [0.0.1] - 2026-01-01\n- Older\n"
        )
        self.assertEqual(
            release.release_notes(changelog, "0.1.0-alpha.1"), "### Added\n\n- Grid"
        )
        wrapped = (
            "## [0.1.0] - 2026-12-13\n\nA text\nin two lines.\n\n### Added\n- **Grid** has\n"
            "  cells\n  ([#1](https://example.com/1)).\n- Rows\n"
        )
        self.assertEqual(
            release.release_notes(wrapped, "0.1.0"),
            "A text in two lines.\n\n### Added\n- **Grid** has cells "
            "([#1](https://example.com/1)).\n- Rows",
        )
        for date in ("YYYY-MM-DD", "2026-02-30"):
            with self.subTest(date=date), self.assertRaises(ValueError):
                release.release_notes(
                    changelog.replace("2026-12-13", date), "0.1.0-alpha.1"
                )


if __name__ == "__main__":
    unittest.main()

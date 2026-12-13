# Changelog

This project follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Choose which grid columns to show and remember their order, widths and visibility.
- Expose visible grid rows, cells and column headings to screen readers, and
  announce cursor and selection changes.
- Convert between tags and file names, preview edits and undo saved renames.

### Changed

- Size grid rows from the current font and draw the grid with theme colours,
  including high contrast and accent colours. Grid lines stay sharp at fractional
  display scales.
- Require GTK 4.14 or newer.

## [0.1.0-alpha.1] - YYYY-MM-DD

### Added

- Open a folder and browse supported audio files, including optional subfolders.
- View tags and file properties in a sortable, keyboard-navigable grid and edit tag
  cells in place.
- Edit selected cells in bulk with fill, numbering, find and replace, case
  conversion and clipboard paste. Undo and redo pending edits.
- Inspect and edit tags shared by selected files in the tag form.
- Save pending tag edits in a batch with per-file feedback and undo the last save
  where the original values can be restored.

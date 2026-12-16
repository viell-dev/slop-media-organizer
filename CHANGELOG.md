# Changelog

This project follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Type on a cell to replace its text, press Delete to clear the selected cells and
  Ctrl+A to select every cell. Up and Down commit an open edit and move.
- **Clear Visible Tags of Selected Files** in the **Edit** menu.
- A coloured bar and tint on cells with unsaved edits.
- Keyboard shortcuts in the **Edit** menu, which now groups related commands.

### Changed

- **Fill Down** with one row selected fills every row below it.
- Selected cells have a translucent accent colour over the whole cell, with an outline
  around the current cell.
- Ctrl+Z with nothing left to undo points to **Undo Save**.

### Fixed

- The cell editor's text was off-centre and hard to read on the selection colour.

### Removed

- Editing file names and building them from tags. Renaming files will return as its
  own feature. **Tags from File Name** still reads tags from names.

## [0.1.0-alpha.1] - 2026-12-13

The first test build of the tag editor, for x86-64 Linux with GTK 4.14 or newer and
glibc 2.39 or newer. Report how it works for you in the
[test request](https://github.com/viell-dev/slop-media-organizer/issues/34).

### Added

- Open a folder and browse supported audio files, including optional subfolders.
- View tags and file properties in a sortable, keyboard-navigable grid and edit tag
  cells in place.
- Choose which grid columns to show and remember their order, widths and visibility.
- Edit selected cells in bulk with fill, numbering, find and replace, case
  conversion and clipboard paste. Undo and redo pending edits.
- Inspect and edit tags shared by selected files in the tag form.
- Convert between tags and file names, preview edits and undo saved renames.
- Save pending tag edits in a batch with per-file feedback and undo the last save
  where the original values can be restored.
- Size grid rows from the current font and draw the grid with theme colours,
  including high contrast and accent colours. Grid lines stay sharp at fractional
  display scales.
- Expose visible grid rows, cells and column headings to screen readers, and
  announce cursor and selection changes.

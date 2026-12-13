# Agent Notes

Read [README.md](./README.md) and [CONTRIBUTING.md](./CONTRIBUTING.md) before changes.
The assigned scope is the tag editor milestone in
[#2](https://github.com/viell-dev/slop-media-organizer/issues/2). Do not add playback or
other behavior outside it, or dependencies it does not need, without an assigned issue.

Keep `main` protected with pull requests, passing CI, and no administrator bypass.
Use task branches from `main`. CI runs formatting, Clippy, tests, and documentation
on Linux with the pinned toolchain; macOS and Windows checks return only when those
platforms become targets. Review the complete diff after checks pass and record
evidence and any remaining limits in the pull request.

Do not publish stable builds before a person installs and uses a representative
candidate and reports on its main workflow. Repeat that check after substantial
UI or workflow changes. Track any required human action in an assigned issue;
automation and agent review do not replace it. Before leaving alpha, obtain an
agreed stable release goal. Publish prereleases by following
[RELEASING.md](./RELEASING.md). A documentation site is deferred until a release is
intended for general use; keep public claims accurate in the meantime.

# Agent Notes

Read [README.md](./README.md) and [CONTRIBUTING.md](./CONTRIBUTING.md) before changes. The
standalone tag editor in [#2](https://github.com/viell-dev/slop-media-organizer/issues/2) is the
first milestone. The current one is [Library milestone 3: browsing all files by tag, refresh options
and issues](https://github.com/viell-dev/slop-media-organizer/issues/88). Keep changes within the
assigned issue. Playback ([#91](https://github.com/viell-dev/slop-media-organizer/issues/91),
[#92](https://github.com/viell-dev/slop-media-organizer/issues/92)) comes next.

Keep `main` protected with pull requests, passing CI, and no administrator bypass.
Use task branches from `main`. CI runs formatting, Clippy, tests, and documentation
on Linux with the pinned toolchain; macOS and Windows checks return only when those
platforms become targets. Review the complete diff after checks pass and record
evidence and any remaining limits in the pull request.

Before requesting a human test, verify observable behavior yourself and record the results and
limits in the issue. Test grid logic in Rust and exercise actual key and pointer input for
shortcuts, focus and hit targets. Calling a command directly misses those paths. Keep untested
mechanics with the agent and explain any specific environment gap. Ask people only for judgments or
observations that require them, such as whether they could tell which files a command would change
or how to recover from a mistake.

Do not publish stable builds before a person installs and uses a representative
candidate and reports on its main workflow. Repeat that check after substantial
UI or workflow changes. Track any required human action in an assigned issue;
automation and agent review do not replace it. Before leaving alpha, obtain an
agreed stable release goal. Publish prereleases by following
[RELEASING.md](./RELEASING.md). A documentation site is deferred until a release is
intended for general use; keep public claims accurate in the meantime.
